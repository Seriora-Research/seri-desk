# Fase 8 — Multi-Session Agents, Reactive Mailbox, Worktrees & Performance Architecture

Evolución de Seri Desktop de subagentes efímeros padre→hijo a un sistema **multi-agente de sesiones aisladas persistentes** con **mailbox reactivo en SQLite**, **aislamiento opcional por `git worktree`**, y **endurecimiento explícito de performance en Rust + WebView2** para escalar features sin perder velocidad ni fluidez.

---

## 1. Decisión de Arquitectura (Por qué Sesiones Aisladas + Mailbox)

No se implementan chats grupales de hilo compartido (estilo AutoGen/GrokBot GroupChat). Toda coordinación multi-agente usa **sesiones independientes persistentes** conectadas por un **mailbox asíncrono en SQLite + wakeup reactivo en Rust**:

* **Contexto limpio y prompt cache intacto:** cada agente vive en su propia sesión con su `system_prompt`, proveedor, modelo y cuenta/subscripción independiente (p. ej. *ChatGPT sub #1* investigando, *Grok sub #1* implementando, *GPT-6.2 OpenRouter* auditando, *Ollama local* resumiendo).
* **Costo $0 en reposo:** una sesión inactiva no ocupa memoria ni consume tokens; solo despierta cuando recibe un mensaje del usuario o de su buzón.
* **Cero cámara de eco:** al no compartir el transcript crudo, un agente revisor audita resultados en frío en vez de capitular ante el agente escritor.
* **Multipropósito:** funciona igual para tareas personales/investigación (sin repo) y para desarrollo paralelo en código (con `git worktree` opcional).

---

## 2. Arquitectura de Performance y Presupuestos de Latencia (Obligatorio desde Fase 8)

Agregar concurrencia multi-sesión exige eliminar cuellos de botella estructurales **antes** de subir la carga. Esta fase fija presupuestos medibles y refactorings obligatorios:

### 2.1 Presupuestos objetivo (Desktop Windows / macOS / Linux)

| Métrica | Presupuesto | Cómo se garantiza |
| --- | --- | --- |
| Resolución de ruta por turno (`resolve_turn_target`) | `< 1 ms` (antes: `40–120 ms`) | Caché en memoria `Arc<EnrichedCatalogSnapshot>` en `AppState`; cero re-parseo de `models.dev` (6.8 MB) por turno. |
| CPU en reposo (N sesiones dormidas) | `~0%` | Cero polling loops; wakeup reactivo vía `tokio::sync::Notify` + eventos Tauri push. |
| Lecturas SQLite concurrentes durante escrituras | Lock-free bajo WAL | Separación de 1 writer serializado + pool acotado de lectores read-only (`query_only=ON`, `mmap_size=64MiB`, `cache_size=-16MiB`, `temp_store=MEMORY`). |
| Fluidez UI con 3 sesiones streameando en paralelo | `60 fps` al escribir | Selectores Zustand aislados por `sessionId` (el composer y el chat activo nunca re-renderizan por deltas de sesiones en background) + batching `rAF`. |
| Bundle inicial JS (`dist/assets/index-*.js`) | `< 450 kB` raw (antes: `~857 kB`) | `React.lazy` para `SettingsModal`, `EvolveModal`, `CommandPalette` y syntax highlighter + `manualChunks` en Vite. |
| RAM por sesión dormida | `0 B` de mensajes en RAM | Solo la sesión activa (y las que están en turno activo) cargan mensajes; al dormir se libera el buffer y queda solo en SQLite. |

### 2.2 Optimizaciones concretas incluidas en PR 1 (Prerrequisito)

1. **Caché autoritativo de catálogo (`CatalogMemoryCache` en `AppState`):**
   * Guarda `Arc<Vec<CatalogModel>>` ya enriquecido (`context_tiers`, `speed_tiers`, `model_tier` con cross-ref `models.dev`).
   * Se invalida únicamente en `refresh_catalog`, actualización de overlays OAuth o cambio de endpoints locales.
   * `find_enriched_catalog_model_in_db` y `list_catalog_models` leen del `Arc` sin tocar ni parsear SQLite en cada turno.
2. **SQLite WAL Reader/Writer Split en `seri-storage::db`:**
   * `Database` mantiene 1 `Mutex<Connection>` para escrituras + 2–4 conexiones `SQLITE_OPEN_READ_ONLY` en `Mutex<Vec<Connection>>` (o pool liviano sin dependencias pesadas) para lecturas concurrentes (`list_sessions`, `list_messages`, `read_mailbox`, `search_messages`).
   * Pragmas al abrir: `journal_mode=WAL`, `synchronous=NORMAL`, `temp_store=MEMORY`, `mmap_size=67108864`, `cache_size=-16000`.
   * Consultas pesadas (`search_messages`, `git worktree`, compactación) fuera del runtime async vía `tokio::task::spawn_blocking`.
3. **Code-splitting del frontend (`vite.config.ts` + `App.tsx`):**
   * Carga diferida (`React.lazy` + `<Suspense>`) de `SettingsModal`, `EvolveModal` y `CommandPalette`.
   * Separación del chunk de Markdown/highlight (`shiki`/`highlight`/`react-markdown`) del shell inicial.
4. **Semáforo de concurrencia acotada (`MAX_CONCURRENT_AGENT_TURNS = 4`):**
   * Limita turnos simultáneos activos en `SessionCoordinator` para proteger RAM, red y rate limits de proveedores/subs.

---

## 3. Modelo de Datos y Migración SQLite v10 (`seri-storage`)

### 3.1 Extensión de `sessions`

Columnas nuevas (compatibles con sesiones existentes vía `DEFAULT`):

```sql
ALTER TABLE sessions ADD COLUMN agent_name TEXT;
ALTER TABLE sessions ADD COLUMN system_prompt_override TEXT;
ALTER TABLE sessions ADD COLUMN credential_id TEXT;
ALTER TABLE sessions ADD COLUMN workspace_mode TEXT NOT NULL DEFAULT 'inherit'
    CHECK (workspace_mode IN ('inherit', 'worktree'));
ALTER TABLE sessions ADD COLUMN worktree_path TEXT;
ALTER TABLE sessions ADD COLUMN worktree_branch TEXT;
ALTER TABLE sessions ADD COLUMN agent_state TEXT NOT NULL DEFAULT 'idle'
    CHECK (agent_state IN ('idle', 'working', 'waiting-human', 'error'));
```

* **`agent_name`**: handle corto único por proyecto (ej. `researcher`, `reviewer`, `backend`) para direccionar mensajes por nombre o `session_id`.
* **`system_prompt_override`**: rol/instrucciones persistentes de esa sesión; se inyecta en el tier congelado de sesión (`session_context`) preservando el prompt cache prefix.
* **`credential_id`**: fija explícitamente qué subscripción o API key usa esa sesión (ej. *ChatGPT #1* vs *Grok #2* vs *OpenRouter*).
* **`workspace_mode`**: `'inherit'` (default, comparte roots del proyecto) o `'worktree'` (carpeta/branch aislado).

### 3.2 Tabla `session_mailbox`

```sql
CREATE TABLE IF NOT EXISTS session_mailbox (
    id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    from_session_id TEXT REFERENCES sessions(id) ON DELETE SET NULL,
    to_session_id TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('task', 'reply', 'note', 'handoff')),
    hop_depth INTEGER NOT NULL DEFAULT 0,
    correlation_id TEXT,
    body TEXT NOT NULL,
    context_refs_json TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL DEFAULT 'unread'
        CHECK (status IN ('unread', 'delivered', 'processed', 'dropped')),
    created_at_ms INTEGER NOT NULL,
    delivered_at_ms INTEGER,
    processed_at_ms INTEGER
);

CREATE INDEX IF NOT EXISTS idx_mailbox_target_status
    ON session_mailbox(to_session_id, status, created_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_mailbox_project_recent
    ON session_mailbox(project_id, created_at_ms DESC);
```

* Todo `body` pasa por `redact_text` antes de persistirse en SQLite (invariante de seguridad).
* `context_refs_json` guarda referencias acotadas (rutas de archivos, rangos de líneas, IDs de artifacts/checkpoints), nunca dumps enteros de transcripts.

---

## 4. `SessionCoordinator` y Mailbox Reactivo (`seri-core`)

Una única primitiva en `seri-core/src/coordinator.rs` gobierna todo el ciclo de vida multi-sesión (sin duplicar lógica en `chat/` ni en el frontend):

* **Estado en memoria mínimo:**
  * `wakeups: Mutex<HashMap<String, Arc<Notify>>>` — señal reactiva por sesión (se limpia cuando no hay tareas esperando).
  * `turn_semaphore: Arc<Semaphore>` — tope global de turnos concurrentes (`4` por defecto, configurable en Settings).
  * `active_hops: Mutex<HashMap<String, u32>>` — contador de rebotes automáticos por `correlation_id`.
* **Flujo de entrega reactiva (cero polling):**
  1. Un agente (o el usuario) invoca `send_session_message(to, body, wake: bool)`.
  2. Rust valida guardrails (mismo proyecto, `hop_depth < MAX_AGENT_HOPS`, presupuesto disponible, redacción de secretos + `injectionScan` en mensajes entre sesiones) e inserta en `session_mailbox`.
  3. Emite un evento Tauri ligero `mailbox-updated { projectId, toSessionId, unreadCount }` (sin payload pesado).
  4. Si `wake == true`, despierta inmediatamente a la sesión destino (adquiriendo `turn_semaphore` y el lock de `SessionTurnRegistry` de esa sesión), inyectando solo los mensajes `unread` como bloque estructurado `<session_mail from="...">...</session_mail>` y marcándolos `delivered` → `processed` al finalizar el turno.
  5. Si la sesión destino ya está trabajando, el mensaje queda `unread` en SQLite y se drena automáticamente al cerrar el turno actual (sin perder ni reordenar mensajes).

---

## 5. Tools Nativas de Coordinación Inter-Sesión

Expuestas al agente solo en modo interactivo (nunca en schedules read-only ni en subagentes efímeros de nivel 2):

| Tool | Read-only | Contrato |
| --- | --- | --- |
| `spawn_agent_session` | No | Crea una sesión persistente en el proyecto actual con `agent_name`, `system_prompt`, ruta opcional (`provider_id`, `model_id`, `credential_kind`, `credential_id`), `workspace_mode` (`inherit` \| `worktree`) y tarea inicial opcional. Devuelve `{ sessionId, agentName, worktreePath }`. |
| `send_session_message` | No | Envía un mensaje acotado (`<= 8,000 chars`) + `context_refs` opcionales a otra sesión del mismo proyecto (`target`: `session_id` o `agent_name`), con `wake: bool` (default `true`). |
| `list_project_sessions` | Sí | Lista las sesiones del proyecto con `{ sessionId, agentName, title, modelId, agentState, unreadMailCount, worktreeBranch, updatedAtMs }`. |
| `read_session_summary` | Sí | Devuelve el estado, último mensaje final del asistente y resumen compacto (o último recap) de otra sesión sin volcar tool calls intermedios ni inflar el contexto. |

### Guardrails Anti-Caos y Seguridad (No Negociables)

1. **Tope duro de rebotes (`MAX_AGENT_HOPS = 4`):** si una cadena de mensajes entre agentes (`correlation_id`) alcanza 4 saltos sin intervención humana, el mensaje se guarda con `status = 'unread'` pero `wake` se fuerza a `false` y se notifica al usuario (*"Agent handoff paused after 4 hops — review to continue"*).
2. **Tope de sesiones hijas creadas por turno (`MAX_SPAWNS_PER_TURN = 3`) y por proyecto (`MAX_ACTIVE_AGENT_SESSIONS = 12`):** evita spawn storms.
3. **Aislamiento de permisos intacto:** un agente **nunca** puede aprobar el `PermissionGate` de otro agente. Si una sesión en background requiere permiso (`ask` mode) o una acción riesgosa, pasa a `agent_state = 'waiting-human'`, estaciona su `InterruptGate`, y enciende un indicador discreto en el sidebar/notificación OS para que el humano apruebe o deniegue.
4. **Cero escalación de credenciales:** un agente solo puede elegir cuentas/subs ya conectadas por el usuario; nunca falla en silencio de una sub a una API key paga.
5. **Aislamiento de proyecto:** una sesión del proyecto A nunca puede enviar mensajes ni leer sesiones del proyecto B.

---

## 6. Aislamiento Opcional por `git worktree` (Fail-Closed)

Para evitar que dos sesiones editen los mismos archivos en paralelo dentro de un repositorio Git:

* **Opt-in explícito:** `workspace_mode = 'worktree'` solo se activa cuando el usuario o `spawn_agent_session` lo solicita (proyectos sin Git o sesiones de investigación/lectura usan `'inherit'`).
* **Ubicación aislada y limpia:** los worktrees viven bajo `<SERI_DATA_DIR>/worktrees/<project_id>/<session_id>` en rama `seri/session-<short_id>` (nunca contaminan el árbol del repo con carpetas sueltas).
* **Fail-closed obligatorio:** si el proyecto no es un repo Git válido, tiene un bloqueo corrupto o `git worktree add` falla por cualquier motivo, **aborta la creación con error explícito** — jamás cae silenciosamente a editar el repo principal.
* **Limpieza determinística (sin ghost worktrees):**
  * Al archivar/borrar la sesión o elegir **Discard Worktree** en la UI, Rust ejecuta `git worktree remove --force <path>` + `git worktree prune` y borra la rama temporal si no tiene cambios preservados.
  * Al arrancar la app (`Diagnostics` / startup GC), detecta y reporta worktrees huérfanos para limpieza en 1 click.
* **Advertencia de recursos compartidos:** la UI y el system prompt de una sesión en worktree informan que el código está aislado en `<worktree_path>`, pero puertos locales y bases de datos externas siguen siendo compartidos por el OS.
* **Integración humana:** panel minimalista de estado de worktree en el header de la sesión (`branch`, `+X -Y` archivos modificados, botón **Apply / Merge to base** con preview de diff o **Discard**).

---

## 7. Diseño de UI Minimalista (Estética Seri / Antigravity)

Sin recargar la interfaz ni agregar "pantallas de administración" innecesarias:

1. **Sidebar de sesiones (ya existente, enriquecido sin ruido):**
   * Badge discreto de estado por sesión: spinner sutil (`working`), punto ámbar (`waiting-human` — necesita tu aprobación), contador tenue de mensajes sin leer en mailbox (`2`).
   * Etiqueta mínima de `@agentName` y rama `worktree` cuando aplica.
2. **Hilo de conversación:**
   * Los mensajes recibidos desde otra sesión se muestran como un bloque colapsable minimalista sin bordes pesados (`From @researcher · 2m ago`, click para expandir).
   * En el composer: soporte para **`@agentName`** (autocompletado liviano similar al `/` menu) o acción rápida **"Send context to session…"** en el menú de un mensaje para enviar un resumen/fragmento a otro chat con un click.
3. **Vista paralela opcional (Split View de 2 sesiones):**
   * Botón sutil en el header para fijar una segunda sesión al lado (ej. ver al coordinador a la izquierda y al worker/revisor a la derecha en tiempo real) sin obligar a usar tabs complejos.
4. **Cero degradación de render:**
   * Los eventos `TurnEvent` de sesiones en background actualizan solo un mapa ligero de estado (`agentState`, `unreadCount`, `lastActivityMs`) y su buffer aislado por `sessionId`; el árbol DOM de la sesión visible no se entera ni re-renderiza.

---

## 8. Plan de PRs Atómicas

### PR 1 — `perf/catalog-cache-sqlite-readers-lazy-ui` (Base de Performance)
* `CatalogMemoryCache` (`Arc<Vec<CatalogModel>>`) en `AppState` con invalidación explícita.
* Pool de lectores read-only SQLite WAL + pragmas de memoria (`mmap_size`, `cache_size`, `temp_store`) en `seri-storage/src/db/`.
* Code-splitting del frontend (`React.lazy` para `SettingsModal`, `EvolveModal`, `CommandPalette` + `manualChunks` en `vite.config.ts`).
* Micro-benchmarks / tests de latencia en Rust verificando `< 1 ms` en lookup de catálogo cacheado y lecturas concurrentes sin bloqueo.

### PR 2 — `feat/session-mailbox-coordinator` (Core Multi-Sesión)
* Migración SQLite v10 (`sessions` extendido + `session_mailbox` con redacción automática).
* `SessionCoordinator` en `seri-core/src/coordinator.rs` con wakeup reactivo (`Notify`), `MAX_CONCURRENT_AGENT_TURNS`, `MAX_AGENT_HOPS`, `MAX_SPAWNS_PER_TURN` y `injectionScan` inter-sesión.
* 4 tools nativas (`spawn_agent_session`, `send_session_message`, `list_project_sessions`, `read_session_summary`) cableadas en `chat/router.rs`.
* Comandos IPC + regeneración de `src/bindings/tauri.ts`.

### PR 3 — `feat/session-git-worktrees` (Aislamiento Fail-Closed)
* Módulo `seri-tools/src/worktree.rs`: creación fail-closed (`git worktree add`), diff summary, merge/apply controlado y limpieza garantizada (`git worktree remove` + `prune`) + chequeo de huérfanos en `Diagnostics`.
* Cableado de `workspace_mode = 'worktree'` en `spawn_agent_session`, creación de sesiones y `chat/mod.rs` (inyectando `worktree_path` como root efectivo y `Write Ledger` acotado al worktree).

### PR 4 — `feat/multi-session-ui-and-split-view` (UI Minimalista)
* Indicadores de estado en Sidebar (`working`, `waiting-human`, unread mailbox), bloques colapsables de correo inter-sesión en `MessageBubble`, acción rápida de envío de contexto / creación de sesión con rol+modelo+worktree, barra mínima de worktree en `ChatHeader` y Split View opcional de 2 sesiones con selectores Zustand aislados.

---

## 9. Criterio de Done (End-of-Phase)

* **Checks obligatorios:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `pnpm typecheck`, `pnpm lint`, `pnpm test`, `pnpm build`.
* **Verificación de performance:**
  * Bundle inicial JS `< 450 kB` raw verificado en output de `pnpm build`.
  * Test Rust confirmando resolución de catálogo `< 1 ms` y lecturas concurrentes bajo escritura activa.
* **Verificación en app desktop real (`verify-seri` con `SERI_DATA_DIR` aislado):**
  * Sesión A crea Sesión B con otro modelo/rol (`spawn_agent_session`), le envía una tarea (`send_session_message`), Sesión B se despierta reactivamente y responde al buzón de A.
  * Sesión en modo `ask` en background cambia a `waiting-human`, aparece indicador en sidebar y se resuelve desde la UI sin bloquear otras sesiones.
  * Sesión en modo `worktree` edita sin tocar el repo base y limpia el worktree cleanly en `Discard` (0 ghost worktrees).
