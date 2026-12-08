# Fase 2 — Providers, Subscriptions & Local Models

**Objetivo:** Construir `seri-providers` como una capa unificada, extensible y sin código duplicado capaz de hablar con **API keys (BYOK)**, **agregadores** (OpenRouter, Vercel AI Gateway), **suscripciones de consumo** (Grok, ChatGPT/Codex) y **modelos locales** (Ollama, LM Studio, llama.cpp, endpoints OpenAI-compatible).

---

## 1. Arquitectura de `ProviderRegistry` (Cero `switch` Duplicados)

En lugar de repartir definiciones por 7 archivos, cada proveedor se registra una sola vez en `ProviderRegistry` mediante un descriptor y trait único:

```rust
pub enum CredentialKind { ApiKey, Subscription, Local }

pub enum ProviderKind { NativeCloud, Aggregator, LocalRuntime }

pub struct ProviderCapabilities {
    pub requires_streaming: bool,
    pub supports_max_output_tokens: bool,
    pub supports_temperature: bool,
    pub supports_seed: bool,
    pub supports_vision: bool,
    pub supports_tool_calling: bool,
    pub reasoning_wire_format: ReasoningWireFormat,
    pub needs_refusal_recovery: bool,
    pub supports_prompt_cache_pinning: bool,
}
```

* Toda diferencia de protocolo (por ej. ChatGPT/Codex requiere `store: false`, streaming en compactación y omitir `max_output_tokens`) se declara en `ProviderCapabilities` — **jamás** como `if provider == "openai" && cred == "subscription"` dentro del loop.
* **Adaptadores de protocolo HTTP/SSE (solo 4 clientes base reales):**
  1. `OpenAiResponsesAdapter` (OpenAI BYOK, ChatGPT/Codex sub, xAI Grok sub)
  2. `OpenAiChatCompatAdapter` (xAI BYOK, Groq, OpenRouter, Vercel AI Gateway, **Ollama / LM Studio / llama.cpp / custom local**)
  3. `AnthropicMessagesAdapter` (Anthropic)
  4. `GoogleGeminiAdapter` (Google Generative AI)

---

## 2. Proveedores BYOK y Agregadores

* **Proveedores soportados de fábrica:**
  * Nativos: `anthropic`, `openai`, `google`, `xai`, `groq`.
  * Agregadores pares (independientes entre sí): `openrouter`, `vercel` (Vercel AI Gateway).
* **OpenRouter:** header/body con `session_id` (routing sticky para prompt cache) u orden explícito de upstream provider (`provider.order` sin fallback), más lectura de costo real en respuesta y manejo de error `402` `"can only afford <N>"` para reintentar una vez reduciendo `max_output_tokens`.
* **Validación live de API key:** probe mínimo de 1 token con timeout de 10s contra un modelo económico del provider. `401`/`403` bloquean el guardado; errores de red/rate-limit permiten guardar con warning explícito.
* **Almacenamiento:** todas las keys van a `seri-storage::secrets` (OS Keychain) y la UI muestra solo máscara (`abcd...wxyz`).

---

## 3. Suscripciones de Consumo (Grok y ChatGPT/Codex)

### `OAuthSessionManager` Único
Reemplaza las 4 implementaciones duplicadas de `seri-agent`:
* **Single-flight refresh** por proveedor (`tokio::sync::Mutex`/broadcast watch): si 3 subagentes reciben `401` simultáneamente, se ejecuta **un solo refresh** y todos reutilizan el nuevo token.
* **Cancelable:** cada request hace `tokio::select!` entre el refresh compartido y su propio `CancellationToken`, sin cancelar el refresh para requests hermanos.
* **Invariante anti-cobro:** si una suscripción está conectada, `resolve_route` fija la credencial a `Subscription`. Si la suscripción devuelve `401`/`403`/`tier-denied`/`reconnect-required`, falla con error claro y **nunca** hace fallback a una API key paga del mismo vendor. La UI marca la API key sombreada como *"No usada (cubierta por suscripción)"*.

### Grok Subscription (xAI)
* **OIDC Device Authorization Grant (RFC 8628)** contra `https://auth.x.ai/.well-known/openid-configuration` con **same-origin pinning** estricto en los endpoints descubiertos.
* Abre navegador vía `tauri-plugin-opener`, muestra código de dispositivo en UI y hace polling respetando `authorization_pending` / `slow_down` / `expired_token` / `access_denied` / `403 tier-denied`.
* Usa `OpenAiResponsesAdapter` hacia `https://cli-chat-proxy.grok.com/v1` con headers requeridos y overlay de catálogo desde `/models`.
* Client ID, issuer, proxy URL y client version son **configurables en Settings avanzados** (sin recompilar) e incluyen el aviso honesto de cliente OAuth prestado.

### ChatGPT / Codex Subscription (OpenAI)
* **OAuth 2.0 Authorization Code + PKCE S256** con servidor loopback nativo en Rust (`tokio::net::TcpListener` en `127.0.0.1`, puertos `[1455, 1457]` + fallback efímero, verificación estricta de `state`, timeout 5m, HTML limpio de confirmación).
* Extrae `chatgpt_account_id` del JWT. Puede importar opcionalmente `~/.codex/auth.json` si el usuario lo elige; desconectar en Seri usa un flag local sin borrar `~/.codex/auth.json` (coexistencia no destructiva).
* Usa `OpenAiResponsesAdapter` hacia `https://chatgpt.com/backend-api/codex` con `store: false`, `include: ["reasoning.encrypted_content"]`, refresh por HTTP directo y listado paginado de `/models` (sin legacy `codex app-server` stdio).

