use base64::Engine;
use serde::{Deserialize, Serialize};
use seri_remote::{
    evaluate_webauthn_eligibility, CreatePreviewTunnelInput, PreviewTunnelView, WebAuthnStatusView,
};
use seri_storage::models::PreviewTunnelRecord;
use seri_storage::redact::redact_text;
use seri_terminal::{TerminalActivityState, TerminalReadRequest, TerminalReadView};
use tokio_util::sync::CancellationToken;

use crate::credentials::collect_known_secret_literals;
use crate::state::AppState;

const MAX_REMOTE_AUDIO_BYTES: usize = 12 * 1024 * 1024;
const MAX_PEEK_TAIL_LINES: u32 = 400;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalPeekSnapshot {
    pub terminal_id: String,
    pub label: String,
    pub current_cwd: String,
    pub activity_kind: String,
    pub is_secret_blind: bool,
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAudioTranscriptionView {
    pub text: String,
    pub route_label: String,
}

pub async fn create_preview_tunnel_impl(
    state: &AppState,
    input: CreatePreviewTunnelInput,
) -> Result<PreviewTunnelView, String> {
    let bind_mode = state.remote.config().bind_mode;
    let view = state
        .preview_tunnels
        .create_tunnel(input, bind_mode)
        .await
        .map_err(|err| err.to_string())?;

    let record = PreviewTunnelRecord {
        id: view.id.clone(),
        session_id: view.session_id.clone(),
        target_port: view.target_port,
        listen_port: view.listen_port,
        label: view.label.clone(),
        created_at_ms: view.created_at_ms,
        expires_at_ms: view.expires_at_ms,
        revoked_at_ms: None,
    };
    let db = state.db.clone();
    let _ = tokio::task::spawn_blocking(move || db.insert_preview_tunnel(&record)).await;

    Ok(view)
}

pub async fn list_preview_tunnels_impl(state: &AppState) -> Vec<PreviewTunnelView> {
    state.preview_tunnels.list_active().await
}

pub async fn revoke_preview_tunnel_impl(state: &AppState, tunnel_id: &str) -> Result<bool, String> {
    let revoked = state.preview_tunnels.revoke(tunnel_id).await;
    let db = state.db.clone();
    let tid = tunnel_id.trim().to_string();
    let db_revoked = tokio::task::spawn_blocking(move || db.revoke_preview_tunnel_record(&tid))
        .await
        .map_err(|err| err.to_string())?
        .unwrap_or(false);
    Ok(revoked || db_revoked)
}

pub fn get_webauthn_status_impl(state: &AppState) -> WebAuthnStatusView {
    let cfg = state.remote.config();
    evaluate_webauthn_eligibility(cfg.public_base_url.as_deref())
}

fn activity_kind_label(activity: &TerminalActivityState) -> &'static str {
    match activity {
        TerminalActivityState::Starting => "starting",
        TerminalActivityState::PromptReady => "prompt-ready",
        TerminalActivityState::Running { .. } => "running",
        TerminalActivityState::AwaitingInput { .. } => "awaiting-input",
        TerminalActivityState::AltScreenTui { .. } => "alt-screen-tui",
        TerminalActivityState::Exited { .. } => "exited",
        TerminalActivityState::Stopped => "stopped",
    }
}

