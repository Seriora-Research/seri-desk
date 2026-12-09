//! Provider registry, BYOK/OAuth adapters, local model discovery, and routing for Seri.

pub mod catalog;
pub mod error;
pub mod registry;
pub mod types;

pub use catalog::{
    parse_models_dev_json, CatalogService, CatalogSource, DEFAULT_CATALOG_TTL_MS,
    MODELS_DEV_CACHE_SOURCE,
};
pub use error::ProviderError;
pub use registry::{default_local_capabilities, ProviderRegistry, BUILTIN_PROVIDER_IDS};
pub use types::{
    CatalogModel, CostReport, CostStatus, CredentialKind, ModelPricing, ProtocolAdapterKind,
    ProviderCapabilities, ProviderDescriptor, ProviderKind, ReasoningEffort, ReasoningSupport,
    ReasoningWireFormat, TokenUsage,
};
