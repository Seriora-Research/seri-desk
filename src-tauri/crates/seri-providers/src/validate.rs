use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::adapters::ProviderClient;
use crate::error::ProviderError;
use crate::stall::StallConfig;
use crate::stream::{ChatMessage, ContentPart, MessageRole, OpenRouterOptions, StreamRequest};
use crate::types::{CredentialKind, ProviderDescriptor, ReasoningSupport};

pub const VALIDATION_TIMEOUT: Duration = Duration::from_secs(10);
const VALIDATION_SESSION_ID: &str = "seri-setup-key-validation";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct KeyValidationResult {
    pub ok: bool,
    pub checked: bool,
    pub warning: Option<String>,
    pub error: Option<String>,
}

pub async fn validate_api_key(
    client: &ProviderClient,
    descriptor: &ProviderDescriptor,
    api_key: &str,
    base_url_override: Option<&str>,
) -> KeyValidationResult {
    validate_api_key_with_timeout(
        client,
        descriptor,
        api_key,
        base_url_override,
        VALIDATION_TIMEOUT,
    )
    .await
}

pub async fn validate_api_key_with_timeout(
    client: &ProviderClient,
    descriptor: &ProviderDescriptor,
    api_key: &str,
    base_url_override: Option<&str>,
    timeout: Duration,
) -> KeyValidationResult {
    let trimmed_key = api_key.trim();
    if trimmed_key.is_empty() {
        return KeyValidationResult {
            ok: false,
            checked: true,
            warning: None,
            error: Some("API key cannot be empty.".to_string()),
        };
    }

    let Some(validation_model_id) = descriptor
        .validation_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return KeyValidationResult {
            ok: true,
            checked: false,
            warning: Some(format!(
                "No validation model configured for provider '{}'.",
                descriptor.id
            )),
            error: None,
        };
    };

    let openrouter = if descriptor.id == "openrouter" {
        Some(OpenRouterOptions {
            session_id: Some(VALIDATION_SESSION_ID.to_string()),
            provider_order: None,
        })
    } else {
        None
    };

    let req = StreamRequest {
        provider_id: descriptor.id.clone(),
        model_id: validation_model_id.to_string(),
        credential_kind: CredentialKind::ApiKey,
        base_url: base_url_override
            .unwrap_or(&descriptor.default_base_url)
            .to_string(),
        api_key: Some(trimmed_key.to_string()),
        extra_headers: BTreeMap::new(),
        system_prompt: None,
        messages: vec![ChatMessage {
            role: MessageRole::User,
            parts: vec![ContentPart::Text {
                text: "hi".to_string(),
            }],
        }],
        tools: Vec::new(),
        max_output_tokens: Some(1),
        temperature: None,
        seed: None,
        reasoning_effort: None,
        capabilities: descriptor.capabilities.clone(),
        reasoning_support: ReasoningSupport::None,
        openrouter,
        service_tier: None,
        ollama_num_ctx: None,
        openrouter_sort: None,
        stall: StallConfig {
            first_byte_timeout: timeout,
            idle_timeout: timeout,
            max_first_byte_retries: 0,
        },
    };

    match client
        .stream(descriptor.adapter, req, CancellationToken::new())
        .await
    {
        Ok(_stream) => KeyValidationResult {
            ok: true,
            checked: true,
            warning: None,
            error: None,
        },
        Err(ProviderError::Auth { status, message }) => KeyValidationResult {
            ok: false,
            checked: true,
            warning: None,
            error: Some(format!("Authentication failed (HTTP {status}): {message}")),
        },
        Err(err) => KeyValidationResult {
            ok: true,
            checked: false,
            warning: Some(err.to_string()),
            error: None,
        },
    }
}
