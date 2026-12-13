# Fase 14 — Persistent Mode (`/persistent`): Ejecución Autónoma de Largo Horizonte

## 1. Objetivo y Reverse-Engineering de GPT-6.3-Astra

**GPT-6.3-Astra** introdujo *Persistent Mode* como un cambio de paradigma frente al turno único tradicional: en lugar de devolver una respuesta rápida y esperar prompts repetidos del usuario, el modelo trabaja de forma autónoma sobre un objetivo complejo durante **1 a 24 horas**, investigando, probando hipótesis, verificando resultados, cuestionando sus propios supuestos y entrando en reposo entre ciclos sin supervisión constante.

Según la especificación pública de OpenAI (Responses API + Codex Desktop), ese modo descansa sobre cuatro pilares:
1. **Ejecución desacoplada (`background: true`):** el trabajo no depende de mantener un único stream interactivo frágil.
2. **Noción explícita del tiempo (`tools: [{ "type": "clock" }]`):** el modelo consulta cuánto tiempo transcurrió y cuánto margen queda antes del deadline para calibrar profundidad vs. cierre.
3. **Horizonte extendido con reposo (`reasoning.experimental.persistent.deadline`):** permite múltiples ciclos de iteración, pausando sin quemar tokens activos cuando espera verificaciones o descanso.
4. **Criterios de verificación upfront:** el éxito se mide contra criterios objetivos definidos al inicio (tests, builds, métricas o checks verificables), no contra la auto-percepción optimista del modelo.

### Propuesta de Seri Desktop (`/persistent`)
Replicar y **superar** esa experiencia a nivel de harness en Rust para **cualquier modelo configurado en Seri** (Claude, Gemini / Antigravity ACP, Grok, GPT-5.6-Luna, OpenRouter y modelos locales Ollama/LM Studio), sumando capacidades que un proveedor cerrado no ofrece:
* **Durable local en SQLite:** si cerrás la app o reiniciás la máquina, el run queda persistido y puede reanudarse exactamente en el ciclo donde quedó.
* **Verificación real en el entorno local:** tests, `VerifySlot`, diagnósticos LSP nativos (Fase 10) y verificación visual con Browser CDP (Fase 11) ejecutados a **0 tokens** entre ciclos.
* **Presupuesto y guardrails duros:** límites configurables de tiempo, ciclos y tokens/USD + detección de estancamiento (*stagnation pivot*) para no quemar saldo en bucles infinitos.
* **Passthrough nativo opcional:** cuando el usuario elige `gpt-6.3-astra` sobre la API de OpenAI, el mismo `/persistent` puede habilitar además los parámetros nativos (`background`, `clock`, `reasoning.experimental.persistent.deadline`).

---

## 2. Invariantes de Seguridad, Presupuesto y Performance

1. **Presupuesto y tiempo acotados (fail-closed):** toda corrida tiene límites explícitos (`deadline_secs`, `max_cycles`, `max_tokens` opcional, `max_cost_usd` opcional). Al alcanzar cualquier límite, el motor detiene el ciclo limpiamente, guarda el estado y notifica al usuario; jamás corre sin techo.
2. **Cero pérdida de trabajo humano:** toda escritura al workspace pasa por `CheckpointStore` + `WriteLedger` (en modo directo) o por `WorkspaceOverlay` CoW (en modo aislado con confirmación final **Apply** + `/undo`).
3. **Permisos e rails no desactivables intactos:** Catastrophic Rail, Containment Rail y la política de permisos del proyecto aplican en todos los ciclos. Si un ciclo requiere aprobación humana, el run entra en estado `waiting-human` (0 tokens consumidos mientras espera) y dispara una notificación nativa del SO.
4. **Sin fallback silencioso entre rutas:** una suscripción fallida o sin cuota pausa el run con error explícito y opción de **Resume with another model**; nunca deriva silenciosamente a una API key paga.
5. **Cero degradación de rendimiento:** entre ciclos el estado duerme sin polling (0% CPU); el `WorkingLedger` acotado evita que el historial crezca linealmente con 20+ ciclos.

---

## 3. Arquitectura Técnica

### 3.1 Máquina de Estados Durable (`seri-core::persistent`)

