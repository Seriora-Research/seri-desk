use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_storage::Database;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::adapters::{apply_extra_headers, join_endpoint};
use crate::catalog::CatalogService;
use crate::error::ProviderError;
use crate::oauth::loopback::{
    LoopbackCallbackOutcome, LoopbackServer, LoopbackServerConfig, DEFAULT_LOOPBACK_TIMEOUT,
};
use crate::oauth::{
    expires_at_from_secs, now_ms, parse_json_or_error_body, random_base64url, send_cancellable,
    OAuthGrant, OAuthSessionManager, SubscriptionFailureKind,
};
use crate::types::{CatalogModel, CredentialKind, ReasoningEffort, ReasoningSupport};

pub const CODEX_PROVIDER_ID: &str = "openai";
pub const CODEX_ISSUER_DEFAULT: &str = "https://auth.openai.com";
pub const CODEX_CLIENT_ID_DEFAULT: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
pub const CODEX_BACKEND_BASE_URL_DEFAULT: &str = "https://chatgpt.com/backend-api/codex";
pub const CODEX_CLIENT_VERSION_DEFAULT: &str = "0.148.0";
pub const CODEX_ORIGINATOR: &str = "seri";
pub const CODEX_SCOPE: &str =
    "openid profile email offline_access api.connectors.read api.connectors.invoke";
pub const CODEX_CALLBACK_PATH: &str = "/auth/callback";
pub const CODEX_CALLBACK_PORTS: &[u16] = &[1455, 1457];
pub const CODEX_LOGIN_TIMEOUT: Duration = DEFAULT_LOOPBACK_TIMEOUT;
pub const CODEX_MAX_MODEL_PAGES: usize = 20;
pub const CODEX_IGNORE_SETTING_KEY: &str = "oauth.openai.codex_ignore";
pub const CODEX_BORROWED_CLIENT_WARNING: &str = "This uses Codex CLI's OAuth client id, which seri does not own. Traffic from the connected account is attributed to that id. If OpenAI rate-limits, revokes, or rotates it, this subscription stops working, and every other harness using the same id breaks at the same moment.";

const OPENAI_AUTH_CLAIM: &str = "https://api.openai.com/auth";
const CODEX_AUTH_FILENAME: &str = "auth.json";
const CODEX_DEFAULT_CONTEXT_WINDOW: u32 = 272_000;
const CODEX_DEFAULT_MAX_OUTPUT_TOKENS: u32 = 16_384;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CodexOAuthConfig {
    pub issuer: String,
    pub client_id: String,
    pub backend_base_url: String,
    pub client_version: String,
}

impl Default for CodexOAuthConfig {
    fn default() -> Self {
        Self {
            issuer: CODEX_ISSUER_DEFAULT.to_string(),
            client_id: CODEX_CLIENT_ID_DEFAULT.to_string(),
            backend_base_url: CODEX_BACKEND_BASE_URL_DEFAULT.to_string(),
            client_version: CODEX_CLIENT_VERSION_DEFAULT.to_string(),
        }
    }
}

impl CodexOAuthConfig {
    pub fn authorize_endpoint(&self) -> String {
        join_endpoint(&self.issuer, "/oauth/authorize")
    }

