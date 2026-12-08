# Fase 3 — Agent Loop & Minimalist Chat UI

**Objetivo:** Construir el motor de turnos del agente en Rust (`seri-core`), la compactación inteligente de contexto y la interfaz principal de chat oscura minimalista (Vercel / Grok / Antigravity). Al cerrar esta fase ya tenés un producto usable para probar, alternar y comparar API keys, suscripciones y modelos locales en conversaciones reales.

---

## 1. Motor del Agent Loop (`seri-core::loop_engine`)

* **Motor puro basado en eventos:** `run_turn(ctx, channel, cancel_token)` no conoce la UI ni escribe en stdout. Emite un enum tipado `TurnEvent` por **`tauri::ipc::Channel<TurnEvent>`** (sin SSE local ni HTTP loopback).
* **Variantes de `TurnEvent`:**
  * `TextDelta`, `ReasoningDelta` (ephemeral, nunca persistido como texto final si el modelo solo lo emite como pensamiento)
  * `ToolCall`, `ToolResult`, `PermissionDenied`
  * `InterruptRequested`, `InterruptResolved` (cableado completo en Fases 4 y 5)
  * `Compacted`, `CompactionHeld`, `MessageTrimmed`
  * `Usage` (tokens de entrada/salida/cache + `CostReport` + `served_provider`)
  * `Retry`, `Warning`
  * `Done { reason: NoToolCall | MaxIterations | Aborted | TimedOut | RepeatedDenials | DestructiveDenied | PlanSubmitted | ModelRefusal }`
  * `Error`
* **Ciclo por iteración (default `max_iterations = 500`, configurable):**
  1. **Self-healing al inicio:** `drop_incomplete_tool_calls` (descarta JSON truncado o no-objeto) y `close_unanswered_tool_calls` (inyecta `execution-denied` sintético si un crash dejó llamadas huérfanas).
  2. **Gestión de contexto:** `trim_oversized_messages` → chequeo de `CompactionHold` → compactación proactiva si supera umbral (`0.5` del input útil).
  3. **Streaming con recuperación:** quita imágenes si el modelo no soporta visión (emitiendo `Warning`), aplica reintento de OpenRouter `402` bajando `max_output_tokens`, y reintenta 1 vez tras compactación dura si el provider devuelve `context_overflow`.
  4. **Ejecución de tools (lista para Fase 4):** batching concurrente de llamadas consecutivas de solo lectura (`futures::future::join_all`) preservando el orden de resultados; flush síncrono antes de cualquier tool mutante, error o denegación.
  5. **Persistencia transaccional en Rust:** `messages` y `CompactCursor` se persisten en SQLite **antes** de emitir el evento terminal `Done` (jamás desde un `useEffect` de React).
* **Límites y cancelación:** cada turno tiene su propio `CancellationToken` + `MaxDuration` opcional (`TimedOut` vs `Aborted`). Múltiples sesiones en distintos proyectos pueden correr turnos en paralelo con serialización por sesión (`SessionActor` / cola por `session_id`).

---

## 2. Compactación No Destructiva y `CompactionHold`

Portado de `seri-agent` sin pérdida de rigor:
* **Archivo intacto + `CompactCursor`:** `messages` conserva todo el historial completo en SQLite para scroll, auditoría y FTS5. Al LLM se le envía solo `[recap_message, ...archive[compact_window_start..]]`.
* **Corte seguro (`find_safe_eviction_boundary`):** preserva al menos `20.000` tokens recientes y nunca separa un `assistant(tool_call)` de su `role: "tool"` adyacente.
* **Recap estructurado seguro:** resume con barrera anti-prompt-injection (`HISTORICAL_SOURCE_RULE`), elide strings > 2 KB en el input del sumarizador, valida schema JSON estricto `{ goal, progress, blockers, next_steps }` (hasta 2 intentos) y fija determinísticamente el listado de archivos leídos/modificados + último objetivo del usuario + todos abiertos.
* **`CompactionHold` anti-thrashing:** si tras compactar la ventana sigue >= 80% del umbral, pausa auto-compactación por 10 turnos (salvo crecimiento >= 50% o error real de overflow).
* **Compactación manual:** botón/acción rápida en la barra de sesión (`Compactar contexto` con instrucciones opcionales).

