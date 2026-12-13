# Seri Desktop — Master Roadmap

Plan por fases para construir **Seri** (`seri-desk`) en **Tauri v2 (Rust) + TypeScript (React)**, combinando las mejores prácticas de ingeniería de `seri-agent` con una arquitectura desktop escalable, modelos locales, permisos configurables, Plan Artifacts y soporte de Plugins.

---

## Decisiones de Alcance (vs `seri-agent`)

* **Trasladado y mejorado:** separación Provider/Credential + suscripciones Grok/ChatGPT sin fallback silencioso a keys, `OAuthSessionManager` unificado, `stallDeadlines`, `refusalRecovery`, loop puro con batching de lecturas, compactación no destructiva + `CompactionHold`, SQLite WAL/FTS5 + redacción + artifacts, Permission Gate configurable + rails no desactivables, tools nativos en Rust (`edit` directo en disco, ripgrep embebido, `similar` diffs), Checkpoints BLAKE3 + Write Ledger, Plan Mode con Artifacts interactivos, Subagentes, Memoria + Archivist + Skills con `injectionScan`, MCP (HTTP + `stdio`) con tool fingerprints, Hooks con trust SHA-256 y Scheduler durable.
* **Modelado nuevo para Desktop:** modelos locales first-class (Ollama, LM Studio, llama.cpp, OpenAI-compatible), herramientas web (`web_fetch` / `web_search`), sistema de **Proyectos** (sin usuarios ni login), **Plugin Bundles** (estilo Cursor/Antigravity), UI oscura minimalista (Vercel/Grok/Antigravity), Settings Modal con Review Inbox, y fork/comparación de modelos en chat.
* **Descartado intencionalmente:** todo el stack hosted/WorkOS/billing (`packages/plans`, `usage/*`, `gateway.ts`), daemon HTTP/SSE + `daemon-client`, `tui/*` + OpenTUI + `cli.ts`, migradores `.jsonl` legacy, `codexAppServer` stdio, `rg-vendored.bin`, stubs sin cablear (`bang`, `ioUringChild`, `packedRenderer`, `classifier` stub, `verify` hardcodeado a `tsc`) y almacenamiento de secretos en texto plano.

---

## Mapa de Fases

```
Fase 1: Foundation, Projects & Storage
   │
   ▼
Fase 2: Providers, Subscriptions & Local Models
   │
   ▼
Fase 3: Agent Loop & Minimalist Chat UI        ◄── Milestone 1: App usable para probar y comparar modelos/subs/locales
   │
   ▼
Fase 4: Permission Gate, Native Tools & Undo   ◄── Milestone 2: Agente completo (código + general + web) seguro
   │
   ▼
Fase 5: Plan Artifacts, Memory, Subagents & Plugins
   │
   ▼
Fase 6: Scheduler, Hooks, Diagnostics & Polish ◄── Milestone 3: Release Desktop v1.0
   │
   ▼
Fase 7: Trajectory Learning & Harness POLICY   ◄── Milestone 4: Evolución offline calibrada por tier
   │
   ▼
Fase 8: Multi-Session Mailbox, Worktrees & Perf ◄── Milestone 5: Multi-agente aislado + velocidad nativa
   │
   ▼
Fase 9: Google Antigravity / AI Ultra vía ACP   ◄── Milestone 6: Suscripción Google AI Ultra oficial (BYOS)
   │
   ▼
Fase 10: Inteligencia de Código Nativa vía LSP  ◄── Milestone 7: Diagnósticos post-edit + símbolos reales
   │
   ▼
Fase 11: Browser Nativo vía CDP                 ◄── Milestone 8: Navegación, AXTree y verificación visual
   │
   ▼
Fase 12: Seri Reflex (System 2 → System 1)      ◄── Milestone 9: Procedimientos deterministas 0-tokens + Self-Healing
   │
   ▼
Fase 13: Execution Modes Engine & /arena        ◄── Milestone 10: Modos extensibles (/arena) + OverlayFs + Semantic Graft
   │
   ▼
Fase 14: Persistent Mode (/persistent)          ◄── Milestone 11: Ejecución autónoma multi-ciclo estilo GPT-6.3-Astra para todos los modelos
   │
   ▼
Fase 15: Swarm Mode (/swarm)                    ◄── Milestone 12: Descomposición paralela y coordinación multi-agente sobre Mailbox
```

