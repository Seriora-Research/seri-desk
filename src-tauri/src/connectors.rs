use std::collections::BTreeMap;
use std::sync::Arc;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_connectors::{
    extract_primary_token, google_workspace_scopes, import_github_cli_token,
    import_google_workspace_cli_token, resolve_google_oauth_client, run_mcp_oauth_pkce_flow,
    run_standard_oauth_pkce_flow, AuthFlowSpec, BoxFuture, BridgeRoutingPolicy, BridgedTurnRequest,
    BridgedTurnResult, ConnectorAccountView, ConnectorAuthProgressEvent, ConnectorContext,
    ConnectorHealthResult, ConnectorOverview, ConnectorStatus, ConnectorStatusChangedEvent,
    ConnectorToolView, DownloadedAttachment, GoogleWorkspaceAccountConfig,
    GoogleWorkspaceSecretRecord, McpConnectorAccountConfig, McpOAuthFlowOptions,
    PairingChallengeView, PendingPairingCandidate, StandardOAuthPkceOptions, TurnDispatchBridge,
    VerifiedIdentity,
};
use seri_core::{InterruptResponse, TurnEvent};
use seri_providers::{CredentialKind, ReasoningEffort};
use seri_storage::models::{
    ConnectorAccountRecord, ConnectorBindingKind, ConnectorBindingRecord,
    CreateConnectorAccountInput, CreateIntegrationThreadInput, IntegrationThreadKind,
    SessionSummary, UpdateConnectorAccountInput, UpdateIntegrationThreadInput,
    UpsertConnectorBindingInput, UpsertConnectorSessionLinkInput, GENERAL_PROJECT_ID,
};
use seri_storage::secrets::{mask_secret, SecretKey};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::automation::{
    resolve_project_default_route, resolve_scheduled_model_route, resolve_session_pinned_route,
    ScheduledModelRoute, SessionRouteLookup,
};
use crate::chat::routing::{credential_kind_to_str, reasoning_effort_to_str};
use crate::credentials::subscription_service_display_name;
use crate::state::AppState;

pub const CONNECTOR_STATUS_CHANGED_EVENT: &str = "seri:connector-status-changed";
pub const CONNECTOR_AUTH_PROGRESS_EVENT: &str = "seri:connector-auth-progress";

pub struct AppTurnDispatchBridge {
    state: AppState,
}

impl AppTurnDispatchBridge {
    pub fn new(state: AppState) -> Self {
        Self { state }
    }
}