---

## 3. System Prompt en 3 Tiers (Cache-Friendly)

Construido en `seri-core::prompt` para maximizar hits de prompt caching:
1. **Stable Tier:** identidad, contratos de tools y reglas de comportamiento.
2. **Session Context Tier:** `AGENTS.md` del proyecto (búsqueda acotada al root del proyecto / `.git`, sin subir a `$HOME`), reglas `always` y catálogo de skills (se congela en sesión; solo se reconstruye si cambia efectivamente).
3. **Volatile Tier:** modelo activo, OS, memoria congelada de sesión y overlays de turno (Plan Mode / Ask User en Fase 5).

---

## 4. UI de Chat Oscura Minimalista (Vercel / Grok / Antigravity)

* **Store único sin doble reducer:** Zustand en `src/stores/` recibe eventos de `tauri::ipc::Channel`. Un buffer liviano fuera de React acumula `TextDelta` / `ReasoningDelta` y hace flush en `requestAnimationFrame` (~60 fps) o inmediatamente al recibir cualquier evento no-delta.
* **Layout limpio y enfocado:**
  * **Sidebar izquierda:** switcher de **Proyecto** (`General` / proyectos locales), botón `+ Nuevo chat`, búsqueda instantánea **FTS5** (`/` o input superior), lista de sesiones recientes con indicador sutil de turno activo.
  * **Header minimalista de sesión:** título editable, badge de contexto usado (% barra fina + botón compactar) y menú rápido (`Fork conversación`, `Exportar Markdown`, `Eliminar`).
  * **Canvas de conversación:** tipografía de alta legibilidad, bloques de código con syntax highlight + botón copiar, bloque colapsable de *Reasoning / Thinking* (muestra pensamiento en vivo sin ruido), metadatos discretos por turno (modelo usado, proveedor/ruta, tokens, latencia y costo: `$0.004`, `Included`, `Local`).
  * **Composer limpio:** textarea auto-expandible, adjunto de imágenes por drag-and-drop / paste (`seri-artifact://` preview, límite 4 MiB + magic-byte check), botón Stop inmediato y **selector inline compacto**:
    * **Model & Route Switcher:** busca entre todos los modelos configurados agrupados por **Suscripciones**, **Locales**, **BYOK** y **Agregadores**, mostrando badges claros (`Grok Sub`, `ChatGPT Sub`, `Ollama`, `OpenRouter`, `Vercel`) y permitiendo cambiar mid-session sin perder contexto.
    * **Effort Selector:** `Off / Low / Medium / High / Max` (solo niveles soportados por el modelo activo).
* **Experimentación de modelos (Fork & Re-run):**
  * Desde cualquier mensaje del usuario: **Re-run con otro modelo** o **Fork desde aquí** (crea una sesión hija en el mismo proyecto compartiendo historial hasta ese `seq` para comparar cómo responden distintos modelos/subs/locales al mismo prompt).

---

## Criterio de Done (Fase 3)

- [ ] Streaming fluido a 60 fps sin congelar la UI en respuestas largas ni con múltiples chats abiertos en paralelo.
- [ ] Cambio de modelo/credencial (BYOK ↔ Suscripción ↔ Local) mid-session y Fork desde cualquier mensaje verificados en vivo.
- [ ] Tests de integración en Rust para: self-healing de tool calls incompletos/sin respuesta, compactación no destructiva, `CompactionHold`, `trim_oversized_messages` y cancelación inmediata de turno.
- [ ] Adjunto de imágenes funcionando con `seri-artifact://` y degradación limpia (warning) al cambiar a un modelo sin visión.
