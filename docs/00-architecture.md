# Seri Desktop — Arquitectura y Principios de Ingeniería

**Seri** (`seri-desk`) es una aplicación de escritorio **local-first** construida con **Tauri v2 (Rust) + TypeScript (React)** diseñada como agente multipropósito y de código (estilo Grokbot / Muse / Dots / Antigravity). Permite usar indistintamente **API keys (BYOK)**, **agregadores** (OpenRouter, Vercel AI Gateway), **suscripciones de consumo** (Grok, ChatGPT) y **modelos locales** (Ollama, LM Studio, llama.cpp, endpoints OpenAI-compatible) sin cuentas ni login de Seri.

---

## 1. Arquitectura de Alto Nivel (Rust-First)

Todo el estado autoritativo, la lógica del agente, el acceso a red/OS/FS y la persistencia viven en **Rust**. El frontend en **TypeScript** es una capa de presentación reactiva, liviana y sin lógica de negocio duplicada.

```
┌──────────────────────────────────────────────────────────────────────┐
│ Frontend — React + TypeScript + Tailwind + Zustand (src/)            │
│  • UI oscura minimalista (Vercel / Grok / Antigravity)               │
│  • Store único reactivo + coalescing de deltas en rAF                │
│  • Contratos tipados autogenerados desde Rust (tauri-specta)         │
└───────────────────┬──────────────────────────────────▲───────────────┘
                    │ Tauri Commands (RPC tipado)      │ tauri::ipc::Channel
                    ▼                                  │ (stream por turno)
┌──────────────────────────────────────────────────────────────────────┐
│ Backend — Tauri v2 + Rust Cargo Workspace (src-tauri/)               │
│                                                                      │
│  seri-core        Agent loop, compactación, interrupt gate,          │
│                   subagentes, plan mode, prompt tiers, scheduler     │
│  seri-providers   ProviderRegistry, BYOK, OAuth subs (Grok/ChatGPT), │
│                   modelos locales, catálogo, routing, stall/refusal  │
│  seri-tools       Permission Gate, FS boundary, catastrophic &       │
│                   containment rails, FS/edit/ripgrep/shell/web,      │
│                   checkpoints BLAKE3 + write ledger                  │
│  seri-storage     SQLite (1 pool WAL+FTS5), redacción de secretos,   │
│                   artifacts (seri-artifact://), OS Keychain          │
│  seri-extensions  Plugins (plugin.json), MCP (HTTP+stdio), skills,   │
│                   rules, memoria + archivist, hooks (trust SHA-256)  │
└──────────────────────────────────────────────────────────────────────┘
```

### Por qué esta separación
1. **Un solo binario nativo** (~20 MB), sin sidecar de Bun/Node, sin daemon HTTP loopback, sin lockfiles ni bearer tokens locales.
2. **Un solo origen de tipos**: los structs/enums de Rust se exportan a `src/bindings/tauri.ts` vía `tauri-specta`. Si un evento o comando cambia en Rust, el frontend falla en compile-time.
3. **Concurrencia real sin estado global**: sin `process.cwd()`, sin singletons de perfil ni señales globales (`SIGINT`). Múltiples proyectos, sesiones y turnos corren aislados con su propio `ProjectContext` y `CancellationToken`.

---

## 2. Estructura del Repositorio

