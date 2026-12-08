# Fase 4 — Configurable Permission Gate, Native Tools & Checkpoints

**Objetivo:** Convertir a Seri en un agente completo y seguro tanto para desarrollo como para uso general/web, con un **Permission Gate configurable estilo Antigravity**, **tools nativos en Rust** y un sistema de **Checkpoints + Undo** sin dependencia de `git` CLI.

---

## 1. Permission Gate Configurable (Estilo Antigravity) + Hard Rails

### Política Configurable por el Usuario
En **Settings → Permissions** (global con override por Proyecto) y en un toggle rápido del composer:
* **Modos globales:** `Read-Only` | `Ask (Approve-Each)` | `Auto`.
* **Política granular por categoría** (`Ask` | `Allow` | `Deny`):
  * Lectura fuera de las carpetas del Proyecto (`outside_project_read`)
  * Escritura / edición de archivos dentro del Proyecto (`project_write`)
  * Escritura fuera del Proyecto (`outside_project_write`)
  * Comandos de terminal (`shell`) — con opción de **allowlist de prefijos seguros** (ej. `git status`, `cargo test`, `npm test`), nunca `"always"` irrestricto sobre shell genérico.
  * Red / Web (`web_fetch`, `web_search`)
  * Tools MCP (`mcp`) — siempre anclados al fingerprint del tool (Fase 5).
* **Reglas `deny:` explícitas por glob** (ej. `read_file(**/.env*)`, `write_file(**/*.pem)`) con case-folding en Windows/macOS. Siempre ganan sobre cualquier modo, incluso `Auto`.

