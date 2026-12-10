# Fase 9 — Google Antigravity / Google AI Ultra vía Agent Client Protocol (ACP)

## 1. Objetivo

Conectar la suscripción **Google AI Ultra** (y límites de **Google Antigravity**) dentro de Seri Desktop de forma **100 % oficial, compatible con los Términos de Servicio de Google y sin proxies no autorizados**, siguiendo exactamente el mismo patrón que **T3 Code**, Zed, JetBrains, Xcode y Android Studio: ejecutar el runtime oficial y sin modificar de **Google Antigravity CLI (`agy acp`)** como subproceso local mediante el estándar abierto **Agent Client Protocol (ACP)** sobre JSON-RPC 2.0 (`stdin`/`stdout`).

Como ACP es un protocolo abierto, diseñar esta capa como un **External Agent Runtime** genérico (con `Google Antigravity` como primer runtime integrado) evita acoplamiento propietario y deja lista la puerta para cualquier otro agente ACP oficial en el futuro sin reescribir el core nativo de Seri.

---

## 2. Reglas de Compliance y Fronteras No Negociables

Bajo los Términos Adicionales de Google Antigravity (Sección 6) y la guía oficial de planes Google AI en apps de terceros:

1. **Solo runtime oficial sin modificar:** Seri lanza el binario oficial `agy` instalado localmente por el usuario (`agy acp`), nunca un fork, parche ni proxy HTTP.
2. **Autenticación delegada al runtime oficial:** El usuario inicia sesión con su propia cuenta mediante el flujo oficial de Antigravity (`agy acp --login` / método ACP `authenticate`). Seri **nunca** extrae, lee ni reutiliza tokens OAuth de Google/Antigravity fuera de `agy acp`, ni almacena credenciales de Antigravity en su propio Keychain.
3. **Identidad honesta (`clientInfo`):** En el handshake `initialize` de ACP, Seri se identifica honestamente (`name: "seri-desk"`, `version: <CARGO_PKG_VERSION>`). **Prohibido** falsificar `clientInfo.name` (ej. fingir ser `zed` o `xcode`) para desbloquear modelos restringidos.
4. **Prohibido usar `agy acp` como proxy de LLM crudo:** `agy acp` ejecuta un **agente completo** (su propio loop, herramientas y políticas). Nunca se debe enrutar el loop nativo de `seri-core`, el Archivist, `/evolve`, el Compactor ni la generación de títulos a través de `agy acp`.
5. **Cero fallback silencioso a API keys pagas:** Si `agy` no está instalado, la sesión expiró o se agotó la cuota de Google AI Ultra, Seri muestra un error accionable ("Reconectar en Antigravity" / "Instalar `agy`") y **jamás** cae en silencio a una API key de Gemini u OpenRouter.
6. **Catálogo de modelos dinámico:** Seri muestra únicamente los modelos que `agy acp` anuncia dinámicamente para la cuenta y cliente actuales (típicamente los modelos Google/Gemini incluidos en el plan para clientes ACP de terceros), sin hardcodear modelos ni prometer proveedores exclusivos de surfaces first-party.

---

## 3. Impacto Arquitectónico (Por qué NO requiere reescribir la infra)

Seri Desktop ya posee todas las costuras arquitectónicas que ACP necesita:

| Primitiva de Seri existente | Rol en la integración ACP |
| --- | --- |
| Patrón JSON-RPC 2.0 sobre `stdio` (`seri-extensions/src/mcp.rs`) | Reutilizable en estructura: framing newline-delimited JSON-RPC, timeouts, process-tree kill en cancelación/drop (Windows Job Object / Unix process group). |
| Stream de eventos tipados (`TurnEvent` en `seri-core`) | La UI (`ChatView`, `MessageBubble`, `ToolActivityCard`, `TodoList`) ya renderiza `TurnEvent` agnóstico al backend; `session/update` de ACP mapea casi 1:1. |
| `InterruptGate` (`seri-core/src/interrupt.rs`) | `session/request_permission` (request Agent → Client) estaciona en el mismo `InterruptGate` humano no delegable y devuelve la opción elegida al subproceso ACP. |
| `SessionCoordinator` + `session_mailbox` (Fase 8) | Una sesión respaldada por `agy acp` puede coexistir en el mismo Proyecto junto a sesiones nativas (Grok Sub, ChatGPT Sub, OpenRouter, Ollama), verse en **Split View** e intercambiar mensajes acotados por mailbox. |
| Aislamiento por `git worktree` (Fase 8) | Al pasar `worktree_path` como `cwd` en `session/new`, el runtime `agy acp` queda aislado en su propia rama `seri/session-<id>` con diff preview, Apply y Discard limpios. |

