//! Provider registry, BYOK/OAuth adapters, local model discovery, and routing for Seri.

pub mod adapters;
pub mod catalog;
pub mod cost;
pub mod error;
pub mod oauth;
pub mod reasoning;
pub mod refusal;
pub mod registry;
pub mod routing;
pub mod stall;
pub mod stream;
pub mod types;
pub mod validate;

pub use adapters::{parse_openrouter_affordable_tokens, ProviderClient};
pub use catalog::{
    parse_models_dev_json, refresh_models_dev_catalog, CatalogRefreshOutcome, CatalogService,
    CatalogSource, CATALOG_REFRESH_TIMEOUT, DEFAULT_CATALOG_TTL_MS, MODELS_DEV_API_URL,
    MODELS_DEV_CACHE_SOURCE,
};
pub use cost::{aggregate_costs, compute_cost};
pub use error::{ProviderError, StallPhase};
pub use oauth::loopback::{
    LoopbackCallbackOutcome, LoopbackServer, LoopbackServerConfig, DEFAULT_LOOPBACK_TIMEOUT,
};
pub use oauth::{OAuthGrant, OAuthSessionManager, SubscriptionFailureKind, SubscriptionStatus};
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
