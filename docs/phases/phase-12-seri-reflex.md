# Fase 12 — Seri Reflex (System 2 → System 1: Procedimientos Deterministas Auto-Reparables)

## 1. Objetivo

Eliminar el **"impuesto de inteligencia"** en tareas repetitivas — tanto de ingeniería como de asistente personal en el desktop — convirtiendo cualquier ejecución exitosa del chat en un **Reflex**: un procedimiento local determinista, parametrizable y auditable que corre directo en Rust en **milisegundos y con 0 tokens de LLM**, y que además se **auto-repara quirúrgicamente** si algún paso cambia con el tiempo:

* **System 2 → System 1:** el usuario resuelve una tarea una sola vez con el agente (usando `shell`, archivos, web, browser CDP o MCP), la compila a un Reflex verificable y a partir de ahí la re-ejecuta sin quemar tokens ni latencia de modelo.
* **Transparencia absoluta en cada paso:** el usuario siempre ve qué se va a ejecutar antes de guardar, qué paso corre en vivo (`Step 2/5 · 0 tokens · 42 ms`), por qué falló un paso si algo cambió y qué evidencia concreta verificó el resultado.
* **Surgical Self-Healing bajo control humano:** si un paso falla (selector web cambiado, error de comando, aserción rota), Seri congela el Reflex en el paso `N`, despierta al LLM **únicamente para reparar ese paso** con el error/estado real, continúa determinísticamente los pasos `N+1..end` y deja el parche propuesto en **Pending Review** (`ReviewInbox`) — **nunca** muta el procedimiento en silencio.

---

## 2. Invariantes de Seguridad y Arquitectura

1. **Zero-Bypass de permisos y rails:** el `ReflexExecutor` nunca ejecuta comandos ni toca archivos "por fuera". Cada paso pasa por la misma primitiva `ToolSuite` + `PermissionGate` + `InterruptGate` + `WriteLedger` (catastrophic/containment rails no desactivables y undo garantizado).
2. **Redacción y saneamiento al compilar:** al extraer pasos desde una sesión, cualquier secreto detectado se redacta o se promueve a parámetro explícito; ningún secreto literal se persiste en `reflexes`.
3. **Zero auto-mutación silenciosa:** cuando un paso entra en *Surgical Self-Healing*, el parche al `ReflexSpec` se envía como `ReviewProposalKind::ReflexPatch` a `ReviewInbox` con diff antes/después; solo se aplica si el usuario aprueba.
4. **Cero procesos en reposo y ejecución cancelable:** toda corrida recibe un `CancellationToken` por run y emite telemetría ligera `reflex-run-event` sin polling.

---

## 3. Diseño Técnico

### 3.1 Modelo y Persistencia SQLite (`MIGRATION_V12_SQL`, `seri-storage`)

* Tabla `reflexes`: `id`, `project_id` (scoped al proyecto o `general`), `name`, `description`, `source_session_id`, `params_json` (`Vec<ReflexParam>`), `steps_json` (`Vec<ReflexStep>`), `allow_self_heal`, `version`, `run_count`, `last_run_at_ms`, `last_status`, `created_at_ms`, `updated_at_ms`.
* Tabla `reflex_runs`: `id`, `reflex_id`, `project_id`, `status` (`running` | `succeeded` | `healed` | `failed` | `cancelled`), `param_values_json`, `step_results_json` (`Vec<ReflexStepResult>` con `duration_ms`, `tokens_used`, `healed`, `assertion_summary`, `output_preview`), `total_duration_ms`, `total_tokens`, `healed_steps`, `patch_proposal_id`, `started_at_ms`, `finished_at_ms`.
* Extensión de `ReviewProposalKind` con `ReflexPatch` (al aprobar en `ReviewInbox`, aplica atómicamente los nuevos `steps_json` e incrementa `version` en `reflexes`).

### 3.2 Compilador de Trayectorias (`seri-core::reflex`)

* **`compile_reflex_from_messages`:** recorre los `ToolCall` / `ToolResult` exitosos (`!is_error`) de una sesión, descarta tools efímeras de orquestación/planificación (`todo`, `ask_user`, `submit_plan`, `dispatch_subagents`), conserva pasos reproducibles (`read_file`, `edit`, `write_file`, `glob`, `grep`, `shell`, `web_fetch`, `web_search`, `browser_*`, `mcp_*`), genera etiquetas legibles, infiere aserciones por defecto (`ExitCodeZero`, `NonEmptyOutput`, `OutputContains`) y extrae parámetros sugeridos (`{{param}}`) aplicando redacción de secretos.
* **Interpolación segura:** `render_step_arguments` sustituye `{{param}}` dentro de valores JSON sin permitir inyección estructural en el AST JSON; los parámetros faltantes fallan explícitamente antes de arrancar el run.