```text
                ┌───────────────┐
                │   Planning    │  Deriva GoalContract (done_criteria, hipótesis inicial)
                └───────┬───────┘
                        ▼
             ┌─────────────────────┐
        ┌───►│   Working (Cycle k) │  Turno acotado con <persistent_clock> + WorkingLedger
        │    └──────────┬──────────┘
        │               ▼
        │    ┌─────────────────────┐
        │    │  Verifying (0 tok)  │  Verify command + LSP diagnostics + diff stats
        │    └──────────┬──────────┘
        │               ▼
        │    ┌─────────────────────┐
        │    │ Self-Audit (Critic) │  Evalúa evidencia real vs done_criteria (¿terminó?)
        │    └────┬─────┬─────┬────┘
        │         │     │     │
        │   pass  │     │     │ stuck (2 ciclos sin mejora)
        │         ▼     │     ▼
        │   ┌─────────┐ │ ┌────────────────┐
        │   │Completed│ │ │ Pivoting / Ask │  Fuerza nueva estrategia o escala al usuario
        │   └─────────┘ │ └───────┬────────┘
        │               │         │
        │        retry  ▼         ▼
        │    ┌─────────────────────┐
        └────┤  Resting / Compact  │  Compacta historial, actualiza WorkingLedger + SQLite
             └─────────────────────┘
```

Estados posibles (`PersistentRunStatus`):
`planning` · `working` · `verifying` · `auditing` · `resting` · `waiting-human` · `paused` · `completed` · `budget-reached` · `failed` · `cancelled`.

### 3.2 Primitivas del Harness

#### A. Reloj Sintético (`<persistent_clock>`)
Inyectado automáticamente en el tier volátil de cada ciclo (y disponible como tool read-only `persistent_clock` si el modelo quiere consultarlo mid-cycle):
```json
{
  "cycle": 4,
  "maxCycles": 16,
  "elapsedSecs": 842,
  "remainingSecs": 6358,
  "deadlineLabel": "2h",
  "tokensUsed": 148200,
  "tokenBudget": 500000,
  "consecutiveNoProgressCycles": 0
}
```
Replica el rol del `clock` hospedado de OpenAI para cualquier modelo: el modelo sabe exactamente si está al principio (investigar a fondo), a mitad (ejecutar y probar), o cerca del deadline (estabilizar, verificar y entregar reporte limpio).

#### B. `WorkingLedger` Persistente (Anti-Amnesia entre Ciclos)
Estructura compacta guardada en SQLite y pineada en cada ciclo tras compactar el historial:
* **`goal`**: objetivo original del usuario.
* **`doneCriteria`**: lista concreta de criterios verificables (derivados del prompt o ingresados por el usuario).
* **`verifiedFacts`**: hallazgos confirmados con rutas/símbolos exactos.
* **`hypothesesTried`**: lista estructurada `{ cycle, approach, outcome, evidence }` — impide que el ciclo 11 repita algo que ya falló en el ciclo 3.
* **`lastVerifySummary`**: resultado objetivo de la última corrida de tests + cantidad de errores LSP.
* **`nextPlan`**: siguiente experimento concreto a ejecutar.

#### C. Verificador Objetivo + Self-Audit Critic
1. **Verificación determinística (0 tokens):** corre `verify_command` (si fue configurado, usando `VerifySlot` si el aislamiento es `OverlayCow` o shell acotado si es directo) y consulta `LspManager` para contar errores nuevos en archivos tocados.
2. **Self-Audit Critic (anti-cierre prematuro):** cuando el modelo declara que terminó (o al final de cada ciclo con cambios), un pase corto de auditoría recibe **únicamente**: `goal`, `doneCriteria`, `diff stats`, `lastVerifySummary` y el resumen del ciclo.
   * Si todos los criterios tienen evidencia concreta y el verify pasó → **`completed`**.
   * Si falta verificación, quedan errores o el modelo entregó algo parcial → **`continue`** con feedback quirúrgico de qué falta demostrar.
   * Si el modelo pidió información ambigua o alcanzó 2 ciclos consecutivos sin mejora (`stagnation_threshold = 2`) → **`pivot`** (inyecta directiva explícita de cambiar de enfoque, o si ya pivoteó sin éxito, pasa a `waiting-human` con las 2 opciones claras para el usuario).