| Fase | Documento | Objetivo principal | Criterio de Done |
| --- | --- | --- | --- |
| **Fase 1** | [phase-01-foundation-projects-storage.md](phases/phase-01-foundation-projects-storage.md) | Scaffolding Tauri/Rust/React, contratos `tauri-specta`, OS Keychain, SQLite WAL+FTS5, redacción, `seri-artifact://`, modelo de Proyectos. | La app abre con UI base oscura, crea/cambia Proyectos, guarda secretos en Keychain y persiste/busca mensajes redactados en SQLite con tests de integración verdes. |
| **Fase 2** | [phase-02-providers-auth-local.md](phases/phase-02-providers-auth-local.md) | `ProviderRegistry`, BYOK (7 providers incl. OpenRouter y Vercel Gateway), OAuth Grok + ChatGPT, modelos locales (Ollama/LM Studio/llama.cpp/OpenAI-compat), catálogo cacheado, routing, stall/refusal, cost. | Se puede configurar cualquier API key, conectar Grok/ChatGPT por OAuth o detectar modelos locales y ejecutar streaming real con manejo de stalls, refusals y costo correcto. |
| **Fase 3** | [phase-03-agent-loop-chat-ui.md](phases/phase-03-agent-loop-chat-ui.md) | Agent Loop en Rust sobre `tauri::ipc::Channel`, compactación + `CompactionHold` + self-healing, Chat UI minimalista, model switcher, fork/compare, imágenes y Settings Modal. | Chat fluido multi-sesión/multi-proyecto con streaming sin lag, cambio de modelo/ruta mid-session, fork para comparar modelos, búsqueda FTS5 y compactación automática probada. |
| **Fase 4** | [phase-04-permissions-tools-checkpoints.md](phases/phase-04-permissions-tools-checkpoints.md) | Permission Gate configurable (estilo Antigravity), rails duros, Interrupt Gate unificado, tools nativos (`read_file`, `edit`, `write_file`, `glob`, `grep`, shell, `web_fetch`/`web_search`), diffs multi-hunk y Checkpoints BLAKE3 + Write Ledger. | El agente ejecuta tareas de código y uso general pidiendo permisos según política, muestra diffs limpios y permite `/undo` / restore sin tocar archivos ajenos al Write Ledger. |
| **Fase 5** | [phase-05-plan-artifacts-memory-plugins.md](phases/phase-05-plan-artifacts-memory-plugins.md) | Plan Mode con Artifacts interactivos en chat, Todo List, Subagentes, Memoria + Archivist + Skills (`injectionScan`) en Settings → Review Inbox, Rules, MCP (HTTP OAuth + `stdio`) y Plugins (`plugin.json`). | Flujo Plan Artifact (preguntas → aprobar/declinar → ejecutar), subagentes paralelos/serializados, propuestas de memoria/skills revisables en Settings y plugins/MCP habilitables por proyecto. |
| **Fase 6** | [phase-06-automation-hooks-polish.md](phases/phase-06-automation-hooks-polish.md) | Scheduler nativo (cron + sleep/wake + read-only), Hooks con trust SHA-256, Diagnostics (`doctor` + scrub), Command Palette (`Cmd+K`), notificaciones OS, tray/quick launcher y auto-updater. | Tareas programadas durables, hooks auditados, panel de salud + scrub funcionando, `Cmd+K`, notificaciones y build de distribución firmado para Windows/macOS/Linux. |
| **Fase 7** | [phase-07-trajectory-policy.md](phases/phase-07-trajectory-policy.md) | Trajectory Event Recorder en SQLite + export JSONL (`12a`), agregador determinístico + compactor incremental (`12b`), `POLICY.<tier>.md` versionado + `evolver` + `/evolve` + UX minimalista de Pending Review (`12d`). | Trayectorias redactadas con `model_tier` por turno, compactaciones determinísticas cacheadas, evolución aprobable en Pending Review con provenance/rollback y cero auto-promoción silenciosa. |
| **Fase 8** | [phase-08-multi-session-mailbox.md](phases/phase-08-multi-session-mailbox.md) | Hardening de performance (caché de catálogo en `Arc`, pool read-only SQLite WAL, code-splitting UI), sesiones persistentes multi-sub con `session_mailbox` reactivo, 4 tools inter-sesión, aislamiento fail-closed por `git worktree` y Split View minimalista. | Resolución de turno `< 1 ms`, bundle inicial `< 450 kB`, sesiones heterogéneas comunicándose por mailbox sin polling (con tope de hops y permisos humanos intactos) y worktrees sin ghost locks. |
| **Fase 9** | [phase-09-antigravity-acp.md](phases/phase-09-antigravity-acp.md) | Integración oficial de **Google AI Ultra / Antigravity** vía **Agent Client Protocol (ACP)** (`agy acp` sobre JSON-RPC 2.0 `stdio`, mismo patrón que T3 Code), mapeo a `TurnEvent` + `InterruptGate`, compatibilidad con Mailbox/Worktrees y UI minimalista en Subscriptions. | Detección/login oficial vía `agy acp` sin extraer tokens ni proxies, streaming + permisos humanos funcionando en la UI nativa de Seri, 0 subprocesos ACP en reposo y cero fallback silencioso a API keys. |
| **Fase 10** | [phase-10-native-lsp.md](phases/phase-10-native-lsp.md) | Inteligencia semántica de código vía **LSP 3.17** en Rust (`seri-tools::lsp`): auto-detección lazy de `rust-analyzer`/`tsserver`/`pyright`/`gopls`/`clangd`, diagnósticos automáticos post-edit (`<lsp_diagnostics>`) y 4 tools paralelas read-only (`lsp_diagnostics`, `lsp_definition`, `lsp_references`, `lsp_hover`). | 0 servidores LSP al iniciar, diagnósticos inyectados tras `edit_file`/`write_file` en `≤ 600 ms`, navegación de símbolos dentro de `fs_boundary`, reaper a 10 min y Settings/Diagnostics minimalistas. |
| **Fase 11** | [phase-11-native-browser-cdp.md](phases/phase-11-native-browser-cdp.md) | Automatización y verificación visual de **Browser nativo vía CDP** (WebSocket sobre Edge/Chrome/Brave/Chromium instalado, sin bundlear Playwright), perfil efímero aislado, `AXTree` compacto con refs `[eN]`, screenshots en `ArtifactStore`, `InterruptGate` y `scan_for_injection`. | 0 procesos de browser en reposo, navegación + click/type + screenshot reales bajo rails SSRF/metadata fail-closed, limpieza total del perfil temporal y controles minimalistas en Header/Settings. |
| **Fase 12** | [phase-12-seri-reflex.md](phases/phase-12-seri-reflex.md) | **Seri Reflex (System 2 → System 1):** compilación de trayectorias exitosas en procedimientos deterministas parametrizados de **0 tokens** en Rust (`seri_core::reflex`), ejecución paso a paso con verificación y **Surgical Self-Healing** (despierta al LLM solo en el paso roto y propone parche auditable en Pending Review). | Compilar una sesión real a Reflex, correrla en milisegundos con 0 tokens y evidencia paso a paso, simular rotura de un paso con auto-reparación quirúrgica y aprobar el parche en Pending Review para que la siguiente corrida vuelva a 0 tokens. |
| **Fase 13** | [phase-13-execution-modes-arena.md](phases/phase-13-execution-modes-arena.md) | **Execution Modes Engine (`ExecutionModeRegistry`) + `/arena`:** arquitectura escalable de modos slash (`/arena` primero, extensible a `/swarm`, `/persistent`, `/redteam`), aislamiento adaptativo en 3 niveles (`Shared ReadOnly` → `OverlayFs` CoW + Verify Slot caliente → `Worktree` opt-in), Scorecard objetivo y **Semantic Graft** multi-modelo. | Motor de modos extensible probado con `/arena` entre 2+ modelos reales/mock en `OverlayFs` sin tocar el workspace activo, Scorecard objetivo (tests/LSP/diff/costo), Apply Winner y Graft verificados en app desktop real. |
| **Fase 14** | [phase-14-persistent-mode.md](phases/phase-14-persistent-mode.md) | **Persistent Mode (`/persistent`):** ejecución autónoma de largo horizonte (15m–24h) inspirada en GPT-6.3-Astra para cualquier modelo (HTTP, ACP y local), con estado durable en SQLite, reloj sintético (`<persistent_clock>`), `WorkingLedger` anti-amnesia, verificación 0-tokens + Self-Audit Critic, Stagnation Pivot, pausa/reanudación tras reinicio y passthrough nativo opcional para `gpt-6.3-astra`. | Lanzar `/persistent <goal>` en 1 paso en sesión dedicada `Persistent · ...`, iterar múltiples ciclos con verificación real, pausar/reanudar tras reiniciar la app sin perder estado, aplicar con `/undo` y respetar topes de tiempo/presupuesto. |
| **Fase 15** | [phase-15-swarm-mode.md](phases/phase-15-swarm-mode.md) | **Swarm Mode (`/swarm`):** coordinación cooperativa multi-agente sobre el Mailbox reactivo de Fase 8 + `WorkspaceOverlay` CoW + `VerifySlot`. Coordinator descompone en 2–5 frentes disjuntos con DAG de dependencias, workers comparten avances en tiempo real, sidebar agrupada bajo el chat padre, Split View por worker e integración atómica con `/undo`. | Lanzar `/swarm <tarea>` en 1 paso, observar descomposición + workers en paralelo + feed de coordinación en vivo + inspección en Split View sin ensuciar la sidebar, e integrar cambios verificados en 1 click con `/undo`. |

---

## Convenciones de Ejecución

* **Sin deuda arrastrada:** cada fase debe cerrar con `cargo test`, `cargo clippy -- -D warnings`, `tsc --noEmit` y verificación manual de los flujos críticos de la fase antes de abrir la siguiente.
* **Cross-platform desde el día 1:** Windows (prioritario), macOS y Linux; toda operación de path/symlink/proceso usa APIs nativas de Rust sin asumir POSIX shell.
* **Cero features fuera de fase:** si una idea no es esencial para el objetivo de la fase activa, se registra como extensión futura sin contaminar el scope actual.
