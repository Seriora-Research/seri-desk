# Fase 10 — Inteligencia de Código Nativa vía LSP

## 1. Objetivo

Dotar al agente nativo de Seri Desktop de **inteligencia semántica de código en tiempo real** usando el protocolo abierto **Language Server Protocol (LSP 3.17)** directamente desde Rust (`seri-tools::lsp`), siguiendo el estándar de los mejores agentes de código modernos (como OpenCode):

1. **Diagnósticos automáticos post-edit:** tras cada `edit_file` o `write_file` exitoso, Seri sincroniza el documento con el language server correspondiente, espera una ventana acotada (`~600 ms`) y adjunta un bloque compacto `<lsp_diagnostics>` dentro del mismo `ToolResult` **únicamente si existen errores o warnings**. El agente detecta errores de tipos, imports o sintaxis al instante sin gastar turnos ni tokens corriendo `cargo check` o `tsc` completos tras cada cambio.
2. **Herramientas nativas de navegación semántica (read-only, paralelas):** `lsp_diagnostics`, `lsp_definition`, `lsp_references` y `lsp_hover`, para que el agente navegue símbolos reales del compilador en vez de adivinar con `grep`.

---

## 2. Principios de Performance y Cero Bloat

1. **0 language servers al iniciar Seri Desktop:** el arranque en frío no levanta ningún subproceso LSP (0 MB RAM / 0 % CPU en reposo).
2. **Arranque perezoso (Lazy Spawn) por `(workspace_root, language)`:** un language server se inicia recién en el primer `edit_file`, `write_file` o llamada `lsp_*` sobre un archivo cuya extensión coincida con un servidor habilitado.
3. **Auto-detección sin descargas forzadas:** Seri busca los binarios ya presentes en `PATH` (o rutas configuradas por el usuario en Settings):
   * **Rust:** `rust-analyzer`
   * **TypeScript / JavaScript:** `typescript-language-server` (`--stdio`)
   * **Python:** `basedpyright-langserver` (`--stdio`) o `pyright-langserver` (`--stdio`)
   * **Go:** `gopls`
   * **C / C++:** `clangd`
   * Si un lenguaje no tiene servidor instalado, `edit_file` / `write_file` siguen funcionando exactamente igual (degradación silenciosa, cero errores espurios) y las tools `lsp_*` responden un mensaje claro indicando qué binario falta.
4. **Reaper por inactividad (10 min) y limpieza de árbol de procesos:** cualquier servidor LSP sin actividad durante `10 min` (o al cerrar la app / borrar worktree) se apaga limpiamente (`shutdown` + `exit` + `ProcessTreeGuard` Job Object / process group).
5. **Aislamiento de worktrees (Fase 8):** las instancias LSP se indexan por `(canonical_workspace_root, language)`, por lo que una sesión en un `git worktree` nunca contamina diagnósticos ni símbolos del árbol base.

---

## 3. Diseño Técnico

### 3.1 Transporte LSP (`seri-tools::lsp`)

A diferencia de MCP/ACP (newline-delimited JSON), LSP usa framing HTTP-style sobre `stdio`:

```text
Content-Length: <bytes>\r\n
\r\n
<utf-8 JSON-RPC 2.0 payload>
```

* **Módulo `seri-tools/src/lsp/`:**
  * `types.rs`: `LspLanguage`, `LspServerSpec`, `LspDiagnostic`, `LspSeverity`, `LspLocation`, `LspConfig`, `LspServerStatus`, conversión bidireccional `PathBuf ↔ file:// URI` (cross-platform Windows `file:///C:/...` y Unix `file:///...`).
  * `client.rs`: cliente JSON-RPC 2.0 bidireccional con framing `Content-Length`, writer serializado, reader concurrente que despacha responses, notificaciones entrantes (`textDocument/publishDiagnostics`) a un caché por URI con `tokio::sync::Notify` para espera reactiva (cero polling), y responde `workspace/configuration` / `client/registerCapability` sin bloquear al servidor.
  * `manager.rs`: `LspManager` (`Arc` compartida en `AppState`) con:
    * Mapa concurrente `(PathBuf, LspLanguage) -> Arc<LspClient>` + tracking de versiones de documentos abiertos (`didOpen` / `didChange` / `didSave`).
    * Auto-detección de binarios + overrides de ruta personalizada desde SQLite (`app_settings`).
    * `sync_file_and_wait_diagnostics(workspace_root, path, wait_ms)` con debounce acotado y tope de salida (máx. 20 diagnósticos por archivo, priorizando `Error` antes que `Warning`).
    * Idle reaper cada 30 s (umbral 10 min) + `shutdown_all()` y `shutdown_for_root(root)` (invocado al descartar worktrees o cerrar la app).

### 3.2 Integración en `ToolSuite` y Agent Loop

