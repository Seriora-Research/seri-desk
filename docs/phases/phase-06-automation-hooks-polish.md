# Fase 6 — Automation, Hooks, Diagnostics & Desktop Polish

**Objetivo:** Completar las capacidades de automatización segura (Scheduler + Hooks auditados), observabilidad/salud del sistema (`Diagnostics` + scrub de secretos) y el pulido final de experiencia de escritorio para una versión v1.0 lista para distribución.

---

## 1. Scheduler Nativo Durable (`seri-core::scheduler`)

Evolución del scheduler de `seri-agent` adaptado a una app desktop real (que duerme/suspende con la laptop):

* **Cadencias soportadas:**
  * `once` (timestamp ISO con zona horaria explícita)
  * `interval` (cada N segundos/minutos/horas)
  * **`cron`** (expresión estándar de 5 campos con zona horaria local vía crate `cron`)
* **State Machine durable en SQLite (3 fases):**
  * Tablas `schedules` y `schedule_runs` con fases `Idle → Claimed → Firing`.
  * **Awareness de sleep/wake y reinicio:** al arrancar la app o detectar salto de reloj (wake tras suspensión), salta slots vencidos (`skip_missed_schedules`) en vez de disparar una estampida de corridas acumuladas, y recupera corridas `Claimed` interrumpidas.
  * **Backoff exponencial y auto-pausa:** tras 2 fallos consecutivos aplica backoff exponencial; tras 3 fallos consecutivos pausa la tarea con `pause_reason` explícito hasta que el usuario la reanude.
* **Sandboxing estricto para corridas desatendidas:**
  * Por defecto toda tarea programada corre en modo **`read-only`** estricto (solo tools de lectura del proyecto + `web_fetch`/`web_search` si el usuario lo autorizó explícitamente en esa tarea; nunca escritura ni shell ni escalación silenciosa).
  * Retención automática de corridas antiguas (`retention_days`, default 30) manteniendo la definición de la tarea y limpiando sus artifacts.
* **UI:** sección **Automations** accesible desde la sidebar o Settings con creación visual de horarios, historial de corridas (`ok | timed-out | failed | paused`), logs y botón ejecutar ahora / pausar / reanudar.

---

## 2. Hooks con Modelo de Confianza SHA-256 (`seri-extensions::hooks`)

* Eventos `PreToolUse` (puede bloquear la ejecución con exit code `2` + motivo en stderr) y `PostToolUse` (adjunta avisos al resultado del tool).
* Provienen de `.seri/hooks/` del Proyecto o de Plugins habilitados.
* **Trust por contenido (heredado de `seri-agent`):**
  * Calcula el SHA-256 recursivo de `hooks.yaml` y de todos los scripts del directorio, persistiendo los digests aprobados por Proyecto en SQLite (`hooks_trust`).
  * Valida nombres de script sin path traversal ni Windows NTFS Alternate Data Streams (`:`).
  * Cualquier archivo agregado, modificado o eliminado invalida inmediatamente la confianza y deshabilita los hooks del proyecto hasta revisión.
  * `PreToolUse` falla **closed** si el script es ilegible o falta intérprete; `PostToolUse` emite warning.
* **UI en Settings → Plugins & Hooks:** en vez de volcar código al chat, muestra un modal de revisión con los archivos del hook y diff respecto a la versión aprobada anteriormente antes de hacer clic en `Confiar en estos hooks`.

---

## 3. System Diagnostics (`doctor`) y Secret Scrub

Panel limpio en **Settings → Diagnostics** que reemplaza `seri doctor` del CLI:

* **Chequeos estructurados (`ok | warn | fail | info` + acción rápida):**
  * Integridad de SQLite (`PRAGMA foreign_key_check` + FTS5 `integrity-check`)
  * Estado del OS Keychain y credenciales configuradas (API keys, expiración/estado de tokens OAuth de Grok y ChatGPT)
  * Estado de endpoints de modelos locales (Ollama / LM Studio / llama.cpp)
  * Salud de servidores MCP conectados y estado de trust de Plugins/Hooks
  * Espacio ocupado por `seri.db`, `artifacts/` y `checkpoints/blobs/` (con botón `Ejecutar GC / Compactar DB`)
  * **Escaneo de secretos residuales:** ejecuta `scan_secrets` sobre `messages`, recaps y archivos de memoria; si detecta coincidencias, ofrece botón **`Scrub & VACUUM`** (reescribe redactado + `VACUUM` + `wal_checkpoint(TRUNCATE)`).

---

## 4. Pulido Desktop y Distribución

* **Command Palette (`Cmd/Ctrl+K`):** acceso instantáneo desde teclado a cambiar Proyecto, cambiar modelo/ruta/effort, nuevo chat, buscar en historial (FTS5), activar Plan Mode, abrir Settings / Review Inbox / Diagnostics o hacer Undo.
* **Notificaciones nativas del OS (`tauri-plugin-notification`):** avisa de forma discreta solo cuando la ventana está en segundo plano y ocurre un evento accionable (turno largo finalizado, Permission Gate / Plan Artifact esperando decisión, o tarea programada fallida/completada).
* **System Tray y Quick Launcher (opcional en Settings):** ícono minimalista en la bandeja del sistema para mantener el Scheduler vivo en segundo plano y atajo global configurable para traer Seri al frente al instante.
* **Auto-Updater nativo (`tauri-plugin-updater`):** actualizaciones firmadas desde GitHub Releases para Windows (NSIS/MSI), macOS (DMG/app notarizada) y Linux (AppImage/deb), reemplazando por completo el updater manual de `seri-agent`.
* **CI/CD Multi-plataforma:** workflow de build + `cargo test` + `cargo clippy` + `tsc --noEmit` + bundle Tauri en Windows, macOS y Linux.

---

## Criterio de Done (Fase 6 — Release v1.0)

- [ ] Scheduler verificado con tareas `once`, `interval` y `cron`, simulación de sleep/wake sin estampida, backoff/auto-pause y enforcement estricto de toolset read-only.
- [ ] Hooks verificados: modificar 1 byte de un script bloquea ejecución hasta re-aprobar el diff en Settings; `PreToolUse` exit `2` veta el tool antes del Permission Gate.
- [ ] Panel de Diagnostics operativo con GC de blobs/artifacts y `Scrub & VACUUM` verificado contra secretos sintéticos.
- [ ] `Cmd/Ctrl+K`, notificaciones en segundo plano, tray opcional y build firmado de Tauri funcionando en Windows (plus CI verde en macOS y Linux).