pub fn peek_terminal_snapshot_impl(
    state: &AppState,
    terminal_id: &str,
    tail_lines: Option<u32>,
) -> Result<TerminalPeekSnapshot, String> {
    let meta = state
        .terminals
        .get_meta(terminal_id)
        .map_err(|err| err.to_string())?;

    let is_secret_blind = meta.lease.is_secret_blind()
        || matches!(
            meta.activity,
            TerminalActivityState::AwaitingInput {
                sensitive: true,
                ..
            }
        );

    if is_secret_blind {
        return Ok(TerminalPeekSnapshot {
            terminal_id: meta.id,
            label: meta.label,
            current_cwd: meta.current_cwd,
            activity_kind: activity_kind_label(&meta.activity).to_string(),
            is_secret_blind: true,
            text: "[Live peek paused: terminal is awaiting sensitive input on the host.]"
                .to_string(),
            truncated: false,
        });
    }

    let limit = tail_lines.unwrap_or(120).clamp(10, MAX_PEEK_TAIL_LINES);
    let snap = state
        .terminals
        .read_snapshot(
            terminal_id,
            None,
            &TerminalReadRequest {
                view: TerminalReadView::Scrollback,
                limit_lines: limit,
                advance_cursor: false,
                ..Default::default()
            },
            &[],
        )
        .map_err(|err| err.to_string())?;

    let known_secrets = collect_known_secret_literals(state);
    let mut sanitized = redact_text(&snap.content).text;
    for secret in known_secrets {
        let trimmed = secret.trim();
        if trimmed.len() >= 12 && sanitized.contains(trimmed) {
            sanitized = sanitized.replace(trimmed, "[redacted:known-secret]");
        }
    }

    Ok(TerminalPeekSnapshot {
        terminal_id: meta.id,
        label: meta.label,
        current_cwd: meta.current_cwd,
        activity_kind: activity_kind_label(&meta.activity).to_string(),
        is_secret_blind: false,
        text: sanitized,
        truncated: snap.truncated,
    })
}

pub async fn transcribe_remote_audio_impl(
    state: &AppState,
    audio_b64: &str,
    mime_type: Option<&str>,
    filename: Option<&str>,
) -> Result<RemoteAudioTranscriptionView, String> {
    let trimmed = audio_b64.trim();
    if trimmed.is_empty() {
        return Err("Audio payload is empty.".to_string());
    }
    let payload = trimmed
        .split_once(",")
        .map(|(_, b64)| b64)
        .unwrap_or(trimmed);
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .map_err(|err| format!("Invalid base64 audio payload: {err}"))?;
    if decoded.is_empty() {
        return Err("Decoded audio payload is empty.".to_string());
    }
    if decoded.len() > MAX_REMOTE_AUDIO_BYTES {
        return Err("Audio recording exceeds the 12 MiB limit.".to_string());
    }

    let config = crate::voice::load_voice_config(state)?;
    let route = crate::voice::resolve_voice_route(state, &config).map_err(|err| err.to_string())?;
    let route_label = route.route_label();
    let effective_mime = mime_type
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("audio/webm");

    let text = state
        .voice
        .transcribe_audio_bytes(
            decoded,
            filename,
            effective_mime,
            &config,
            route,
            CancellationToken::new(),
        )
        .await
        .map_err(|err| err.to_string())?;

    Ok(RemoteAudioTranscriptionView { text, route_label })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_remote::CreatePreviewTunnelInput;
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[tokio::test]
    async fn preview_tunnel_lifecycle_creates_lists_and_revokes() {
        let (_dir, state) = test_state();
        let created = create_preview_tunnel_impl(
            &state,
            CreatePreviewTunnelInput {
                target_port: 3000,
                target_host: Some("127.0.0.1".to_string()),
                session_id: None,
                label: Some("Next.js Dev".to_string()),
                ttl_seconds: Some(300),
            },
        )
        .await
        .unwrap();

        assert_eq!(created.target_port, 3000);
        assert_ne!(created.listen_port, 3000);
        assert_ne!(created.listen_port, state.remote.config().port);
        assert_eq!(created.label.as_deref(), Some("Next.js Dev"));

        let listed = list_preview_tunnels_impl(&state).await;
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, created.id);

        assert!(revoke_preview_tunnel_impl(&state, &created.id)
            .await
            .unwrap());
        assert!(list_preview_tunnels_impl(&state).await.is_empty());
    }

    #[tokio::test]
    async fn preview_tunnel_blocks_ssrf_and_imds_targets() {
        let (_dir, state) = test_state();
        let err = create_preview_tunnel_impl(
            &state,
            CreatePreviewTunnelInput {
                target_port: 8080,
                target_host: Some("169.254.169.254".to_string()),
                session_id: None,
                label: None,
                ttl_seconds: None,
            },
        )
        .await
        .unwrap_err();
        assert!(err.contains("SSRF") || err.contains("loopback"));
    }

    #[test]
    fn webauthn_status_defaults_to_ineligible_without_https_domain() {
        let (_dir, state) = test_state();
        let status = get_webauthn_status_impl(&state);
        assert!(!status.eligible);
        assert!(status.rp_id.is_none());
    }
}