### Diferencia de modelo mental (Transparencia de tradeoffs)

* **Sesiones Nativas (`runtime_kind = 'native'`):** Seri ejecuta `seri-core::loop_engine`, `ToolSuite` en Rust, `PermissionGate`, Checkpoints BLAKE3 + Write Ledger, Archivist y `POLICY.md`.
* **Sesiones ACP (`runtime_kind = 'acp'`):** El subproceso oficial (`agy acp`) ejecuta su propio loop y sus herramientas sobre `cwd`. Seri actúa como **host/control surface**:
  * Renderiza streaming de texto, pensamiento, tool calls, diffs y checklists en la misma UI minimalista.
  * Traduce `session/request_permission` al modal/tarjeta inline de permisos de Seri y sincroniza el modo de sesión (`default` / `accept-edits` / `plan`).
  * **Límite explícito:** Los Checkpoints BLAKE3/Write Ledger de Seri no interceptan escrituras internas del binario `agy`; para ediciones seguras con rollback garantizado en sesiones ACP se recomienda habilitar **Worktree Isolation** (Fase 8).

---

## 4. Contrato Técnico y Mapeo ACP ↔ Seri

### 4.1 Ciclo de vida del subproceso (`AcpRuntimeManager`)

* **Arranque perezoso (Lazy Spawn):** Cero subprocesos `agy acp` al iniciar Seri Desktop (0 MB RAM / 0 % CPU en reposo). El proceso se inicia recién al abrir o enviar un turno en una sesión ACP o al consultar salud/modelos desde Settings.
* **Reaper por inactividad:** Si no hay turnos activos ni sesiones ACP abiertas durante `10 min`, el proceso se cierra limpiamente (`SIGTERM` / Windows Job Object) y se re-adjunta/recrea bajo demanda.
* **Desconexión / Crash Recovery:** Si `agy acp` termina inesperadamente durante un turno, se marca `agent_state = 'error'`, se emite `TurnEvent::Error` con diagnóstico de `stderr` redactado y se permite reintentar sin reiniciar la app.

### 4.2 Mapeo de Protocolo JSON-RPC 2.0

| Método / Evento ACP | Dirección | Mapeo en Seri Desktop |
| --- | --- | --- |
| `initialize` | Client → Agent | Envía `clientInfo: { name: "seri-desk", version }` y capabilities de cliente. Lee `agentCapabilities` y métodos de auth soportados. |
| `authenticate` | Client → Agent | Dispara flujo oficial de login si el runtime reporta no autenticado (o guía a `agy acp --login` si requiere terminal). |
| `session/new` | Client → Agent | Envía `cwd` (root primario del Proyecto o `worktree_path` de Fase 8) y lista opcional de `mcpServers` aprobados. Persiste `acp_session_id` en SQLite. |
| `session/set_model` / `session/set_config_option` | Client → Agent | Aplica el modelo/effort elegido por el usuario en el `ModelSwitcher` dentro de la sesión ACP. |
| `session/set_mode` | Client → Agent | Mapea `plan_mode` → `"plan"`, permiso `auto` → `"accept-edits"`, permiso `ask` → `"default"`. |
| `session/prompt` | Client → Agent | Envía el mensaje del usuario (o bloque `<session_mail>` de Fase 8) como content blocks y espera `stopReason`. |
| `session/cancel` | Client → Agent | Disparado por `CancellationToken` de la sesión cuando el usuario presiona Stop/Escape. |
| `session/update` (`agent_message_chunk`) | Agent → Client | Emite `TurnEvent::TextDelta` y acumula texto para persistencia en `messages` (SQLite + FTS5). |
| `session/update` (`agent_thought_chunk`) | Agent → Client | Emite `TurnEvent::ReasoningDelta`. |
| `session/update` (`tool_call` / `tool_call_update`) | Agent → Client | Emite `TurnEvent::ToolStart` / `TurnEvent::ToolResult` para el bloque colapsable `Worked for Ns`. |
| `session/update` (`plan`) | Agent → Client | Emite `TurnEvent::TodoUpdated`. |
| `session/request_permission` | Agent → Client | Cambia `agent_state = 'waiting-human'`, estaciona en `InterruptGate` con las opciones declaradas por ACP (`allow_once`, `allow_always`, `reject_*`) y responde el JSON-RPC request con la elección humana. |

### 4.3 Esquema SQLite (Migración v11)

Extensión mínima y aditiva en `sessions`:

