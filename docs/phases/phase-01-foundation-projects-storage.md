# Fase 1 — Foundation, Projects & Storage

**Objetivo:** Levantar la base sólida del repositorio Tauri v2 (Rust workspace + React/TS), la capa de persistencia segura en SQLite, el manejo de secretos en OS Keychain y el modelo de **Proyectos** (sin usuarios ni login).

---

## 1. Scaffolding y Workspace

* **Tauri v2 + Cargo Workspace (`src-tauri/`):**
  * Crates vacíos pero cableados desde el día 1: `seri-storage`, `seri-providers`, `seri-tools`, `seri-extensions`, `seri-core`, más el crate binario `seri-desk` (`src-tauri/src/`).
  * `tauri-specta` configurado para generar automáticamente `src/bindings/tauri.ts` en cada build/dev. Ningún comando IPC o tipo compartido se escribe a mano en TS.
* **Frontend (`src/`):**
  * Vite + React + TypeScript (`strict: true`) + Tailwind CSS + Zustand.
  * Sistema de tokens oscuros minimalistas (`#09090B`, `#111113`, `#232329`, `#FAFAFA`, `#A1A1AA`) y primitivos base (`Button`, `Modal`, `Badge`, `Input`, `Dropdown`, `ScrollArea`).
* **Calidad desde el inicio:** `cargo clippy -- -D warnings`, `cargo test`, `tsc --noEmit` y Biome/ESLint configurados en scripts raíz.

---

## 2. Modelo de Proyectos (Sin Usuarios ni Login)

Reemplaza por completo perfiles de CLI, cuentas de usuario y sesiones de login:

* **Entidad `Project`:**
  * `id` (UUID/ULID), `name`, `kind` (`"workspace" | "general"`), `roots: Vec<PathBuf>` (1 o más carpetas locales; vacío en `General`), `created_at`, `updated_at`, `archived`.
  * Proyecto por defecto `General` siempre disponible para conversaciones multipropósito sin carpeta asociada.
* **Operaciones:** crear proyecto seleccionando carpeta(s) con diálogo nativo de Tauri (`tauri-plugin-dialog`), agregar/quitar carpetas raíz a un proyecto existente, renombrar, archivar o eliminar (con borrado en cascada opcional de sesiones/artifacts).
* **Contexto explícito:** cada operación del backend recibe `project_id`; prohibido usar `std::env::current_dir()` o estado global de proyecto activo.

---

## 3. Persistencia SQLite (`seri-storage`)

Una sola base de datos en `<app_data_dir>/seri.db`, abierta una única vez al iniciar la app y administrada por `tauri::State<AppState>` (pool `rusqlite`/`r2d2` o actor dedicado en hilo bloqueante — nunca abrir/cerrar por llamada).

* **PRAGMAs obligatorios al boot:** `journal_mode = WAL`, `busy_timeout = 5000`, `foreign_keys = ON`, verificación de disponibilidad FTS5 y `PRAGMA foreign_key_check`.
* **Migraciones versionadas (`PRAGMA user_version`):** transaccionales e idempotentes. Esquema inicial:
  * `projects` (`id`, `name`, `kind`, `roots_json`, `settings_json`, `created_at_ms`, `updated_at_ms`)
  * `sessions` (`id`, `project_id`, `parent_session_id`, `fork_from_seq`, `title`, `model_provider`, `model_id`, `credential_kind`, `reasoning_effort`, `compact_window_start`, `compact_recap_json`, `archivist_cursor`, `created_at_ms`, `updated_at_ms`)
  * `messages` (`session_id`, `seq`, `role`, `json`, `search_text`, `created_at_ms`, `UNIQUE(session_id, seq)`)
  * `messages_fts` (`fts5` external-content sobre `messages.search_text` con `unicode61` + triggers de sincronización)
  * `app_settings` (`key`, `value_json` — settings no sensibles, tipados)
  * `artifacts` (`id`, `session_id`, `sha256`, `mime`, `bytes`, `rel_path`, `created_at_ms`)