    pub fn token_endpoint(&self) -> String {
        join_endpoint(&self.issuer, "/oauth/token")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CodexCatalogFetchResult {
    pub models: Vec<CatalogModel>,
    pub plan_type: Option<String>,
}

pub fn generate_pkce_verifier() -> Result<String, ProviderError> {
    random_base64url(32)
}

pub fn pkce_challenge_s256(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub fn generate_oauth_state() -> Result<String, ProviderError> {
    random_base64url(32)
}

pub fn build_codex_authorize_url(
    config: &CodexOAuthConfig,
    redirect_uri: &str,
    code_challenge: &str,
    state: &str,
) -> Result<String, ProviderError> {
    let mut url = Url::parse(&config.authorize_endpoint()).map_err(|err| {
        ProviderError::Protocol(format!(
            "invalid Codex authorize endpoint '{}': {err}",
            config.issuer
        ))
    })?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &config.client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", CODEX_SCOPE)
        .append_pair("code_challenge", code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("id_token_add_organizations", "true")
        .append_pair("codex_cli_simplified_flow", "true")
        .append_pair("state", state)
        .append_pair("originator", CODEX_ORIGINATOR);
    Ok(url.into())
}

pub fn decode_jwt_payload(jwt: &str) -> Result<Value, ProviderError> {
    let mut segments = jwt.split('.');
    let _header = segments
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ProviderError::Protocol("ChatGPT access token is not a JWT".to_string()))?;
    let payload_b64 = segments
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ProviderError::Protocol("ChatGPT access token is not a JWT".to_string()))?;
    let _signature = segments
        .next()
        .ok_or_else(|| ProviderError::Protocol("ChatGPT access token is not a JWT".to_string()))?;
    if segments.next().is_some() {
        return Err(ProviderError::Protocol(
            "ChatGPT access token has unexpected JWT segments".to_string(),
        ));
    }

    let decoded = URL_SAFE_NO_PAD
        .decode(payload_b64.as_bytes())
        .map_err(|_| {
            ProviderError::Protocol(
                "ChatGPT access token payload is not valid base64url".to_string(),
            )
        })?;
    let value: Value = serde_json::from_slice(&decoded).map_err(|_| {
        ProviderError::Protocol("ChatGPT access token payload is not valid JSON".to_string())
    })?;
    if !value.is_object() {
        return Err(ProviderError::Protocol(
            "ChatGPT access token payload is not a JSON object".to_string(),
        ));
    }
    Ok(value)
}

pub fn extract_codex_account_id(access_token: &str) -> Result<String, ProviderError> {
    let payload = decode_jwt_payload(access_token)?;
    let claim = payload
        .get(OPENAI_AUTH_CLAIM)
        .and_then(Value::as_object)
        .ok_or_else(|| {
            ProviderError::Protocol("ChatGPT access token has no auth claim".to_string())
        })?;
    let account_id = claim
        .get("chatgpt_account_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ProviderError::Protocol("ChatGPT access token has no chatgpt_account_id".to_string())
        })?;
    Ok(account_id.to_string())
}

pub fn extract_jwt_expiry_ms(access_token: &str) -> Option<i64> {
    let payload = decode_jwt_payload(access_token).ok()?;
    let exp = payload.get("exp")?;
    if let Some(secs) = exp.as_i64() {
        return secs.checked_mul(1_000);
    }
    let secs_f64 = exp.as_f64()?;
    if secs_f64.is_finite() && secs_f64 > 0.0 {
        Some((secs_f64 * 1_000.0) as i64)
    } else {
        None
    }
}

pub fn extract_codex_plan_type(access_token: &str) -> Option<String> {
    let payload = decode_jwt_payload(access_token).ok()?;
    payload
        .get(OPENAI_AUTH_CLAIM)
        .and_then(Value::as_object)
        .and_then(|claim| {
            claim
                .get("chatgpt_plan_type")
                .or_else(|| claim.get("plan_type"))
        })
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

pub struct CodexAuthFlow {
    authorize_url: String,
    redirect_uri: String,
    state: String,
    code_verifier: String,
    server: LoopbackServer,
}

impl CodexAuthFlow {
    pub fn authorize_url(&self) -> &str {
        &self.authorize_url
    }

    pub fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    pub fn port(&self) -> u16 {
        self.server.port()
    }

    pub fn state(&self) -> &str {
        &self.state
    }

    pub async fn finish(
        self,
        session_mgr: &OAuthSessionManager,
        config: &CodexOAuthConfig,
        db: Option<&Database>,
        timeout: Duration,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError> {
        self.finish_for_slot(session_mgr, CODEX_PROVIDER_ID, config, db, timeout, cancel)
            .await
    }

    pub async fn finish_for_slot(
        self,
        session_mgr: &OAuthSessionManager,
        secret_id: &str,
        config: &CodexOAuthConfig,
        db: Option<&Database>,
        timeout: Duration,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError> {
        let outcome = self
            .server
            .wait_for_callback(&self.state, timeout, cancel.clone())
            .await?;

        let code = match outcome {
            LoopbackCallbackOutcome::Code { code, .. } => code,
            LoopbackCallbackOutcome::Cancelled => {
                return Err(ProviderError::SubscriptionFailed {
                    provider_id: CODEX_PROVIDER_ID.to_string(),
                    kind: SubscriptionFailureKind::Cancelled,
                    message: "ChatGPT subscription sign-in was cancelled".to_string(),
                });
            }
            LoopbackCallbackOutcome::Timeout => {
                return Err(ProviderError::SubscriptionFailed {
                    provider_id: CODEX_PROVIDER_ID.to_string(),
                    kind: SubscriptionFailureKind::Expired,
                    message: "The ChatGPT connect request expired. Please try again.".to_string(),
                });
            }
            LoopbackCallbackOutcome::Denied { error, description } => {
                let message = description
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(error);
                return Err(ProviderError::SubscriptionFailed {
                    provider_id: CODEX_PROVIDER_ID.to_string(),
                    kind: SubscriptionFailureKind::Cancelled,
                    message,
                });
            }
        };

        let grant = exchange_codex_authorization_code(
            session_mgr.http_client(),
            config,
            &code,
            &self.code_verifier,
            &self.redirect_uri,
            &cancel,
        )
        .await?;

        session_mgr.save_grant_for_slot(secret_id, &grant)?;
        if let Some(db) = db {
            set_codex_ignore(db, false)?;
        }
        Ok(grant)
    }
}

pub async fn start_codex_pkce_flow(
    config: &CodexOAuthConfig,
    preferred_ports: Option<&[u16]>,
) -> Result<CodexAuthFlow, ProviderError> {
    let server = LoopbackServer::bind(LoopbackServerConfig {
        preferred_ports: preferred_ports.unwrap_or(CODEX_CALLBACK_PORTS).to_vec(),
        callback_path: CODEX_CALLBACK_PATH.to_string(),
        redirect_host: "localhost".to_string(),
        fallback_ephemeral: true,
    })
    .await?;

    let code_verifier = generate_pkce_verifier()?;
    let code_challenge = pkce_challenge_s256(&code_verifier);
    let state = generate_oauth_state()?;
    let redirect_uri = server.redirect_uri().to_string();
    let authorize_url = build_codex_authorize_url(config, &redirect_uri, &code_challenge, &state)?;

    Ok(CodexAuthFlow {
        authorize_url,
        redirect_uri,
        state,
        code_verifier,
        server,
    })
}

pub async fn exchange_codex_authorization_code(
    http: &Client,
    config: &CodexOAuthConfig,
    code: &str,
    code_verifier: &str,
    redirect_uri: &str,
    cancel: &CancellationToken,
) -> Result<OAuthGrant, ProviderError> {
    let request = http
        .post(config.token_endpoint())
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", config.client_id.as_str()),
            ("code", code),
            ("code_verifier", code_verifier),
            ("redirect_uri", redirect_uri),
        ])
        .build()
        .map_err(|err| {
            ProviderError::Http(format!(
                "failed to build Codex code exchange request: {err}"
            ))
        })?;

    let response = send_cancellable(http, request, cancel).await?;
    let (status, payload) = parse_json_or_error_body(response).await;
    if !status.is_success() {
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            message: format!("ChatGPT authorization-code exchange failed: {payload}"),
        });
    }