```text
seri-desk/
├── docs/
│   ├── 00-architecture.md
│   ├── ROADMAP.md
│   └── phases/
│       ├── phase-01-foundation-projects-storage.md
│       ├── phase-02-providers-auth-local.md
│       ├── phase-03-agent-loop-chat-ui.md
│       ├── phase-04-permissions-tools-checkpoints.md
│       ├── phase-05-plan-artifacts-memory-plugins.md
│       ├── phase-06-automation-hooks-polish.md
│       ├── phase-07-trajectory-policy.md
│       ├── phase-08-multi-session-mailbox.md
│       ├── phase-09-antigravity-acp.md
│       ├── phase-10-native-lsp.md
│       ├── phase-11-native-browser-cdp.md
│       ├── phase-12-seri-reflex.md
│       ├── phase-13-execution-modes-arena.md
│       ├── phase-14-persistent-mode.md
│       └── phase-15-swarm-mode.md
├── src/                                # Frontend React + TypeScript
│   ├── bindings/                       # Tipos autogenerados desde Rust (no editar a mano)
│   ├── stores/                         # Store único particionado por slices (sessions, chat, settings, ui)
│   ├── features/
│   │   ├── projects/                   # Selector de proyectos, sidebar, búsqueda FTS5
│   │   ├── chat/                       # Transcript, streaming, composer, model switcher, fork/compare
│   │   ├── artifacts/                  # Plan artifacts interactivos, diffs multi-hunk, previews
│   │   ├── interrupts/                 # Tarjetas inline de permiso, ask_user y plan_questions
│   │   ├── subagents/                  # Vista de actividad de subagentes
│   │   └── settings/                   # Modal Settings (Providers, Subs, Local, Permissions, Review Inbox, Plugins/MCP, Diagnostics)
│   ├── components/ui/                  # Primitivos de diseño minimalista reutilizables
│   └── styles/                         # Tokens CSS (dark theme)
└── src-tauri/                          # Cargo Workspace
    ├── Cargo.toml
    ├── src/                            # Capa fina de Tauri: commands, IPC channels, protocol handlers, tray/updater
    └── crates/
        ├── seri-storage/               # SQLite, FTS5, redacción, artifacts, keychain, atomic I/O
        ├── seri-providers/             # Registry, adapters HTTP/SSE, OAuth, local discovery, catalog, routing, cost
        ├── seri-tools/                 # Gate, rails, FS boundary, tools nativos, checkpoints BLAKE3
        ├── seri-extensions/            # Plugins, MCP, skills, rules, memoria/archivist, injectionScan, hooks
        └── seri-core/                  # Agent loop, compactación, self-healing, subagentes, plan, scheduler
```

---

## 3. Reglas Anti-Duplicación (Lecciones de `seri-agent`)

En `seri-agent` se acumularon duplicaciones críticas que acá quedan prohibidas por diseño:

| Patrón prohibido | Primitiva única en `seri-desk` |
| --- | --- |
| 4 implementaciones de `authedFetch` + refresh | `seri-providers::oauth::OAuthSessionManager` (single-flight + `CancellationToken` + 401 retry único). |
| 7+ archivos con `switch` por provider | `seri-providers::registry::ProviderRegistry` gobernado por `ProviderCapabilities`. |
| 3 helpers de escritura atómica | `seri-storage::fs::atomic_write` (temp + retry en Windows + permisos `0o600`). |
| 2 detectores de comandos destructivos | `seri-tools::safety::shell_analyzer` único para Permission Gate y Checkpoints. |
| 3 implementaciones de UI parking | `seri-core::interrupt::InterruptGate` único para permisos, `ask_user` y `plan_questions`/`plan_review`. |
| 2 sistemas de staging (`memory` y `skills`) | `seri-extensions::review::ReviewInbox` único en SQLite con diff y verificación TOCTOU. |
| 2 reducers en paralelo (`cli.ts` vs React) | Backend emite eventos tipados; Frontend tiene **un solo store** con flush en `rAF`. |
| Abrir/cerrar SQLite por cada operación | Un único `Database` pool en estado administrado de Tauri (`tauri::State`) con 1 writer + lectores WAL concurrentes. |
| Re-parsear `models.dev` en cada turno | `CatalogMemoryCache` (`Arc<Vec<CatalogModel>>`) en `AppState` invalidado solo al refrescar catálogo/overlays. |
| Polling de archivos/DB entre sesiones | `seri-core::coordinator::SessionCoordinator` único con `session_mailbox` en SQLite + `tokio::sync::Notify`. |

---

## 4. Modelo de Proyectos (Sin Usuarios ni Login)

No existen cuentas de Seri, sesiones de usuario ni login de app.

* **Proyectos:** unidad principal de organización (similar a Antigravity). Cada proyecto apunta a 1 o más carpetas raíz locales (o `General` sin carpeta para chat multipropósito).
* **Aislamiento limpio:** cada proyecto tiene sus conversaciones, permisos aprobados para ese proyecto, memoria de proyecto, checkpoints y plugins/MCP habilitados.
* **Configuración global:** API keys, tokens OAuth de suscripciones (Grok/ChatGPT), endpoints de modelos locales, permisos por defecto y plugins globales viven en el directorio de datos de la app + OS Keychain.

---

## 5. Invariantes de Seguridad No Negociables