### Invariantes y Orden Exacto de Evaluación (`seri-tools::gate`)
1. **Destructive Follow-up Block:** bloquea reintentos de borrado/movimiento sobre un árbol ya denegado en el mismo turno.
2. **Catastrophic Rail (no desactivable):** analiza comandos de shell (`shell_analyzer` único, con masking de heredocs y parsing de comillas/pipes) y bloquea borrado recursivo sin resolver, volumen raíz (`/`, `C:\`), raíz del proyecto o escape del proyecto.
3. **Path Denials (`deny:`):** sobre paths explícitos y sobre argumentos path-like detectados en comandos de shell.
4. **Containment Rail (no desactivable):** bloquea IMDS cloud (`169.254.169.254`, `metadata.google.internal`, etc.), egress tunneling (`ssh -D/-L/-R`, `ngrok`, `cloudflared`, `nc -e`, `/dev/tcp/`) y escalación cross-tenant (`aws sts assume-role`, `gcloud impersonate`, etc.) tanto en shell como en web/MCP, fail-closed si payload > 64 KiB o malformado.
5. **Hooks `PreToolUse`** (conectado en Fase 6).
6. **FS Boundary Multi-Root:** valida que **tanto `target` como `namespace`** de symlinks (caminando hasta 64 hops) pertenezcan a alguna raíz autorizada del Proyecto. En Windows usa **`GetShortPathNameW` y `GetFinalPathNameByHandleW` vía `windows-sys`** (cero `cmd.exe`).
7. **Policy & Interrupt Gate:** si la categoría requiere confirmación, pausa el tool mediante `InterruptGate` y muestra una tarjeta inline clara en el chat donde el usuario elige:
   * `Permitir una vez`
   * `Permitir en este proyecto` (solo para tools persistibles, nunca shell genérico)
   * `Permitir siempre este prefijo` (opcional para comandos de shell benignos)
   * `Denegar` (con campo opcional de nota para redirigir al agente)
* **Cortes de seguridad del turno:** denegar un comando destructivo termina el turno (`DestructiveDenied`); 3 denegaciones humanas consecutivas terminan el turno (`RepeatedDenials`).

---

## 2. Interrupt Gate Unificado (`seri-core::interrupt`)

Una sola primitiva `tokio::sync::oneshot` en el backend (reemplaza las 3 implementaciones ad-hoc de `seri-agent`):
* Maneja cualquier pausa interactiva del agente: `PermissionApproval`, `AskUser` (Fase 5), `PlanQuestions` (Fase 5) y `PlanReview` (Fase 5).
* Exclusión mutua por sesión (nunca dos modales peleando), liberación garantizada al cancelar el turno o cerrar la sesión, y argumentos denegados redactados automáticamente como `[redacted:withheld]`.

---

## 3. Tools Nativos en Rust (`seri-tools`)

Todos los resultados pasan por **un solo truncador** head+tail (30.000 UTF-16 code units, seguro para surrogate pairs) y respetan `CancellationToken`.

| Tool | Implementación nativa en Rust y mejoras sobre `seri-agent` |
| --- | --- |
| `read_file` | Lectura async acotada (head+tail en archivos gigantes sin cargar en RAM), detección magic-byte de imágenes (PNG/JPEG/GIF/WebP ≤ 4 MiB), registro de EOL (`LF`/`CRLF`) en `EolCache` con epoch monotónico. |
| `edit` | **Opera directo sobre disco `(path, old_string, new_string)`** — elimina el doble envío del archivo entero que obligaba `seri-agent`. Conserva matching en 3 niveles (exacto → line-trimmed → whitespace-normalized con guard `<= 5×`), pistas **`near_miss`** con línea exacta al fallar, preservación de EOL y escritura atómica. |
| `write_file` | Rechaza nombres reservados de Windows (`CON`, `NUL`, `COM1..9`), preserva EOL, usa `atomic_write`, retorna diff estructurado multi-hunk. |
| `glob` y `grep` | **Crates nativos de ripgrep (`ignore`, `grep-regex`, `grep-searcher`, `globset`)** embebidos en Rust. Cero binario externo `rg`, cero extracción temporal, cancelación instantánea, respeta `.gitignore`. `grep` soporta modos `files_with_matches` (default eficiente), `count` y `content`. |
| `shell` | Ejecución nativa (`powershell.exe`/`pwsh` en Windows, `bash`/`sh` en macOS/Linux) con streaming acotado head+tail, timeout (default 120s, máx 600s) y **kill real del árbol de procesos** (Win32 **Job Objects** con `KILL_ON_JOB_CLOSE` / POSIX `setsid` + `-pgid`). Invalida `EolCache` al terminar. |
| `web_fetch` | Descarga controlada de URLs (solo `http:`/`https:`, bloqueando IPs privadas/loopback/link-local/IMDS en el resolver DNS para evitar SSRF), extracción limpia a Markdown/texto acotado y sujeta al Permission Gate (`web_fetch`). |
| `web_search` | Interfaz pluggable de búsqueda web (configurable en Settings: Tavily / Brave / Exa / SearXNG local / DuckDuckGo fallback), sujeta al Permission Gate (`web_search`) y devolviendo resultados compactos con URL + snippet. |

---

## 4. Diff Viewer Multi-Hunk y Tarjetas de Tools en UI

* **Diffs reales (`similar` crate):** algoritmo Patience/Myers en Rust produciendo hunks limpios con contexto (reemplaza el single-hunk ingenuo de `seri-agent`).
* **UI minimalista en el chat:**
  * Grupos compactos y colapsables de actividad (`Leyó 3 archivos`, `Buscó en src/`, `Editó auth.rs +14 -3`).
  * Al expandir `edit`/`write_file`: visor de diff oscuro limpio con líneas agregadas/eliminadas y botón para abrir archivo en el editor del OS.
  * Tarjeta inline del **Interrupt Gate** limpia y directa, con atajos de teclado (`Enter` / `Esc`) para aprobar o denegar sin mover el mouse.

---

## 5. Checkpoints Content-Addressed (BLAKE3) + Undo con Write Ledger

Reemplaza el shadow-git por CLI para funcionar en **cualquier proyecto o carpeta** (tenga o no `git` instalado) manteniendo intactas todas las garantías de `seri-agent`:

* **Snapshot Store en Rust (`seri-tools::checkpoint`):**
  * Blobs comprimidos con `zstd` e indexados por hash **BLAKE3** en `<app_data_dir>/checkpoints/blobs/` + manifiestos ligeros en SQLite (`checkpoints` + `checkpoint_entries` + `write_ledger`).
  * Snapshot **síncrono antes de mutar** (`on_before_mutation`): para `write_file`/`edit` solo hashea/respalda el archivo objetivo (O(1), instantáneo); para `shell` destructivo escanea el árbol del proyecto respetando `.gitignore` y el límite de archivos grandes.
  * Retención configurable (ej. últimas 30 sesiones por proyecto) con GC de blobs no referenciados.
* **Write Ledger & Undo seguro:**
  * Cada escritura de Seri registra `(path, blake3_hash)` en `write_ledger`.
  * Antes de hacer **Undo / Restore**, siempre se guarda un checkpoint `pre-undo` (deshacer es reversible).
  * **Garantía anti-pérdida:** antes de borrar cualquier archivo creado después del checkpoint destino, se verifica doblemente contra `write_ledger`. Si el archivo fue creado o editado por el usuario fuera de Seri, **se preserva** y se informa en la UI.
* **UI de Checkpoints:** timeline discreto por sesión con botones `Undo último cambio` y `Restaurar a este punto` con vista previa de archivos afectados (qué se restaura, qué se borra, qué se preserva).

---

## Criterio de Done (Fase 4)

- [ ] Tests de seguridad exhaustivos en Rust: catastrophic rail, containment rail (IMDS/tunnel/cross-tenant + SSRF en `web_fetch`), symlink dual-form (`target` + `namespace`), Win32 8.3 short paths, `deny:` globs, y garantía de que `shell` nunca recibe `"always"` irrestricto.
- [ ] Todos los tools (`read_file`, `edit` con `near_miss`, `write_file`, `glob`, `grep`, `shell` con tree-kill, `web_fetch`, `web_search`) probados en Windows/macOS/Linux.
- [ ] Checkpoints BLAKE3 + Undo + Write Ledger verificados: un archivo editado por fuera nunca se borra al restaurar, y todo Undo crea un punto `pre-undo` recuperable.
- [ ] Flujo completo en UI: pedir permiso configurable → aprobar/denegar inline → ver diff multi-hunk → deshacer cambios en 1 clic.