fn extract_final_assistant_text(view: &crate::chat::SessionTranscriptView) -> String {
    for msg in view.messages.iter().rev() {
        if msg.role != "assistant" {
            continue;
        }
        let combined: String = msg
            .parts
            .iter()
            .filter_map(|p| match p {
                crate::chat::MessagePartView::Text { text } => {
                    let t = text.trim();
                    (!t.is_empty()).then_some(t)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !combined.is_empty() {
            return combined;
        }
    }
    String::new()
}

pub(crate) fn resolve_bridged_turn_route(
    state: &AppState,
    session_id: &str,
    project_id: &str,
) -> Result<ScheduledModelRoute, String> {
    if let Ok(Some(session)) = state.db.get_session(session_id) {
        match resolve_session_pinned_route(state, &session) {
            SessionRouteLookup::Found(route) => return Ok(route),
            SessionRouteLookup::UnavailableSubscription {
                provider_id,
                model_id,
                ..
            } => {
                return Err(format!(
                    "Chat bridge reply blocked: this conversation is pinned to {} subscription ({provider_id}/{model_id}), which is expired or disconnected. Reconnect it in Settings; chat bridges never silently fall back to a metered API key or another account.",
                    subscription_service_display_name(&provider_id),
                ));
            }
            SessionRouteLookup::None => {}
        }

        if let Some(parent_id) = session
            .parent_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if let Ok(Some(parent)) = state.db.get_session(parent_id) {
                match resolve_session_pinned_route(state, &parent) {
                    SessionRouteLookup::Found(route) => return Ok(route),
                    SessionRouteLookup::UnavailableSubscription {
                        provider_id,
                        model_id,
                        ..
                    } => {
                        return Err(format!(
                            "Chat bridge reply blocked: the parent conversation is pinned to {} subscription ({provider_id}/{model_id}), which is expired or disconnected. Reconnect it in Settings; chat bridges never silently fall back to a metered API key or another account.",
                            subscription_service_display_name(&provider_id),
                        ));
                    }
                    SessionRouteLookup::None => {}
                }
            }
        }
    }

    match resolve_project_default_route(state, project_id) {
        SessionRouteLookup::Found(route) => return Ok(route),
        SessionRouteLookup::UnavailableSubscription {
            provider_id,
            model_id,
            ..
        } => {
            return Err(format!(
                "Chat bridge reply blocked: this project's default route is pinned to {} subscription ({provider_id}/{model_id}), which is expired or disconnected. Reconnect it in Settings; chat bridges never silently fall back to a metered API key or another account.",
                subscription_service_display_name(&provider_id),
            ));
        }
        SessionRouteLookup::None => {}
    }

    resolve_scheduled_model_route(state, project_id)
}

impl TurnDispatchBridge for AppTurnDispatchBridge {
    fn run_bridged_turn<'a>(
        &'a self,
        req: BridgedTurnRequest,
        on_event: Arc<dyn Fn(TurnEvent) + Send + Sync>,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<BridgedTurnResult, String>> {
        let state = self.state.clone();
        Box::pin(async move {
            let route = resolve_bridged_turn_route(&state, &req.session_id, &req.project_id)?;

            let cancel_state = state.clone();
            let cancel_sid = req.session_id.clone();
            let cancel_tok = cancel.clone();
            let cancel_guard = tokio::spawn(async move {
                cancel_tok.cancelled().await;
                let _ = crate::chat::cancel_turn_impl(&cancel_state, &cancel_sid).await;
            });

            let ui_state = state.clone();
            let ui_sid = req.session_id.clone();
            let ui_pid = req.project_id.clone();
            let send_input = crate::chat::SendChatInput {
                session_id: req.session_id.clone(),
                text: req.prompt_text,
                attachment_shas: Vec::new(),
                provider_id: route.provider_id,
                model_id: route.model_id,
                credential_kind: route.credential_kind,
                credential_id: route.credential_id,
                reasoning_effort: route.reasoning_effort,
                max_duration_secs: None,
                plan_mode: false,
                context_window: None,
                speed_mode: None,
            };
            let origin = crate::chat::TurnOriginMeta {
                hop_depth: 0,
                correlation_id: Some(format!("connector:{}:{}", req.connector_id, req.account_id)),
                is_background_mailbox: true,
                is_recovery_continuation: false,
                tool_turn_origin: seri_tools::TurnOrigin::ExternalConnector {
                    connector_id: req.connector_id,
                    respect_chat_permissions: req.respect_chat_permissions,
                },
                start_tainted_untrusted: false,
            };

            let result =
                crate::chat::execute_session_turn_impl(&state, send_input, origin, move |event| {
                    ui_state.emit_background_turn_event(&ui_sid, &ui_pid, event.clone());
                    on_event(event);
                })
                .await;

            cancel_guard.abort();
            let transcript = result?;
            Ok(BridgedTurnResult {
                final_assistant_text: extract_final_assistant_text(&transcript),
            })
        })
    }

    fn resolve_interrupt<'a>(
        &'a self,
        session_id: &'a str,
        interrupt_id: &'a str,
        response: InterruptResponse,
    ) -> BoxFuture<'a, Result<(), String>> {
        let state = self.state.clone();
        let sid = session_id.to_string();
        let iid = interrupt_id.to_string();
        Box::pin(
            async move { crate::chat::resolve_interrupt_impl(&state, &sid, &iid, response).await },
        )
    }

    fn emit_status_changed(&self, event: ConnectorStatusChangedEvent) {
        self.state
            .emit_ui_event(CONNECTOR_STATUS_CHANGED_EVENT, &event);
    }

    fn emit_auth_progress(&self, event: ConnectorAuthProgressEvent) {
        self.state
            .emit_ui_event(CONNECTOR_AUTH_PROGRESS_EVENT, &event);
    }

    fn transcribe_audio<'a>(
        &'a self,
        audio: DownloadedAttachment,
    ) -> BoxFuture<'a, Result<String, String>> {
        let state = self.state.clone();
        Box::pin(async move {
            let config = crate::voice::load_voice_config(&state)?;
            if !config.enabled {
                return Err(
                    "Voice transcription is disabled. Enable it in Settings -> Voice to transcribe voice notes."
                        .to_string(),
                );
            }
            let route = crate::voice::resolve_voice_route(&state, &config)
                .map_err(|err| err.to_string())?;
            state
                .voice
                .transcribe_audio_bytes(
                    audio.bytes,
                    audio.filename.as_deref(),
                    &audio.mime_type,
                    &config,
                    route,
                    CancellationToken::new(),
                )
                .await
                .map_err(|err| err.to_string())
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StartConnectorOAuthInput {
    pub connector_id: String,
    pub auth_mode_id: String,
    pub label: Option<String>,
    #[serde(default)]
    pub read_only: bool,
    pub custom_client_id: Option<String>,
    #[serde(default)]
    pub custom_client_secret: Option<String>,
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConnectConnectorSecretInput {
    pub connector_id: String,
    pub auth_mode_id: String,
    pub label: Option<String>,
    #[serde(default)]
    pub secrets: BTreeMap<String, String>,
    #[serde(default)]
    pub config: BTreeMap<String, String>,
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportConnectorLocalInput {
    pub connector_id: String,
    pub auth_mode_id: String,
    pub label: Option<String>,
    pub project_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateConnectorAccountCmdInput {
    pub account_id: String,
    pub label: Option<String>,
    pub enabled: Option<bool>,
    pub config_json: Option<String>,
}

pub fn build_connector_context(
    state: &AppState,
    account: ConnectorAccountRecord,
) -> ConnectorContext {
    ConnectorContext {
        account,
        db: state.db.clone(),
        secrets: Arc::clone(&state.secrets),
        oauth: state.oauth.clone(),
        mcp: state.mcp.clone(),
        http: state.provider_client.http_client().clone(),
        allow_http_loopback: cfg!(debug_assertions)
            || std::env::var("SERI_ALLOW_LOOPBACK_CONNECTORS")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false),
    }
}

fn emit_status_changed(
    state: &AppState,
    account_id: &str,
    connector_id: &str,
    status: ConnectorStatus,
    last_error: Option<String>,
) {
    state.emit_ui_event(
        CONNECTOR_STATUS_CHANGED_EVENT,
        &ConnectorStatusChangedEvent {
            account_id: account_id.to_string(),
            connector_id: connector_id.to_string(),
            status,
            last_error,
        },
    );
}

fn emit_auth_progress(state: &AppState, event: &ConnectorAuthProgressEvent) {
    state.emit_ui_event(CONNECTOR_AUTH_PROGRESS_EVENT, event);
}

fn register_auth_cancel(state: &AppState, connector_id: &str) -> CancellationToken {
    let cancel = CancellationToken::new();
    if let Ok(mut map) = state.connector_auth_cancels.lock() {
        if let Some(prev) = map.insert(connector_id.to_string(), cancel.clone()) {
            prev.cancel();
        }
    }
    cancel
}

fn clear_auth_cancel(state: &AppState, connector_id: &str) {
    if let Ok(mut map) = state.connector_auth_cancels.lock() {
        map.remove(connector_id);
    }
}

fn create_default_tool_binding(
    state: &AppState,
    account: &ConnectorAccountRecord,
    project_id: Option<&str>,
) {
    let target_project = project_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(GENERAL_PROJECT_ID);
    let _ = state
        .db
        .upsert_connector_binding(UpsertConnectorBindingInput {
            id: None,
            account_id: account.id.clone(),
            project_id: target_project.to_string(),
            kind: ConnectorBindingKind::Tools,
            enabled: true,
            external_scope_json: "{}".to_string(),
            routing_policy_json: "{}".to_string(),
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CredentialStorageKind {
    PublicMcp,
    McpOAuth,
    OAuthPkce,
    SocketMode,
    ConnectorSecret,
}

fn credential_storage_kind(auth_kind: &str) -> CredentialStorageKind {
    match auth_kind.trim() {
        "public-mcp" => CredentialStorageKind::PublicMcp,
        "mcp-oauth" => CredentialStorageKind::McpOAuth,
        "oauth-pkce" => CredentialStorageKind::OAuthPkce,
        "socket-mode" => CredentialStorageKind::SocketMode,
        _ => CredentialStorageKind::ConnectorSecret,
    }
}

fn normalize_mcp_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn extract_real_external_id(external_identity_json: &str, account_id: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(external_identity_json).ok()?;
    let raw = parsed
        .get("externalId")
        .or_else(|| parsed.get("external_id"))
        .and_then(Value::as_str)?
        .trim();
    if raw.is_empty() || raw == account_id {
        return None;
    }
    Some(raw.to_ascii_lowercase())
}

fn extract_jwt_identity_key(token: &str) -> Option<String> {
    let mut parts = token.trim().split('.');
    let _header = parts.next()?;
    let payload_b64 = parts.next()?;
    let _sig = parts.next()?;
    if parts.next().is_some() || payload_b64.is_empty() {
        return None;
    }
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload_b64)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(payload_b64))
        .ok()?;
    let claims: Value = serde_json::from_slice(&decoded).ok()?;
    let obj = claims.as_object()?;
    let subject = obj
        .get("sub")
        .or_else(|| obj.get("email"))
        .or_else(|| obj.get("user_id"))
        .or_else(|| obj.get("uid"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let iss = obj
        .get("iss")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let org = obj
        .get("org_id")
        .or_else(|| obj.get("tenant_id"))
        .or_else(|| obj.get("workspace_id"))
        .or_else(|| obj.get("account_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    Some(format!(
        "jwt:{}:{}:{}",
        iss.to_ascii_lowercase(),
        subject.to_ascii_lowercase(),
        org.to_ascii_lowercase()
    ))
}

struct DedupeProbe<'a> {
    connector_id: &'a str,
    auth_kind: &'a str,
    exclude_account_id: Option<&'a str>,
    external_id: Option<&'a str>,
    primary_secret: Option<&'a str>,
    mcp_url: Option<&'a str>,
    read_only: Option<bool>,
    label: Option<&'a str>,
}

fn find_matching_existing_account(
    state: &AppState,
    probe: &DedupeProbe<'_>,
) -> Option<ConnectorAccountRecord> {
    let target_storage = credential_storage_kind(probe.auth_kind);
    let normalized_ext_id = probe
        .external_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let normalized_mcp_url = probe.mcp_url.map(normalize_mcp_url);
    let normalized_label = probe
        .label
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let candidates: Vec<ConnectorAccountRecord> = state
        .db
        .list_connector_accounts()
        .ok()?
        .into_iter()
        .filter(|acc| {
            acc.connector_id == probe.connector_id
                && probe.exclude_account_id != Some(acc.id.as_str())
                && credential_storage_kind(&acc.auth_kind) == target_storage
        })
        .collect();

    if candidates.is_empty() {
        return None;
    }

    // 1. Authoritative platform identity match (Google sub, Telegram/Discord/Slack/WhatsApp ID, GitHub handle, JWT sub).
    if let Some(ref target_ext_id) = normalized_ext_id {
        if let Some(found) = candidates.iter().find(|acc| {
            extract_real_external_id(&acc.external_identity_json, &acc.id)
                .is_some_and(|existing_id| existing_id == *target_ext_id)
        }) {
            return Some(found.clone());
        }
    }

    // 2. Public zero-auth MCP match: one connection per normalized endpoint + read_only mode.
    if target_storage == CredentialStorageKind::PublicMcp {
        if let Some(ref target_url) = normalized_mcp_url {
            if let Some(found) = candidates.iter().find(|acc| {
                let cfg: McpConnectorAccountConfig =
                    serde_json::from_str(&acc.config_json).unwrap_or_default();
                normalize_mcp_url(&cfg.mcp_url) == *target_url
                    && probe.read_only.is_none_or(|ro| cfg.read_only == ro)
            }) {
                return Some(found.clone());
            }
        }
    }

    // 3. Exact credential token match for secret-based connectors (GitHub CLI/PAT, API keys, bot tokens).
    if let Some(target_secret) = probe
        .primary_secret
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if matches!(
            target_storage,
            CredentialStorageKind::ConnectorSecret | CredentialStorageKind::SocketMode
        ) {
            for acc in &candidates {
                if let Ok(key) = SecretKey::connector_credential(&acc.secret_id) {
                    if let Ok(Some(existing_raw)) = state.secrets.get(&key) {
                        if extract_primary_token(&existing_raw) == target_secret {
                            return Some(acc.clone());
                        }
                    }
                }
            }
        }
    }

    // 4. Opaque-token MCP OAuth reconnect: same endpoint, mode, and label with no distinct JWT subject.
    if target_storage == CredentialStorageKind::McpOAuth && normalized_ext_id.is_none() {
        if let (Some(ref target_url), Some(ref target_label)) =
            (&normalized_mcp_url, &normalized_label)
        {
            if let Some(found) = candidates.iter().find(|acc| {
                let cfg: McpConnectorAccountConfig =
                    serde_json::from_str(&acc.config_json).unwrap_or_default();
                extract_real_external_id(&acc.external_identity_json, &acc.id).is_none()
                    && normalize_mcp_url(&cfg.mcp_url) == *target_url
                    && probe.read_only.is_none_or(|ro| cfg.read_only == ro)
                    && acc.label.trim().to_ascii_lowercase() == *target_label
            }) {
                return Some(found.clone());
            }
        }
    }

    None
}

fn attach_external_id_to_identity(
    mut identity: VerifiedIdentity,
    fallback_external_id: Option<&str>,
    account_id: &str,
) -> VerifiedIdentity {
    if let Some(ext_id) = fallback_external_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if identity.external_id.trim().is_empty() || identity.external_id == account_id {
            identity.external_id = ext_id.to_string();
        }
    }
    identity
}

pub fn list_connectors_overview_impl(state: &AppState) -> Result<ConnectorOverview, String> {
    let descriptors = state.connectors_registry.descriptors();
    let accounts = state
        .db
        .list_connector_accounts()
        .map_err(|err| err.to_string())?
        .into_iter()
        .map(ConnectorAccountView::from)
        .collect();
    let bindings = state
        .db
        .list_connector_bindings()
        .map_err(|err| err.to_string())?;
    Ok(ConnectorOverview {
        descriptors,
        accounts,
        bindings,
    })
}

pub async fn start_connector_oauth_impl<F>(
    state: &AppState,
    input: StartConnectorOAuthInput,
    open_browser: F,
) -> Result<ConnectorAccountView, String>
where
    F: Fn(&str) + Send + Sync + 'static,
{
    let connector = state
        .connectors_registry
        .get(&input.connector_id)
        .ok_or_else(|| format!("Unknown connector '{}'", input.connector_id))?;
    let desc = connector.descriptor().clone();
    let mode = desc
        .auth_modes
        .iter()
        .find(|m| m.id == input.auth_mode_id)
        .ok_or_else(|| {
            format!(
                "Connector '{}' does not support auth mode '{}'",
                input.connector_id, input.auth_mode_id
            )
        })?
        .clone();

    if let AuthFlowSpec::OAuthPkce {
        authorize_url,
        token_url,
        client_id: default_client_id,
        scopes,
        ..
    } = &mode.flow
    {
        let (resolved_id, resolved_secret) = if input.connector_id == "google-workspace" {
            resolve_google_oauth_client(
                input.custom_client_id.as_deref(),
                input.custom_client_secret.as_deref(),
            )
        } else {
            (
                input
                    .custom_client_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .or_else(|| default_client_id.clone()),
                input
                    .custom_client_secret
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned),
            )
        };
        let client_id = resolved_id.ok_or_else(|| {
            format!(
                "OAuth Client ID for '{}' is not configured. Open Advanced OAuth options to supply your own Desktop App Client ID, or set SERI_GOOGLE_OAUTH_CLIENT_ID.",
                desc.display_name
            )
        })?;
        let effective_scopes = if input.connector_id == "google-workspace" {
            google_workspace_scopes(input.read_only)
        } else {
            scopes.clone()
        };

        let secret_id = format!(
            "conn-{}-{}",
            input.connector_id,
            &Uuid::new_v4().simple().to_string()[..12]
        );
        let cancel = register_auth_cancel(state, &input.connector_id);
        let mut opts = StandardOAuthPkceOptions::new(
            authorize_url.clone(),
            token_url.clone(),
            client_id.clone(),
            effective_scopes,
        );
        opts.client_secret = resolved_secret.clone();
        if input.connector_id == "google-workspace" {
            opts.extra_auth_params = vec![
                ("access_type".to_string(), "offline".to_string()),
                ("prompt".to_string(), "consent".to_string()),
            ];
        }
        opts.allow_http_loopback = cfg!(debug_assertions)
            || std::env::var("SERI_ALLOW_LOOPBACK_CONNECTORS")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);

        let state_for_url = state.clone();
        let conn_id_for_url = input.connector_id.clone();
        let grant_res = run_standard_oauth_pkce_flow(
            opts,
            move |auth_url| {
                emit_auth_progress(
                    &state_for_url,
                    &ConnectorAuthProgressEvent::OAuthUrlReady {
                        connector_id: conn_id_for_url.clone(),
                        authorize_url: auth_url.to_string(),
                    },
                );
                open_browser(auth_url);
                Ok(())
            },
            cancel,
        )
        .await;
        clear_auth_cancel(state, &input.connector_id);

        let grant = match grant_res {
            Ok(g) => g,
            Err(err) => {
                emit_auth_progress(
                    state,
                    &ConnectorAuthProgressEvent::Failed {
                        connector_id: input.connector_id.clone(),
                        message: err.to_string(),
                    },
                );
                return Err(err.to_string());
            }
        };

        let secret_record = GoogleWorkspaceSecretRecord {
            access_token: grant.access_token,
            refresh_token: grant.refresh_token,
            expires_at_ms: grant.expires_at_ms,
            client_id: Some(client_id),
            client_secret: resolved_secret,
            token_url: Some(token_url.clone()),
        };
        let secret_key =
            SecretKey::connector_credential(&secret_id).map_err(|err| err.to_string())?;
        let payload = serde_json::to_string(&secret_record).map_err(|err| err.to_string())?;
        state
            .secrets
            .set(&secret_key, &payload)
            .map_err(|err| err.to_string())?;

        let cfg = GoogleWorkspaceAccountConfig {
            read_only: input.read_only,
            api_base_override: None,
        };
        let config_json = serde_json::to_string(&cfg).map_err(|err| err.to_string())?;
        let label = input
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| desc.display_name.clone());

        let account = state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: input.connector_id.clone(),
                label,
                auth_kind: "oauth-pkce".to_string(),
                secret_id,
                masked_hint: Some("OAuth 2.0 PKCE".to_string()),
                external_identity_json: "{}".to_string(),
                config_json: config_json.clone(),
                enabled: true,
                status: ConnectorStatus::Connected.as_str().to_string(),
            })
            .map_err(|err| {
                let _ = state.secrets.delete(&secret_key);
                err.to_string()
            })?;

        if mode.unlocked_capabilities.tools {
            create_default_tool_binding(state, &account, input.project_id.as_deref());
        }

        let ctx = build_connector_context(state, account.clone());
        let verified_identity = connector
            .verify_account(&ctx, CancellationToken::new())
            .await
            .ok();
        let verified_ext_id = verified_identity
            .as_ref()
            .map(|id| id.external_id.as_str())
            .filter(|id| !id.trim().is_empty() && *id != account.id);

        let final_account = if let Some(existing) = find_matching_existing_account(
            state,
            &DedupeProbe {
                connector_id: &input.connector_id,
                auth_kind: "oauth-pkce",
                exclude_account_id: Some(&account.id),
                external_id: verified_ext_id,
                primary_secret: None,
                mcp_url: None,
                read_only: None,
                label: None,
            },
        ) {
            if let Ok(existing_key) = SecretKey::connector_credential(&existing.secret_id) {
                let _ = state.secrets.set(&existing_key, &payload);
            }
            let _ = state.db.delete_connector_account(&account.id);
            let _ = state.secrets.delete(&secret_key);
            let id_json = verified_identity
                .as_ref()
                .and_then(|id| serde_json::to_string(id).ok());
            let updated = state
                .db
                .update_connector_account(
                    &existing.id,
                    UpdateConnectorAccountInput {
                        external_identity_json: id_json,
                        masked_hint: verified_identity
                            .as_ref()
                            .and_then(|id| id.masked_hint.clone())
                            .map(Some),
                        config_json: Some(config_json),
                        enabled: Some(true),
                        status: Some(ConnectorStatus::Connected.as_str().to_string()),
                        last_error: Some(None),
                        ..Default::default()
                    },
                )
                .unwrap_or(existing);
            if mode.unlocked_capabilities.tools {
                create_default_tool_binding(state, &updated, input.project_id.as_deref());
            }
            updated
        } else if let Some(identity) = verified_identity {
            let id_json = serde_json::to_string(&identity).unwrap_or_else(|_| "{}".to_string());
            state
                .db
                .update_connector_account(
                    &account.id,
                    UpdateConnectorAccountInput {
                        external_identity_json: Some(id_json),
                        masked_hint: Some(identity.masked_hint.or(account.masked_hint.clone())),
                        status: Some(ConnectorStatus::Connected.as_str().to_string()),
                        last_error: Some(None),
                        ..Default::default()
                    },
                )
                .unwrap_or(account)
        } else {
            account
        };

        emit_status_changed(
            state,
            &final_account.id,
            &final_account.connector_id,
            ConnectorStatus::Connected,
            None,
        );
        emit_auth_progress(
            state,
            &ConnectorAuthProgressEvent::Completed {
                connector_id: final_account.connector_id.clone(),
                account_id: final_account.id.clone(),
            },
        );
        return Ok(ConnectorAccountView::from(final_account));
    }

    if let AuthFlowSpec::PublicMcp {
        mcp_endpoint_url, ..
    } = &mode.flow
    {
        let cfg = McpConnectorAccountConfig {
            mcp_url: mcp_endpoint_url.clone(),
            read_only: input.read_only,
            oauth: None,
            auth_header_name: None,
            auth_header_prefix: None,
        };
        let config_json = serde_json::to_string(&cfg).map_err(|err| err.to_string())?;
        let label = input
            .label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| desc.display_name.clone());

        let account = if let Some(existing) = find_matching_existing_account(
            state,
            &DedupeProbe {
                connector_id: &input.connector_id,
                auth_kind: "public-mcp",
                exclude_account_id: None,
                external_id: None,
                primary_secret: None,
                mcp_url: Some(mcp_endpoint_url),
                read_only: Some(input.read_only),
                label: Some(&label),
            },
        ) {
            state
                .db
                .update_connector_account(
                    &existing.id,
                    UpdateConnectorAccountInput {
                        config_json: Some(config_json),
                        enabled: Some(true),
                        status: Some(ConnectorStatus::Connected.as_str().to_string()),
                        last_error: Some(None),
                        ..Default::default()
                    },
                )
                .unwrap_or(existing)
        } else {
            let secret_id = format!(
                "public-{}-{}",
                input.connector_id,
                &Uuid::new_v4().simple().to_string()[..12]
            );
            state
                .db
                .create_connector_account(CreateConnectorAccountInput {
                    id: None,
                    connector_id: input.connector_id.clone(),
                    label,
                    auth_kind: "public-mcp".to_string(),
                    secret_id,
                    masked_hint: Some("Public MCP".to_string()),
                    external_identity_json: "{}".to_string(),
                    config_json,
                    enabled: true,
                    status: ConnectorStatus::Connected.as_str().to_string(),
                })
                .map_err(|err| err.to_string())?
        };

        if mode.unlocked_capabilities.tools {
            create_default_tool_binding(state, &account, input.project_id.as_deref());
        }

        let ctx = build_connector_context(state, account.clone());
        let final_account = match connector
            .verify_account(&ctx, CancellationToken::new())
            .await
        {
            Ok(identity) => {
                let id_json = serde_json::to_string(&identity).unwrap_or_else(|_| "{}".to_string());
                state
                    .db
                    .update_connector_account(
                        &account.id,
                        UpdateConnectorAccountInput {
                            external_identity_json: Some(id_json),
                            status: Some(ConnectorStatus::Connected.as_str().to_string()),
                            last_error: Some(None),
                            ..Default::default()
                        },
                    )
                    .unwrap_or(account)
            }
            Err(_) => account,
        };

        emit_status_changed(
            state,
            &final_account.id,
            &final_account.connector_id,
            ConnectorStatus::Connected,
            None,
        );
        emit_auth_progress(
            state,
            &ConnectorAuthProgressEvent::Completed {
                connector_id: final_account.connector_id.clone(),
                account_id: final_account.id.clone(),
            },
        );
        return Ok(ConnectorAccountView::from(final_account));
    }

    let (mcp_endpoint_url, fallback_scopes) = match &mode.flow {
        AuthFlowSpec::McpOAuth {
            mcp_endpoint_url,
            readonly_endpoint_url,
            fallback_scopes,
            ..
        } => {
            let url = if input.read_only {
                readonly_endpoint_url
                    .clone()
                    .unwrap_or_else(|| mcp_endpoint_url.clone())
            } else {
                mcp_endpoint_url.clone()
            };
            (url, fallback_scopes.clone())
        }
        _ => {
            return Err(format!(
                "Auth mode '{}' for '{}' does not use MCP OAuth",
                input.auth_mode_id, input.connector_id
            ));
        }
    };

    let secret_id = format!(
        "conn-{}-{}",
        input.connector_id,
        &Uuid::new_v4().simple().to_string()[..12]
    );
    let cancel = register_auth_cancel(state, &input.connector_id);
    let mut opts = McpOAuthFlowOptions::new(mcp_endpoint_url.clone());
    opts.fallback_scopes = fallback_scopes;
    opts.custom_client_id = input.custom_client_id.clone();
    opts.allow_http_loopback = cfg!(debug_assertions)
        || std::env::var("SERI_ALLOW_LOOPBACK_CONNECTORS")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

    let state_for_url = state.clone();
    let conn_id_for_url = input.connector_id.clone();
    let flow_res = run_mcp_oauth_pkce_flow(
        opts,
        secret_id.clone(),
        move |authorize_url| {
            emit_auth_progress(
                &state_for_url,
                &ConnectorAuthProgressEvent::OAuthUrlReady {
                    connector_id: conn_id_for_url.clone(),
                    authorize_url: authorize_url.to_string(),
                },
            );
            open_browser(authorize_url);
            Ok(())
        },
        cancel.clone(),
    )
    .await;
    clear_auth_cancel(state, &input.connector_id);

    let flow = match flow_res {
        Ok(f) => f,
        Err(err) => {
            emit_auth_progress(
                state,
                &ConnectorAuthProgressEvent::Failed {
                    connector_id: input.connector_id.clone(),
                    message: err.to_string(),
                },
            );
            return Err(err.to_string());
        }
    };

    let jwt_identity_key = extract_jwt_identity_key(&flow.grant.access_token);
    let label = input
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| desc.display_name.clone());
    let masked_hint = if flow.used_cimd {
        "OAuth 2.1 (CIMD)".to_string()
    } else {
        "OAuth 2.1".to_string()
    };

    let account = if let Some(existing) = find_matching_existing_account(
        state,
        &DedupeProbe {
            connector_id: &input.connector_id,
            auth_kind: "mcp-oauth",
            exclude_account_id: None,
            external_id: jwt_identity_key.as_deref(),
            primary_secret: None,
            mcp_url: Some(&mcp_endpoint_url),
            read_only: Some(input.read_only),
            label: Some(&label),
        },
    ) {
        let mut oauth_cfg = flow.oauth_config;
        oauth_cfg.secret_key_id = Some(existing.secret_id.clone());
        let existing_key =
            SecretKey::mcp_oauth_token(&existing.secret_id).map_err(|err| err.to_string())?;
        state
            .oauth
            .save_grant_for_key(&existing_key, &flow.grant)
            .map_err(|err| err.to_string())?;
        let cfg = McpConnectorAccountConfig {
            mcp_url: mcp_endpoint_url,
            read_only: input.read_only,
            oauth: Some(oauth_cfg),
            auth_header_name: None,
            auth_header_prefix: None,
        };
        let config_json = serde_json::to_string(&cfg).map_err(|err| err.to_string())?;
        state
            .mcp
            .invalidate_http_session(&format!("conn_{}", existing.id.replace('-', "_")))
            .await;
        state
            .db
            .update_connector_account(
                &existing.id,
                UpdateConnectorAccountInput {
                    masked_hint: Some(Some(masked_hint)),
                    config_json: Some(config_json),
                    enabled: Some(true),
                    status: Some(ConnectorStatus::Connected.as_str().to_string()),
                    last_error: Some(None),
                    ..Default::default()
                },
            )
            .map_err(|err| err.to_string())?
    } else {
        let secret_key = SecretKey::mcp_oauth_token(&secret_id).map_err(|err| err.to_string())?;
        state
            .oauth
            .save_grant_for_key(&secret_key, &flow.grant)
            .map_err(|err| err.to_string())?;

        let cfg = McpConnectorAccountConfig {
            mcp_url: mcp_endpoint_url,
            read_only: input.read_only,
            oauth: Some(flow.oauth_config),
            auth_header_name: None,
            auth_header_prefix: None,
        };
        let config_json = serde_json::to_string(&cfg).map_err(|err| err.to_string())?;
        state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: input.connector_id.clone(),
                label,
                auth_kind: "mcp-oauth".to_string(),
                secret_id,
                masked_hint: Some(masked_hint),
                external_identity_json: "{}".to_string(),
                config_json,
                enabled: true,
                status: ConnectorStatus::Connected.as_str().to_string(),
            })
            .map_err(|err| err.to_string())?
    };

    if mode.unlocked_capabilities.tools {
        create_default_tool_binding(state, &account, input.project_id.as_deref());
    }

    // Best-effort initial verification to populate tool count / display name.
    let ctx = build_connector_context(state, account.clone());
    let final_account = match connector
        .verify_account(&ctx, CancellationToken::new())
        .await
    {
        Ok(identity) => {
            let identity =
                attach_external_id_to_identity(identity, jwt_identity_key.as_deref(), &account.id);
            let id_json = serde_json::to_string(&identity).unwrap_or_else(|_| "{}".to_string());
            state
                .db
                .update_connector_account(
                    &account.id,
                    UpdateConnectorAccountInput {
                        external_identity_json: Some(id_json),
                        status: Some(ConnectorStatus::Connected.as_str().to_string()),
                        last_error: Some(None),
                        ..Default::default()
                    },
                )
                .unwrap_or(account)
        }
        Err(_) => {
            if let Some(ref ext_id) = jwt_identity_key {
                let fallback = VerifiedIdentity {
                    external_id: ext_id.clone(),
                    display_name: account.label.clone(),
                    workspace_name: Some(account.label.clone()),
                    masked_hint: account.masked_hint.clone(),
                };
                let id_json = serde_json::to_string(&fallback).unwrap_or_else(|_| "{}".to_string());
                state
                    .db
                    .update_connector_account(
                        &account.id,
                        UpdateConnectorAccountInput {
                            external_identity_json: Some(id_json),
                            ..Default::default()
                        },
                    )
                    .unwrap_or(account)
            } else {
                account
            }
        }
    };

    emit_status_changed(
        state,
        &final_account.id,
        &final_account.connector_id,
        ConnectorStatus::Connected,
        None,
    );
    emit_auth_progress(
        state,
        &ConnectorAuthProgressEvent::Completed {
            connector_id: final_account.connector_id.clone(),
            account_id: final_account.id.clone(),
        },
    );

    Ok(ConnectorAccountView::from(final_account))
}