* **Diff-based message writes:** al actualizar `messages`, comparar prefijo/sufijo común antes de escribir para no re-indexar filas sin cambios en FTS5.

---

## 4. Redacción de Secretos y Binary Artifacts

### Motor de Redacción (`seri-storage::redact`)
Portado y unificado desde `seri-agent`:
* **16 patrones de secretos:** GitHub PAT, AWS keys, Anthropic/OpenAI `sk-`, Groq, xAI, Google, Slack, GitLab, JWTs, bloques PEM, `Bearer` tokens, passwords en URLs, asignaciones `KEY/SECRET/TOKEN/PASSWORD=...` literales y marcador `withheld`.
* **Pasadas iterativas sin solapamiento** (hasta 8 pasadas), preservando 4 caracteres de cola en keys de providers (`[redacted:sk-key:abcd]`) e ignorando nodos binarios/artifacts.
* **Withheld tool args:** cualquier `tool-call` cuyo resultado fue denegado o no ejecutado persiste sus strings de entrada como `[redacted:withheld]`.
* **API de scrub retroactivo (`scan_secrets` / `scrub_secrets`)** lista para ser invocada desde Diagnostics (Fase 6) seguida de `VACUUM` + `wal_checkpoint(TRUNCATE)`.

### Binary Artifacts (`seri-storage::artifacts`)
* Imágenes y adjuntos binarios nunca se guardan como base64 gigante dentro de `messages.json`.
* Se escriben content-addressed en `<app_data_dir>/artifacts/<session_id>/<sha256>.<ext>` usando `atomic_write`, reemplazando el payload en SQLite por `{ type: "artifact", id, sha256, mime, bytes }`.
* **Protocolo Tauri `seri-artifact://<session_id>/<sha256>`:** sirve los archivos directamente a la WebView validando estrictamente contención de path (sin traversal). Solo se hidrata a base64 al construir el request saliente hacia un LLM.
* **Garbage Collection:** borrar una sesión o proyecto elimina su directorio de artifacts y limpia huérfanos.

---

## 5. OS Keychain y Escritura Atómica Única

* **OS Keychain (`seri-storage::secrets`):**
  * Wrapper sobre `keyring` (Windows Credential Manager, macOS Keychain, Linux Secret Service).
  * Almacena exclusivamente secretos: API keys (`provider:<id>:api_key`), tokens OAuth de suscripciones (`sub:xai`, `sub:codex`), y tokens OAuth de servidores MCP (`mcp:<server>`).
  * Ninguna API key ni refresh token se guarda en JSON/YAML plano.
* **Escritura Atómica Única (`seri-storage::fs::atomic_write`):**
  * Un único helper usado por toda la app: crea directorio `0o700` (POSIX), escribe temporal `<name>.<pid>.<rand>.tmp` con permisos `0o600`, limpia `.tmp` huérfanos de PIDs muertos, y renombra con retry acotado (5×20ms) ante `EPERM`/`EBUSY` de antivirus/indexer en Windows.

---

## 6. UI Base de Fase 1

* Shell de ventana Tauri con tema oscuro minimalista:
  * Sidebar izquierda colapsable: selector de **Proyecto** (`General` + proyectos locales) + lista de conversaciones + botón `+ Nuevo Proyecto`.
  * Área principal placeholder lista para recibir el Chat en Fase 3.
  * Botón de **Settings** (abre modal base vacío con navegación lateral por secciones).

---

## Criterio de Done (Fase 1)

- [ ] `cargo test` y `cargo clippy -- -D warnings` verdes en todo el workspace.
- [ ] `src/bindings/tauri.ts` generado automáticamente vía `tauri-specta` y `tsc --noEmit` verde.
- [ ] CRUD de Proyectos, sesiones y mensajes en SQLite con búsqueda FTS5 verificada por tests.
- [ ] Tests unitarios de redacción (los 16 patrones + `withheld`), `atomic_write` (Windows/POSIX), `artifacts` (contención + borrado en cascada) y roundtrip en OS Keychain.
- [ ] La app Tauri arranca en modo dev con el layout oscuro base y creación/cambio de proyectos funcional.