### 3.3 Ejecutor Determinista + Surgical Self-Healing (`src-tauri/src/reflex.rs`)

* **`ReflexExecutor`:**
  1. Valida parámetros y emite `reflex-run-event` (`run-started`).
  2. Por cada paso `i`: emite `step-started`, interpola argumentos, ejecuta vía `ToolSuite::execute` (mismo `PermissionGate`/`InterruptGate`/`WriteLedger`), evalúa `assertions` y registra `duration_ms` con `tokens_used = 0`.
  3. Si el paso falla y `allow_self_heal` está activo con ruta de modelo disponible:
     * Emite `healing-started` con el error exacto observado.
     * Envía una llamada acotada de un solo paso al LLM (error + argumentos originales + output/AXTree + objetivo del paso) pidiendo un JSON estructurado `{ toolName, arguments, reason }`.
     * Re-ejecuta el paso reparado por el mismo `ToolSuite` (pasando por `PermissionGate`!), valida aserciones y emite `healing-succeeded`.
     * Al finalizar el run, crea una propuesta `ReviewProposalKind::ReflexPatch` en `ReviewInbox` mostrando el antes/después del paso reparado + el motivo exacto del cambio.
  4. Persiste `reflex_runs` redactado en SQLite y emite `run-completed`.

### 3.4 Comandos IPC (`tauri-specta`) y UI Minimalista

* **IPC:** `compile_reflex_from_session`, `list_reflexes`, `save_reflex`, `delete_reflex`, `run_reflex`, `cancel_reflex_run`, `list_reflex_runs`.
* **UI Minimalista (estilo AGY/Vercel):**
  * Botón **"Compile to Reflex"** en `ChatHeader` (cuando la sesión tiene tools exitosas) + acción en Command Palette (`Ctrl+K`) + comando `/reflex`.
  * **`ReflexCompileModal`:** preview paso a paso antes de guardar (nombre, descripción, parámetros editables con defaults, pasos con su tool/argumentos/aserciones, toggle `Surgical Self-Healing`).
  * **Sección `Reflexes` en Sidebar + Modal/Panel minimalista:** lista de Reflexes del proyecto, formulario rápido de parámetros al ejecutar, historial de corridas (`0 tokens · 120 ms` vs `Healed`) y evidencia expandible por paso.
  * **`ReflexRunCard` en vivo:** checklist paso a paso (4 puntitos animados en el paso activo, check verde + `0 tok · 42ms` en deterministas, badge ámbar con motivo exacto si se auto-reparó + link directo a **Pending Review**).
  * **`ReviewInboxSettings`:** renderizado claro de propuestas `reflex_patch` con diff antes/después y botones Approve / Reject.

---

## 4. Plan de PRs Atómicos (Fase 12)

### PR 1 — `docs/phase-12-reflex-and-phase-13-modes`
* Specs formales de Fase 12 y Fase 13 y actualización de `docs/ROADMAP.md`.

### PR 2 — `feat/reflex-schema-storage-and-compiler`
* Migración SQLite `v12` (`reflexes`, `reflex_runs`), `ReviewProposalKind::ReflexPatch`, modelos `tauri-specta` y CRUD en `seri-storage`.
* `seri-core::reflex`: `ReflexSpec`, `ReflexStep`, `ReflexAssertion`, compilador determinístico desde historial, interpolador seguro y tests unitarios completos.

### PR 3 — `feat/reflex-executor-and-self-healing`
* `src-tauri/src/reflex.rs`: ejecutor determinista 0-tokens sobre `ToolSuite`, streaming `reflex-run-event`, cancelación, Surgical Self-Healing acotado a un paso, propuesta automática a `ReviewInbox` y aprobación atómica.
* Comandos IPC + regeneración de `src/bindings/tauri.ts` + tests de integración (0-token happy path + broken-step self-healing → review approve → 0-token replay).

### PR 4 — `feat/reflex-ui-and-review-integration`
* `ReflexCompileModal`, `ReflexesModal` / acceso desde Sidebar & `/reflex`, `ReflexRunCard` en vivo, soporte `reflex_patch` en `ReviewInboxSettings` y tests Vitest + verificación en app desktop real.

---

## 5. Criterio de Done (End-of-Phase)

* **Checks obligatorios:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* **Verificación en app desktop real:** compilar una sesión a Reflex desde la UI, ejecutarlo con `0 tokens` verificando evidencia paso a paso, probar la vista de historial y persistencia tras reinicio, y limpiar todo binario/temporal al cerrar.