#### D. Passthrough Nativo para `gpt-6.3-astra`
En `seri-providers` (OpenAI Responses adapter): si el modelo seleccionado es `gpt-6.3-astra` por API key (no suscripción) y `persistent_native` está habilitado, se habilita el soporte para enviar `background: true`, `tools: [{ "type": "clock" }]` y `reasoning.experimental.persistent.deadline`, haciendo poll cooperativo/cancellable sobre la Responses API y registrando el mismo audit trail en la sesión local. Para el resto de los modelos (y suscripciones), corre el motor universal de ciclos de Seri.

### 3.3 Persistencia SQLite (Migración v13)

* **`persistent_runs`**: `id`, `project_id`, `session_id`, `goal`, `done_criteria_json`, `status`, `isolation`, `model_provider`, `model_id`, `credential_kind`, `credential_id`, `verify_command`, `deadline_secs`, `max_cycles`, `token_budget`, `cost_budget_usd`, `current_cycle`, `total_input_tokens`, `total_output_tokens`, `total_cost_usd`, `stagnation_count`, `working_ledger_json`, `started_at_ms`, `elapsed_active_ms`, `finished_at_ms`, `error`.
* **`persistent_cycles`**: `id`, `run_id`, `cycle_index`, `phase_summary`, `verify_passed`, `verify_exit_code`, `lsp_errors`, `files_touched`, `added_lines`, `removed_lines`, `audit_verdict`, `audit_reason`, `tokens_used`, `duration_ms`, `created_at_ms`.
* **Defaults guardados:** clave `persistent.defaults` (y `persistent.defaults.<project_id>`) en tabla `settings`, exactamente con el mismo patrón que `arena.defaults`.

### 3.4 Integración con `ExecutionModeRegistry` e IPC

* Se registra `ExecutionModeSpec { id: "persistent", slash_command: "/persistent", default_isolation: OverlayCow, supports_multi_model: false, supports_verification: true, max_lanes: 1 }`.
* **Comandos IPC (`tauri-specta`):**
  * `get_persistent_defaults(projectId?)` / `save_persistent_defaults(projectId?, config)`
  * `start_persistent_run(input)`
  * `pause_persistent_run(runId)` / `resume_persistent_run(runId, steerNote?)`
  * `steer_persistent_run(runId, message)` *(inyecta guía del usuario para el siguiente ciclo sin perder progreso)*
  * `cancel_persistent_run(runId)`
  * `apply_persistent_run(runId)` / `discard_persistent_run(runId)` *(en modo `OverlayCow`)*
  * `get_persistent_run_by_session(sessionId)`
* **Eventos en vivo:** `ModeProgressEvent` (`modeId: "persistent"`) + notificación nativa OS al llegar a `completed`, `waiting-human` o `budget-reached`.

---

## 4. Diseño de UX (Soft, Minimalista, Sin Fricción)

Siguiendo exactamente los principios visuales establecidos en Fase 13 (sin cajas anidadas, sin bordes duros, sin pills ruidosos):

### 4.1 Inicialización en 1 paso + Defaults
* **Uso diario (1 paso, cero modal):** desde cualquier chat, escribir `/persistent <objetivo>` y apretar Enter:
  1. Crea automáticamente una sesión dedicada `Persistent · <objetivo corto>` (con ícono sutil `Infinity` `∞` en la sidebar).
  2. Usa el modelo activo (o el default guardado) + defaults de `deadline` (default `1h`), `maxCycles` (default `12`), aislamiento (`Overlay CoW` si el proyecto tiene carpeta, o `Read-Only` en `General`), y `verifyCommand` si está configurado.
  3. Arranca inmediatamente **inline** dentro del chat.