    let obtained_at_ms = now_ms();
    let access_token = required_codex_str(&payload, "access_token")?;
    let refresh_token = required_codex_str(&payload, "refresh_token")?;
    let account_id = extract_codex_account_id(&access_token)?;
    let expires_in = payload.get("expires_in").and_then(Value::as_u64);
    let expires_at_ms = expires_at_from_secs(obtained_at_ms, expires_in)
        .or_else(|| extract_jwt_expiry_ms(&access_token));
    let scope = payload
        .get("scope")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let plan_type = extract_codex_plan_type(&access_token);

    Ok(OAuthGrant {
        access_token,
        refresh_token: Some(refresh_token),
        obtained_at_ms,
        expires_at_ms,
        scope,
        account_id: Some(account_id),
        plan_type,
    })
}

pub async fn refresh_codex_grant(
    http: &Client,
    config: &CodexOAuthConfig,
    current: &OAuthGrant,
    cancel: &CancellationToken,
) -> Result<OAuthGrant, ProviderError> {
    let refresh_token = current
        .refresh_token
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ProviderError::SubscriptionFailed {
            provider_id: CODEX_PROVIDER_ID.to_string(),
            kind: SubscriptionFailureKind::ReconnectRequired,
            message: "Your ChatGPT plan session has expired. Connect it again.".to_string(),
        })?;

    let request = http
        .post(config.token_endpoint())
        .header(CONTENT_TYPE, "application/json")
        .json(&json!({
            "client_id": config.client_id,
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
        }))
        .build()
        .map_err(|err| {
            ProviderError::Http(format!("failed to build Codex refresh request: {err}"))
        })?;

    let response = send_cancellable(http, request, cancel).await?;
    let (status, payload) = parse_json_or_error_body(response).await;

    if status == StatusCode::FORBIDDEN {
        let message = payload
            .get("error_description")
            .or_else(|| payload.get("error"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Plan tier not allowed")
            .to_string();
        return Err(ProviderError::SubscriptionFailed {
            provider_id: CODEX_PROVIDER_ID.to_string(),
            kind: SubscriptionFailureKind::TierDenied,
            message,
        });
    }

    if payload.get("error").and_then(Value::as_str) == Some("invalid_grant") {
        return Err(ProviderError::SubscriptionFailed {
            provider_id: CODEX_PROVIDER_ID.to_string(),
            kind: SubscriptionFailureKind::ReconnectRequired,
            message: "Your ChatGPT plan session has expired. Connect it again.".to_string(),
        });
    }

    if !status.is_success() {
        let reason = payload
            .get("error")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| status.as_u16().to_string());
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            message: format!("ChatGPT refresh failed: {reason}"),
        });
    }

    let obtained_at_ms = now_ms();
    let access_token = required_codex_str(&payload, "access_token")?;
    let rotated_refresh = payload
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(refresh_token)
        .to_string();
    let account_id = extract_codex_account_id(&access_token)
        .ok()
        .or_else(|| current.account_id.clone());
    let expires_in = payload.get("expires_in").and_then(Value::as_u64);
    let expires_at_ms = expires_at_from_secs(obtained_at_ms, expires_in)
        .or_else(|| extract_jwt_expiry_ms(&access_token));
    let plan_type = extract_codex_plan_type(&access_token).or_else(|| current.plan_type.clone());

    Ok(OAuthGrant {
        access_token,
        refresh_token: Some(rotated_refresh),
        obtained_at_ms,
        expires_at_ms,
        scope: current.scope.clone(),
        account_id,
        plan_type,
    })
}

