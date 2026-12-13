//! Provider registry, BYOK/OAuth adapters, local model discovery, and routing for Seri.

pub mod adapters;
pub mod capabilities;
pub mod catalog;
pub mod cost;
pub mod error;
pub mod local;
pub mod oauth;
pub mod reasoning;
pub mod refusal;
pub mod registry;
pub mod routing;
pub mod stall;
pub mod stream;
pub mod types;
pub mod validate;

pub use adapters::openai_responses::{build_native_persistent_body, is_native_persistent_model};
pub use adapters::{parse_openrouter_affordable_tokens, ProviderClient};
pub use capabilities::{
    classify_model_tier, classify_model_tier_with_metadata, enrich_catalog_models,
    format_context_label, normalize_model_slug, resolve_execution_options, ContextTier,
    ContextWireStrategy, ModelTier, ResolvedExecutionOptions, SpeedMode, SpeedTier,
    SpeedWireStrategy, TurnExecutionOptions, ANTHROPIC_1M_BETA_HEADER,
    OPENAI_PRIORITY_SERVICE_TIER, OPENROUTER_FAST_SORT,
};
pub use catalog::{
    parse_models_dev_json, refresh_models_dev_catalog, CatalogRefreshOutcome, CatalogService,
    CatalogSource, CATALOG_REFRESH_TIMEOUT, DEFAULT_CATALOG_TTL_MS, MODELS_DEV_API_URL,
    MODELS_DEV_CACHE_SOURCE,
};
pub use cost::{aggregate_costs, compute_cost};
pub use error::{ProviderError, StallPhase};
pub use local::{
    add_online_local_endpoints_to_snapshot, apply_discoveries_to_catalog,
    apply_local_model_override, capabilities_for_local_model, inference_base_url,
    local_preset_templates, ollama_api_root, parse_reasoning_wire_format, preset_template,
    strip_v1_suffix, sync_local_endpoints_into_registry, LocalEndpointDiscovery, LocalHealthStatus,
    LocalRuntimeService, PresetTemplate, DEFAULT_LOCAL_CONTEXT_WINDOW,
    DEFAULT_LOCAL_MAX_OUTPUT_TOKENS, DEFAULT_LOCAL_PROBE_TIMEOUT, LOCAL_PRESET_TEMPLATES,
    OLLAMA_SHOW_CONCURRENCY,
};
pub use oauth::codex::{
    apply_codex_catalog_overlay, build_codex_authorize_url, codex_request_headers,
    decode_jwt_payload, default_codex_home, disconnect_codex, disconnect_codex_slot,
    exchange_codex_authorization_code, extract_codex_account_id, extract_codex_plan_type,
    extract_jwt_expiry_ms, fetch_codex_catalog_models, fetch_codex_catalog_models_for_slot,
    generate_oauth_state, generate_pkce_verifier, import_external_codex_grant,
    import_external_codex_grant_into_slot, import_external_codex_grant_into_store,
    is_codex_ignored, parse_codex_models_page, pkce_challenge_s256, reconnect_external_codex,
    refresh_codex_grant, set_codex_ignore, start_codex_pkce_flow, CodexAuthFlow,
    CodexCatalogFetchResult, CodexOAuthConfig, CODEX_BACKEND_BASE_URL_DEFAULT,
    CODEX_BORROWED_CLIENT_WARNING, CODEX_CALLBACK_PATH, CODEX_CALLBACK_PORTS,
    CODEX_CLIENT_ID_DEFAULT, CODEX_CLIENT_VERSION_DEFAULT, CODEX_IGNORE_SETTING_KEY,
    CODEX_ISSUER_DEFAULT, CODEX_LOGIN_TIMEOUT, CODEX_MAX_MODEL_PAGES, CODEX_PROVIDER_ID,
};
pub use oauth::grok::{
    apply_grok_catalog_overlay, discover_grok_endpoints, fetch_grok_account_id,
    fetch_grok_catalog_models, fetch_grok_catalog_models_for_slot, grok_catalog_headers,
    grok_request_headers, parse_grok_models_payload, poll_grok_device_flow,
    poll_grok_device_flow_for_slot, refresh_grok_grant, start_grok_device_flow,
    valid_grok_account_id, DeviceFlowChallenge, GrokOAuthConfig, GrokOidcEndpoints,
    GROK_BORROWED_CLIENT_WARNING, GROK_CLIENT_ID_DEFAULT, GROK_CLIENT_VERSION_DEFAULT,
    GROK_ISSUER_DEFAULT, GROK_PROVIDER_ID, GROK_PROXY_BASE_URL_DEFAULT,
};
pub use oauth::loopback::{
    LoopbackCallbackOutcome, LoopbackServer, LoopbackServerConfig, DEFAULT_LOOPBACK_TIMEOUT,
};
pub use oauth::{
    borrowed_client_warning_for, OAuthGrant, OAuthSessionManager, SubscriptionFailureKind,
    SubscriptionStatus,
};
pub use reasoning::{applied_reasoning_effort, build_reasoning_payload};
pub use refusal::RefusalTracker;
pub use registry::{default_local_capabilities, ProviderRegistry, BUILTIN_PROVIDER_IDS};
pub use routing::{canonical_route_key, resolve_route, CredentialSnapshot, ResolvedRoute};
pub use stall::{
    apply_stall_deadlines, open_stream_with_first_byte_retry, StallConfig,
    DEFAULT_FIRST_BYTE_TIMEOUT, DEFAULT_IDLE_TIMEOUT, DEFAULT_MAX_FIRST_BYTE_RETRIES,
};
pub use stream::{
    ChatMessage, ContentPart, FinishReason, MessageRole, OpenRouterOptions, SseEvent, SseParser,
    StreamChunk, StreamRequest, ToolDefinition,
};
pub use types::{
    CatalogModel, CostReport, CostStatus, CredentialKind, ModelPricing, ProtocolAdapterKind,
    ProviderCapabilities, ProviderDescriptor, ProviderKind, ReasoningEffort, ReasoningSupport,
    ReasoningWireFormat, TokenUsage,
};
pub use validate::{
    validate_api_key, validate_api_key_with_timeout, KeyValidationResult, VALIDATION_TIMEOUT,
};