* **Configuración rápida (opcional):** escribir `/persistent` sin argumentos (o clickear `Defaults` en el panel inline) abre un modal limpio y minimalista donde elegir:
  * **Horizonte:** presets rápidos `15m` · `1h` · `4h` · `24h`
  * **Max cycles** (`6` / `12` / `24`) y **Budget cap** opcional (`tokens` o `$ USD`)
  * **Isolation:** `Overlay CoW` (seguro, aplicás al final con 1 click) o `Workspace + /undo` (escribe directo con checkpoints BLAKE3 por ciclo)
  * **Verify Command** (opcional, ej. `cargo test` / `pnpm test`) y **Done Criteria** (opcional)
  * **Save Defaults** / **Start Persistent**

### 4.2 Vista Inline en Vivo (Ultra-Minimalista, Paso a Paso)
Directamente sobre el fondo del chat (sin caja exterior ni bordes horizontales):
* **Cabecera discreta:** `∞ Persistent · Overlay CoW · Cycle 3/12 · 14m / 1h` + a la derecha controles discretos: `Pause`, `Defaults`, y `Stop` (ícono rojo suave con `cursor-pointer`).
* **Línea vertical sutil (`border-white/[0.06]`) con ciclos:**
  * `✓ Cycle 1 — Mapped auth flow & reproduced refresh race · 2f +48 -12 · verify fail · 2m 10s` *(click para expandir hipótesis, evidencia de verify y diff del ciclo)*
  * `✓ Cycle 2 — Added single-flight mutex & retry guard · 3f +74 -19 · verify ok · 3m 05s`
  * `∷ Cycle 3 — Self-audit checking edge cases & cancellation paths…`
* **Intervenir en vivo (Steer):** escribir un mensaje normal en el composer mientras corre no interrumpe el trabajo actual — se encola suavemente como `"Queued steering note for Cycle 4"` y se inyecta al inicio del siguiente ciclo.
* **Al finalizar:**
  * Persiste el **Persistent Goal Report** completo en Markdown dentro de la conversación (resumen final, tabla de ciclos, hipótesis probadas, evidencia de verificación).
  * Si corrió en `Overlay CoW`, muestra debajo del resumen la barra tranquila monocromática: **`Apply Changes`** + `Inspect diff` + `Discard` (protegido por `/undo`).
  * Si se pausó o cerraste la app, al volver a abrir la conversación muestra una fila limpia: **`Paused at Cycle 4/12`** + botón suave **`Resume`**.

---

## 5. Plan de PRs Atómicos (Fase 14)

### PR 1 — `feat/persistent-schema-ledger-and-state-machine`
* Migración SQLite v13 (`persistent_runs`, `persistent_cycles`) + CRUD en `seri-storage`.
* `seri-core::persistent`: máquina de estados, `WorkingLedger`, formateador `<persistent_clock>`, detector de estancamiento y registro de `/persistent` en `ExecutionModeRegistry`.
* Tests unitarios de transición de estados, persistencia tras reinicio y límites de presupuesto.

### PR 2 — `feat/persistent-orchestrator-audit-and-ipc`
* `src-tauri/src/persistent.rs`: motor multi-ciclo (`Work → Verify → Self-Audit → Pivot/Rest`), soporte de modelos HTTP y ACP (`antigravity-acp`), passthrough nativo opcional para `gpt-6.3-astra`, defaults en `settings`, notificaciones OS, audit trail Markdown en la sesión y comandos IPC `tauri-specta`.
* Tests de integración end-to-end (ciclo fallido → pivot → verify ok → self-audit approve → apply + `/undo`, pausa/reanudación desde SQLite y corte por presupuesto).

### PR 3 — `feat/persistent-minimalist-ui-and-slash-command`
* Comando `/persistent` en `slashCommands.ts` y `ChatComposer` (lanzamiento 1-paso + steering mid-run).
* `PersistentInlinePanel.tsx` (ultra-minimalista sin bordes, timeline de ciclos, pause/resume/stop, diff & apply) + `PersistentModal.tsx` (configurador de defaults) + badge `∞` en `Sidebar.tsx`.
* Tests Vitest + verificación en vivo en WebView2 + CDP.

---

## 6. Criterio de Done (End-of-Phase)

* `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* Prueba real en desktop: lanzar `/persistent <tarea>` en 1 paso, verificar múltiples ciclos reales con verificación objetiva, pausar y reanudar conservando estado tras reiniciar la app, aplicar resultado con `/undo` y confirmar `0` errores de consola/CSP.