* **Post-edit automático:** `ToolSuite` recibe opcionalmente `Arc<LspManager>`. Cuando `edit_file` o `write_file` finaliza con éxito y `auto_diagnostics_enabled == true`, llama a `sync_file_and_wait_diagnostics` (timeout duro `600 ms`, cancelable con `CancellationToken`). Si devuelve diagnósticos no vacíos, agrega:
  ```text
  <lsp_diagnostics file="src/foo.rs" server="rust-analyzer">
  - [error] line 42:13: mismatched types: expected `u32`, found `&str`
  </lsp_diagnostics>
  ```
* **4 tools read-only nativas** (marcadas `is_read_only = true` → ejecutan en paralelo en `loop_engine`, sin fricción de permisos dentro del workspace, respetando siempre `fs_boundary` y contención de symlinks):
  * `lsp_diagnostics { path }`: devuelve diagnósticos actuales de un archivo.
  * `lsp_definition { path, line, character }`: resuelve definición(es) del símbolo (1-based `line`/`character` amigables para el modelo, traducidas internamente a 0-based UTF-16 LSP).
  * `lsp_references { path, line, character, include_declaration? }`: lista referencias en el workspace (acotado a máx. 50 resultados dentro de `workspace_roots`).
  * `lsp_hover { path, line, character }`: firma de tipo y documentación del símbolo.

### 3.3 IPC y UI Minimalista

* **Comandos IPC tipados (`tauri-specta`):**
  * `get_lsp_status`: devuelve estado de detección de los 5 lenguajes soportados (binario encontrado, versión, ruta personalizada, cantidad de servidores activos en memoria, configuración global `enabled` / `autoDiagnostics`). Nunca spawnea servidores LSP.
  * `update_lsp_config`: guarda `enabled`, `autoDiagnostics` y overrides de ruta por lenguaje en SQLite (`app_settings`), apagando servidores afectados si cambió una ruta o se deshabilitó.
* **UI en Settings (`Settings → Tools / LSP` o sección dedicada minimalista):**
  * Toggle global de **LSP Code Intelligence** y **Auto-diagnostics after edits**.
  * Tabla minimalista (sin cajas ni bordes pesados) con los 5 lenguajes, badge de estado (`Detected` / `Not installed` / `Running`), versión y campo opcional para ruta personalizada.
* **Diagnostics (`doctor`):** nuevo chequeo no bloqueante `"lsp-servers"` que informa cuántos language servers están disponibles y cuántos procesos están corriendo (0 en reposo).

---

## 4. Plan de PRs Atómicos (Fase 10)

### PR 1 — `feat/lsp-stdio-client` (Transporte `Content-Length` + `LspManager`)
* Nuevo módulo `seri-tools/src/lsp/` (`types.rs`, `client.rs`, `manager.rs`, `mod.rs`).
* Framing `Content-Length` bidireccional sobre `AsyncRead`/`AsyncWrite` y `tokio::process::Child` con `ProcessTreeGuard` + ring buffer `stderr` redactado.
* `LspManager` con arranque perezoso por `(root, language)`, tracking `didOpen`/`didChange`/`didSave`, caché reactivo de `publishDiagnostics`, auto-detección de los 5 lenguajes e idle reaper.
* Suite de tests determinísticos con servidor LSP mock en Rust (probando `initialize`, `didOpen`/`didChange` + espera reactiva de `publishDiagnostics`, `definition`, `references`, `hover`, URI Windows/Unix y shutdown limpio).

### PR 2 — `feat/lsp-tools-and-post-edit-diagnostics` (Tools + Post-Edit + Backend IPC)
* 4 tools read-only (`lsp_diagnostics`, `lsp_definition`, `lsp_references`, `lsp_hover`) registradas en `ToolSuite` (respetando `fs_boundary`, Plan Mode read-only y ejecución paralela).
* Hook post-edit acotado (`600 ms`) en `edit_file` y `write_file` para adjuntar `<lsp_diagnostics>`.
* `Arc<LspManager>` en `AppState`, limpieza en quit/worktree discard, comandos IPC `get_lsp_status` y `update_lsp_config`, actualización de `src/bindings/tauri.ts` y chequeo `"lsp-servers"` en `Diagnostics`.

### PR 3 — `feat/lsp-settings-ui` (UI Minimalista en Settings + Verificación Real)
* Sección **Code Intelligence (LSP)** en Settings (minimalista, sin bordes pesados) + tests Vitest.
* Verificación end-to-end en app desktop real (`verify-seri` con `SERI_DATA_DIR` aislado) probando detección, configuración persistida, `Diagnostics` y diagnósticos reales con servidor mock/real.

---

## 5. Criterio de Done (End-of-Phase)

* **Checks obligatorios:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* **Performance:** 0 procesos LSP en arranque en frío, latencia post-edit acotada (`≤ 600 ms` si hay servidor, `0 ms` si no hay servidor), bundle inicial `< 450 kB` raw.
* **Verificación en app desktop real (`verify-seri`):** Settings muestra estado real de servidores LSP, guarda config en SQLite tras reinicio y `Diagnostics` reporta `"lsp-servers"` sin levantar procesos en reposo.
