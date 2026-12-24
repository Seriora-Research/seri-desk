use seri_storage::secrets::SecretKey;
use seri_voice::{
    validate_custom_stt_base_url, AudioInputDeviceView, LocalWhisperModelId,
    ResolvedTranscriptionRoute, SaveVoiceConfigInput, VoiceConfig, VoiceConfigView, VoiceError,
    VoiceProviderKind, VoiceProviderReadinessView, VoiceSessionState, VoiceTranscriptionResult,
};

use crate::credentials::{has_active_api_key_with, resolve_api_key_credential_with};
use crate::state::AppState;

pub const VOICE_CONFIG_SETTING_KEY: &str = "voice.config";
pub const VOICE_CUSTOM_STT_SECRET_ID: &str = "voice_custom_stt";
pub const VOICE_SESSION_EVENT: &str = "seri:voice-session-event";
pub const VOICE_DOWNLOAD_PROGRESS_EVENT: &str = "seri:voice-download-progress";

fn load_custom_stt_api_key(state: &AppState) -> Result<Option<String>, String> {
    let key = SecretKey::tool_api_key(VOICE_CUSTOM_STT_SECRET_ID).map_err(|err| err.to_string())?;
    Ok(state
        .secrets
        .get(&key)
        .map_err(|err| err.to_string())?
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty()))
}

pub fn load_voice_config(state: &AppState) -> Result<VoiceConfig, String> {
    let Some(value) = state
        .db
        .get_setting(VOICE_CONFIG_SETTING_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(VoiceConfig::default());
    };
    let parsed: VoiceConfig = serde_json::from_value(value).unwrap_or_default();
    Ok(parsed.normalized())
}

pub fn resolve_voice_route(
    state: &AppState,
    config: &VoiceConfig,
) -> Result<ResolvedTranscriptionRoute, VoiceError> {
    match config.provider {
        VoiceProviderKind::LocalWhisper => Ok(ResolvedTranscriptionRoute::LocalWhisper {
            model: config.local_model,
        }),
        VoiceProviderKind::OpenAiApi => {
            let (api_key, _) = resolve_api_key_credential_with(
                &state.db,
                state.secrets.as_ref(),
                "openai",
                config.credential_id.as_deref(),
            )
            .map_err(VoiceError::missing_api_key)?;
            Ok(ResolvedTranscriptionRoute::OpenAiApi {
                api_key,
                model: config.effective_api_model(),
            })
        }
        VoiceProviderKind::GroqApi => {
            let (api_key, _) = resolve_api_key_credential_with(
                &state.db,
                state.secrets.as_ref(),
                "groq",
                config.credential_id.as_deref(),
            )
            .map_err(VoiceError::missing_api_key)?;
            Ok(ResolvedTranscriptionRoute::GroqApi {
                api_key,
                model: config.effective_api_model(),
            })
        }
        VoiceProviderKind::GoogleGeminiApi => {
            let (api_key, _) = resolve_api_key_credential_with(
                &state.db,
                state.secrets.as_ref(),
                "google",
                config.credential_id.as_deref(),
            )
            .map_err(VoiceError::missing_api_key)?;
            Ok(ResolvedTranscriptionRoute::GoogleGeminiApi {
                api_key,
                model: config.effective_api_model(),
            })
        }
        VoiceProviderKind::CustomOpenAiCompat => {
            let raw_url = config.custom_base_url.as_deref().unwrap_or("");
            let base_url = validate_custom_stt_base_url(raw_url)?;
            let api_key = load_custom_stt_api_key(state).map_err(VoiceError::internal)?;
            Ok(ResolvedTranscriptionRoute::CustomOpenAiCompat {
                base_url,
                api_key,
                model: config.effective_api_model(),
            })
        }
    }
}

