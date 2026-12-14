use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::catalog::CatalogService;
use crate::error::ProviderError;
use crate::oauth::SubscriptionFailureKind;
use crate::registry::ProviderRegistry;
use crate::types::{CatalogModel, CredentialKind, ProtocolAdapterKind, ProviderKind};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CredentialSnapshot {
    pub api_key_providers: BTreeSet<String>,
    pub subscription_providers: BTreeSet<String>,
    pub failed_subscriptions: BTreeMap<String, String>,
    pub local_endpoints: BTreeSet<String>,
}

impl CredentialSnapshot {
    pub fn with_api_key(mut self, provider_id: impl Into<String>) -> Self {
        self.api_key_providers.insert(provider_id.into());
        self
    }

    pub fn with_subscription(mut self, provider_id: impl Into<String>) -> Self {
        self.subscription_providers.insert(provider_id.into());
        self
    }

    pub fn with_failed_subscription(
        mut self,
        provider_id: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        self.failed_subscriptions
            .insert(provider_id.into(), message.into());
        self
    }

    pub fn with_local_endpoint(mut self, endpoint_id: impl Into<String>) -> Self {
        self.local_endpoints.insert(endpoint_id.into());
        self
    }

    pub fn has_api_key(&self, provider_id: &str) -> bool {
        self.api_key_providers.contains(provider_id)
    }

    pub fn has_subscription(&self, provider_id: &str) -> bool {
        self.subscription_providers.contains(provider_id)
    }

    pub fn failed_subscription_message(&self, provider_id: &str) -> Option<&str> {
        self.failed_subscriptions
            .get(provider_id)
            .map(String::as_str)
    }

