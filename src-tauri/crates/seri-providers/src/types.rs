use serde::{Deserialize, Serialize};
use specta_typescript::Number;

use crate::capabilities::{ContextTier, ModelTier, SpeedTier};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum CredentialKind {
    ApiKey,
    Subscription,
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    NativeCloud,
    Aggregator,
    LocalRuntime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ProtocolAdapterKind {
    OpenAiResponses,
    OpenAiChatCompat,
    AnthropicMessages,
    GoogleGemini,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "lowercase")]
pub enum ReasoningEffort {
    Off,
    Low,
    Medium,
    High,
    Max,
}

impl ReasoningEffort {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Max => "max",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ReasoningSupport {
    None,
    Toggle,
    Effort { values: Vec<ReasoningEffort> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum ReasoningWireFormat {
    None,
    AnthropicThinking,
    GoogleThinkingConfig,
    OpenAiReasoningEffort,
    OpenRouterReasoning,
    VercelGateway,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricing {
    pub input_per_million_usd: f64,
    pub output_per_million_usd: f64,
    pub cache_read_per_million_usd: Option<f64>,
    pub cache_write_per_million_usd: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CatalogModel {
    pub provider_id: String,
    pub model_id: String,
    pub display_name: String,
    pub credential_kind: CredentialKind,
    pub context_window: u32,
    pub max_output_tokens: u32,
    pub supports_tool_calling: bool,
    pub supports_vision: bool,
    pub reasoning: ReasoningSupport,
    pub pricing: Option<ModelPricing>,
    #[serde(default)]
    pub context_tiers: Vec<ContextTier>,
    #[serde(default)]
    pub speed_tiers: Vec<SpeedTier>,
    #[serde(default)]
    pub model_tier: ModelTier,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    #[specta(type = Number)]
    pub input_tokens: u64,
    #[specta(type = Number)]
    pub output_tokens: u64,
    #[specta(type = Number)]
    pub cache_read_tokens: u64,
    #[specta(type = Number)]
    pub cache_write_tokens: u64,
}

/// Ordered weakest-to-strongest so multi-turn aggregation downgrades via `min`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "lowercase")]
pub enum CostStatus {
    Unknown,
    Estimated,
    Actual,
    Included,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CostReport {
    pub amount_usd: Option<f64>,
    pub status: CostStatus,
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDescriptor {
    pub id: String,
    pub display_name: String,
    pub kind: ProviderKind,
    pub adapter: ProtocolAdapterKind,
    pub subscription_adapter: Option<ProtocolAdapterKind>,
    pub default_base_url: String,
    pub subscription_base_url: Option<String>,
    pub env_var: Option<String>,
    pub validation_model_id: Option<String>,
    pub supports_subscription: bool,
    pub capabilities: ProviderCapabilities,
    pub subscription_capabilities: Option<ProviderCapabilities>,
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use specta::{datatype::DataType, Format, FormatError, Types};
    use specta_typescript::Typescript;

    struct PassthroughFormat;

    impl Format for PassthroughFormat {
        fn map_types(&'_ self, types: &Types) -> Result<Cow<'_, Types>, FormatError> {
            Ok(Cow::Owned(types.clone()))
        }

        fn map_type(
            &'_ self,
            _types: &Types,
            dt: &DataType,
        ) -> Result<Cow<'_, DataType>, FormatError> {
            Ok(Cow::Owned(dt.clone()))
        }
    }

    #[test]
    fn public_types_export_cleanly_with_specta_typescript() {
        let types = Types::default()
            .register::<CredentialKind>()
            .register::<ProviderKind>()
            .register::<ProtocolAdapterKind>()
            .register::<ReasoningEffort>()
            .register::<ReasoningSupport>()
            .register::<ReasoningWireFormat>()
            .register::<ProviderCapabilities>()
            .register::<ModelPricing>()
            .register::<crate::capabilities::ContextWireStrategy>()
            .register::<crate::capabilities::ContextTier>()
            .register::<crate::capabilities::SpeedMode>()
            .register::<crate::capabilities::SpeedWireStrategy>()
            .register::<crate::capabilities::SpeedTier>()
            .register::<crate::capabilities::TurnExecutionOptions>()
            .register::<CatalogModel>()
            .register::<TokenUsage>()
            .register::<CostStatus>()
            .register::<CostReport>()
            .register::<ProviderDescriptor>()
            .register::<crate::routing::ResolvedRoute>()
            .register::<crate::validate::KeyValidationResult>()
            .register::<crate::oauth::SubscriptionFailureKind>()
            .register::<crate::oauth::SubscriptionStatus>()
            .register::<crate::oauth::grok::GrokOAuthConfig>()
            .register::<crate::oauth::grok::DeviceFlowChallenge>()
            .register::<crate::oauth::codex::CodexOAuthConfig>()
            .register::<seri_storage::models::LocalPreset>()
            .register::<seri_storage::models::LocalEndpointRecord>()
            .register::<seri_storage::models::CreateLocalEndpointInput>()
            .register::<seri_storage::models::UpdateLocalEndpointInput>()
            .register::<seri_storage::models::LocalModelOverrideRecord>()
            .register::<seri_storage::models::UpsertLocalModelOverrideInput>()
            .register::<crate::local::PresetTemplate>()
            .register::<crate::local::LocalHealthStatus>()
            .register::<crate::local::LocalEndpointDiscovery>();

        let exported = Typescript::default()
            .export(&types, PassthroughFormat)
            .unwrap();
        assert!(exported.contains("ProviderDescriptor"));
        assert!(exported.contains("CatalogModel"));
        assert!(exported.contains("ContextTier"));
        assert!(exported.contains("ContextWireStrategy"));
        assert!(exported.contains("SpeedMode"));
        assert!(exported.contains("SpeedTier"));
        assert!(exported.contains("SpeedWireStrategy"));
        assert!(exported.contains("TurnExecutionOptions"));
        assert!(exported.contains("TokenUsage"));
        assert!(exported.contains("CostReport"));
        assert!(exported.contains("ResolvedRoute"));
        assert!(exported.contains("KeyValidationResult"));
        assert!(exported.contains("SubscriptionFailureKind"));
        assert!(exported.contains("SubscriptionStatus"));
        assert!(exported.contains("GrokOAuthConfig"));
        assert!(exported.contains("DeviceFlowChallenge"));
        assert!(exported.contains("CodexOAuthConfig"));
        assert!(exported.contains("LocalPreset"));
        assert!(exported.contains("LocalEndpointRecord"));
        assert!(exported.contains("LocalModelOverrideRecord"));
        assert!(exported.contains("PresetTemplate"));
        assert!(exported.contains("LocalHealthStatus"));
        assert!(exported.contains("LocalEndpointDiscovery"));
    }

    #[test]
    fn cost_status_is_ordered_weakest_to_strongest() {
        assert!(CostStatus::Unknown < CostStatus::Estimated);
        assert!(CostStatus::Estimated < CostStatus::Actual);
        assert!(CostStatus::Actual < CostStatus::Included);
        assert!(CostStatus::Included < CostStatus::Local);
    }
}