```sql
ALTER TABLE sessions ADD COLUMN runtime_kind TEXT NOT NULL DEFAULT 'native'; -- native | acp
ALTER TABLE sessions ADD COLUMN acp_agent_id TEXT;                           -- ej. 'antigravity'
ALTER TABLE sessions ADD COLUMN acp_session_id TEXT;                         -- sessionId remoto devuelto por session/new
```

* Los mensajes finales (usuario + respuesta del asistente + resúmenes de tool calls) se persisten igual en `messages` (redactados con `redact_text`) para mantener historial unificado, búsqueda **FTS5**, exportación Markdown y `read_session_summary` entre sesiones.

---

## 5. Plan de PRs Atómicos (Fase 9)

### PR 1 — `feat/acp-stdio-client` (Transporte y Protocolo ACP)
* Nuevo módulo `seri-core/src/acp.rs` (o crate dedicado `seri-acp` si supera ~1,200 LOC):
  * Cliente JSON-RPC 2.0 bidireccional sobre `tokio::process::Child` (`stdin`/`stdout` newline-delimited, `stderr` acotado y redactado).
  * Manejo concurrente de requests salientes (Client → Agent), notificaciones entrantes (`session/update`) y requests entrantes (Agent → Client `session/request_permission`) sin deadlocks.
  * Terminación garantizada del árbol de procesos al cancelar o cerrar (reutilizando primitiva de process-tree cleanup).
  * Tests de integración con un servidor ACP mock determinístico en Rust (probando `initialize`, `session/new`, `session/prompt`, streaming de chunks, `session/request_permission` approve/reject y `session/cancel`).

### PR 2 — `feat/antigravity-acp-runtime` (Integración Backend + Detección `agy`)
* Migración SQLite v11 (`runtime_kind`, `acp_agent_id`, `acp_session_id`).
* `AcpRuntimeManager` en `AppState` (arranque perezoso, reaper por inactividad de 10 min, detección de `agy` en `PATH` o ruta configurada por usuario, chequeo `agy --version`).
* Bridge de ejecución en `src-tauri/src/chat/acp.rs` invocado desde `execute_session_turn_impl` cuando `runtime_kind == Acp` (o cuando el usuario selecciona un modelo del runtime `antigravity-acp`):
  * Traduce `session/update` → `TurnEvent` y `session/request_permission` → `InterruptGate`.
  * Respeta `worktree_path` como `cwd` y funciona con `SessionCoordinator` / `session_mailbox`.
* Comandos IPC tipados (`get_acp_runtime_status`, `refresh_acp_models`, `start_acp_login`, `set_acp_binary_path`) + actualización de `Diagnostics` (chequeo de salud de `agy` sin bloquear inicio).

### PR 3 — `feat/antigravity-acp-ui` (UI Minimalista en Settings y Selector)
* En **Settings → Subscriptions**: tarjeta minimalista **Google Antigravity (ACP)** (junto a ChatGPT y Grok):
  * Muestra estado detectado (`agy` instalado/versión, autenticado/sin login, ruta personalizada opcional).
  * Botón directo para iniciar sesión vía flujo oficial de Antigravity (o instrucciones breves para instalar `agy` si no está presente).
  * Aviso claro y transparente: *"Usa el runtime oficial `agy acp` con tus límites de Google AI Ultra / Antigravity (sin extraer tokens)."*
* En `ModelSwitcher` y modal de nueva sesión de agente:
  * Agrupa modelos anunciados por `agy acp` con el badge/logo de **Antigravity (ACP)** claramente diferenciado de API keys de Gemini/OpenRouter.
  * Badge sutil `ACP` en sesiones activas respaldadas por Antigravity y sugerencia de Worktree Isolation al editar código.

---

## 6. Criterio de Done (End-of-Phase)

* **Checks obligatorios:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* **Invariantes de performance preservados:**
  * Arranque en frío de Seri Desktop sin lanzar `agy acp` (0 subprocesos ACP si no se usa).
  * Bundle inicial JS `< 450 kB` raw.
* **Verificación en app desktop real (`verify-seri` con `SERI_DATA_DIR` aislado):**
  * Con `agy` instalado y autenticado: Settings detecta `agy`, lista los modelos permitidos por el plan, crea una sesión Antigravity (ACP), streamea respuesta + thinking + tool calls, resuelve un `session/request_permission` desde la UI de Seri y cancela limpiamente con Stop.
  * Sin `agy` instalado o sin sesión: falla cerrado con guía clara y cero fallback silencioso a API keys.
  * Con Fase 8 activa: una sesión Antigravity (ACP) corriendo en un `git worktree` recibe un mensaje de una sesión nativa (ej. Grok/OpenRouter) por mailbox, ejecuta su tarea y responde sin bloquear el UI.
