# Fase 13 — Execution Modes Engine & `/arena` (Aislamiento Adaptativo + Semantic Graft)

## 1. Objetivo

Construir una **arquitectura escalable de modos de ejecución slash** (`ExecutionModeRegistry`) que permita despachar flujos avanzados sin ensuciar el agent loop base ni duplicar UI, inaugurándola con la primera feature multi-modelo imposible de copiar por proveedores cerrados: **`/arena`**.

* **Arquitectura extensible de modos:** un registro tipado en `seri-core` donde cada modo (`/arena` en esta fase; y a futuro `/swarm`, `/persistent`, `/redteam`) define su parser, estrategia de aislamiento, condiciones de parada, verificador y telemetría unificada `TurnEvent::ModeProgress`.
* **Aislamiento Adaptativo (liviano y rápido, sin clonar repos enteros por defecto):**
  * **Nivel 0 — Shared Read-Only (`0 ms`, `0 MB`):** para investigación, auditoría o tareas personales sin mutación; todos los modelos leen el mismo workspace en paralelo.
  * **Nivel 1 — `OverlayFs` Copy-on-Write en Rust + Verify Slot caliente (default para código):** cada competidor lee el workspace real y escribe sus cambios (3–15 archivos) en un overlay liviano aislado dentro de `ToolSuite` (`< 5 ms`, funciona incluso sin Git, sin duplicar `node_modules` ni `target/`). Al ejecutar `shell` (tests/builds) o la verificación final de Arena, un **Verify Slot reutilizable** con junctions/symlinks de caché caliente corre tests y LSP sin hacer parpadear el workspace activo del usuario.
  * **Nivel 2 — Worktrees completos (opt-in):** reservado para casos donde dos modelos necesitan correr servidores/dev-servers concurrentes en simultáneo.
* **Evaluación por evidencia real + Semantic Graft:** Scorecard objetivo (tests, LSP diagnostics, tamaño del diff, duración, costo) + visor de diff por competidor + botones **Apply Winner** y **Graft Best Parts** (sintetizar lo mejor de cada modelo en un único patch limpio).

---

## 2. Invariantes de Seguridad y Performance

1. **Zero-mutation en el workspace real durante la carrera:** ningún competidor de `/arena` modifica el árbol de trabajo activo del usuario hasta que el usuario confirme explícitamente **Apply Winner** o **Apply Graft** (siempre protegido por `WriteLedger` + Checkpoint para `/undo` en 1 click).
2. **Containment y permisos intactos:** todos los competidores corren bajo la misma política de permisos del proyecto; los rails catastróficos/SSRF siguen siendo no desactivables.
3. **Sin fallback silencioso entre rutas:** si un competidor apunta a una suscripción (ChatGPT, Grok o Antigravity ACP) que falla por auth/cuota, ese competidor reporta error explícito sin caer silenciosamente a otra API key paga.
4. **Concurrencia acotada y cancelable:** tope configurable (default 2–3 competidores), cancelación individual o global en 1 click vía `CancellationToken`, y limpieza garantizada del overlay / Verify Slot al cancelar o cerrar la app.

---

## 3. Diseño Técnico

### 3.1 `ExecutionModeRegistry` (`seri-core::modes`)

* Trait/estructura tipada `ExecutionModeSpec`:
  * `id: &'static str` (ej. `"arena"`, futuro `"swarm"`, `"persistent"`).
  * `slash_command`, `description`, `isolation_policy`, `stop_condition`, `verifier`.
* Evento unificado `TurnEvent::ModeProgress` (`mode_id`, `run_id`, `phase`, `lanes: Vec<ModeLaneStatus>`, `summary`):
  * Cada lane reporta: `lane_id`, `label` (ej. `GPT-5.6-Luna`, `Gemini 4 Neon`), `status`, `current_activity` (tool/archivo actual), `files_touched`, `tests_passed`, `tests_failed`, `lsp_errors`, `elapsed_ms`, `usage`, `cost`.
* Esto garantiza que cuando mañana se agreguen `/swarm` (N agentes coordinados por mailbox sobre subtareas) o `/persistent` (loop profundo con verificación obligatoria hasta resolver), reutilicen exactamente el mismo registro, eventos y panel minimalista de UI.

### 3.2 `OverlayFs` Copy-on-Write + Verify Slot (`seri-tools::overlay`)