pub async fn connect_connector_secret_impl(
    state: &AppState,
    input: ConnectConnectorSecretInput,
) -> Result<ConnectorAccountView, String> {
    connect_connector_secret_with_hint(state, input, None).await
}

async fn connect_connector_secret_with_hint(
    state: &AppState,
    input: ConnectConnectorSecretInput,
    external_id_hint: Option<String>,
) -> Result<ConnectorAccountView, String> {
    let connector = state
        .connectors_registry
        .get(&input.connector_id)
        .ok_or_else(|| format!("Unknown connector '{}'", input.connector_id))?;
    let desc = connector.descriptor().clone();
    let mode = desc
        .auth_modes
        .iter()
        .find(|m| m.id == input.auth_mode_id)
        .ok_or_else(|| {
            format!(
                "Connector '{}' does not support auth mode '{}'",
                input.connector_id, input.auth_mode_id
            )
        })?
        .clone();

    if let AuthFlowSpec::SecretPaste { fields, .. } = &mode.flow {
        for field in fields {
            if field.required {
                let present = input
                    .secrets
                    .get(&field.key)
                    .or_else(|| input.config.get(&field.key))
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false);
                if !present {
                    return Err(format!("Missing required field '{}'.", field.label));
                }
            }
        }
    }

    let primary_secret = input
        .secrets
        .get("token")
        .or_else(|| input.secrets.get("bot_token"))
        .or_else(|| input.secrets.values().next())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if primary_secret.is_empty() {
        return Err("At least one secret credential value is required.".to_string());
    }

    let secret_id = format!(
        "conn-{}-{}",
        input.connector_id,
        &Uuid::new_v4().simple().to_string()[..12]
    );
    let secret_payload = if input.secrets.len() == 1 {
        primary_secret.clone()
    } else {
        serde_json::to_string(&input.secrets).map_err(|err| err.to_string())?
    };

    let secret_key = SecretKey::connector_credential(&secret_id).map_err(|err| err.to_string())?;
    state
        .secrets
        .set(&secret_key, &secret_payload)
        .map_err(|err| err.to_string())?;

    let config_json = if input.config.is_empty() {
        "{}".to_string()
    } else {
        serde_json::to_string(&input.config).map_err(|err| err.to_string())?
    };

    let label = input
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| desc.display_name.clone());

    let account = state
        .db
        .create_connector_account(CreateConnectorAccountInput {
            id: None,
            connector_id: input.connector_id.clone(),
            label,
            auth_kind: input.auth_mode_id.clone(),
            secret_id: secret_id.clone(),
            masked_hint: Some(mask_secret(&primary_secret)),
            external_identity_json: "{}".to_string(),
            config_json: config_json.clone(),
            enabled: true,
            status: ConnectorStatus::Connecting.as_str().to_string(),
        })
        .map_err(|err| {
            let _ = state.secrets.delete(&secret_key);
            err.to_string()
        })?;

    let ctx = build_connector_context(state, account.clone());
    let verified = match connector
        .verify_account(&ctx, CancellationToken::new())
        .await
    {
        Ok(id) => attach_external_id_to_identity(id, external_id_hint.as_deref(), &account.id),
        Err(err) => {
            let _ = state.db.delete_connector_account(&account.id);
            let _ = state.secrets.delete(&secret_key);
            return Err(format!("Verification failed: {err}"));
        }
    };

    let effective_ext_id = (!verified.external_id.trim().is_empty()
        && verified.external_id != account.id)
        .then_some(verified.external_id.as_str());
    let id_json = serde_json::to_string(&verified).unwrap_or_else(|_| "{}".to_string());

    let (updated, reused_existing) = if let Some(existing) = find_matching_existing_account(
        state,
        &DedupeProbe {
            connector_id: &input.connector_id,
            auth_kind: &input.auth_mode_id,
            exclude_account_id: Some(&account.id),
            external_id: effective_ext_id,
            primary_secret: Some(&primary_secret),
            mcp_url: None,
            read_only: None,
            label: None,
        },
    ) {
        let existing_key =
            SecretKey::connector_credential(&existing.secret_id).map_err(|err| err.to_string())?;
        state
            .secrets
            .set(&existing_key, &secret_payload)
            .map_err(|err| err.to_string())?;
        let _ = state.db.delete_connector_account(&account.id);
        let _ = state.secrets.delete(&secret_key);
        state
            .mcp
            .invalidate_http_session(&format!("conn_{}", existing.id.replace('-', "_")))
            .await;

        let next_config = if !input.config.is_empty() {
            Some(config_json)
        } else {
            None
        };
        let refreshed = state
            .db
            .update_connector_account(
                &existing.id,
                UpdateConnectorAccountInput {
                    external_identity_json: Some(id_json),
                    masked_hint: Some(
                        verified
                            .masked_hint
                            .or_else(|| Some(mask_secret(&primary_secret))),
                    ),
                    config_json: next_config,
                    enabled: Some(true),
                    status: Some(ConnectorStatus::Connected.as_str().to_string()),
                    last_error: Some(None),
                    ..Default::default()
                },
            )
            .map_err(|err| err.to_string())?;
        (refreshed, true)
    } else {
        let saved = state
            .db
            .update_connector_account(
                &account.id,
                UpdateConnectorAccountInput {
                    external_identity_json: Some(id_json),
                    masked_hint: Some(verified.masked_hint.or(account.masked_hint.clone())),
                    status: Some(ConnectorStatus::Connected.as_str().to_string()),
                    last_error: Some(None),
                    ..Default::default()
                },
            )
            .map_err(|err| err.to_string())?;
        (saved, false)
    };

    if mode.unlocked_capabilities.tools {
        create_default_tool_binding(state, &updated, input.project_id.as_deref());
    }
    if mode.unlocked_capabilities.chat_channel && !reused_existing {
        let requires_pairing = matches!(
            mode.flow,
            AuthFlowSpec::SecretPaste {
                requires_pairing_step: true,
                ..
            }
        );
        if !requires_pairing {
            let target_project = input
                .project_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(GENERAL_PROJECT_ID);
            let policy = BridgeRoutingPolicy {
                implicit_private_owner: true,
                remote_approvals_enabled: true,
                ..Default::default()
            };
            let policy_json = serde_json::to_string(&policy).unwrap_or_else(|_| "{}".to_string());
            let _ = state
                .db
                .upsert_connector_binding(UpsertConnectorBindingInput {
                    id: None,
                    account_id: updated.id.clone(),
                    project_id: target_project.to_string(),
                    kind: ConnectorBindingKind::Channel,
                    enabled: true,
                    external_scope_json: "{}".to_string(),
                    routing_policy_json: policy_json,
                });
        }
    }
    state.reconcile_connectors().await;

    emit_status_changed(
        state,
        &updated.id,
        &updated.connector_id,
        ConnectorStatus::Connected,
        None,
    );

    Ok(ConnectorAccountView::from(updated))
}