    pub fn has_local_endpoint(&self, endpoint_id: &str) -> bool {
        self.local_endpoints.contains(endpoint_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRoute {
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: CredentialKind,
    pub adapter: ProtocolAdapterKind,
    pub rerouted: bool,
    pub shadowed_api_key: bool,
    pub reason: Option<String>,
}

pub fn canonical_route_key(provider_id: &str, model_id: &str) -> String {
    let (raw_vendor, raw_slug) = match model_id.split_once('/') {
        Some((vendor, slug)) => (vendor.trim_start_matches('~').to_ascii_lowercase(), slug),
        None => (provider_id.to_ascii_lowercase(), model_id),
    };

    let vendor = match raw_vendor.as_str() {
        "x-ai" => "xai",
        other => other,
    };

    let slug: String = raw_slug
        .to_ascii_lowercase()
        .chars()
        .map(|ch| match ch {
            '.' | '_' => '-',
            other => other,
        })
        .collect();

    format!("{vendor}/{slug}")
}

pub fn resolve_route(
    registry: &ProviderRegistry,
    catalog: &CatalogService,
    creds: &CredentialSnapshot,
    requested_provider: &str,
    requested_model: &str,
) -> Result<ResolvedRoute, ProviderError> {
    let requested_model = requested_model.trim();
    if requested_model.is_empty() {
        return Err(ProviderError::InvalidRoute(
            "requested model_id must not be empty".to_string(),
        ));
    }

    let descriptor = registry
        .get(requested_provider)
        .ok_or_else(|| ProviderError::UnknownProvider(requested_provider.to_string()))?;

    if descriptor.kind == ProviderKind::LocalRuntime {
        if creds.has_local_endpoint(requested_provider) {
            return Ok(ResolvedRoute {
                provider_id: requested_provider.to_string(),
                model_id: requested_model.to_string(),
                credential_kind: CredentialKind::Local,
                adapter: descriptor.adapter,
                rerouted: false,
                shadowed_api_key: false,
                reason: None,
            });
        }
        return Err(ProviderError::MissingCredential {
            provider_id: requested_provider.to_string(),
            model_id: requested_model.to_string(),
        });
    }

    if let Some(message) = creds.failed_subscription_message(requested_provider) {
        return Err(ProviderError::SubscriptionFailed {
            provider_id: requested_provider.to_string(),
            kind: SubscriptionFailureKind::ReconnectRequired,
            message: message.to_string(),
        });
    }

    if creds.has_subscription(requested_provider) {
        let adapter = registry.adapter_for(requested_provider, CredentialKind::Subscription)?;
        return Ok(ResolvedRoute {
            provider_id: requested_provider.to_string(),
            model_id: requested_model.to_string(),
            credential_kind: CredentialKind::Subscription,
            adapter,
            rerouted: false,
            shadowed_api_key: creds.has_api_key(requested_provider),
            reason: None,
        });
    }

    if creds.has_api_key(requested_provider) {
        let adapter = registry.adapter_for(requested_provider, CredentialKind::ApiKey)?;
        return Ok(ResolvedRoute {
            provider_id: requested_provider.to_string(),
            model_id: requested_model.to_string(),
            credential_kind: CredentialKind::ApiKey,
            adapter,
            rerouted: false,
            shadowed_api_key: false,
            reason: None,
        });
    }

    let target_key = canonical_route_key(requested_provider, requested_model);
    let mut best: Option<(RoutePriority, &CatalogModel, CredentialKind)> = None;

    for candidate in catalog.models_iter() {
        if candidate.provider_id == requested_provider {
            continue;
        }
        if canonical_route_key(&candidate.provider_id, &candidate.model_id) != target_key {
            continue;
        }

        let Some(cand_desc) = registry.get(&candidate.provider_id) else {
            continue;
        };
        if cand_desc.kind == ProviderKind::LocalRuntime {
            continue;
        }
        if creds
            .failed_subscription_message(&candidate.provider_id)
            .is_some()
        {
            continue;
        }

        let Some(credential_kind) = effective_cloud_credential(
            cand_desc.supports_subscription,
            &candidate.provider_id,
            creds,
        ) else {
            continue;
        };

        if credential_kind == CredentialKind::ApiKey
            && candidate.credential_kind != CredentialKind::ApiKey
        {
            continue;
        }

        let priority = RoutePriority {
            provider_tier: match cand_desc.kind {
                ProviderKind::NativeCloud => 0,
                ProviderKind::Aggregator => 1,
                ProviderKind::LocalRuntime => 2,
            },
            registry_index: registry
                .index_of(&candidate.provider_id)
                .unwrap_or(usize::MAX),
            entry_match_rank: u8::from(candidate.credential_kind != credential_kind),
            model_id: candidate.model_id.as_str(),
        };

        if best
            .as_ref()
            .is_none_or(|(best_priority, _, _)| priority < *best_priority)
        {
            best = Some((priority, candidate, credential_kind));
        }
    }

    let Some((_, chosen, chosen_credential)) = best else {
        return Err(ProviderError::MissingCredential {
            provider_id: requested_provider.to_string(),
            model_id: requested_model.to_string(),
        });
    };

    let adapter = registry.adapter_for(&chosen.provider_id, chosen_credential)?;
    let shadowed_api_key =
        chosen_credential == CredentialKind::Subscription && creds.has_api_key(&chosen.provider_id);
    let reason = descriptor
        .env_var
        .clone()
        .or_else(|| Some(format!("missing credential for '{requested_provider}'")));

    Ok(ResolvedRoute {
        provider_id: chosen.provider_id.clone(),
        model_id: chosen.model_id.clone(),
        credential_kind: chosen_credential,
        adapter,
        rerouted: true,
        shadowed_api_key,
        reason,
    })
}

fn effective_cloud_credential(
    supports_subscription: bool,
    provider_id: &str,
    creds: &CredentialSnapshot,
) -> Option<CredentialKind> {
    if creds.has_subscription(provider_id) {
        if supports_subscription {
            return Some(CredentialKind::Subscription);
        }
        return None;
    }
    if creds.has_api_key(provider_id) {
        return Some(CredentialKind::ApiKey);
    }
    None
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct RoutePriority<'a> {
    provider_tier: u8,
    registry_index: usize,
    entry_match_rank: u8,
    model_id: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ReasoningSupport;

    #[test]
    fn canonical_route_key_normalizes_vendor_aliases_prefixes_and_separators() {
        assert_eq!(
            canonical_route_key("anthropic", "claude-sonnet-4-5"),
            "anthropic/claude-sonnet-4-5"
        );
        assert_eq!(
            canonical_route_key("openrouter", "anthropic/claude-sonnet-4.5"),
            "anthropic/claude-sonnet-4-5"
        );
        assert_eq!(
            canonical_route_key("vercel", "~Anthropic/Claude_Sonnet_4.5"),
            "anthropic/claude-sonnet-4-5"
        );
        assert_eq!(canonical_route_key("xai", "grok-3"), "xai/grok-3");
        assert_eq!(
            canonical_route_key("openrouter", "x-ai/grok-3"),
            "xai/grok-3"
        );
    }

    #[test]
    fn subscription_beats_api_key_and_surfaces_shadowed_api_key() {
        let registry = ProviderRegistry::with_builtins();
        let catalog = CatalogService::from_bundled().unwrap();
        let creds = CredentialSnapshot::default()
            .with_subscription("xai")
            .with_api_key("xai");

        let route = resolve_route(&registry, &catalog, &creds, "xai", "grok-3").unwrap();
        assert_eq!(route.provider_id, "xai");
        assert_eq!(route.model_id, "grok-3");
        assert_eq!(route.credential_kind, CredentialKind::Subscription);
        assert_eq!(route.adapter, ProtocolAdapterKind::OpenAiResponses);
        assert!(!route.rerouted);
        assert!(route.shadowed_api_key);
    }

    #[test]
    fn failed_subscription_never_falls_back_to_paid_api_key_or_aggregator() {
        let registry = ProviderRegistry::with_builtins();
        let catalog = CatalogService::from_bundled().unwrap();
        let creds = CredentialSnapshot::default()
            .with_failed_subscription("openai", "401 token expired")
            .with_api_key("openai")
            .with_api_key("openrouter");

        let err = resolve_route(&registry, &catalog, &creds, "openai", "gpt-5").unwrap_err();
        assert!(matches!(
            err,
            ProviderError::SubscriptionFailed { provider_id, .. } if provider_id == "openai"
        ));

        // Even when rerouting from openrouter (without openrouter key), failed openai sub must not bill openai key.
        let reroute_creds = CredentialSnapshot::default()
            .with_failed_subscription("openai", "403 tier denied")
            .with_api_key("openai")
            .with_api_key("vercel");
        let route = resolve_route(
            &registry,
            &catalog,
            &reroute_creds,
            "openrouter",
            "openai/gpt-5",
        )
        .unwrap();
        assert_eq!(route.provider_id, "vercel");
        assert_eq!(route.credential_kind, CredentialKind::ApiKey);
        assert!(route.rerouted);
    }

    #[test]
    fn rerouting_prefers_native_cloud_before_aggregators_and_respects_registry_order() {
        let registry = ProviderRegistry::with_builtins();
        let catalog = CatalogService::from_bundled().unwrap();

        // Missing openrouter key: anthropic (native) beats vercel (aggregator).
        let creds_native_and_agg = CredentialSnapshot::default()
            .with_api_key("anthropic")
            .with_api_key("vercel");
        let route = resolve_route(
            &registry,
            &catalog,
            &creds_native_and_agg,
            "openrouter",
            "anthropic/claude-sonnet-4.5",
        )
        .unwrap();
        assert_eq!(route.provider_id, "anthropic");
        assert_eq!(route.model_id, "claude-sonnet-4-5");
        assert_eq!(route.credential_kind, CredentialKind::ApiKey);
        assert_eq!(route.adapter, ProtocolAdapterKind::AnthropicMessages);
        assert!(route.rerouted);
        assert_eq!(route.reason.as_deref(), Some("OPENROUTER_API_KEY"));

        // Missing anthropic key: openrouter precedes vercel in registry order.
        let creds_both_aggs = CredentialSnapshot::default()
            .with_api_key("vercel")
            .with_api_key("openrouter");
        let route_agg = resolve_route(
            &registry,
            &catalog,
            &creds_both_aggs,
            "anthropic",
            "claude-sonnet-4-5",
        )
        .unwrap();
        assert_eq!(route_agg.provider_id, "openrouter");
        assert_eq!(route_agg.model_id, "anthropic/claude-sonnet-4.5");
        assert!(route_agg.rerouted);

        // Missing openrouter key, xai subscription + key both configured -> reroutes to xai subscription.
        let creds_xai_sub = CredentialSnapshot::default()
            .with_subscription("xai")
            .with_api_key("xai");
        let route_xai = resolve_route(
            &registry,
            &catalog,
            &creds_xai_sub,
            "openrouter",
            "x-ai/grok-3",
        )
        .unwrap();
        assert_eq!(route_xai.provider_id, "xai");
        assert_eq!(route_xai.model_id, "grok-3");
        assert_eq!(route_xai.credential_kind, CredentialKind::Subscription);
        assert_eq!(route_xai.adapter, ProtocolAdapterKind::OpenAiResponses);
        assert!(route_xai.rerouted);
        assert!(route_xai.shadowed_api_key);
    }

    #[test]
    fn enforces_strict_local_and_cloud_isolation_in_both_directions() {
        let mut registry = ProviderRegistry::with_builtins();
        registry
            .register_local_endpoint("local-ollama", "Ollama", "http://127.0.0.1:11434/v1", None)
            .unwrap();

        let mut catalog = CatalogService::from_bundled().unwrap();
        catalog.apply_local_models(vec![CatalogModel {
            provider_id: "local-ollama".to_string(),
            model_id: "anthropic/claude-sonnet-4-5".to_string(),
            display_name: "Local Alias".to_string(),
            credential_kind: CredentialKind::Local,
            context_window: 32_768,
            max_output_tokens: 8_192,
            supports_tool_calling: true,
            supports_vision: false,
            reasoning: ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: crate::capabilities::ModelTier::default(),
        }]);

        // Local request when endpoint is offline NEVER reroutes to cloud anthropic key.
        let cloud_only = CredentialSnapshot::default().with_api_key("anthropic");
        let local_err = resolve_route(
            &registry,
            &catalog,
            &cloud_only,
            "local-ollama",
            "anthropic/claude-sonnet-4-5",
        )
        .unwrap_err();
        assert!(matches!(
            local_err,
            ProviderError::MissingCredential { provider_id, .. } if provider_id == "local-ollama"
        ));

        // Cloud request when no cloud key exists NEVER reroutes to local runtime even on canonical match.
        let local_only = CredentialSnapshot::default().with_local_endpoint("local-ollama");
        let cloud_err = resolve_route(
            &registry,
            &catalog,
            &local_only,
            "anthropic",
            "claude-sonnet-4-5",
        )
        .unwrap_err();
        assert!(matches!(
            cloud_err,
            ProviderError::MissingCredential { provider_id, .. } if provider_id == "anthropic"
        ));

        // Active local endpoint resolves directly with Local credential.
        let local_ok = resolve_route(
            &registry,
            &catalog,
            &local_only,
            "local-ollama",
            "anthropic/claude-sonnet-4-5",
        )
        .unwrap();
        assert_eq!(local_ok.credential_kind, CredentialKind::Local);
        assert!(!local_ok.rerouted);
    }

    #[test]
    fn returns_errors_for_unknown_provider_empty_model_or_missing_credentials() {
        let registry = ProviderRegistry::with_builtins();
        let catalog = CatalogService::from_bundled().unwrap();
        let empty_creds = CredentialSnapshot::default();

        assert!(matches!(
            resolve_route(&registry, &catalog, &empty_creds, "unknown", "m"),
            Err(ProviderError::UnknownProvider(_))
        ));
        assert!(matches!(
            resolve_route(&registry, &catalog, &empty_creds, "openai", "   "),
            Err(ProviderError::InvalidRoute(_))
        ));
        assert!(matches!(
            resolve_route(
                &registry,
                &catalog,
                &empty_creds,
                "anthropic",
                "claude-sonnet-4-5"
            ),
            Err(ProviderError::MissingCredential { .. })
        ));
    }
}
