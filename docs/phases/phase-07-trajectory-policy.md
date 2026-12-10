# Fase 7 — Trajectory Learning & Harness `POLICY.md`

Evolución offline del comportamiento del harness a partir de trayectorias reales de sesiones, con telemetría determinística, calibración por `model_tier` y aprobación humana obligatoria en `Pending Review`.

---

## Frontera de Artefactos (sin solapamiento)

| Artefacto | Alcance | Dueño | Contenido |
| --- | --- | --- | --- |
| `USER.md` | Global | `archivist` | Identidad y preferencias personales del usuario |
| `MEMORY.md` (global / proyecto) | Global o Proyecto | `archivist` | Hechos declarativos del entorno local o de un proyecto |
| `Skills` | Global o Proyecto | `archivist` / Plugins | Procedimientos invocables multi-paso |
| `POLICY.<tier>.md` | **Global del harness por `model_tier`** | **`evolver`** | **Comportamiento del harness** (uso de tools, orden de inspección, recuperación de errores, frenado de loops, hábitos del OS) |

**Regla estricta: un writer por archivo.** El `archivist` nunca escribe `POLICY.md`; el `evolver` nunca escribe `USER.md`, `MEMORY.md` ni `Skills`.

---

## Invariantes No Negociables

1. **Telemetría determinística en Rust:** las métricas se computan en código sobre `trajectory_events`. El modelo nunca cuenta tool calls, errores, reverts ni costos.
2. **Calibración por `model_tier` (`local-small < standard < frontier`):**
   * Cada evento/turno registra `provider_id`, `model_id`, `credential_kind` y `model_tier`.
   * **Never promote up:** trayectorias producidas por un tier menor nunca alimentan el `POLICY.md` de un tier superior.
   * **Analizador frontier:** `/evolve` pre-selecciona el mejor modelo `frontier` conectado y advierte explícitamente si el usuario elige un modelo chico o rápido.
3. **Formato de regla basado en evidencia:** guardrail concreto + alternativa directa + frontera (`Except:`). Prohibido prosa aspiracional (*"escribí código limpio"*), negaciones puras sin alternativa y reglas atadas a un repo/lenguaje/framework puntual.
4. **Enforcement mecánico en Rust:**
   * Tope duro: máx. **12 reglas / 2,200 chars** (hard fail en overflow, fuerza consolidación).
   * Provenance obligatorio: cada regla propuesta debe citar `>= 2` `session_id` reales del batch + `signal` determinística; cualquier regla sin esto se descarta antes de llegar al humano.
   * Doble `injectionScan` (sobre la compactación y sobre el diff propuesto) + redacción de secretos antes de salir de la máquina.
5. **Versionado inmutable y aprobación humana siempre ON:**
   * Ningún `POLICY.<tier>.md` se auto-promueve; siempre entra como propuesta `Policy` en `Settings → Pending Review` con diff `v(k) → v(k+1)` y rollback en 1 click.
   * Consentimiento explícito antes de ejecutar `/evolve` (cantidad de sesiones, modelo analizador y costo estimado).
   * Inyección en el tier volátil congelado por sesión (preserva prompt cache prefix).
   * Monitoreo pasivo post-promoción: compara tasas de `reverts`, `aborts` y `error-loops` de `v(k)` vs `v(k-1)` y alerta si empeoran.

---

## Plan de PRs

### PR 1 — `12a` Trajectory Event Recorder (`feat/trajectory-recorder`)

* `ModelTier` (`local-small`, `standard`, `frontier`) y `classify_model_tier(...)` en `seri-providers`.
* Migración SQLite v7: tabla `trajectory_events` con índices por `(session_id, seq)`, `(model_tier, created_at_ms)`, `(project_id, created_at_ms)` y `created_at_ms`. Redacción automática de secretos en `payload_json`.
* `TrajectoryRecorder` en `seri-core`: resume args/results sin guardar bodies grandes (elision markers), clasifica `edit_outcome`, registra `turn_start`, `tool_call`, `tool_result`, `denial`, `usage`, `subagent`, `compacted`, `retry`, `done`, `error`, `checkpoint` (`restore`/`undo`/`undo-to-message`), `user_action` (`fork`) y `archivist`.
* Retención configurable (30 días por defecto), toggle ON/OFF, estadísticas por tier, limpieza manual y exportación JSONL en Settings → Diagnostics.

### PR 2 — `12b` Deterministic Metrics Aggregator & Incremental Compactor (`feat/trajectory-compactor`)

* Migración SQLite v8: tabla `trajectory_compactions` inmutable y cacheada por `session_id` (schema versionado).
* Agregador determinístico puro en Rust: computa tool counts por herramienta, lecturas duplicadas de archivos sin cambios, fallos `edit` (near-miss/ambiguous/error), loops de error repetidos, checkpoint reverts/undos, denials, aborts, forks, tokens/costo real, duración, modelos usados y tier efectivo de sesión (`pure` vs `mixed`).
* Compactor incremental: resume en schema JSON fijo solo sesiones aún no compactadas, pasa `injectionScan` y jamás recibe el frontmatter métrico para reescribirlo.

### PR 3 — `12d` Harness `POLICY.md`, `evolver`, `/evolve` & Pending Review UX (`feat/policy-evolver`)

* `PolicyStore` en `seri-extensions`: almacenamiento versionado por tier (`policies/<tier>/POLICY.md` + `versions/vN.md`), hard cap (12 reglas / 2,200 chars), rollback y monitor pasivo de regresión post-promoción.
* Inyección de `POLICY.<tier>.md` en el tier volátil congelado de `build_volatile_tier`.
* Rol `evolver` con el contrato de prompt de alta señal (solo comportamiento del harness, guardrail + alternativa + `Except:`, output diff `add`/`replace`/`remove`), filtrado "never promote up" y descarte mecánico de reglas sin evidencia.
* Comando `/evolve` + modal previo de consentimiento (selección recomendada de modelo frontier, sesiones candidatas, costo estimado).
* Rediseño minimalista de `Settings → Pending Review`: filtros por categoría (`All`, `Policy`, `Memory`, `Skills`) con contadores, tarjetas limpias sin ruido visual y sub-navegación ordenada en `Active` (`Memory`, `Policy`, `Skills`) con historial y rollback en 1 click.

---

## Criterio de Done

* `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
* `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* Verificación end-to-end en la app desktop real (`verify-seri` con `SERI_DATA_DIR` aislado) comprobando grabación de trayectorias, compactación, propuesta `/evolve` en `Pending Review`, aprobación/rollback de `POLICY.md` y exportación JSONL.