fn build_provider_readiness(state: &AppState, config: &VoiceConfig) -> VoiceProviderReadinessView {
    match config.provider {
        VoiceProviderKind::LocalWhisper => {
            let spec = config.local_model.spec();
            let installed = state.voice.is_local_model_installed(config.local_model);
            let route_label = format!("Local · {}", spec.display_name);
            if installed {
                VoiceProviderReadinessView {
                    provider: config.provider,
                    ready: true,
                    route_label,
                    reason: None,
                    needs_model_download: false,
                    needs_api_key: false,
                    needs_endpoint: false,
                }
            } else {
                VoiceProviderReadinessView {
                    provider: config.provider,
                    ready: false,
                    route_label,
                    reason: Some(format!(
                        "{} is not downloaded yet. Download it (~{} MB) to dictate offline.",
                        spec.display_name,
                        ((spec.total_size_bytes() + 500_000) / 1_000_000).max(1)
                    )),
                    needs_model_download: true,
                    needs_api_key: false,
                    needs_endpoint: false,
                }
            }
        }
        VoiceProviderKind::OpenAiApi
        | VoiceProviderKind::GroqApi
        | VoiceProviderKind::GoogleGeminiApi => {
            let provider_id = config
                .provider
                .byok_provider_id()
                .expect("BYOK voice provider has provider id");
            let model = config.effective_api_model();
            let route_label = format!("{} · {model}", config.provider.display_name());
            match resolve_api_key_credential_with(
                &state.db,
                state.secrets.as_ref(),
                provider_id,
                config.credential_id.as_deref(),
            ) {
                Ok(_) => VoiceProviderReadinessView {
                    provider: config.provider,
                    ready: true,
                    route_label,
                    reason: None,
                    needs_model_download: false,
                    needs_api_key: false,
                    needs_endpoint: false,
                },
                Err(err) => VoiceProviderReadinessView {
                    provider: config.provider,
                    ready: false,
                    route_label,
                    reason: Some(err),
                    needs_model_download: false,
                    needs_api_key: true,
                    needs_endpoint: false,
                },
            }
        }
        VoiceProviderKind::CustomOpenAiCompat => {
            let raw_url = config.custom_base_url.as_deref().unwrap_or("");
            match validate_custom_stt_base_url(raw_url) {
                Ok(validated) => {
                    let route = ResolvedTranscriptionRoute::CustomOpenAiCompat {
                        base_url: validated,
                        api_key: None,
                        model: config.effective_api_model(),
                    };
                    VoiceProviderReadinessView {
                        provider: config.provider,
                        ready: true,
                        route_label: route.route_label(),
                        reason: None,
                        needs_model_download: false,
                        needs_api_key: false,
                        needs_endpoint: false,
                    }
                }
                Err(err) => VoiceProviderReadinessView {
                    provider: config.provider,
                    ready: false,
                    route_label: "Custom STT".to_string(),
                    reason: Some(err.to_string()),
                    needs_model_download: false,
                    needs_api_key: false,
                    needs_endpoint: true,
                },
            }
        }
    }
}

pub async fn get_voice_config_impl(state: &AppState) -> Result<VoiceConfigView, String> {
    let config = load_voice_config(state)?;
    let has_custom_api_key = load_custom_stt_api_key(state)?.is_some();
    let has_openai_api_key = has_active_api_key_with(&state.db, state.secrets.as_ref(), "openai");
    let has_groq_api_key = has_active_api_key_with(&state.db, state.secrets.as_ref(), "groq");
    let has_google_api_key = has_active_api_key_with(&state.db, state.secrets.as_ref(), "google");
    let readiness = build_provider_readiness(state, &config);
    let local_models = state.voice.list_local_model_statuses().await;

    Ok(VoiceConfigView {
        config,
        has_custom_api_key,
        has_openai_api_key,
        has_groq_api_key,
        has_google_api_key,
        readiness,
        local_models,
    })
}