* **`WorkspaceOverlay`:** mapa in-memory/temp por competidor (`written: HashMap<PathBuf, Vec<u8>>`, `deleted: HashSet<PathBuf>`) conectado opcionalmente en `ToolSuite`.
  * `read_file`, `glob`, `grep` resuelven primero contra `WorkspaceOverlay` y hacen fallback transparente al disco real.
  * `edit` y `write_file` mutan únicamente el overlay del competidor (respetando `fs_boundary` y generando diffs reales `similar` contra la base).
* **`VerifySlot`:** carpeta shadow reutilizable bajo `.seri-verify-slot/` (o directorio temporal en `data_dir/arena-slots/<project_hash>`) protegida por `tokio::sync::Mutex`:
  * Sincroniza incrementalmente los archivos del overlay, enlaza `node_modules` / comparte `CARGO_TARGET_DIR` para compilación incremental en segundos, corre los comandos de verificación + `LspManager` diagnostics, captura resultados y limpia los archivos temporales del slot.

### 3.3 Orquestador `/arena` + Scorecard + Semantic Graft (`src-tauri/src/chat/arena.rs`)

* **Flujo `/arena`:**
  1. El usuario escribe `/arena <tarea>` (opcionalmente elige 2–3 modelos en el selector inline minimalista del composer).
  2. Arena detecta automáticamente si el modo es **Read-Only** (Nivel 0) o **Code/Overlay** (Nivel 1, con toggle a Worktree Nivel 2 si quiere previews en vivo).
  3. Despacha los competidores en paralelo emitiendo `TurnEvent::ModeProgress` en tiempo real.
  4. Ejecuta el verificador objetivo sobre cada competidor (comandos de verificación configurados o detectados + LSP diagnostics + diff stats) y genera un `ArenaScorecard`.
  5. Para tareas de investigación/no-código, genera automáticamente **Consenso Verificado + Contradicciones Detectadas** entre modelos.
  6. **Acciones del usuario (1 click):**
     * **Inspect Diff / Stream:** ver el diff exacto y la evidencia de cada competidor.
     * **Apply Winner:** aplica atómicamente el overlay ganador al workspace real registrando Checkpoint + `WriteLedger`.
     * **Graft Best Parts:** invoca a un modelo juez (elegible por el usuario) con los diffs + evidencia verificada de todos los competidores para sintetizar un patch combinado, verifica el patch en el `VerifySlot` y muestra el diff resultante para confirmar **Apply Graft**.

---

## 4. Plan de PRs Atómicos (Fase 13)

### PR 1 — `feat/execution-modes-registry-and-overlay-fs`
* `seri-core::modes` (`ExecutionModeRegistry`, `ModeSpec`, `TurnEvent::ModeProgress`).
* `seri-tools::overlay` (`WorkspaceOverlay` CoW integrado en `read_file`, `edit`, `write_file`, `glob`, `grep` + `VerifySlot` con caché caliente) + tests unitarios/integración.

### PR 2 — `feat/arena-orchestrator-verifier-and-graft`
* `src-tauri/src/chat/arena.rs`: ejecución paralela multi-modelo, verificador objetivo (tests/LSP/diff), síntesis consenso/contradicciones para tareas read-only, **Semantic Graft**, `Apply` con Checkpoint + `WriteLedger`, persistencia de corridas en SQLite e IPC `tauri-specta`.

### PR 3 — `feat/arena-minimalist-ui-and-slash-modes`
* Integración de `/arena` en `slashCommands.ts` y `ChatComposer` (picker inline de 2–3 modelos + modo de aislamiento).
* `ModeProgressCard` unificada + `ArenaScorecard` minimalista (tabla objetiva, visor de diff por lane, stream en vivo por competidor, botones `Apply Winner` / `Graft Best Parts` / `Discard`) + tests Vitest y verificación en app desktop real.

---

## 5. Criterio de Done (End-of-Phase)

* **Checks obligatorios:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* **Performance y aislamiento:** Nivel 0 y Nivel 1 arrancan en `< 50 ms`, el workspace real permanece 100 % intacto hasta confirmación explícita del usuario y `/undo` revierte cualquier patch aplicado.
* **Extensibilidad probada:** contrato de `ExecutionModeRegistry` listo para registrar `/swarm` y `/persistent` como módulos independientes sin modificar el motor base.
