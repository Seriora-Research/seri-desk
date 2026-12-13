# Fase 15 — Swarm Mode (`/swarm`): Coordinación Multi-Agente sobre Mailbox

## 1. Objetivo

Construir **`/swarm`** como modo de ejecución cooperativo multi-agente que **reutiliza íntegramente la infraestructura ya construida en Seri** — `SessionCoordinator` + `session_mailbox` reactivo (Fase 8), `ExecutionModeRegistry` + `WorkspaceOverlay` CoW + `VerifySlot` + Semantic Graft (Fase 13) y `Split View` — para dividir una tarea grande en **N subtareas disjuntas ejecutadas en paralelo** por workers especializados que comparten avances entre sí y entregan un único resultado integrado y verificable.

### Diferencia clara respecto a `/arena`
* **`/arena` = Competencia:** 2–3 modelos resuelven **la misma tarea** para comparar y combinar lo mejor.
* **`/swarm` = Descomposición y Cooperación:** un **Coordinator** parte 1 tarea grande en 2–5 frentes complementarios (ej. `@backend`, `@frontend`, `@tests`, `@reviewer`), cada worker ejecuta su frente en paralelo con propiedad explícita de archivos, se comparten avances y contratos por el **Mailbox** en tiempo real, y el Coordinator integra y verifica el conjunto completo antes de que el usuario apruebe con 1 click.

---

## 2. Reutilización de Primitivas Existentes (Cero Duplicación)

| Necesidad de `/swarm` | Primitiva existente que se reutiliza |
| --- | --- |
| Comunicación y avances entre workers | `session_mailbox` en SQLite + `SessionCoordinator` reactivo con `tokio::sync::Notify` (Fase 8, 0% CPU en reposo, `MAX_MAIL_HOPS` intacto). |
| Aislamiento liviano por worker | `WorkspaceOverlay` CoW (`< 5 ms`, sin clonar `target/` ni `node_modules`) o `GitWorktree` opt-in si se necesitan dev servers paralelos (Fase 8 / 13). |
| Verificación objetiva integrada | `VerifySlot` + `LspManager` diagnostics a 0 tokens (Fase 10 / 13). |
| Resolución de solapamiento de archivos | Merge determinístico de overlays disjuntos + **Semantic Graft** únicamente para archivos tocados por >1 worker (Fase 13). |
| Progreso en vivo y registro de modos | `ExecutionModeRegistry` + `ModeProgressEvent` (`modeId: "swarm"`). |
| Modelos heterogéneos y suscripciones | `resolve_turn_target` + ACP (`antigravity-acp`) + `SubagentRoleRoutes` (permite asignar p. ej. modelo frontier al Coordinator y modelos rápidos o distintas subs a los workers). |
| Inspección lado a lado | **Split View** (Fase 8): click en cualquier worker para abrir su hilo vivo en panel dividido sin salir del chat del Swarm. |

---

## 3. Arquitectura de Coordinación y Flujo Completo

### 3.1 Ciclo de Vida de un Swarm

```text
Usuario: /swarm <tarea grande>
   │
   ▼
1. Sesión Padre dedicada: "Swarm · <tarea>" (SQLite + Sidebar)
   │
   ▼
2. Fase Plan & Assign (Coordinator)
   • Inspecciona estructura del repo (read-only).
   • Emite SwarmPlan JSON con 2–5 workers:
     [{ handle: "@backend", role, model, ownedPaths: ["src-tauri/**"], brief, dependsOn: [] },
      { handle: "@ui",      role, model, ownedPaths: ["src/**"],       brief, dependsOn: [] },
      { handle: "@tests",   role, model, ownedPaths: ["**/*.test.*"],  brief, dependsOn: ["@backend"] }]
   • Respeta dependencias: workers independientes arrancan juntos; dependientes arrancan apenas su upstream publica contrato.
   │
   ▼
3. Fase Parallel Execution + Mailbox Coordination
   • Cada worker corre como una Session hija real (`parent_session_id = swarm_session_id`)
     con su propio `WorkspaceOverlay` CoW y `CancellationToken` hijo.
   • Los workers comparten avances mediante el Mailbox existente:
     - `post_swarm_update` (envuelve `send_session_mail` hacia el Coordinator y peers interesados):
       ej. "@backend → @ui: exporté `SwarmRunView` con campos `workers`, `boardEvents`, `status`".
     - Cuando un worker recibe un mensaje relevante mientras corre o espera, el Coordinator lo entrega
       reactivamente (`tokio::sync::Notify`) sin polling.
   • Concurrencia acotada por `MAX_CONCURRENT_AGENT_TURNS` (semáforo global).
   │
   ▼
4. Fase Integrate & Verify (Coordinator)
   • Fusiona automáticamente todos los `WorkspaceOverlay` sin colisiones.
   • Si 2 workers tocaron el mismo archivo accidentalmente, dispara Semantic Graft solo sobre ese archivo.
   • Corre `VerifySlot` (`verify_command`) + diagnósticos LSP sobre el overlay integrado.
   • Si falla un test/check de integración, puede despachar 1 ronda dirigida de fix al worker dueño del archivo fallido (tope: 1–2 rondas).
   │
   ▼
5. Entrega Única + Aprobación Humana (1 click)
   • Persiste el **Swarm Decision & Integration Report** completo en Markdown en la sesión padre.
   • Muestra diff unificado + botón **Apply Swarm** (atómico con `CheckpointStore` + `WriteLedger` para `/undo`) o **Discard**.
```

