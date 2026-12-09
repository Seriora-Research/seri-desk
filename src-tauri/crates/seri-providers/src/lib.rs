//! Provider registry, BYOK/OAuth adapters, local model discovery, and routing for Seri.

pub mod catalog;
pub mod cost;
pub mod error;
pub mod reasoning;
pub mod registry;
pub mod routing;
pub mod types;

pub use catalog::{
    parse_models_dev_json, CatalogService, CatalogSource, DEFAULT_CATALOG_TTL_MS,
    MODELS_DEV_CACHE_SOURCE,
};
pub use cost::{aggregate_costs, compute_cost};
pub use error::ProviderError;
pub use reasoning::{applied_reasoning_effort, build_reasoning_payload};
pub use registry::{default_local_capabilities, ProviderRegistry, BUILTIN_PROVIDER_IDS};
pub use routing::{canonical_route_key, resolve_route, CredentialSnapshot, ResolvedRoute};
pub use types::{
    CatalogModel, CostReport, CostStatus, CredentialKind, ModelPricing, ProtocolAdapterKind,
    ProviderCapabilities, ProviderDescriptor, ProviderKind, ReasoningEffort, ReasoningSupport,
    ReasoningWireFormat, TokenUsage,
};