---

## 4. Integración First-Class de Modelos Locales

Soporte nativo pensado para probar y alternar modelos locales con la misma fluidez que modelos cloud:

* **Presets integrados + Custom:**
  * **Ollama** (`http://127.0.0.1:11434`) — discovery vía `/api/tags` + `/api/show` (para leer ventana de contexto, familia y capacidades) e inferencia vía `/v1/chat/completions`.
  * **LM Studio** (`http://127.0.0.1:1234/v1`) — discovery vía `/v1/models`.
  * **llama.cpp server** (`http://127.0.0.1:8080/v1`) — discovery vía `/v1/models` + `/props`.
  * **Custom OpenAI-Compatible** — cualquier `base_url` + API key opcional (vLLM, LocalAI, MLX server, servidor en LAN).
* **Detección de estado y Metadata Override:**
  * Health-check liviano (timeout 1.5s) para mostrar estado `Online / Offline` sin bloquear el arranque.
  * Permite editar por modelo local: `context_window`, `max_output_tokens`, `supports_tool_calling`, `supports_vision` y `reasoning_wire_format` (crítico porque muchos servidores locales omiten o reportan mal estos campos).
* **Costo y privacidad:** siempre etiquetados como `Local · $0` y excluidos de cualquier reroute hacia providers cloud (un modelo local nunca hace fallback silencioso a la nube).

---

## 5. Catálogo, Routing Canónico, Resiliencia y Costo

* **Catálogo unificado y cacheado:**
  * Fetch en background de `https://models.dev/api.json` (timeout 10s, ETag/TTL 24h) persistido en SQLite + snapshot mínimo embebido para primer arranque offline.
  * Overlay dinámico de modelos de suscripciones (Grok / ChatGPT) y modelos locales descubiertos.
* **Routing canónico (`resolve_route`):**
  * Normaliza `vendor/slug` (`x-ai` → `xai`, `[._]` → `-`) para agrupar el mismo modelo across providers.
  * Prioridad de ruta automática: credencial explícita solicitada → nativo configurado (suscripción > key) → agregador configurado (`openrouter` / `vercel`). Nunca cruza la barrera `Local ↔ Cloud` ni `Subscription → Paid Key`.
* **Stall Deadlines (`stall_deadlines`):**
  * `first_byte_timeout` (default 300s, configurable; reintenta 1 vez antes de fallar).
  * `idle_timeout` (default 300s) medido solo mientras el consumidor hace `poll_next`, ignorando pulsos vacíos/keep-alive (`hold`).
* **Refusal Recovery (`refusal_recovery`):**
  * Inspector paralelo sobre el stream SSE de Responses API que captura eventos `response.refusal.*` / `output_item.done` y emite `DoneReason::ModelRefusal` sin corromper el parseo principal.
* **Reasoning & Effort:**
  * Mapeo unificado (`off | low | medium | high | max`) traducido al wire format del provider (Anthropic `thinking.budget_tokens`, Google `thinkingConfig`, OpenAI/Groq/xAI `reasoning_effort`, OpenRouter `reasoning`, Vercel `gateway`). Niveles no soportados por el modelo se omiten limpiamente.
* **Cost Accounting cache-aware:**
  * `CostReport { amount_usd: Option<f64>, status: Actual | Estimated | Included | Local | Unknown }`.
  * Resta `cache_read_tokens` y `cache_write_tokens` de `input_tokens` antes de multiplicar por tarifa base; nunca reporta `$0` cuando falta tarifa (`Unknown`).

---

## 6. UI de Settings (Secciones de Fase 2)

Dentro del **Settings Modal** minimalista:
* **Providers (API Keys):** lista limpia de los 7 providers, input seguro con botón Test & Save, estado conectado/sombreado por suscripción.
* **Subscriptions:** tarjetas para **Grok** (Device Flow con código copiable) y **ChatGPT** (OAuth en navegador), botón Conectar/Desconectar y toggle de configuración avanzada (client ID / proxy URL).
* **Local Models:** presets 1-clic (Ollama, LM Studio, llama.cpp) + botón `+ Endpoint Custom`, botón Refresh Discovery, indicador Online/Offline y editor inline de overrides (contexto/tools/visión).

---

## Criterio de Done (Fase 2)

- [ ] Streaming real verificado contra al menos 1 provider BYOK (ej. OpenRouter o Vercel Gateway), 1 suscripción (Grok o ChatGPT) y 1 runtime local (Ollama/LM Studio/OpenAI-compat).
- [ ] Tests de integración con mock HTTP server para: `OAuthSessionManager` single-flight refresh + abort, invariante de cero fallback suscripción → API key, `stall_deadlines` (first-byte + idle), `refusal_recovery`, routing canónico y cálculo de costo cache-aware.
- [ ] Catálogo persistido en SQLite funcionando offline y con discovery local sin bloquear la UI.