### 3.2 Propiedad de Archivos y Prevención de Colisiones
* Cada worker recibe un `owned_paths` (globs/directorios) en su brief y en su `ToolSuite`:
  * **Lectura:** libre sobre todo el proyecto + vista read-only de contratos publicados en el tablero.
  * **Escritura:** restringida por preferencia a sus `owned_paths` (si un worker necesita un cambio fuera de su área, envía un mail `@otro-worker` por el Mailbox en vez de pisar archivos ajenos).
* Si aun así dos overlays tocan el mismo path, nunca hay overwrite silencioso: el integrador marca el conflicto explícitamente y lo resuelve vía Semantic Graft antes de mostrar el diff final al usuario.

### 3.3 Modelo de Conversaciones y Chats en la Sidebar (Cero Ruido)
Uno de los riesgos clásicos de los sistemas multi-agente es contaminar la sidebar con 6 chats sueltos. En Seri lo resolvemos con **jerarquía limpia**:
* **1 sola entrada principal en la Sidebar:** `Swarm · <tarea>` con ícono sutil de red/nodos y el indicador de trabajo vivo (`WorkingDotsIcon`) mientras algún worker está activo.
* **Workers agrupados debajo del padre (colapsables):** cada worker es una `Session` real en SQLite (`parent_session_id = swarm_session_id`, `agent_name = "backend"`, etc.), pero en la sidebar aparecen **colapsados por defecto** bajo un disclosure minimalista (`▸ 3 workers`) en la fila del Swarm.
* **Inspección sin fricción:**
  * Desde el chat principal del Swarm ves el estado de todos los workers, sus avances y el feed del Mailbox en un solo lugar.
  * Si querés ver el transcript completo o el stream crudo de un worker puntual (`@backend`), 1 click lo abre en **Split View** al costado del Swarm (o te cambia a ese hilo).
* **Al borrar la sesión Swarm:** borra en cascada sus sesiones hijas y limpia overlays/worktrees sin dejar huérfanos.

### 3.4 Persistencia y Contratos IPC

* **SQLite (Migración v14):**
  * `swarm_runs`: `id`, `project_id`, `session_id`, `prompt`, `status` (`planning` | `running` | `integrating` | `verifying` | `ready` | `applied` | `discarded` | `failed` | `cancelled`), `isolation`, `coordinator_model_json`, `verify_command`, `plan_json`, `integration_summary`, `applied_at_ms`, `created_at_ms`, `finished_at_ms`.
  * `swarm_workers`: `id`, `run_id`, `session_id`, `handle`, `role`, `brief`, `owned_paths_json`, `depends_on_json`, `provider_id`, `model_id`, `status`, `files_touched`, `added_lines`, `removed_lines`, `elapsed_ms`, `input_tokens`, `output_tokens`, `cost_usd`, `summary`, `error`.
  * Los mensajes entre workers reutilizan directamente `session_mailbox` (añadiendo filtro por `swarm_run_id` o `parent_session_id` para construir el **Swarm Feed** sin duplicar tabla de mensajes!).
* **Defaults guardados:** clave `swarm.defaults` (y `swarm.defaults.<project_id>`) en `settings`:
  * `coordinator`: modelo del planificador/integrador (default: modelo seleccionado).
  * `workerModel`: modelo por defecto de workers (o `"role-routes"` para usar automáticamente `SubagentRoleRoutes` de Settings → Providers!).
  * `maxWorkers`: `2`..`5` (default `3`).
  * `isolation`: `overlay-cow` (default) o `git-worktree`.
  * `defaultVerifyCommand`: opcional.
* **Comandos IPC (`tauri-specta`):**
  * `get_swarm_defaults(projectId?)` / `save_swarm_defaults(projectId?, config)`
  * `run_swarm(input)`
  * `cancel_swarm_run(runId)` / `cancel_swarm_worker(runId, workerId)`
  * `send_swarm_message(runId, targetHandleOrAll, body)` *(permite al usuario guiar a un worker puntual o al swarm entero mid-run)*
  * `apply_swarm_run(runId)` / `discard_swarm_run(runId)`
  * `get_swarm_run_by_session(sessionId)`

---

## 4. Diseño de UX (Soft, Minimalista, Mínimos Pasos)