pub async fn import_connector_local_impl(
    state: &AppState,
    input: ImportConnectorLocalInput,
) -> Result<ConnectorAccountView, String> {
    let imported = match input.connector_id.as_str() {
        "github" => import_github_cli_token()
            .await
            .map_err(|err| err.to_string())?,
        "google-workspace" => import_google_workspace_cli_token()
            .await
            .map_err(|err| err.to_string())?,
        other => {
            return Err(format!(
                "Local CLI import is not supported for connector '{other}'"
            ));
        }
    };
    let mut secrets = BTreeMap::new();
    secrets.insert("token".to_string(), imported.token);
    connect_connector_secret_with_hint(
        state,
        ConnectConnectorSecretInput {
            connector_id: input.connector_id,
            auth_mode_id: input.auth_mode_id,
            label: input.label.or(imported.display_name),
            secrets,
            config: BTreeMap::new(),
            project_id: input.project_id,
        },
        imported.external_id,
    )
    .await
}

pub fn cancel_connector_auth_impl(state: &AppState, connector_id: &str) -> bool {
    if let Ok(mut map) = state.connector_auth_cancels.lock() {
        if let Some(cancel) = map.remove(connector_id) {
            cancel.cancel();
            return true;
        }
    }
    false
}

pub async fn test_connector_account_impl(
    state: &AppState,
    account_id: &str,
) -> Result<ConnectorHealthResult, String> {
    let account = state
        .db
        .get_connector_account(account_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Connector account '{account_id}' not found"))?;
    let connector = state
        .connectors_registry
        .get(&account.connector_id)
        .ok_or_else(|| format!("Unknown connector '{}'", account.connector_id))?;

    let ctx = build_connector_context(state, account.clone());
    match connector
        .verify_account(&ctx, CancellationToken::new())
        .await
    {
        Ok(identity) => {
            let tool_count = match connector.as_tools() {
                Some(adapter) => adapter
                    .list_tools(&ctx, CancellationToken::new())
                    .await
                    .map(|list| list.len() as u32)
                    .unwrap_or(0),
                None => 0,
            };
            let id_json = serde_json::to_string(&identity).unwrap_or_else(|_| "{}".to_string());
            let _ = state.db.update_connector_account(
                &account.id,
                UpdateConnectorAccountInput {
                    external_identity_json: Some(id_json),
                    status: Some(ConnectorStatus::Connected.as_str().to_string()),
                    last_error: Some(None),
                    ..Default::default()
                },
            );
            emit_status_changed(
                state,
                &account.id,
                &account.connector_id,
                ConnectorStatus::Connected,
                None,
            );
            Ok(ConnectorHealthResult {
                account_id: account.id,
                ok: true,
                status: ConnectorStatus::Connected,
                identity_summary: Some(identity.display_name.clone()),
                tool_count,
                message: format!("Connected: {}", identity.display_name),
            })
        }
        Err(err) => {
            let msg = err.to_string();
            let _ = state.db.set_connector_account_status(
                &account.id,
                ConnectorStatus::Error.as_str(),
                Some(&msg),
            );
            emit_status_changed(
                state,
                &account.id,
                &account.connector_id,
                ConnectorStatus::Error,
                Some(msg.clone()),
            );
            Ok(ConnectorHealthResult {
                account_id: account.id,
                ok: false,
                status: ConnectorStatus::Error,
                identity_summary: None,
                tool_count: 0,
                message: msg,
            })
        }
    }
}

pub fn update_connector_account_impl(
    state: &AppState,
    input: UpdateConnectorAccountCmdInput,
) -> Result<ConnectorAccountView, String> {
    let status_override = match input.enabled {
        Some(false) => Some(ConnectorStatus::Paused.as_str().to_string()),
        Some(true) => Some(ConnectorStatus::Connected.as_str().to_string()),
        None => None,
    };
    let updated = state
        .db
        .update_connector_account(
            &input.account_id,
            UpdateConnectorAccountInput {
                label: input.label,
                config_json: input.config_json,
                enabled: input.enabled,
                status: status_override,
                ..Default::default()
            },
        )
        .map_err(|err| err.to_string())?;
    let view = ConnectorAccountView::from(updated);
    emit_status_changed(
        state,
        &view.id,
        &view.connector_id,
        view.status,
        view.last_error.clone(),
    );
    Ok(view)
}

pub async fn delete_connector_account_impl(
    state: &AppState,
    account_id: &str,
) -> Result<bool, String> {
    let existing = state
        .db
        .get_connector_account(account_id)
        .map_err(|err| err.to_string())?;
    let deleted = state
        .db
        .delete_connector_account(account_id)
        .map_err(|err| err.to_string())?;
    if let Some(acc) = existing {
        if acc.auth_kind != "public-mcp" {
            if let Ok(key) = SecretKey::connector_credential(&acc.secret_id) {
                let _ = state.secrets.delete(&key);
            }
            if let Ok(key) = SecretKey::mcp_oauth_token(&acc.secret_id) {
                let _ = state.secrets.delete(&key);
            }
        }
        state
            .mcp
            .invalidate_http_session(&format!("conn_{}", acc.id.replace('-', "_")))
            .await;
    }
    state.reconcile_connectors().await;
    Ok(deleted)
}

pub async fn start_connector_pairing_impl(
    state: &AppState,
    account_id: &str,
) -> Result<PairingChallengeView, String> {
    let sup = state
        .connectors_supervisor()
        .ok_or_else(|| "Connector bridge supervisor is not initialized.".to_string())?;
    sup.start_pairing(account_id)
        .await
        .map_err(|err| err.to_string())
}

pub fn list_pending_pairings_impl(state: &AppState) -> Vec<PendingPairingCandidate> {
    state
        .connectors_supervisor()
        .map(|sup| sup.list_pending_pairings())
        .unwrap_or_default()
}

pub async fn confirm_connector_pairing_impl(
    state: &AppState,
    account_id: &str,
    sender_id: &str,
    project_id: Option<&str>,
) -> Result<ConnectorBindingRecord, String> {
    let sup = state
        .connectors_supervisor()
        .ok_or_else(|| "Connector bridge supervisor is not initialized.".to_string())?;
    sup.confirm_pairing(account_id, sender_id, project_id)
        .await
        .map_err(|err| err.to_string())
}

pub fn upsert_connector_binding_impl(
    state: &AppState,
    input: UpsertConnectorBindingInput,
) -> Result<ConnectorBindingRecord, String> {
    state
        .db
        .upsert_connector_binding(input)
        .map_err(|err| err.to_string())
}

pub fn delete_connector_binding_impl(state: &AppState, binding_id: &str) -> Result<bool, String> {
    state
        .db
        .delete_connector_binding(binding_id)
        .map_err(|err| err.to_string())
}

pub async fn list_connector_tools_impl(
    state: &AppState,
    account_id: &str,
) -> Result<Vec<ConnectorToolView>, String> {
    let account = state
        .db
        .get_connector_account(account_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Connector account '{account_id}' not found"))?;
    let connector = state
        .connectors_registry
        .get(&account.connector_id)
        .ok_or_else(|| format!("Unknown connector '{}'", account.connector_id))?;
    let Some(adapter) = connector.as_tools() else {
        return Ok(Vec::new());
    };
    let ctx = build_connector_context(state, account.clone());
    let tools = adapter
        .list_tools(&ctx, CancellationToken::new())
        .await
        .map_err(|err| err.to_string())?;
    let prefix = format!("conn_{}", account.connector_id);
    Ok(tools
        .into_iter()
        .map(|spec| ConnectorToolView {
            qualified_name: format!("{prefix}_{}", spec.name),
            name: spec.name,
            description: spec.description,
            read_only: spec.read_only,
            fingerprint: spec.fingerprint,
        })
        .collect())
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AttachIntegrationThreadInput {
    pub parent_session_id: String,
    pub connector_id: String,
    pub account_id: Option<String>,
    pub scope_label: Option<String>,
    #[serde(default)]
    pub scoped_tools_only: Option<bool>,
    #[serde(default)]
    pub read_only: bool,
    pub watch_interval_mins: Option<u32>,
    #[serde(default)]
    pub model_provider: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub credential_kind: Option<CredentialKind>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<ReasoningEffort>,
    #[serde(default)]
    pub external_chat_id: Option<String>,
    #[serde(default)]
    pub external_thread_id: Option<String>,
}

fn deserialize_double_option_u32<'de, D>(deserializer: D) -> Result<Option<Option<u32>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateIntegrationThreadCmdInput {
    pub session_id: String,
    pub scope_label: Option<String>,
    pub scoped_tools_only: Option<bool>,
    pub read_only: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_double_option_u32")]
    #[specta(type = Option<u32>)]
    pub watch_interval_mins: Option<Option<u32>>,
}

pub(crate) fn sync_integration_watch_schedule(state: &AppState, session: &SessionSummary) {
    let Some(ref meta) = session.integration_thread else {
        return;
    };
    if meta.kind != IntegrationThreadKind::McpThread {
        let _ = state.db.delete_schedules_for_target_session(&session.id);
        return;
    }

    match meta.watch_interval_mins {
        Some(mins) => {
            let clamped = mins.clamp(5, 1440);
            let cadence_value = (u64::from(clamped) * 60).to_string();
            let name = format!("Watch · {}", session.title);
            let connector_display = seri_connectors::custom_mcp_server_name(&meta.connector_id)
                .unwrap_or(&meta.connector_id);
            let prompt = format!(
                "Check '{}' ({connector_display}) for new updates, issues, alerts, or changes since the last check. Summarize only actionable changes concisely.",
                session.title
            );
            let now_ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);

            if let Ok(Some(existing)) = state.db.get_schedule_by_target_session(&session.id) {
                let _ = seri_core::update_validated_schedule(
                    &state.db,
                    &existing.id,
                    seri_storage::models::UpdateScheduleInput {
                        name: Some(name),
                        prompt: Some(prompt),
                        target_kind: Some(seri_storage::models::ScheduleTargetKind::Prompt),
                        reflex_id: None,
                        cadence_kind: Some(seri_storage::models::ScheduleCadenceKind::Interval),
                        cadence_value: Some(cadence_value),
                        timezone: None,
                        allow_web_tools: Some(false),
                        retention_days: None,
                        max_duration_seconds: Some(180),
                        enabled: Some(true),
                        next_run_at_ms: None,
                        ..Default::default()
                    },
                    now_ms,
                );
            } else if let Ok(created) = seri_core::create_validated_schedule(
                &state.db,
                seri_storage::models::CreateScheduleInput {
                    project_id: session.project_id.clone(),
                    name,
                    prompt,
                    target_kind: seri_storage::models::ScheduleTargetKind::Prompt,
                    reflex_id: None,
                    cadence_kind: seri_storage::models::ScheduleCadenceKind::Interval,
                    cadence_value,
                    timezone: None,
                    allow_web_tools: false,
                    retention_days: Some(14),
                    max_duration_seconds: Some(180),
                    enabled: Some(true),
                    next_run_at_ms: None,
                    ..Default::default()
                },
                now_ms,
            ) {
                let _ = state
                    .db
                    .set_schedule_target_session(&created.id, Some(&session.id));
            }
        }
        None => {
            let _ = state.db.delete_schedules_for_target_session(&session.id);
        }
    }
}

pub(crate) fn effective_connector_thread_kind(
    desc: &seri_connectors::ConnectorDescriptor,
    account: Option<&ConnectorAccountRecord>,
) -> IntegrationThreadKind {
    let is_bridge = account
        .and_then(|acc| desc.auth_modes.iter().find(|mode| mode.id == acc.auth_kind))
        .map(|mode| mode.unlocked_capabilities.chat_channel)
        .unwrap_or(desc.capabilities.chat_channel);
    if is_bridge {
        IntegrationThreadKind::Bridge
    } else {
        IntegrationThreadKind::McpThread
    }
}

pub(crate) fn parse_account_read_only(config_json: &str) -> bool {
    serde_json::from_str::<Value>(config_json)
        .ok()
        .and_then(|v| {
            v.get("read_only")
                .or_else(|| v.get("readOnly"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectedBridgeTargetInfo {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectedIntegrationAccountSummary {
    pub account_id: String,
    pub label: String,
    pub masked_hint: Option<String>,
    pub status: String,
    pub auth_kind: String,
    pub effective_kind: IntegrationThreadKind,
    pub ready: bool,
    pub not_ready_reason: Option<String>,
    pub account_read_only: bool,
    pub bound_to_project: bool,
    pub bridge_targets: Vec<ConnectedBridgeTargetInfo>,
    pub implicit_private_owner: bool,
    pub existing_bridge_parent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectedIntegrationSummary {
    pub connector_id: String,
    pub display_name: String,
    pub category: String,
    pub accounts: Vec<ConnectedIntegrationAccountSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectedCustomMcpSummary {
    pub connector_id: String,
    pub server_name: String,
    pub transport: String,
    pub approved: bool,
    pub ready: bool,
    pub not_ready_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AttachedChildIntegrationSummary {
    pub session_id: String,
    pub connector_id: String,
    pub account_id: Option<String>,
    pub scope_label: String,
    pub kind: IntegrationThreadKind,
    pub scoped_tools_only: bool,
    pub read_only: bool,
    pub watch_interval_mins: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectedIntegrationsReport {
    pub project_id: String,
    pub connected_integrations: Vec<ConnectedIntegrationSummary>,
    pub custom_mcp_servers: Vec<ConnectedCustomMcpSummary>,
    pub attached_children: Vec<AttachedChildIntegrationSummary>,
}

pub(crate) fn collect_bridge_targets_for_policy(
    policy: &BridgeRoutingPolicy,
) -> Vec<ConnectedBridgeTargetInfo> {
    let mut targets = Vec::new();
    if let Some(dm) = policy
        .owner_dm_chat_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        targets.push(ConnectedBridgeTargetInfo {
            id: dm.to_string(),
            label: format!("Owner DM ({dm})"),
        });
    }
    for cid in &policy.allowed_channel_ids {
        let trimmed = cid.trim();
        if !trimmed.is_empty() && !targets.iter().any(|t| t.id == trimmed) {
            targets.push(ConnectedBridgeTargetInfo {
                id: trimmed.to_string(),
                label: format!("Channel ({trimmed})"),
            });
        }
    }
    targets
}

pub(crate) fn list_connected_integrations_for_session(
    state: &AppState,
    project_id: &str,
    parent_session_id: &str,
) -> Result<ConnectedIntegrationsReport, String> {
    let accounts = state
        .db
        .list_connector_accounts()
        .map_err(|err| err.to_string())?;
    let bindings = state
        .db
        .list_connector_bindings()
        .map_err(|err| err.to_string())?;

    let mut by_connector: BTreeMap<String, Vec<ConnectorAccountRecord>> = BTreeMap::new();
    for acc in accounts {
        if acc.enabled {
            by_connector
                .entry(acc.connector_id.clone())
                .or_default()
                .push(acc);
        }
    }

    let mut connected_integrations = Vec::new();
    for desc in state.connectors_registry.descriptors() {
        let Some(conn_accounts) = by_connector.remove(&desc.id) else {
            continue;
        };
        let mut account_views = Vec::with_capacity(conn_accounts.len());
        for acc in conn_accounts {
            let effective_kind = effective_connector_thread_kind(&desc, Some(&acc));
            let account_read_only = parse_account_read_only(&acc.config_json);
            let account_bindings: Vec<&ConnectorBindingRecord> =
                bindings.iter().filter(|b| b.account_id == acc.id).collect();
            let bound_to_project = account_bindings.iter().any(|b| {
                b.enabled
                    && b.project_id == project_id
                    && matches!(
                        (effective_kind, b.kind),
                        (
                            IntegrationThreadKind::McpThread,
                            ConnectorBindingKind::Tools
                        ) | (IntegrationThreadKind::Bridge, ConnectorBindingKind::Channel)
                    )
            });

            let mut bridge_targets = Vec::new();
            let mut implicit_private_owner = false;
            let mut existing_bridge_parent_id = None;
            if effective_kind == IntegrationThreadKind::Bridge {
                if let Some(channel_binding) = account_bindings
                    .iter()
                    .find(|b| b.kind == ConnectorBindingKind::Channel)
                {
                    let policy =
                        BridgeRoutingPolicy::from_json(&channel_binding.routing_policy_json);
                    implicit_private_owner = policy.implicit_private_owner;
                    bridge_targets = collect_bridge_targets_for_policy(&policy);
                    existing_bridge_parent_id = policy
                        .parent_sessions_by_project
                        .get(project_id)
                        .cloned()
                        .or_else(|| {
                            (channel_binding.project_id == project_id)
                                .then(|| policy.parent_session_id.clone())
                                .flatten()
                        });
                }
            }

            let status_lower = acc.status.trim().to_ascii_lowercase();
            let (ready, not_ready_reason) = if status_lower != "connected" {
                (
                    false,
                    Some(if status_lower.is_empty() {
                        "disconnected".to_string()
                    } else {
                        status_lower
                    }),
                )
            } else if effective_kind == IntegrationThreadKind::Bridge
                && bridge_targets.is_empty()
                && !implicit_private_owner
            {
                (false, Some("needs_pairing".to_string()))
            } else {
                (true, None)
            };

            account_views.push(ConnectedIntegrationAccountSummary {
                account_id: acc.id,
                label: acc.label,
                masked_hint: acc.masked_hint,
                status: acc.status,
                auth_kind: acc.auth_kind,
                effective_kind,
                ready,
                not_ready_reason,
                account_read_only,
                bound_to_project,
                bridge_targets,
                implicit_private_owner,
                existing_bridge_parent_id,
            });
        }
        connected_integrations.push(ConnectedIntegrationSummary {
            connector_id: desc.id.clone(),
            display_name: desc.display_name.clone(),
            category: format!("{:?}", desc.category).to_ascii_lowercase(),
            accounts: account_views,
        });
    }
    connected_integrations.sort_by(|a, b| a.display_name.cmp(&b.display_name));

    let workspace_roots: Vec<std::path::PathBuf> = state
        .db
        .get_project(project_id)
        .ok()
        .flatten()
        .map(|p| p.roots.into_iter().map(std::path::PathBuf::from).collect())
        .unwrap_or_default();
    let mut effective = state
        .plugins
        .resolve_effective_extensions(&state.db, project_id, &workspace_roots)
        .unwrap_or_default();
    crate::extensions::merge_user_mcp_servers(state, &mut effective.mcp_servers);

    let mut custom_mcp_servers = Vec::with_capacity(effective.mcp_servers.len());
    for spec in effective.mcp_servers {
        let is_stdio = matches!(
            spec.transport,
            seri_extensions::McpTransportConfig::Stdio { .. }
        );
        let approved = seri_extensions::is_server_approved(&state.db, &spec).unwrap_or(false);
        let ready = !is_stdio || approved;
        custom_mcp_servers.push(ConnectedCustomMcpSummary {
            connector_id: format!(
                "{}{}",
                seri_connectors::CUSTOM_MCP_CONNECTOR_PREFIX,
                spec.name
            ),
            server_name: spec.name,
            transport: if is_stdio {
                "stdio".to_string()
            } else {
                "http".to_string()
            },
            approved,
            ready,
            not_ready_reason: (!ready).then(|| "needs_approval".to_string()),
        });
    }
    custom_mcp_servers.sort_by(|a, b| a.server_name.cmp(&b.server_name));

    let attached_children = state
        .db
        .list_child_integration_threads(parent_session_id)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|child| {
            let meta = child.integration_thread?;
            Some(AttachedChildIntegrationSummary {
                session_id: child.id,
                connector_id: meta.connector_id,
                account_id: meta.account_id,
                scope_label: if meta.scope_label.trim().is_empty() {
                    child.title
                } else {
                    meta.scope_label
                },
                kind: meta.kind,
                scoped_tools_only: meta.scoped_tools_only,
                read_only: meta.read_only,
                watch_interval_mins: meta.watch_interval_mins,
            })
        })
        .collect();

    Ok(ConnectedIntegrationsReport {
        project_id: project_id.to_string(),
        connected_integrations,
        custom_mcp_servers,
        attached_children,
    })
}

pub async fn attach_integration_thread_impl(
    state: &AppState,
    input: AttachIntegrationThreadInput,
) -> Result<SessionSummary, String> {
    let parent = state
        .db
        .get_session(&input.parent_session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Parent session '{}' not found.", input.parent_session_id))?;

    let root_parent_id = if parent.integration_thread.is_some() {
        parent
            .parent_session_id
            .clone()
            .unwrap_or_else(|| parent.id.clone())
    } else {
        parent.id.clone()
    };

    if let Some(server_name) = seri_connectors::custom_mcp_server_name(&input.connector_id) {
        let project = state
            .db
            .get_project(&parent.project_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| format!("Project '{}' not found.", parent.project_id))?;
        let workspace_roots: Vec<std::path::PathBuf> =
            project.roots.iter().map(std::path::PathBuf::from).collect();
        let mut effective = state
            .plugins
            .resolve_effective_extensions(&state.db, &parent.project_id, &workspace_roots)
            .unwrap_or_default();
        crate::extensions::merge_user_mcp_servers(state, &mut effective.mcp_servers);

        let matched = effective
            .mcp_servers
            .iter()
            .find(|spec| spec.name == server_name)
            .ok_or_else(|| format!("Unknown MCP server '{server_name}'."))?;

        let scoped_tools_only = input.scoped_tools_only.unwrap_or(true);
        let scope_label = input
            .scope_label
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| matched.name.clone());

        let created = state
            .db
            .create_integration_thread_session(CreateIntegrationThreadInput {
                project_id: parent.project_id.clone(),
                parent_session_id: Some(root_parent_id),
                title: Some(scope_label.clone()),
                connector_id: format!(
                    "{}{}",
                    seri_connectors::CUSTOM_MCP_CONNECTOR_PREFIX,
                    matched.name
                ),
                account_id: None,
                kind: IntegrationThreadKind::McpThread,
                scope_label,
                scoped_tools_only,
                read_only: input.read_only,
                watch_interval_mins: input.watch_interval_mins,
                model_provider: input.model_provider,
                model_id: input.model_id,
                credential_kind: input
                    .credential_kind
                    .map(|k| credential_kind_to_str(k).to_string()),
                credential_id: input.credential_id,
                reasoning_effort: input
                    .reasoning_effort
                    .map(|e| reasoning_effort_to_str(e).to_string()),
            })
            .map_err(|err| err.to_string())?;
        sync_integration_watch_schedule(state, &created);
        state.emit_session_upserted(&created);
        return Ok(created);
    }

    let connector = state
        .connectors_registry
        .get(&input.connector_id)
        .ok_or_else(|| format!("Unknown connector '{}'.", input.connector_id))?;
    let desc = connector.descriptor().clone();

    let resolved_account = match input
        .account_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(aid) => state
            .db
            .get_connector_account(aid)
            .map_err(|err| err.to_string())?,
        None => state
            .db
            .list_connector_accounts()
            .map_err(|err| err.to_string())?
            .into_iter()
            .find(|acc| acc.connector_id == input.connector_id && acc.enabled),
    };

    let kind = effective_connector_thread_kind(&desc, resolved_account.as_ref());
    let scoped_tools_only = input
        .scoped_tools_only
        .unwrap_or(kind == IntegrationThreadKind::McpThread);
    let scope_label = input
        .scope_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| desc.display_name.clone());

    let mut pending_bridge_link: Option<(String, String, String, String)> = None;
    if let Some(ref account) = resolved_account {
        if desc.capabilities.tools {
            let existing_tools = state
                .db
                .list_connector_bindings_for_account(&account.id)
                .unwrap_or_default()
                .into_iter()
                .find(|b| {
                    b.project_id == parent.project_id && b.kind == ConnectorBindingKind::Tools
                });
            if existing_tools.as_ref().is_none_or(|b| !b.enabled) {
                let _ = state
                    .db
                    .upsert_connector_binding(UpsertConnectorBindingInput {
                        id: existing_tools.map(|b| b.id),
                        account_id: account.id.clone(),
                        project_id: parent.project_id.clone(),
                        kind: ConnectorBindingKind::Tools,
                        enabled: true,
                        external_scope_json: "{}".to_string(),
                        routing_policy_json: "{}".to_string(),
                    });
            }
        }
        if kind == IntegrationThreadKind::Bridge {
            let existing_channel = state
                .db
                .list_connector_bindings_for_account(&account.id)
                .unwrap_or_default()
                .into_iter()
                .find(|b| b.kind == ConnectorBindingKind::Channel);
            if let Some(binding) = existing_channel {
                let mut policy = BridgeRoutingPolicy::from_json(&binding.routing_policy_json);
                policy
                    .parent_sessions_by_project
                    .insert(parent.project_id.clone(), root_parent_id.clone());
                if binding.project_id == parent.project_id || policy.parent_session_id.is_none() {
                    policy.parent_session_id = Some(root_parent_id.clone());
                }
                let explicit_chat = input
                    .external_chat_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let target_chat_id = explicit_chat
                    .or_else(|| {
                        policy
                            .allowed_channel_ids
                            .iter()
                            .find(|cid| cid.eq_ignore_ascii_case(&scope_label))
                            .cloned()
                    })
                    .or_else(|| policy.default_chat_id().map(ToOwned::to_owned));
                if let Some(chat_id) = target_chat_id {
                    let thread_id = input
                        .external_thread_id
                        .as_deref()
                        .map(str::trim)
                        .unwrap_or("")
                        .to_string();
                    pending_bridge_link =
                        Some((account.id.clone(), binding.id.clone(), chat_id, thread_id));
                }
                if let Ok(policy_json) = serde_json::to_string(&policy) {
                    let _ = state
                        .db
                        .upsert_connector_binding(UpsertConnectorBindingInput {
                            id: Some(binding.id),
                            account_id: binding.account_id,
                            project_id: binding.project_id,
                            kind: ConnectorBindingKind::Channel,
                            enabled: binding.enabled,
                            external_scope_json: binding.external_scope_json,
                            routing_policy_json: policy_json,
                        });
                }
            }
        }
    }

    let mut created = state
        .db
        .create_integration_thread_session(CreateIntegrationThreadInput {
            project_id: parent.project_id.clone(),
            parent_session_id: Some(root_parent_id),
            title: Some(scope_label.clone()),
            connector_id: input.connector_id,
            account_id: resolved_account.map(|a| a.id),
            kind,
            scope_label,
            scoped_tools_only,
            read_only: input.read_only,
            watch_interval_mins: input.watch_interval_mins,
            model_provider: input.model_provider,
            model_id: input.model_id,
            credential_kind: input
                .credential_kind
                .map(|k| credential_kind_to_str(k).to_string()),
            credential_id: input.credential_id,
            reasoning_effort: input
                .reasoning_effort
                .map(|e| reasoning_effort_to_str(e).to_string()),
        })
        .map_err(|err| err.to_string())?;

    if let Some((account_id, binding_id, external_chat_id, external_thread_id)) =
        pending_bridge_link
    {
        let _ = state
            .db
            .upsert_connector_session_link(UpsertConnectorSessionLinkInput {
                account_id,
                external_chat_id,
                external_thread_id,
                binding_id,
                session_id: created.id.clone(),
                last_inbound_msg_id: None,
                last_outbound_msg_id: None,
            });
        if let Ok(Some(reloaded)) = state.db.get_session(&created.id) {
            created = reloaded;
        }
    }

    sync_integration_watch_schedule(state, &created);
    state.reconcile_connectors().await;
    state.emit_session_upserted(&created);
    Ok(created)
}

pub fn update_integration_thread_impl(
    state: &AppState,
    input: UpdateIntegrationThreadCmdInput,
) -> Result<SessionSummary, String> {
    let updated = state
        .db
        .update_integration_thread(
            &input.session_id,
            UpdateIntegrationThreadInput {
                scope_label: input.scope_label,
                scoped_tools_only: input.scoped_tools_only,
                read_only: input.read_only,
                watch_interval_mins: input.watch_interval_mins,
            },
        )
        .map_err(|err| err.to_string())?;
    sync_integration_watch_schedule(state, &updated);
    Ok(updated)
}

pub fn mark_integration_thread_read_impl(
    state: &AppState,
    session_id: &str,
) -> Result<SessionSummary, String> {
    state
        .db
        .mark_integration_thread_read(session_id)
        .map_err(|err| err.to_string())
}

pub fn summarize_connector_identity(identity_json: &str) -> Value {
    serde_json::from_str(identity_json).unwrap_or_else(|_| json!({}))
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveTreeBlueprintInput {
    pub session_id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct InstantiateTreeBlueprintInput {
    pub blueprint_id: String,
    pub project_id: String,
    #[serde(default)]
    pub title: Option<String>,
}

pub fn list_tree_blueprints_impl(
    state: &AppState,
) -> Result<Vec<seri_storage::models::TreeBlueprint>, String> {
    state
        .db
        .list_tree_blueprints()
        .map_err(|err| err.to_string())
}

pub fn save_tree_blueprint_from_session_impl(
    state: &AppState,
    input: SaveTreeBlueprintInput,
) -> Result<seri_storage::models::TreeBlueprint, String> {
    let source = state
        .db
        .get_session(&input.session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{}' not found.", input.session_id))?;
    let root = if source.integration_thread.is_some() {
        if let Some(ref pid) = source.parent_session_id {
            state
                .db
                .get_session(pid)
                .map_err(|err| err.to_string())?
                .unwrap_or(source)
        } else {
            source
        }
    } else {
        source
    };

    let attached_children = state
        .db
        .list_child_integration_threads(&root.id)
        .map_err(|err| err.to_string())?;
    let child_specs: Vec<seri_storage::models::BlueprintChildSpec> = attached_children
        .into_iter()
        .filter_map(|child| {
            let meta = child.integration_thread?;
            let (model_provider, model_id, credential_kind, credential_id, reasoning_effort) =
                if meta.route_inherited {
                    (None, None, None, None, None)
                } else {
                    (
                        child.model_provider,
                        child.model_id,
                        child.credential_kind,
                        child.credential_id,
                        child.reasoning_effort,
                    )
                };
            Some(seri_storage::models::BlueprintChildSpec {
                connector_id: meta.connector_id,
                account_id: meta.account_id,
                scope_label: if meta.scope_label.trim().is_empty() {
                    child.title
                } else {
                    meta.scope_label
                },
                scoped_tools_only: meta.scoped_tools_only,
                read_only: meta.read_only,
                watch_interval_mins: meta.watch_interval_mins,
                route_inherited: meta.route_inherited,
                model_provider,
                model_id,
                credential_kind,
                credential_id,
                reasoning_effort,
            })
        })
        .collect();

    state
        .db
        .create_tree_blueprint(seri_storage::models::CreateTreeBlueprintInput {
            name: input.name,
            description: input.description.unwrap_or_default(),
            agent_name: root.agent_name,
            system_prompt_override: root.system_prompt_override,
            workspace_mode: root.workspace_mode,
            model_provider: root.model_provider,
            model_id: root.model_id,
            credential_kind: root.credential_kind,
            credential_id: root.credential_id,
            reasoning_effort: root.reasoning_effort,
            children: child_specs,
        })
        .map_err(|err| err.to_string())
}

fn deduplicate_agent_handle(
    state: &AppState,
    project_id: &str,
    base_handle: &str,
) -> Option<String> {
    let trimmed = base_handle
        .trim()
        .trim_start_matches('@')
        .to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let existing: std::collections::HashSet<String> = state
        .db
        .list_sessions(project_id)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|s| s.agent_name.map(|n| n.to_ascii_lowercase()))
        .collect();
    if !existing.contains(&trimmed) {
        return Some(trimmed);
    }
    for n in 2..=99 {
        let suffix = format!("-{n}");
        let max_base = 32usize.saturating_sub(suffix.len());
        let prefix: String = trimmed.chars().take(max_base).collect();
        let candidate = format!("{prefix}{suffix}");
        if !existing.contains(&candidate) {
            return Some(candidate);
        }
    }
    None
}

pub async fn instantiate_tree_blueprint_impl(
    state: &AppState,
    input: InstantiateTreeBlueprintInput,
) -> Result<seri_storage::models::InstantiateTreeBlueprintResult, String> {
    let blueprint = state
        .db
        .get_tree_blueprint(&input.blueprint_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Tree blueprint '{}' not found.", input.blueprint_id))?;
    let project = state
        .db
        .get_project(&input.project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{}' not found.", input.project_id))?;

    let effective_workspace_mode = if blueprint.workspace_mode
        == seri_storage::models::SessionWorkspaceMode::Worktree
        && !project.roots.is_empty()
    {
        seri_storage::models::SessionWorkspaceMode::Worktree
    } else {
        seri_storage::models::SessionWorkspaceMode::Inherit
    };

    let resolved_handle = blueprint
        .agent_name
        .as_deref()
        .and_then(|h| deduplicate_agent_handle(state, &project.id, h));
    let resolved_title = input
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| blueprint.name.clone());

    let parent = crate::chat::create_agent_session_impl(
        state,
        crate::chat::CreateAgentSessionRequest {
            project_id: project.id.clone(),
            agent_name: resolved_handle,
            title: Some(resolved_title),
            system_prompt_override: blueprint.system_prompt_override.clone(),
            parent_session_id: None,
            model_provider: blueprint.model_provider.clone(),
            model_id: blueprint.model_id.clone(),
            credential_kind: blueprint.credential_kind.clone(),
            credential_id: blueprint.credential_id.clone(),
            reasoning_effort: blueprint.reasoning_effort.clone(),
            workspace_mode: effective_workspace_mode,
            initial_task: None,
            wake: false,
        },
    )?;

    let mut children = Vec::with_capacity(blueprint.children.len());
    for child in blueprint.children {
        let (model_provider, model_id, credential_kind, credential_id, reasoning_effort) =
            if child.route_inherited {
                (None, None, None, None, None)
            } else {
                (
                    child.model_provider,
                    child.model_id,
                    child
                        .credential_kind
                        .as_deref()
                        .and_then(crate::chat::parse_credential_kind),
                    child.credential_id,
                    child
                        .reasoning_effort
                        .as_deref()
                        .and_then(crate::chat::parse_reasoning_effort),
                )
            };
        if let Ok(created_child) = attach_integration_thread_impl(
            state,
            AttachIntegrationThreadInput {
                parent_session_id: parent.id.clone(),
                connector_id: child.connector_id,
                account_id: child.account_id,
                scope_label: Some(child.scope_label),
                scoped_tools_only: Some(child.scoped_tools_only),
                read_only: child.read_only,
                watch_interval_mins: child.watch_interval_mins,
                model_provider,
                model_id,
                credential_kind,
                credential_id,
                reasoning_effort,
                external_chat_id: None,
                external_thread_id: None,
            },
        )
        .await
        {
            children.push(created_child);
        }
    }

    Ok(seri_storage::models::InstantiateTreeBlueprintResult { parent, children })
}

pub fn delete_tree_blueprint_impl(state: &AppState, blueprint_id: &str) -> Result<bool, String> {
    state
        .db
        .delete_tree_blueprint(blueprint_id)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod dedupe_tests {
    use super::*;
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[test]
    fn dedupe_matches_same_secret_external_id_public_mcp_and_preserves_distinct_accounts() {
        let (_dir, state) = test_state();

        // 1. Secret token dedup (e.g. GitHub CLI / PAT re-imported with same token)
        let gh_key = SecretKey::connector_credential("conn-github-1").unwrap();
        state.secrets.set(&gh_key, "gho_same_token_12345").unwrap();
        let gh_acc = state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "github".to_string(),
                label: "GitHub (@lioarce)".to_string(),
                auth_kind: "gh-cli".to_string(),
                secret_id: "conn-github-1".to_string(),
                masked_hint: Some("gho_...2345".to_string()),
                external_identity_json: serde_json::to_string(&VerifiedIdentity {
                    external_id: "github:lioarce".to_string(),
                    display_name: "GitHub (10 tools)".to_string(),
                    workspace_name: Some("GitHub (@lioarce)".to_string()),
                    masked_hint: None,
                })
                .unwrap(),
                config_json: "{}".to_string(),
                enabled: true,
                status: ConnectorStatus::Connected.as_str().to_string(),
            })
            .unwrap();

        // Same token matches even without external_id
        let matched_by_secret = find_matching_existing_account(
            &state,
            &DedupeProbe {
                connector_id: "github",
                auth_kind: "gh-cli",
                exclude_account_id: None,
                external_id: None,
                primary_secret: Some("gho_same_token_12345"),
                mcp_url: None,
                read_only: None,
                label: None,
            },
        );
        assert_eq!(matched_by_secret.map(|a| a.id), Some(gh_acc.id.clone()));

        // Rotated token for the same GitHub user matches via external_id
        let matched_by_ext_id = find_matching_existing_account(
            &state,
            &DedupeProbe {
                connector_id: "github",
                auth_kind: "pat",
                exclude_account_id: None,
                external_id: Some("GITHUB:LioArce"),
                primary_secret: Some("ghp_rotated_token_99999"),
                mcp_url: None,
                read_only: None,
                label: None,
            },
        );
        assert_eq!(matched_by_ext_id.map(|a| a.id), Some(gh_acc.id));

        // Different GitHub user with different token is NOT deduplicated (multi-account preserved)
        let distinct_user = find_matching_existing_account(
            &state,
            &DedupeProbe {
                connector_id: "github",
                auth_kind: "pat",
                exclude_account_id: None,
                external_id: Some("github:work-org-bot"),
                primary_secret: Some("ghp_work_token_77777"),
                mcp_url: None,
                read_only: None,
                label: None,
            },
        );
        assert!(distinct_user.is_none());

        // 2. Public MCP dedup (e.g. DeepWiki)
        let dw_acc = state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "deepwiki".to_string(),
                label: "DeepWiki".to_string(),
                auth_kind: "public-mcp".to_string(),
                secret_id: "public-deepwiki-1".to_string(),
                masked_hint: Some("Public MCP".to_string()),
                external_identity_json: "{}".to_string(),
                config_json: serde_json::to_string(&McpConnectorAccountConfig {
                    mcp_url: "https://mcp.deepwiki.com/mcp".to_string(),
                    read_only: false,
                    oauth: None,
                    auth_header_name: None,
                    auth_header_prefix: None,
                })
                .unwrap(),
                enabled: true,
                status: ConnectorStatus::Connected.as_str().to_string(),
            })
            .unwrap();
        let matched_public = find_matching_existing_account(
            &state,
            &DedupeProbe {
                connector_id: "deepwiki",
                auth_kind: "public-mcp",
                exclude_account_id: None,
                external_id: None,
                primary_secret: None,
                mcp_url: Some("https://mcp.deepwiki.com/mcp/"),
                read_only: Some(false),
                label: Some("DeepWiki"),
            },
        );
        assert_eq!(matched_public.map(|a| a.id), Some(dw_acc.id));

        // 3. JWT subject extraction + opaque MCP OAuth label dedup
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(r#"{"iss":"https://clerk.example","sub":"user_42","org_id":"org_9"}"#);
        let fake_jwt = format!("eyJhbGciOiJub25lIn0.{payload}.sig");
        assert_eq!(
            extract_jwt_identity_key(&fake_jwt).as_deref(),
            Some("jwt:https://clerk.example:user_42:org_9")
        );
        assert!(extract_jwt_identity_key("opaque_token_without_dots").is_none());

        let upstash_acc = state
            .db
            .create_connector_account(CreateConnectorAccountInput {
                id: None,
                connector_id: "upstash".to_string(),
                label: "Upstash".to_string(),
                auth_kind: "mcp-oauth".to_string(),
                secret_id: "conn-upstash-1".to_string(),
                masked_hint: Some("OAuth 2.1".to_string()),
                external_identity_json: "{}".to_string(),
                config_json: serde_json::to_string(&McpConnectorAccountConfig {
                    mcp_url: "https://mcp.upstash.com/mcp".to_string(),
                    read_only: false,
                    oauth: None,
                    auth_header_name: None,
                    auth_header_prefix: None,
                })
                .unwrap(),
                enabled: true,
                status: ConnectorStatus::Connected.as_str().to_string(),
            })
            .unwrap();

        // Same default label + opaque token updates in place
        assert_eq!(
            find_matching_existing_account(
                &state,
                &DedupeProbe {
                    connector_id: "upstash",
                    auth_kind: "mcp-oauth",
                    exclude_account_id: None,
                    external_id: None,
                    primary_secret: None,
                    mcp_url: Some("https://mcp.upstash.com/mcp"),
                    read_only: Some(false),
                    label: Some("Upstash"),
                },
            )
            .map(|a| a.id),
            Some(upstash_acc.id)
        );

        // Distinct label ("Upstash Work") allows adding a second opaque-token workspace
        assert!(find_matching_existing_account(
            &state,
            &DedupeProbe {
                connector_id: "upstash",
                auth_kind: "mcp-oauth",
                exclude_account_id: None,
                external_id: None,
                primary_secret: None,
                mcp_url: Some("https://mcp.upstash.com/mcp"),
                read_only: Some(false),
                label: Some("Upstash Work"),
            },
        )
        .is_none());
    }
}
