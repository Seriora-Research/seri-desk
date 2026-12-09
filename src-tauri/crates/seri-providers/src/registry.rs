use crate::error::ProviderError;
use crate::types::{
    CredentialKind, ProtocolAdapterKind, ProviderCapabilities, ProviderDescriptor, ProviderKind,
    ReasoningWireFormat,
};

pub const BUILTIN_PROVIDER_IDS: [&str; 7] = [
    "anthropic",
    "openai",
    "google",
    "xai",
    "groq",
    "openrouter",
    "vercel",
];

#[derive(Debug, Clone)]
pub struct ProviderRegistry {
    providers: Vec<ProviderDescriptor>,
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::with_builtins()
    }
}

impl ProviderRegistry {
    pub fn with_builtins() -> Self {
        Self {
            providers: vec![
                ProviderDescriptor {
                    id: "anthropic".to_string(),
                    display_name: "Anthropic".to_string(),
                    kind: ProviderKind::NativeCloud,
                    adapter: ProtocolAdapterKind::AnthropicMessages,
                    subscription_adapter: None,
                    default_base_url: "https://api.anthropic.com/v1".to_string(),
                    subscription_base_url: None,
                    env_var: Some("ANTHROPIC_API_KEY".to_string()),
                    validation_model_id: Some("claude-haiku-4-5".to_string()),
                    supports_subscription: false,
                    capabilities: ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: false,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::AnthropicThinking,
                        needs_refusal_recovery: false,
                        supports_prompt_cache_pinning: false,
                    },
                    subscription_capabilities: None,
                },
                ProviderDescriptor {
                    id: "openai".to_string(),
                    display_name: "OpenAI".to_string(),
                    kind: ProviderKind::NativeCloud,
                    adapter: ProtocolAdapterKind::OpenAiResponses,
                    subscription_adapter: Some(ProtocolAdapterKind::OpenAiResponses),
                    default_base_url: "https://api.openai.com/v1".to_string(),
                    subscription_base_url: Some(
                        "https://chatgpt.com/backend-api/codex".to_string(),
                    ),
                    env_var: Some("OPENAI_API_KEY".to_string()),
                    validation_model_id: Some("gpt-4.1-mini".to_string()),
                    supports_subscription: true,
                    capabilities: ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: true,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::OpenAiReasoningEffort,
                        needs_refusal_recovery: true,
                        supports_prompt_cache_pinning: false,
                    },
                    subscription_capabilities: Some(ProviderCapabilities {
                        requires_streaming: true,
                        supports_max_output_tokens: false,
                        supports_temperature: false,
                        supports_seed: false,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::OpenAiReasoningEffort,
                        needs_refusal_recovery: true,
                        supports_prompt_cache_pinning: false,
                    }),
                },
                ProviderDescriptor {
                    id: "google".to_string(),
                    display_name: "Google".to_string(),
                    kind: ProviderKind::NativeCloud,
                    adapter: ProtocolAdapterKind::GoogleGemini,
                    subscription_adapter: None,
                    default_base_url: "https://generativelanguage.googleapis.com/v1beta"
                        .to_string(),
                    subscription_base_url: None,
                    env_var: Some("GOOGLE_GENERATIVE_AI_API_KEY".to_string()),
                    validation_model_id: Some("gemini-2.5-flash".to_string()),
                    supports_subscription: false,
                    capabilities: ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: true,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::GoogleThinkingConfig,
                        needs_refusal_recovery: false,
                        supports_prompt_cache_pinning: false,
                    },
                    subscription_capabilities: None,
                },
                ProviderDescriptor {
                    id: "xai".to_string(),
                    display_name: "xAI".to_string(),
                    kind: ProviderKind::NativeCloud,
                    adapter: ProtocolAdapterKind::OpenAiChatCompat,
                    subscription_adapter: Some(ProtocolAdapterKind::OpenAiResponses),
                    default_base_url: "https://api.x.ai/v1".to_string(),
                    subscription_base_url: Some("https://cli-chat-proxy.grok.com/v1".to_string()),
                    env_var: Some("XAI_API_KEY".to_string()),
                    validation_model_id: Some("grok-3-mini".to_string()),
                    supports_subscription: true,
                    capabilities: ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: true,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::OpenAiReasoningEffort,
                        needs_refusal_recovery: false,
                        supports_prompt_cache_pinning: false,
                    },
                    subscription_capabilities: Some(ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: true,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::OpenAiReasoningEffort,
                        needs_refusal_recovery: true,
                        supports_prompt_cache_pinning: false,
                    }),
                },
                ProviderDescriptor {
                    id: "groq".to_string(),
                    display_name: "Groq".to_string(),
                    kind: ProviderKind::NativeCloud,
                    adapter: ProtocolAdapterKind::OpenAiChatCompat,
                    subscription_adapter: None,
                    default_base_url: "https://api.groq.com/openai/v1".to_string(),
                    subscription_base_url: None,
                    env_var: Some("GROQ_API_KEY".to_string()),
                    validation_model_id: Some("llama-3.1-8b-instant".to_string()),
                    supports_subscription: false,
                    capabilities: ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: true,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::OpenAiReasoningEffort,
                        needs_refusal_recovery: false,
                        supports_prompt_cache_pinning: false,
                    },
                    subscription_capabilities: None,
                },
                ProviderDescriptor {
                    id: "openrouter".to_string(),
                    display_name: "OpenRouter".to_string(),
                    kind: ProviderKind::Aggregator,
                    adapter: ProtocolAdapterKind::OpenAiChatCompat,
                    subscription_adapter: None,
                    default_base_url: "https://openrouter.ai/api/v1".to_string(),
                    subscription_base_url: None,
                    env_var: Some("OPENROUTER_API_KEY".to_string()),
                    validation_model_id: Some("openai/gpt-4.1-mini".to_string()),
                    supports_subscription: false,
                    capabilities: ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: true,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::OpenRouterReasoning,
                        needs_refusal_recovery: false,
                        supports_prompt_cache_pinning: true,
                    },
                    subscription_capabilities: None,
                },
                ProviderDescriptor {
                    id: "vercel".to_string(),
                    display_name: "Vercel AI Gateway".to_string(),
                    kind: ProviderKind::Aggregator,
                    adapter: ProtocolAdapterKind::OpenAiChatCompat,
                    subscription_adapter: None,
                    default_base_url: "https://ai-gateway.vercel.sh/v1".to_string(),
                    subscription_base_url: None,
                    env_var: Some("AI_GATEWAY_API_KEY".to_string()),
                    validation_model_id: Some("openai/gpt-4.1-mini".to_string()),
                    supports_subscription: false,
                    capabilities: ProviderCapabilities {
                        requires_streaming: false,
                        supports_max_output_tokens: true,
                        supports_temperature: true,
                        supports_seed: true,
                        supports_vision: true,
                        supports_tool_calling: true,
                        reasoning_wire_format: ReasoningWireFormat::VercelGateway,
                        needs_refusal_recovery: false,
                        supports_prompt_cache_pinning: false,
                    },
                    subscription_capabilities: None,
                },
            ],
        }
    }

    pub fn list(&self) -> &[ProviderDescriptor] {
        &self.providers
    }

    pub fn get(&self, provider_id: &str) -> Option<&ProviderDescriptor> {
        self.providers.iter().find(|p| p.id == provider_id)
    }

    pub fn index_of(&self, provider_id: &str) -> Option<usize> {
        self.providers.iter().position(|p| p.id == provider_id)
    }

    pub fn register_local_endpoint(
        &mut self,
        id: impl Into<String>,
        display_name: impl Into<String>,
        base_url: impl Into<String>,
        capabilities: Option<ProviderCapabilities>,
    ) -> Result<&ProviderDescriptor, ProviderError> {
        let id = id.into().trim().to_string();
        let display_name = display_name.into().trim().to_string();
        let base_url = base_url.into().trim().to_string();

        if id.is_empty() || display_name.is_empty() || base_url.is_empty() {
            return Err(ProviderError::InvalidRoute(
                "local endpoint id, display_name, and base_url must not be empty".to_string(),
            ));
        }

        let descriptor = ProviderDescriptor {
            id: id.clone(),
            display_name,
            kind: ProviderKind::LocalRuntime,
            adapter: ProtocolAdapterKind::OpenAiChatCompat,
            subscription_adapter: None,
            default_base_url: base_url,
            subscription_base_url: None,
            env_var: None,
            validation_model_id: None,
            supports_subscription: false,
            capabilities: capabilities.unwrap_or_else(default_local_capabilities),
            subscription_capabilities: None,
        };

        if let Some(pos) = self.providers.iter().position(|p| p.id == id) {
            if self.providers[pos].kind != ProviderKind::LocalRuntime {
                return Err(ProviderError::InvalidRoute(format!(
                    "cannot overwrite built-in cloud provider '{id}' with a local endpoint"
                )));
            }
            self.providers[pos] = descriptor;
            return Ok(&self.providers[pos]);
        }

        self.providers.push(descriptor);
        Ok(self.providers.last().expect("descriptor just pushed"))
    }

    pub fn unregister_local_endpoint(&mut self, id: &str) -> bool {
        let Some(pos) = self.providers.iter().position(|p| p.id == id) else {
            return false;
        };
        if self.providers[pos].kind != ProviderKind::LocalRuntime {
            return false;
        }
        self.providers.remove(pos);
        true
    }

    pub fn capabilities_for(
        &self,
        provider_id: &str,
        credential: CredentialKind,
    ) -> Result<&ProviderCapabilities, ProviderError> {
        let descriptor = self.validate_credential_pair(provider_id, credential)?;
        match credential {
            CredentialKind::Subscription => Ok(descriptor
                .subscription_capabilities
                .as_ref()
                .unwrap_or(&descriptor.capabilities)),
            CredentialKind::ApiKey | CredentialKind::Local => Ok(&descriptor.capabilities),
        }
    }

    pub fn adapter_for(
        &self,
        provider_id: &str,
        credential: CredentialKind,
    ) -> Result<ProtocolAdapterKind, ProviderError> {
        let descriptor = self.validate_credential_pair(provider_id, credential)?;
        match credential {
            CredentialKind::Subscription => Ok(descriptor
                .subscription_adapter
                .unwrap_or(descriptor.adapter)),
            CredentialKind::ApiKey | CredentialKind::Local => Ok(descriptor.adapter),
        }
    }

    pub fn base_url_for(
        &self,
        provider_id: &str,
        credential: CredentialKind,
    ) -> Result<&str, ProviderError> {
        let descriptor = self.validate_credential_pair(provider_id, credential)?;
        match credential {
            CredentialKind::Subscription => Ok(descriptor
                .subscription_base_url
                .as_deref()
                .unwrap_or(&descriptor.default_base_url)),
            CredentialKind::ApiKey | CredentialKind::Local => Ok(&descriptor.default_base_url),
        }
    }

    fn validate_credential_pair(
        &self,
        provider_id: &str,
        credential: CredentialKind,
    ) -> Result<&ProviderDescriptor, ProviderError> {
        let descriptor = self
            .get(provider_id)
            .ok_or_else(|| ProviderError::UnknownProvider(provider_id.to_string()))?;

        match (descriptor.kind, credential) {
            (ProviderKind::LocalRuntime, CredentialKind::Local) => Ok(descriptor),
            (ProviderKind::LocalRuntime, _) => Err(ProviderError::InvalidRoute(format!(
                "local endpoint '{provider_id}' only accepts local credentials"
            ))),
            (_, CredentialKind::Local) => Err(ProviderError::InvalidRoute(format!(
                "cloud provider '{provider_id}' cannot use local credentials"
            ))),
            (_, CredentialKind::Subscription) if !descriptor.supports_subscription => {
                Err(ProviderError::InvalidRoute(format!(
                    "provider '{provider_id}' does not support consumer subscriptions"
                )))
            }
            _ => Ok(descriptor),
        }
    }
}