### 4.1 Inicialización en 1 paso + Defaults
* **Uso diario (1 paso, cero modal):** escribir `/swarm <tarea>` desde cualquier chat:
  1. Crea la sesión dedicada `Swarm · <tarea>` y cambia a ella.
  2. Usa los defaults guardados (o el modelo activo + `maxWorkers: 3` + `Overlay CoW`).
  3. El Coordinator planifica los workers y los lanza automáticamente **inline** en el chat.
* **Configuración rápida (opcional):** escribir `/swarm` vacío (o clickear `Defaults` en el panel inline) abre `SwarmModal` minimalista monocromático para fijar Coordinator model, Worker model (o usar Role Routes), cantidad máxima de workers (`2–5`), aislamiento y comando de verificación, con **Save Defaults** y **Launch Swarm**.

### 4.2 Vista Inline en Vivo (Ultra-Minimalista, Sin Bordes ni Cajas Anidadas)
Exactamente el mismo lenguaje visual limpio y borderless de Arena / Persistent:
* **Cabecera discreta:** `Swarm · Overlay CoW · 3 workers` + controles a la derecha (`Defaults`, `Discard`, y `Stop` con ícono rojo suave y `cursor-pointer`).
* **Progresión vertical paso a paso sobre el lienzo del chat (`border-l border-white/[0.06]`):**
  1. **`✓ Planned 3 workstreams`** *(resumen de 1 línea por slice, colapsable)*
  2. **`∷ Running workers` (`1/3`):**
     * `✓ @backend · GPT-5.6-Luna · Exported SwarmRunView IPC · 2f +94 -12 · 42s` *(ícono discreto para abrir en Split View o expandir diff)*
     * `∷ @ui · Gemini 4 Neon · Building inline timeline… · 1f +61 -0 · 38s`
     * `○ @tests · GPT-5.6-Luna · Waiting for @backend…`
  3. **Live Coordination Feed (sutil, últimas 3 líneas + toggle `Show all`):**
     * `@backend → @ui` *Exported `SwarmRunView` & `getSwarmRun` bindings*
     * `@ui → @backend` *Aligned `workerId` field in cancel payload*
  4. **`✓ Integrated & verified`** *(cuando termina):*
     * Resumen del Coordinator + stats totales (`4f +218 -19 · verify ok`).
     * Barra de acciones monocromática tranquila debajo del resumen: **`Apply Swarm`** (`bg-white/[0.1] hover:bg-white/[0.16]`) · `Inspect diff (4)` · `Discard`.
* **Intervenir en vivo:** desde el composer del mismo chat del Swarm podés escribir `@ui cambiá el copy del botón` (envía mail directo al worker) o un mensaje general al Coordinator para ajustar el rumbo sin cancelar el resto de los workers.

---

## 5. Plan de PRs Atómicos (Fase 15)

### PR 1 — `feat/swarm-schema-planner-and-registry`
* Migración SQLite v14 (`swarm_runs`, `swarm_workers`) + CRUD en `seri-storage`.
* Registro de `/swarm` en `ExecutionModeRegistry` + parser/validador de `SwarmPlan` (disjoint `owned_paths`, detección de ciclos en `depends_on`, tope `max_workers`).
* Tests unitarios de validación de DAG de dependencias, ownership y CRUD SQLite.

### PR 2 — `feat/swarm-orchestrator-mailbox-and-integrator`
* `src-tauri/src/swarm.rs`: creación de sesiones hijas ligadas al `SessionCoordinator`, ejecución DAG paralela con `WorkspaceOverlay` CoW + `session_mailbox` reactivo, integración determinística + fallback Semantic Graft en archivos con solapamiento, `VerifySlot`, Apply atómico con `CheckpointStore`, defaults en `settings` y comandos IPC `tauri-specta`.
* Tests de integración end-to-end (3 workers en paralelo con dependencia DAG, intercambio real por mailbox, integración sin colisiones + resolución de colisión con Graft, Apply + `/undo`).

### PR 3 — `feat/swarm-minimalist-ui-sidebar-nesting-and-slash`
* Comando `/swarm` en `slashCommands.ts` y `ChatComposer` (1-paso + `@worker` steering).
* `SwarmInlinePanel.tsx` (borderless paso a paso + feed en vivo del Mailbox + botón Split View por worker + barra tranquila **Apply Swarm**) + `SwarmModal.tsx` (defaults configurator).
* Agrupación colapsable de workers hijos bajo la sesión `Swarm · …` en `Sidebar.tsx`.
* Tests Vitest + verificación en vivo en WebView2 + CDP.

---

## 6. Criterio de Done (End-of-Phase)

* `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* Prueba real en desktop: lanzar `/swarm <tarea>` en 1 paso, observar descomposición + workers corriendo en paralelo + mensajes reales de coordinación en el feed + abrir un worker en Split View + verificar que la sidebar no se ensucia con chats sueltos + aplicar el diff integrado con `/undo` funcionando y `0` errores de consola/CSP.