pub fn default_codex_home() -> Option<PathBuf> {
    if let Some(custom) = std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(custom));
    }
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    home.filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join(".codex"))
}

pub fn is_codex_ignored(db: &Database) -> Result<bool, ProviderError> {
    Ok(db
        .get_setting(CODEX_IGNORE_SETTING_KEY)?
        .and_then(|v| v.as_bool())
        .unwrap_or(false))
}

pub fn set_codex_ignore(db: &Database, ignored: bool) -> Result<(), ProviderError> {
    db.set_setting(CODEX_IGNORE_SETTING_KEY, &Value::Bool(ignored))?;
    Ok(())
}

pub fn import_external_codex_grant(
    codex_home_override: Option<&Path>,
) -> Result<Option<OAuthGrant>, ProviderError> {
    let Some(home) = codex_home_override
        .map(Path::to_path_buf)
        .or_else(default_codex_home)
    else {
        return Ok(None);
    };

    let auth_path = home.join(CODEX_AUTH_FILENAME);
    let Ok(raw) = std::fs::read_to_string(&auth_path) else {
        return Ok(None);
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return Ok(None);
    };

    let auth_mode = parsed
        .get("auth_mode")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if auth_mode != "chatgpt" {
        return Ok(None);
    }

    let Some(tokens) = parsed.get("tokens").and_then(Value::as_object) else {
        return Ok(None);
    };
    let Some(access_token) = tokens
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
    else {
        return Ok(None);
    };

    let refresh_token = tokens
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let account_id = tokens
        .get("account_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| extract_codex_account_id(&access_token).ok());
    let expires_at_ms = extract_jwt_expiry_ms(&access_token);
    let plan_type = extract_codex_plan_type(&access_token);

    Ok(Some(OAuthGrant {
        access_token,
        refresh_token,
        obtained_at_ms: now_ms(),
        expires_at_ms,
        scope: None,
        account_id,
        plan_type,
    }))
}

pub fn import_external_codex_grant_into_store(
    session_mgr: &OAuthSessionManager,
    db: &Database,
    codex_home_override: Option<&Path>,
) -> Result<Option<OAuthGrant>, ProviderError> {
    import_external_codex_grant_into_slot(
        session_mgr,
        CODEX_PROVIDER_ID,
        db,
        codex_home_override,
        true,
    )
}

pub fn import_external_codex_grant_into_slot(
    session_mgr: &OAuthSessionManager,
    secret_id: &str,
    db: &Database,
    codex_home_override: Option<&Path>,
    respect_ignore: bool,
) -> Result<Option<OAuthGrant>, ProviderError> {
    if respect_ignore && is_codex_ignored(db)? {
        return Ok(None);
    }
    let Some(grant) = import_external_codex_grant(codex_home_override)? else {
        return Ok(None);
    };
    session_mgr.save_grant_for_slot(secret_id, &grant)?;
    if !respect_ignore {
        set_codex_ignore(db, false)?;
    }
    Ok(Some(grant))
}

pub fn disconnect_codex(
    session_mgr: &OAuthSessionManager,
    db: &Database,
) -> Result<(), ProviderError> {
    disconnect_codex_slot(session_mgr, CODEX_PROVIDER_ID, db, true)
}

pub fn disconnect_codex_slot(
    session_mgr: &OAuthSessionManager,
    secret_id: &str,
    db: &Database,
    mark_ignored: bool,
) -> Result<(), ProviderError> {
    session_mgr.delete_grant_for_slot(secret_id)?;
    if mark_ignored {
        set_codex_ignore(db, true)?;
    }
    Ok(())
}

pub fn reconnect_external_codex(db: &Database) -> Result<(), ProviderError> {
    set_codex_ignore(db, false)
}

pub fn codex_request_headers(
    grant: &OAuthGrant,
    _config: &CodexOAuthConfig,
    session_id: &str,
) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    headers.insert("originator".to_string(), CODEX_ORIGINATOR.to_string());
    headers.insert(
        "user-agent".to_string(),
        format!(
            "seri/{} ({}; {})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    );
    if !session_id.is_empty() {
        headers.insert("session_id".to_string(), session_id.to_string());
    }
    if let Some(account_id) = grant.account_id.as_deref().filter(|s| !s.is_empty()) {
        headers.insert("ChatGPT-Account-Id".to_string(), account_id.to_string());
    }
    headers
}

pub fn parse_codex_models_page(
    body: &Value,
) -> (Vec<CatalogModel>, Option<String>, Option<String>) {
    let plan_type = extract_plan_type_from_body(body);
    let next_cursor = body
        .get("nextCursor")
        .or_else(|| body.get("next_cursor"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let items: &[Value] = if let Some(arr) = body.get("data").and_then(Value::as_array) {
        arr
    } else if let Some(arr) = body.get("models").and_then(Value::as_array) {
        arr
    } else if let Some(arr) = body.get("items").and_then(Value::as_array) {
        arr
    } else if let Some(arr) = body.as_array() {
        arr
    } else {
        return (Vec::new(), plan_type, next_cursor);
    };

    let mut models = Vec::new();
    for item in items {
        let Some(row) = item.as_object() else {
            continue;
        };
        let Some(id) = row
            .get("id")
            .or_else(|| row.get("slug"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };

        if let Some(visibility) = row.get("visibility").and_then(Value::as_str) {
            if visibility != "list" {
                continue;
            }
        }
        let supported_in_api = row
            .get("supported_in_api")
            .or_else(|| row.get("supportedInApi"))
            .and_then(Value::as_bool);
        if supported_in_api == Some(false) {
            continue;
        }

        let display_name = row
            .get("displayName")
            .or_else(|| row.get("display_name"))
            .or_else(|| row.get("name"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_string();

        let metadata = row.get("metadata").and_then(Value::as_object);
        let efforts_raw = row
            .get("supportedReasoningEfforts")
            .or_else(|| row.get("supported_reasoning_efforts"))
            .or_else(|| row.get("supported_reasoning_levels"))
            .or_else(|| row.get("reasoningEfforts"))
            .or_else(|| metadata.and_then(|m| m.get("supported_reasoning_levels")))
            .and_then(Value::as_array);

        let mut efforts = Vec::new();
        if let Some(arr) = efforts_raw {
            for entry in arr {
                let raw_name = entry.as_str().or_else(|| {
                    entry.as_object().and_then(|obj| {
                        obj.get("reasoningEffort")
                            .or_else(|| obj.get("effort"))
                            .and_then(Value::as_str)
                    })
                });
                if let Some(effort) = raw_name.and_then(parse_reasoning_effort) {
                    if !efforts.contains(&effort) {
                        efforts.push(effort);
                    }
                }
            }
        }

        let reasoning = if efforts.is_empty() {
            ReasoningSupport::None
        } else {
            ReasoningSupport::Effort { values: efforts }
        };

        models.push(CatalogModel {
            provider_id: CODEX_PROVIDER_ID.to_string(),
            model_id: id.to_string(),
            display_name,
            credential_kind: CredentialKind::Subscription,
            context_window: CODEX_DEFAULT_CONTEXT_WINDOW,
            max_output_tokens: CODEX_DEFAULT_MAX_OUTPUT_TOKENS,
            supports_tool_calling: true,
            supports_vision: true,
            reasoning,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: crate::capabilities::ModelTier::default(),
        });
    }

    (models, plan_type, next_cursor)
}

pub fn apply_codex_catalog_overlay(catalog: &mut CatalogService, models: Vec<CatalogModel>) {
    if models.is_empty() {
        return;
    }
    let enriched = models
        .into_iter()
        .map(|mut model| {
            if let Some(existing) =
                catalog.find_model(CODEX_PROVIDER_ID, &model.model_id, CredentialKind::ApiKey)
            {
                model.context_window = existing.context_window;
                model.max_output_tokens = existing.max_output_tokens;
                model.supports_tool_calling = existing.supports_tool_calling;
                model.supports_vision = existing.supports_vision;
                if matches!(model.reasoning, ReasoningSupport::None) {
                    model.reasoning = existing.reasoning.clone();
                }
            }
            model.credential_kind = CredentialKind::Subscription;
            model.pricing = None;
            model
        })
        .collect();
    catalog.apply_subscription_overlay(CODEX_PROVIDER_ID, enriched);
}

pub async fn fetch_codex_catalog_models(
    session_mgr: &OAuthSessionManager,
    config: &CodexOAuthConfig,
    cancel: CancellationToken,
) -> Result<CodexCatalogFetchResult, ProviderError> {
    fetch_codex_catalog_models_for_slot(session_mgr, CODEX_PROVIDER_ID, config, cancel).await
}

pub async fn fetch_codex_catalog_models_for_slot(
    session_mgr: &OAuthSessionManager,
    secret_id: &str,
    config: &CodexOAuthConfig,
    cancel: CancellationToken,
) -> Result<CodexCatalogFetchResult, ProviderError> {
    let session_id = Uuid::new_v4().to_string();
    let mut models = Vec::new();
    let mut plan_type: Option<String> = None;
    let mut cursor: Option<String> = None;

    for _page in 0..CODEX_MAX_MODEL_PAGES {
        let mut page_url = Url::parse(&join_endpoint(&config.backend_base_url, "/models"))
            .map_err(|err| {
                ProviderError::Protocol(format!(
                    "invalid Codex backend_base_url '{}': {err}",
                    config.backend_base_url
                ))
            })?;
        page_url
            .query_pairs_mut()
            .append_pair("client_version", &config.client_version);
        if let Some(cur) = cursor.as_deref() {
            page_url.query_pairs_mut().append_pair("cursor", cur);
        }
        let url_str: String = page_url.into();

        let http_for_refresh = session_mgr.http_client().clone();
        let cfg_for_refresh = config.clone();
        let cancel_for_refresh = cancel.clone();
        let session_id_ref = session_id.as_str();

        let response = session_mgr
            .execute_authed_for_slot(
                CODEX_PROVIDER_ID,
                secret_id,
                |http, grant| {
                    let mut headers = codex_request_headers(grant, config, session_id_ref);
                    headers.insert("accept".to_string(), "application/json".to_string());
                    apply_extra_headers(http.get(&url_str), &headers)
                },
                move |current| async move {
                    refresh_codex_grant(
                        &http_for_refresh,
                        &cfg_for_refresh,
                        &current,
                        &cancel_for_refresh,
                    )
                    .await
                },
                cancel.clone(),
            )
            .await?;

        let (status, body) = parse_json_or_error_body(response).await;
        if !status.is_success() {
            return Err(ProviderError::HttpStatus {
                status: status.as_u16(),
                message: format!("ChatGPT plan model list failed ({})", status.as_u16()),
            });
        }

        let (page_models, page_plan, next_cursor) = parse_codex_models_page(&body);
        if page_plan.is_some() {
            plan_type = page_plan;
        }
        models.extend(page_models);

        match next_cursor {
            Some(next) if cursor.as_deref() != Some(next.as_str()) => cursor = Some(next),
            _ => break,
        }
    }

    if let Some(ref discovered_plan) = plan_type {
        if let Ok(Some(mut stored)) = session_mgr.load_grant(CODEX_PROVIDER_ID) {
            if stored.plan_type.as_deref() != Some(discovered_plan.as_str()) {
                stored.plan_type = Some(discovered_plan.clone());
                let _ = session_mgr.save_grant(CODEX_PROVIDER_ID, &stored);
            }
        }
    }

    Ok(CodexCatalogFetchResult { models, plan_type })
}

fn extract_plan_type_from_body(body: &Value) -> Option<String> {
    let target = body
        .get("account")
        .and_then(Value::as_object)
        .or_else(|| body.as_object())?;
    target
        .get("planType")
        .or_else(|| target.get("plan_type"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn parse_reasoning_effort(raw: &str) -> Option<ReasoningEffort> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => Some(ReasoningEffort::Off),
        "minimal" | "low" => Some(ReasoningEffort::Low),
        "medium" => Some(ReasoningEffort::Medium),
        "high" => Some(ReasoningEffort::High),
        "xhigh" | "max" => Some(ReasoningEffort::Max),
        _ => None,
    }
}

fn required_codex_str(payload: &Value, field: &str) -> Result<String, ProviderError> {
    payload
        .get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| {
            ProviderError::Protocol(format!("ChatGPT token response carried no '{field}'"))
        })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as StdMutex};

    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    fn make_test_jwt(account_id: &str, plan_type: Option<&str>, exp: i64) -> String {
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
        let mut auth_claim = serde_json::Map::new();
        auth_claim.insert(
            "chatgpt_account_id".to_string(),
            Value::String(account_id.to_string()),
        );
        if let Some(plan) = plan_type {
            auth_claim.insert(
                "chatgpt_plan_type".to_string(),
                Value::String(plan.to_string()),
            );
        }
        let payload_json = json!({
            "sub": "user-1",
            "exp": exp,
            OPENAI_AUTH_CLAIM: Value::Object(auth_claim),
        });
        let payload = URL_SAFE_NO_PAD.encode(payload_json.to_string());
        format!("{header}.{payload}.signature")
    }

    async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
        let mut buf = vec![0u8; 8192];
        let n = socket.read(&mut buf).await.unwrap_or(0);
        String::from_utf8_lossy(&buf[..n]).into_owned()
    }

    async fn write_json(socket: &mut tokio::net::TcpStream, status: &str, body: &str) {
        let resp = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = socket.write_all(resp.as_bytes()).await;
        let _ = socket.shutdown().await;
    }

    #[test]
    fn pkce_s256_and_jwt_account_id_decoding_match_spec() {
        // RFC 7636 Appendix B test vector.
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            pkce_challenge_s256(verifier),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );

        let jwt = make_test_jwt("acct-codex-99", Some("plus"), 1_900_000_000);
        assert_eq!(extract_codex_account_id(&jwt).unwrap(), "acct-codex-99");
        assert_eq!(extract_jwt_expiry_ms(&jwt), Some(1_900_000_000_000));
        assert_eq!(extract_codex_plan_type(&jwt).as_deref(), Some("plus"));

        assert!(extract_codex_account_id("not-a-jwt").is_err());
    }

    #[tokio::test]
    async fn pkce_loopback_flow_rejects_bad_state_exchanges_token_and_paginates_models() {
        let token_jwt = make_test_jwt("acct-live-77", None, 1_950_000_000);
        let token_jwt_srv = token_jwt.clone();
        let captured_token_body = Arc::new(StdMutex::new(String::new()));
        let captured_token_body_srv = Arc::clone(&captured_token_body);

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let token_jwt = token_jwt_srv.clone();
                let captured_body = Arc::clone(&captured_token_body_srv);
                tokio::spawn(async move {
                    let req = read_request(&mut socket).await;
                    let first_line = req.lines().next().unwrap_or("");
                    if first_line.starts_with("POST /oauth/token ") {
                        if let Some((_, body)) = req.split_once("\r\n\r\n") {
                            *captured_body.lock().unwrap() = body.to_string();
                        }
                        let resp = json!({
                            "access_token": token_jwt,
                            "refresh_token": "codex-rt-1",
                            "expires_in": 3600
                        })
                        .to_string();
                        write_json(&mut socket, "200 OK", &resp).await;
                    } else if first_line.starts_with("GET /backend/models?") {
                        assert!(req
                            .to_ascii_lowercase()
                            .contains("chatgpt-account-id: acct-live-77"));
                        if first_line.contains("cursor=page-2") {
                            let resp = json!({
                                "planType": "pro",
                                "data": [
                                    {
                                        "id": "gpt-5-codex",
                                        "displayName": "GPT-5 Codex",
                                        "visibility": "list",
                                        "supportedReasoningEfforts": [
                                            {"effort": "low"},
                                            {"effort": "medium"},
                                            {"effort": "high"},
                                            {"effort": "xhigh"}
                                        ]
                                    },
                                    {
                                        "id": "hidden-model",
                                        "visibility": "hide"
                                    }
                                ]
                            })
                            .to_string();
                            write_json(&mut socket, "200 OK", &resp).await;
                        } else {
                            let resp = json!({
                                "account": { "planType": "pro" },
                                "nextCursor": "page-2",
                                "models": [
                                    {
                                        "slug": "gpt-5",
                                        "display_name": "GPT-5",
                                        "supported_reasoning_efforts": ["low", "medium", "high"]
                                    }
                                ]
                            })
                            .to_string();
                            write_json(&mut socket, "200 OK", &resp).await;
                        }
                    } else {
                        write_json(&mut socket, "404 Not Found", r#"{"error":"not_found"}"#).await;
                    }
                });
            }
        });

        let config = CodexOAuthConfig {
            issuer: base.clone(),
            client_id: "test-codex-client".to_string(),
            backend_base_url: format!("{base}/backend"),
            client_version: "0.148.0".to_string(),
        };
        let db = Database::open_in_memory().unwrap();
        set_codex_ignore(&db, true).unwrap();

        let flow = start_codex_pkce_flow(&config, Some(&[])).await.unwrap();
        let port = flow.port();
        let state = flow.state().to_string();
        let auth_url = Url::parse(flow.authorize_url()).unwrap();
        let params: BTreeMap<String, String> = auth_url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        assert_eq!(
            params.get("code_challenge_method").map(String::as_str),
            Some("S256")
        );
        assert_eq!(
            params.get("state").map(String::as_str),
            Some(state.as_str())
        );

        let secrets = Arc::new(MemorySecretStore::new());
        let mgr = Arc::new(OAuthSessionManager::new(secrets, Client::new()));
        let mgr_flow = Arc::clone(&mgr);
        let cfg_flow = config.clone();
        let db_flow = db.clone();

        let finish_task = tokio::spawn(async move {
            flow.finish(
                &mgr_flow,
                &cfg_flow,
                Some(&db_flow),
                Duration::from_secs(5),
                CancellationToken::new(),
            )
            .await
        });

        let http = Client::new();
        let bad_state = http
            .get(format!(
                "http://127.0.0.1:{port}{CODEX_CALLBACK_PATH}?code=bad&state=wrong-state"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_state.status().as_u16(), 400);

        let good_cb = http
            .get(format!(
                "http://127.0.0.1:{port}{CODEX_CALLBACK_PATH}?code=good-auth-code&state={state}"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(good_cb.status().as_u16(), 200);

        let grant = finish_task.await.unwrap().unwrap();
        assert_eq!(grant.access_token, token_jwt);
        assert_eq!(grant.account_id.as_deref(), Some("acct-live-77"));
        assert!(!is_codex_ignored(&db).unwrap());

        let token_body = captured_token_body.lock().unwrap().clone();
        assert!(token_body.contains("grant_type=authorization_code"));
        assert!(token_body.contains("code=good-auth-code"));
        assert!(token_body.contains("code_verifier="));

        let fetched = fetch_codex_catalog_models(&mgr, &config, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(fetched.plan_type.as_deref(), Some("pro"));
        assert_eq!(fetched.models.len(), 2);
        assert_eq!(fetched.models[0].model_id, "gpt-5");
        assert_eq!(fetched.models[1].model_id, "gpt-5-codex");
        assert_eq!(
            fetched.models[1].reasoning,
            ReasoningSupport::Effort {
                values: vec![
                    ReasoningEffort::Low,
                    ReasoningEffort::Medium,
                    ReasoningEffort::High,
                    ReasoningEffort::Max,
                ]
            }
        );

        let status = mgr.subscription_status(CODEX_PROVIDER_ID).unwrap();
        assert!(status.connected);
        assert_eq!(status.plan_type.as_deref(), Some("pro"));
        assert_eq!(
            status.borrowed_client_warning.as_deref(),
            Some(CODEX_BORROWED_CLIENT_WARNING)
        );

        let mut catalog = CatalogService::from_bundled().unwrap();
        apply_codex_catalog_overlay(&mut catalog, fetched.models);
        let overlaid = catalog
            .find_model("openai", "gpt-5-codex", CredentialKind::Subscription)
            .unwrap();
        assert!(overlaid.pricing.is_none());
    }

    #[test]
    fn external_codex_auth_json_import_and_disconnect_are_non_destructive() {
        let dir = tempdir().unwrap();
        let auth_path = dir.path().join("auth.json");
        let jwt = make_test_jwt("acct-external-1", Some("plus"), 1_960_000_000);
        let original_contents = json!({
            "auth_mode": "chatgpt",
            "tokens": {
                "access_token": jwt,
                "refresh_token": "ext-refresh-1",
                "account_id": "acct-external-1"
            }
        })
        .to_string();
        std::fs::write(&auth_path, &original_contents).unwrap();

        let db = Database::open_in_memory().unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        let mgr = OAuthSessionManager::new(secrets, Client::new());

        let imported = import_external_codex_grant_into_store(&mgr, &db, Some(dir.path()))
            .unwrap()
            .unwrap();
        assert_eq!(imported.account_id.as_deref(), Some("acct-external-1"));
        assert_eq!(imported.refresh_token.as_deref(), Some("ext-refresh-1"));
        assert!(mgr.load_grant(CODEX_PROVIDER_ID).unwrap().is_some());

        disconnect_codex(&mgr, &db).unwrap();
        assert!(mgr.load_grant(CODEX_PROVIDER_ID).unwrap().is_none());
        assert!(is_codex_ignored(&db).unwrap());
        assert_eq!(
            std::fs::read_to_string(&auth_path).unwrap(),
            original_contents
        );

        let blocked = import_external_codex_grant_into_store(&mgr, &db, Some(dir.path())).unwrap();
        assert!(blocked.is_none());

        reconnect_external_codex(&db).unwrap();
        let reimported =
            import_external_codex_grant_into_store(&mgr, &db, Some(dir.path())).unwrap();
        assert!(reimported.is_some());

        std::fs::write(
            &auth_path,
            r#"{"auth_mode":"api_key","tokens":{"access_token":"sk-1"}}"#,
        )
        .unwrap();
        assert!(import_external_codex_grant(Some(dir.path()))
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn refresh_codex_grant_handles_rotation_403_and_invalid_grant() {
        let rotated_jwt = make_test_jwt("acct-rotated-2", Some("pro"), 1_970_000_000);
        let cases = [
            (
                "200 OK",
                json!({ "access_token": rotated_jwt, "expires_in": 1800 }).to_string(),
                None,
            ),
            (
                "403 Forbidden",
                r#"{"error_description":"Plus or Pro required"}"#.to_string(),
                Some(SubscriptionFailureKind::TierDenied),
            ),
            (
                "400 Bad Request",
                r#"{"error":"invalid_grant"}"#.to_string(),
                Some(SubscriptionFailureKind::ReconnectRequired),
            ),
        ];

        for (status, body, expected_err) in cases {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let status_s = status.to_string();
            let body_s = body.clone();
            tokio::spawn(async move {
                if let Ok((mut socket, _)) = listener.accept().await {
                    let _ = read_request(&mut socket).await;
                    write_json(&mut socket, &status_s, &body_s).await;
                }
            });

            let config = CodexOAuthConfig {
                issuer: format!("http://{addr}"),
                client_id: "c".to_string(),
                backend_base_url: format!("http://{addr}"),
                client_version: "0.148.0".to_string(),
            };
            let current = OAuthGrant {
                access_token: "old".to_string(),
                refresh_token: Some("rt-keep".to_string()),
                obtained_at_ms: 1,
                expires_at_ms: None,
                scope: None,
                account_id: Some("acct-old".to_string()),
                plan_type: None,
            };

            let res =
                refresh_codex_grant(&Client::new(), &config, &current, &CancellationToken::new())
                    .await;
            match expected_err {
                None => {
                    let updated = res.unwrap();
                    assert_eq!(updated.access_token, rotated_jwt);
                    assert_eq!(updated.refresh_token.as_deref(), Some("rt-keep"));
                    assert_eq!(updated.account_id.as_deref(), Some("acct-rotated-2"));
                    assert_eq!(updated.plan_type.as_deref(), Some("pro"));
                }
                Some(expected_kind) => {
                    let err = res.unwrap_err();
                    assert!(
                        matches!(
                            err,
                            ProviderError::SubscriptionFailed {
                                ref provider_id,
                                kind,
                                ..
                            } if provider_id == "openai" && kind == expected_kind
                        ),
                        "expected {expected_kind:?}, got {err:?}"
                    );
                }
            }
        }
    }
}