Heredadas y endurecidas desde `seri-agent`:

1. **Cero fallback silencioso de suscripción a API key paga:** si Grok o ChatGPT subscription está activa y falla (`401`/`403`/tier), falla con error explícito; nunca cobra a una API key configurada.
2. **Shell sin `"always"` irrestricto:** comandos de shell nunca obtienen aprobación permanente global sin filtro (solo por turno o mediante allowlist explícita de prefijos configurada por el usuario).
3. **Rails no desactivables:** el **Catastrophic Rail** (borrado recursivo sin resolver, volumen raíz, escape de proyecto) y el **Containment Rail** (IMDS cloud, egress tunneling, escalación cross-tenant) corren siempre, incluso en modo `auto`.
4. **Secretos fuera de disco plano:** API keys y tokens OAuth viven en el **OS Keychain**. Todo texto persistido en SQLite pasa por el motor de redacción (16 patrones + ocultamiento de argumentos denegados).
5. **Integridad de extensibilidad:** MCP tools fijan su aprobación al hash de `(name, description, inputSchema)` (anti rug-pull); Hooks verifican SHA-256 de todo el directorio; Memoria/Skills pasan por `injectionScan` y revisión humana en Settings antes de aplicarse.
6. **Undo sin pérdida de trabajo humano:** el Write Ledger con hashes impide que `/undo` o restore elimine archivos creados o modificados por el usuario fuera de Seri, y siempre crea un snapshot `pre-undo` reversible.

---

## 6. Lenguaje Visual y Principios de UI

Estética oscura minimalista inspirada en **Vercel, Grok y Antigravity**:

* **Paleta base:** fondo primario `#09090B`, superficies elevadas `#111113` / `#16161A`, bordes hairline `1px` `#232329`, texto primario `#FAFAFA`, secundario `#A1A1AA`, muted `#63636E`.
* **Acentos funcionales únicamente:** sin gradientes decorativos ni ruido visual. Colores semánticos discretos solo para estado activo, diffs (verde/rojo tenue), alertas de permiso y badges de propuestas pendientes.
* **Superficies limpias:**
  * **Canvas principal:** chat limpio con Markdown nítido, tarjetas colapsables de tools y **Plan Artifacts interactivos** embebidos directamente en el hilo.
  * **Settings Modal centralizado:** toda configuración avanzada — Providers, Suscripciones, Modelos Locales, Permission Gate, Proyectos, **Review Inbox (Memory & Skills pendientes)**, Plugins/MCP y Diagnostics — vive en un modal ordenado por secciones con badge de notificación cuando hay propuestas para aprobar.
  * **Tipografía y ritmo:** sans-serif geométrica limpia para UI/prosa + monospace legible para código, diffs, rutas y métricas de tokens/latencia.

---

## 7. Invariantes de Performance y Escalabilidad (Rust + WebView2)

Toda feature nueva a partir de Fase 8 debe respetar estos límites sin degradar la rapidez nativa:

1. **Cero I/O o JSON pesado en hot paths de turno:** nunca re-parsear archivos/cachés grandes (como `models.dev`) ni correr `git`/FS scans bloqueantes dentro del runtime async; usar cachés `Arc` en `AppState` y `tokio::task::spawn_blocking` para trabajo bloqueante.
2. **Lecturas SQLite sin contención:** 1 writer serializado + pool acotado de lectores `SQLITE_OPEN_READ_ONLY` bajo WAL con `temp_store = MEMORY`, `mmap_size = 64 MiB` y `cache_size = -16 MiB`.
3. **Cero polling en segundo plano:** toda coordinación entre sesiones, mailbox o notificaciones usa wakeups reactivos (`tokio::sync::Notify` / Tauri events); sesiones dormidas consumen `0%` CPU y `0 B` de buffer de mensajes en RAM.
4. **Concurrencia acotada:** semáforo global de turnos simultáneos (`MAX_CONCURRENT_AGENT_TURNS`) y límites duros de rebotes/spawns para proteger CPU, memoria y rate limits.
5. **Render reactivo aislado + lazy loading en UI:** modales pesados (`SettingsModal`, `EvolveModal`, `CommandPalette`) y highlighters se cargan con `React.lazy`; los streams de sesiones en background jamás provocan re-renders del chat activo ni del composer.