pub fn default_local_capabilities() -> ProviderCapabilities {
    ProviderCapabilities {
        requires_streaming: false,
        supports_max_output_tokens: true,
        supports_temperature: true,
        supports_seed: true,
        supports_vision: false,
        supports_tool_calling: true,
        reasoning_wire_format: ReasoningWireFormat::None,
        needs_refusal_recovery: false,
        supports_prompt_cache_pinning: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_register_all_seven_providers_with_expected_kinds_and_capabilities() {
        let registry = ProviderRegistry::with_builtins();
        let ids: Vec<&str> = registry.list().iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, BUILTIN_PROVIDER_IDS);

        assert_eq!(
            registry.get("anthropic").unwrap().kind,
            ProviderKind::NativeCloud
        );
        assert_eq!(
            registry.get("openrouter").unwrap().kind,
            ProviderKind::Aggregator
        );
        assert_eq!(
            registry.get("vercel").unwrap().kind,
            ProviderKind::Aggregator
        );

        let openrouter_caps = registry
            .capabilities_for("openrouter", CredentialKind::ApiKey)
            .unwrap();
        assert!(openrouter_caps.supports_prompt_cache_pinning);
        assert_eq!(
            openrouter_caps.reasoning_wire_format,
            ReasoningWireFormat::OpenRouterReasoning
        );
    }

    #[test]
    fn openai_and_xai_subscription_capabilities_and_adapters_differ_from_byok() {
        let registry = ProviderRegistry::with_builtins();

        let openai_key = registry
            .capabilities_for("openai", CredentialKind::ApiKey)
            .unwrap();
        assert!(!openai_key.requires_streaming);
        assert!(openai_key.supports_max_output_tokens);
        assert!(openai_key.supports_temperature);
        assert!(openai_key.supports_seed);

        let openai_sub = registry
            .capabilities_for("openai", CredentialKind::Subscription)
            .unwrap();
        assert!(openai_sub.requires_streaming);
        assert!(!openai_sub.supports_max_output_tokens);
        assert!(!openai_sub.supports_temperature);
        assert!(!openai_sub.supports_seed);
        assert!(openai_sub.needs_refusal_recovery);
        assert_eq!(
            registry
                .adapter_for("openai", CredentialKind::Subscription)
                .unwrap(),
            ProtocolAdapterKind::OpenAiResponses
        );
        assert_eq!(
            registry
                .base_url_for("openai", CredentialKind::Subscription)
                .unwrap(),
            "https://chatgpt.com/backend-api/codex"
        );

        assert_eq!(
            registry.adapter_for("xai", CredentialKind::ApiKey).unwrap(),
            ProtocolAdapterKind::OpenAiChatCompat
        );
        assert_eq!(
            registry
                .adapter_for("xai", CredentialKind::Subscription)
                .unwrap(),
            ProtocolAdapterKind::OpenAiResponses
        );
        let xai_key = registry
            .capabilities_for("xai", CredentialKind::ApiKey)
            .unwrap();
        let xai_sub = registry
            .capabilities_for("xai", CredentialKind::Subscription)
            .unwrap();
        assert!(!xai_key.needs_refusal_recovery);
        assert!(xai_sub.needs_refusal_recovery);

        assert!(matches!(
            registry.capabilities_for("anthropic", CredentialKind::Subscription),
            Err(ProviderError::InvalidRoute(_))
        ));
        assert!(matches!(
            registry.capabilities_for("unknown", CredentialKind::ApiKey),
            Err(ProviderError::UnknownProvider(_))
        ));
    }

    #[test]
    fn local_endpoints_register_update_unregister_and_enforce_credential_isolation() {
        let mut registry = ProviderRegistry::with_builtins();

        assert!(matches!(
            registry.register_local_endpoint("openai", "Fake", "http://127.0.0.1:8080/v1", None),
            Err(ProviderError::InvalidRoute(_))
        ));
        assert!(matches!(
            registry.register_local_endpoint("  ", "Ollama", "http://127.0.0.1:11434/v1", None),
            Err(ProviderError::InvalidRoute(_))
        ));

        let ep = registry
            .register_local_endpoint("local-ollama", "Ollama", "http://127.0.0.1:11434/v1", None)
            .unwrap();
        assert_eq!(ep.kind, ProviderKind::LocalRuntime);
        assert_eq!(ep.adapter, ProtocolAdapterKind::OpenAiChatCompat);

        assert!(registry
            .capabilities_for("local-ollama", CredentialKind::Local)
            .is_ok());
        assert!(matches!(
            registry.capabilities_for("local-ollama", CredentialKind::ApiKey),
            Err(ProviderError::InvalidRoute(_))
        ));
        assert!(matches!(
            registry.capabilities_for("openai", CredentialKind::Local),
            Err(ProviderError::InvalidRoute(_))
        ));

        let custom_caps = ProviderCapabilities {
            supports_vision: true,
            ..default_local_capabilities()
        };
        registry
            .register_local_endpoint(
                "local-ollama",
                "Ollama Vision",
                "http://127.0.0.1:11434/v1",
                Some(custom_caps),
            )
            .unwrap();
        assert!(
            registry
                .capabilities_for("local-ollama", CredentialKind::Local)
                .unwrap()
                .supports_vision
        );
        assert_eq!(registry.list().len(), 8);

        assert!(!registry.unregister_local_endpoint("openai"));
        assert!(registry.unregister_local_endpoint("local-ollama"));
        assert!(!registry.unregister_local_endpoint("local-ollama"));
        assert_eq!(registry.list().len(), 7);
    }
}