pub async fn save_voice_config_impl(
    state: &AppState,
    input: SaveVoiceConfigInput,
) -> Result<VoiceConfigView, String> {
    let (mut config, custom_api_key) = input.into_voice_config();

    if let Some(ref raw_url) = config.custom_base_url {
        let validated = validate_custom_stt_base_url(raw_url).map_err(|err| err.to_string())?;
        config.custom_base_url = Some(validated);
    }

    if let Some(raw_key) = custom_api_key {
        let key =
            SecretKey::tool_api_key(VOICE_CUSTOM_STT_SECRET_ID).map_err(|err| err.to_string())?;
        let trimmed = raw_key.trim();
        if trimmed.is_empty() {
            state.secrets.delete(&key).map_err(|err| err.to_string())?;
        } else {
            state
                .secrets
                .set(&key, trimmed)
                .map_err(|err| err.to_string())?;
        }
    }

    let value = serde_json::to_value(&config).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(VOICE_CONFIG_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;

    get_voice_config_impl(state).await
}

pub fn list_audio_input_devices_impl(
    state: &AppState,
) -> Result<Vec<AudioInputDeviceView>, String> {
    state
        .voice
        .list_input_devices()
        .map_err(|err| err.to_string())
}

pub async fn get_voice_session_state_impl(state: &AppState) -> VoiceSessionState {
    state.voice.session_state().await
}

pub async fn start_voice_recording_impl(state: &AppState) -> Result<VoiceSessionState, String> {
    let config = load_voice_config(state)?;
    let route = resolve_voice_route(state, &config).map_err(|err| err.to_string())?;
    state
        .voice
        .start_recording(&config, &route)
        .await
        .map_err(|err| err.to_string())
}

pub async fn stop_voice_recording_impl(
    state: &AppState,
) -> Result<VoiceTranscriptionResult, String> {
    let config = load_voice_config(state)?;
    let route = match resolve_voice_route(state, &config) {
        Ok(route) => route,
        Err(err) => {
            // Always release the microphone if credentials/config became invalid mid-recording.
            let _ = state.voice.cancel_recording().await;
            return Err(err.to_string());
        }
    };
    state
        .voice
        .stop_recording(&config, route)
        .await
        .map_err(|err| err.to_string())
}

pub async fn cancel_voice_recording_impl(state: &AppState) -> bool {
    state.voice.cancel_recording().await
}

pub async fn download_voice_model_impl(
    state: &AppState,
    model: LocalWhisperModelId,
) -> Result<VoiceConfigView, String> {
    state
        .voice
        .download_local_model(model)
        .await
        .map_err(|err| err.to_string())?;
    get_voice_config_impl(state).await
}

pub fn cancel_voice_download_impl(state: &AppState, model: Option<LocalWhisperModelId>) -> bool {
    state.voice.cancel_local_download(model)
}

pub async fn delete_voice_model_impl(
    state: &AppState,
    model: LocalWhisperModelId,
) -> Result<VoiceConfigView, String> {
    state
        .voice
        .delete_local_model(model)
        .await
        .map_err(|err| err.to_string())?;
    get_voice_config_impl(state).await
}

pub async fn unload_voice_model_impl(state: &AppState) -> bool {
    state.voice.unload_local_model().await
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_storage::models::{CreateCredentialAccountInput, CredentialAccountKind};
    use seri_storage::secrets::MemorySecretStore;
    use seri_voice::{MockAudioCapture, MockCaptureScript, VoiceManager};
    use tempfile::tempdir;

    use super::*;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let mut state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let mock_audio = Arc::new(MockAudioCapture::new(MockCaptureScript::default()));
        state.voice = Arc::new(VoiceManager::with_audio_backend(
            dir.path().join("voice-models"),
            mock_audio,
        ));
        (dir, state)
    }

    #[tokio::test]
    async fn voice_config_persists_clamped_defaults_and_isolates_custom_key_in_keychain() {
        let (_dir, state) = test_state();

        let initial = get_voice_config_impl(&state).await.unwrap();
        assert_eq!(initial.config.provider, VoiceProviderKind::LocalWhisper);
        assert_eq!(initial.config.local_model, LocalWhisperModelId::TinyQ8);
        assert_eq!(initial.config.max_duration_secs, 120);
        assert!(!initial.readiness.ready);
        assert!(initial.readiness.needs_model_download);
        assert!(!initial.has_custom_api_key);
        assert_eq!(initial.local_models.len(), 3);

        let saved = save_voice_config_impl(
            &state,
            SaveVoiceConfigInput {
                enabled: true,
                provider: VoiceProviderKind::CustomOpenAiCompat,
                local_model: LocalWhisperModelId::LargeV3TurboQ,
                language: Some("  ES ".to_string()),
                initial_prompt: Some("x".repeat(300)),
                input_device_id: Some("mock-default".to_string()),
                api_model: Some("whisper-large-v3".to_string()),
                custom_base_url: Some("http://127.0.0.1:8080/v1/".to_string()),
                credential_id: None,
                auto_send: true,
                shortcut_enabled: true,
                max_duration_secs: 999,
                custom_api_key: Some("stt-secret-bearer-token".to_string()),
            },
        )
        .await
        .unwrap();

        assert_eq!(saved.config.language.as_deref(), Some("es"));
        assert_eq!(
            saved.config.initial_prompt.as_deref().map(str::len),
            Some(240)
        );
        assert_eq!(saved.config.max_duration_secs, 180);
        assert_eq!(
            saved.config.custom_base_url.as_deref(),
            Some("http://127.0.0.1:8080/v1")
        );
        assert!(saved.has_custom_api_key);
        assert!(saved.readiness.ready);

        let raw_setting = state
            .db
            .get_setting(VOICE_CONFIG_SETTING_KEY)
            .unwrap()
            .unwrap()
            .to_string();
        assert!(!raw_setting.contains("stt-secret-bearer-token"));

        let kept = save_voice_config_impl(
            &state,
            SaveVoiceConfigInput {
                enabled: true,
                provider: VoiceProviderKind::CustomOpenAiCompat,
                local_model: LocalWhisperModelId::TinyQ8,
                language: None,
                initial_prompt: None,
                input_device_id: None,
                api_model: None,
                custom_base_url: Some("http://127.0.0.1:8080/v1".to_string()),
                credential_id: None,
                auto_send: false,
                shortcut_enabled: true,
                max_duration_secs: 5,
                custom_api_key: None,
            },
        )
        .await
        .unwrap();
        assert!(kept.has_custom_api_key);
        assert_eq!(kept.config.max_duration_secs, 10);

        let cleared = save_voice_config_impl(
            &state,
            SaveVoiceConfigInput {
                enabled: true,
                provider: VoiceProviderKind::CustomOpenAiCompat,
                local_model: LocalWhisperModelId::TinyQ8,
                language: None,
                initial_prompt: None,
                input_device_id: None,
                api_model: None,
                custom_base_url: Some("http://127.0.0.1:8080/v1".to_string()),
                credential_id: None,
                auto_send: false,
                shortcut_enabled: true,
                max_duration_secs: 120,
                custom_api_key: Some(String::new()),
            },
        )
        .await
        .unwrap();
        assert!(!cleared.has_custom_api_key);
    }

    #[tokio::test]
    async fn byok_cloud_voice_rejects_oauth_subscriptions_and_requires_api_key() {
        let (_dir, state) = test_state();

        let sub_account = state
            .db
            .create_credential_account(CreateCredentialAccountInput {
                id: None,
                kind: CredentialAccountKind::OauthSub,
                provider_id: "openai".to_string(),
                label: "ChatGPT Plus".to_string(),
                secret_id: "openai.sub".to_string(),
                masked_hint: Some("acct_123".to_string()),
                is_default: true,
            })
            .unwrap();

        let saved = save_voice_config_impl(
            &state,
            SaveVoiceConfigInput {
                enabled: true,
                provider: VoiceProviderKind::OpenAiApi,
                local_model: LocalWhisperModelId::TinyQ8,
                language: None,
                initial_prompt: None,
                input_device_id: None,
                api_model: None,
                custom_base_url: None,
                credential_id: Some(sub_account.id.clone()),
                auto_send: false,
                shortcut_enabled: true,
                max_duration_secs: 120,
                custom_api_key: None,
            },
        )
        .await
        .unwrap();
        assert!(!saved.readiness.ready);
        assert!(saved.readiness.needs_api_key);

        let err = start_voice_recording_impl(&state).await.unwrap_err();
        assert!(err.contains("not an API key account"));

        let key_account = state
            .db
            .create_credential_account(CreateCredentialAccountInput {
                id: None,
                kind: CredentialAccountKind::ApiKey,
                provider_id: "openai".to_string(),
                label: "OpenAI Dev".to_string(),
                secret_id: "openai.dev".to_string(),
                masked_hint: Some("sk-...9999".to_string()),
                is_default: true,
            })
            .unwrap();
        state
            .secrets
            .set(
                &SecretKey::provider_api_key("openai.dev").unwrap(),
                "sk-test-openai-key",
            )
            .unwrap();

        let ready_view = save_voice_config_impl(
            &state,
            SaveVoiceConfigInput {
                enabled: true,
                provider: VoiceProviderKind::OpenAiApi,
                local_model: LocalWhisperModelId::TinyQ8,
                language: None,
                initial_prompt: None,
                input_device_id: None,
                api_model: None,
                custom_base_url: None,
                credential_id: Some(key_account.id),
                auto_send: false,
                shortcut_enabled: true,
                max_duration_secs: 120,
                custom_api_key: None,
            },
        )
        .await
        .unwrap();
        assert!(ready_view.has_openai_api_key);
        assert!(ready_view.readiness.ready);
    }
}
