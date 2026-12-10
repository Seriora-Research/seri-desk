use std::collections::BTreeMap;
use std::future::Future;
use std::time::Duration;

use reqwest::header::CONTENT_TYPE;
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta_typescript::Number;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use url::{Origin, Url};

use crate::adapters::{apply_extra_headers, join_endpoint};
use crate::catalog::CatalogService;
use crate::error::ProviderError;
use crate::oauth::{
    expires_at_from_secs, now_ms, parse_json_or_error_body, send_cancellable, OAuthGrant,
    OAuthSessionManager, SubscriptionFailureKind,
};
use crate::types::{CatalogModel, CredentialKind, ReasoningSupport};

pub const GROK_PROVIDER_ID: &str = "xai";
pub const GROK_ISSUER_DEFAULT: &str = "https://auth.x.ai";
pub const GROK_CLIENT_ID_DEFAULT: &str = "b1a00492-073a-47ea-816f-4c329264a828";
pub const GROK_PROXY_BASE_URL_DEFAULT: &str = "https://cli-chat-proxy.grok.com/v1";
pub const GROK_CLIENT_VERSION_DEFAULT: &str = "1.0.44";
pub const GROK_CLIENT_IDENTIFIER: &str = "seri";
pub const GROK_SCOPE: &str = "openid profile email offline_access grok-cli:access api:access";
pub const GROK_BORROWED_CLIENT_WARNING: &str = "This uses Grok Build's OAuth client id, which seri does not own. Traffic from the connected account is attributed to that id. If xAI rate-limits, revokes, or rotates it, this subscription stops working, and every other harness using the same id breaks at the same moment.";

const DEFAULT_POLL_INTERVAL_SECS: u64 = 5;
const SLOW_DOWN_INCREMENT_SECS: u64 = 5;
const DEFAULT_GROK_CONTEXT_WINDOW: u32 = 131_072;
const DEFAULT_GROK_MAX_OUTPUT_TOKENS: u32 = 16_384;

fn parse_semver_tuple(raw: &str) -> Option<(u64, u64, u64)> {
    let core = raw.trim().split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn ensure_min_grok_client_version(version: &str) -> String {
    let trimmed = version.trim();
    if trimmed.is_empty() {
        return GROK_CLIENT_VERSION_DEFAULT.to_string();
    }
    match (
        parse_semver_tuple(trimmed),
        parse_semver_tuple(GROK_CLIENT_VERSION_DEFAULT),
    ) {
        (Some(current), Some(floor)) if current < floor => GROK_CLIENT_VERSION_DEFAULT.to_string(),
        _ => trimmed.to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct GrokOAuthConfig {
    pub issuer: String,
    pub client_id: String,
    pub proxy_base_url: String,
    pub client_version: String,
}

impl Default for GrokOAuthConfig {
    fn default() -> Self {
        Self {
            issuer: GROK_ISSUER_DEFAULT.to_string(),
            client_id: GROK_CLIENT_ID_DEFAULT.to_string(),
            proxy_base_url: GROK_PROXY_BASE_URL_DEFAULT.to_string(),
            client_version: GROK_CLIENT_VERSION_DEFAULT.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrokOidcEndpoints {
    pub device_authorization_endpoint: String,
    pub token_endpoint: String,
    pub userinfo_endpoint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DeviceFlowChallenge {
    pub user_code: String,
    pub verification_uri: String,
    pub verification_uri_complete: String,
    pub device_code: String,
    #[specta(type = Number)]
    pub interval_secs: u64,
    #[specta(type = Number)]
    pub expires_in_secs: u64,
}

pub fn valid_grok_account_id(account_id: &str) -> bool {
    !account_id.is_empty()
        && account_id.len() <= 1024
        && account_id.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

fn pin_same_origin(
    issuer_url: &Url,
    field_name: &str,
    candidate: &str,
) -> Result<String, ProviderError> {
    let parsed = Url::parse(candidate).map_err(|err| {
        ProviderError::Protocol(format!(
            "OIDC discovery returned invalid URL for {field_name} ('{candidate}'): {err}"
        ))
    })?;

    if matches!(issuer_url.origin(), Origin::Opaque(_))
        || parsed.origin() != issuer_url.origin()
        || parsed.scheme() != issuer_url.scheme()
        || parsed.host() != issuer_url.host()
        || parsed.port_or_known_default() != issuer_url.port_or_known_default()
    {
        return Err(ProviderError::Protocol(format!(
            "OIDC discovery for '{}' returned {field_name} on a different origin ('{candidate}')",
            issuer_url.as_str()
        )));
    }

    Ok(candidate.to_string())
}

pub async fn discover_grok_endpoints(
    http: &Client,
    issuer: &str,
    cancel: &CancellationToken,
) -> Result<GrokOidcEndpoints, ProviderError> {
    let issuer_url = Url::parse(issuer).map_err(|err| {
        ProviderError::Protocol(format!("invalid Grok OIDC issuer URL '{issuer}': {err}"))
    })?;
    if !matches!(issuer_url.scheme(), "https" | "http") || issuer_url.host().is_none() {
        return Err(ProviderError::Protocol(format!(
            "Grok OIDC issuer URL must be http(s) with a host: '{issuer}'"
        )));
    }

    let discovery_url = format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    );
    let request = http.get(&discovery_url).build().map_err(|err| {
        ProviderError::Http(format!("failed to build OIDC discovery request: {err}"))
    })?;
    let response = send_cancellable(http, request, cancel).await?;
    let (status, body) = parse_json_or_error_body(response).await;
    if !status.is_success() {
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            message: format!(
                "OIDC discovery for '{issuer}' failed with status {}",
                status.as_u16()
            ),
        });
    }

    let device_raw = body
        .get("device_authorization_endpoint")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ProviderError::Protocol(format!(
                "OIDC discovery for '{issuer}' returned no device_authorization_endpoint"
            ))
        })?;
    let token_raw = body
        .get("token_endpoint")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ProviderError::Protocol(format!(
                "OIDC discovery for '{issuer}' returned no token_endpoint"
            ))
        })?;
    let default_userinfo = format!("{}/oauth2/userinfo", issuer.trim_end_matches('/'));
    let userinfo_raw = body
        .get("userinfo_endpoint")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(&default_userinfo);

    Ok(GrokOidcEndpoints {
        device_authorization_endpoint: pin_same_origin(
            &issuer_url,
            "device_authorization_endpoint",
            device_raw,
        )?,
        token_endpoint: pin_same_origin(&issuer_url, "token_endpoint", token_raw)?,
        userinfo_endpoint: pin_same_origin(&issuer_url, "userinfo_endpoint", userinfo_raw)?,
    })
}

pub async fn start_grok_device_flow(
    http: &Client,
    config: &GrokOAuthConfig,
    cancel: &CancellationToken,
) -> Result<(DeviceFlowChallenge, GrokOidcEndpoints), ProviderError> {
    let endpoints = discover_grok_endpoints(http, &config.issuer, cancel).await?;
    let request = http
        .post(&endpoints.device_authorization_endpoint)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .form(&[
            ("client_id", config.client_id.as_str()),
            ("scope", GROK_SCOPE),
        ])
        .build()
        .map_err(|err| {
            ProviderError::Http(format!("failed to build device code request: {err}"))
        })?;

    let response = send_cancellable(http, request, cancel).await?;
    let (status, body) = parse_json_or_error_body(response).await;
    if !status.is_success() {
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            message: format!("xAI device authorization failed: {body}"),
        });
    }

    let device_code = required_str(&body, "device_code")?;
    let user_code = required_str(&body, "user_code")?;
    let verification_uri = required_str(&body, "verification_uri")?;
    let verification_uri_complete = body
        .get("verification_uri_complete")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(&verification_uri)
        .to_string();
    let expires_in_secs = body
        .get("expires_in")
        .and_then(Value::as_u64)
        .filter(|&v| v > 0)
        .ok_or_else(|| {
            ProviderError::Protocol(
                "xAI device authorization returned invalid expires_in".to_string(),
            )
        })?;
    let interval_secs = body
        .get("interval")
        .and_then(Value::as_u64)
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_POLL_INTERVAL_SECS);

    Ok((
        DeviceFlowChallenge {
            user_code,
            verification_uri,
            verification_uri_complete,
            device_code,
            interval_secs,
            expires_in_secs,
        },
        endpoints,
    ))
}

pub async fn fetch_grok_account_id(
    http: &Client,
    access_token: &str,
    userinfo_endpoint: &str,
    cancel: &CancellationToken,
) -> Result<String, ProviderError> {
    let request = http
        .get(userinfo_endpoint)
        .bearer_auth(access_token)
        .build()
        .map_err(|err| ProviderError::Http(format!("failed to build userinfo request: {err}")))?;
    let response = send_cancellable(http, request, cancel).await?;
    let (status, body) = parse_json_or_error_body(response).await;
    if !status.is_success() {
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            message: format!("xAI userinfo failed with status {}", status.as_u16()),
        });
    }

    let sub = body
        .get("sub")
        .and_then(Value::as_str)
        .filter(|s| valid_grok_account_id(s))
        .ok_or_else(|| {
            ProviderError::Protocol(
                "xAI userinfo returned no valid printable ASCII account id".to_string(),
            )
        })?;
    Ok(sub.to_string())
}

pub async fn poll_grok_device_flow(
    session_mgr: &OAuthSessionManager,
    config: &GrokOAuthConfig,
    challenge: &DeviceFlowChallenge,
    endpoints: &GrokOidcEndpoints,
    cancel: CancellationToken,
) -> Result<OAuthGrant, ProviderError> {
    poll_grok_device_flow_for_slot(
        session_mgr,
        GROK_PROVIDER_ID,
        config,
        challenge,
        endpoints,
        cancel,
    )
    .await
}

pub async fn poll_grok_device_flow_for_slot(
    session_mgr: &OAuthSessionManager,
    secret_id: &str,
    config: &GrokOAuthConfig,
    challenge: &DeviceFlowChallenge,
    endpoints: &GrokOidcEndpoints,
    cancel: CancellationToken,
) -> Result<OAuthGrant, ProviderError> {
    poll_grok_device_flow_with_sleep(
        session_mgr,
        secret_id,
        config,
        challenge,
        endpoints,
        cancel.clone(),
        move |duration| {
            let cancel = cancel.clone();
            async move {
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => false,
                    () = tokio::time::sleep(duration) => true,
                }
            }
        },
    )
    .await
}

async fn poll_grok_device_flow_with_sleep<S, Fut>(
    session_mgr: &OAuthSessionManager,
    secret_id: &str,
    config: &GrokOAuthConfig,
    challenge: &DeviceFlowChallenge,
    endpoints: &GrokOidcEndpoints,
    cancel: CancellationToken,
    mut sleep_fn: S,
) -> Result<OAuthGrant, ProviderError>
where
    S: FnMut(Duration) -> Fut,
    Fut: Future<Output = bool>,
{
    let mut interval_secs = challenge.interval_secs.max(1);
    let deadline = Instant::now() + Duration::from_secs(challenge.expires_in_secs);

    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::SubscriptionFailed {
                provider_id: GROK_PROVIDER_ID.to_string(),
                kind: SubscriptionFailureKind::Cancelled,
                message: "Grok subscription sign-in was cancelled".to_string(),
            });
        }
        if Instant::now() >= deadline {
            return Err(ProviderError::SubscriptionFailed {
                provider_id: GROK_PROVIDER_ID.to_string(),
                kind: SubscriptionFailureKind::Expired,
                message: "The Grok connect request expired. Please try again.".to_string(),
            });
        }

        if !sleep_fn(Duration::from_secs(interval_secs)).await || cancel.is_cancelled() {
            return Err(ProviderError::SubscriptionFailed {
                provider_id: GROK_PROVIDER_ID.to_string(),
                kind: SubscriptionFailureKind::Cancelled,
                message: "Grok subscription sign-in was cancelled".to_string(),
            });
        }

        let request = session_mgr
            .http_client()
            .post(&endpoints.token_endpoint)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .form(&[
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("device_code", challenge.device_code.as_str()),
                ("client_id", config.client_id.as_str()),
            ])
            .build()
            .map_err(|err| {
                ProviderError::Http(format!("failed to build device token request: {err}"))
            })?;

        let response = match send_cancellable(session_mgr.http_client(), request, &cancel).await {
            Ok(resp) => resp,
            Err(ProviderError::Cancelled) => {
                return Err(ProviderError::SubscriptionFailed {
                    provider_id: GROK_PROVIDER_ID.to_string(),
                    kind: SubscriptionFailureKind::Cancelled,
                    message: "Grok subscription sign-in was cancelled".to_string(),
                });
            }
            Err(err) => return Err(err),
        };

        let (status, payload) = parse_json_or_error_body(response).await;

        if status.is_success() {
            let obtained_at_ms = now_ms();
            let access_token = required_str(&payload, "access_token")?;
            let refresh_token = required_str(&payload, "refresh_token")?;
            let expires_in = payload.get("expires_in").and_then(Value::as_u64);
            let scope = payload
                .get("scope")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);

            let account_id = fetch_grok_account_id(
                session_mgr.http_client(),
                &access_token,
                &endpoints.userinfo_endpoint,
                &cancel,
            )
            .await?;

            let grant = OAuthGrant {
                access_token,
                refresh_token: Some(refresh_token),
                obtained_at_ms,
                expires_at_ms: expires_at_from_secs(obtained_at_ms, expires_in),
                scope,
                account_id: Some(account_id),
                plan_type: None,
            };
            session_mgr.save_grant_for_slot(secret_id, &grant)?;
            return Ok(grant);
        }

        if status == StatusCode::FORBIDDEN {
            let message = oauth_error_description(&payload, "Plan tier not allowed");
            return Err(ProviderError::SubscriptionFailed {
                provider_id: GROK_PROVIDER_ID.to_string(),
                kind: SubscriptionFailureKind::TierDenied,
                message,
            });
        }

        match payload.get("error").and_then(Value::as_str) {
            Some("authorization_pending") => continue,
            Some("slow_down") => {
                interval_secs = interval_secs.saturating_add(SLOW_DOWN_INCREMENT_SECS);
                continue;
            }
            Some("expired_token") => {
                return Err(ProviderError::SubscriptionFailed {
                    provider_id: GROK_PROVIDER_ID.to_string(),
                    kind: SubscriptionFailureKind::Expired,
                    message: "The Grok connect request expired. Please try again.".to_string(),
                });
            }
            Some("access_denied") => {
                return Err(ProviderError::SubscriptionFailed {
                    provider_id: GROK_PROVIDER_ID.to_string(),
                    kind: SubscriptionFailureKind::Cancelled,
                    message: "Authorization was denied.".to_string(),
                });
            }
            other => {
                let reason = other
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| status.as_u16().to_string());
                return Err(ProviderError::HttpStatus {
                    status: status.as_u16(),
                    message: format!("Grok device authorization failed: {reason}"),
                });
            }
        }
    }
}

pub async fn refresh_grok_grant(
    http: &Client,
    config: &GrokOAuthConfig,
    current: &OAuthGrant,
    cancel: &CancellationToken,
) -> Result<OAuthGrant, ProviderError> {
    let refresh_token = current
        .refresh_token
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ProviderError::SubscriptionFailed {
            provider_id: GROK_PROVIDER_ID.to_string(),
            kind: SubscriptionFailureKind::ReconnectRequired,
            message: "Your Grok subscription session has expired. Connect it again.".to_string(),
        })?;

    let endpoints = discover_grok_endpoints(http, &config.issuer, cancel).await?;
    let request = http
        .post(&endpoints.token_endpoint)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", config.client_id.as_str()),
            ("refresh_token", refresh_token),
        ])
        .build()
        .map_err(|err| {
            ProviderError::Http(format!("failed to build Grok refresh request: {err}"))
        })?;

    let response = send_cancellable(http, request, cancel).await?;
    let (status, payload) = parse_json_or_error_body(response).await;

    if status == StatusCode::FORBIDDEN {
        return Err(ProviderError::SubscriptionFailed {
            provider_id: GROK_PROVIDER_ID.to_string(),
            kind: SubscriptionFailureKind::TierDenied,
            message: oauth_error_description(&payload, "Plan tier not allowed"),
        });
    }

    if payload.get("error").and_then(Value::as_str) == Some("invalid_grant") {
        return Err(ProviderError::SubscriptionFailed {
            provider_id: GROK_PROVIDER_ID.to_string(),
            kind: SubscriptionFailureKind::ReconnectRequired,
            message: "Your Grok subscription session has expired. Connect it again.".to_string(),
        });
    }

    if !status.is_success() {
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            message: format!(
                "xAI refresh failed: {}",
                oauth_error_description(&payload, &status.as_u16().to_string())
            ),
        });
    }

    let obtained_at_ms = now_ms();
    let access_token = required_str(&payload, "access_token")?;
    let rotated_refresh = payload
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(refresh_token)
        .to_string();
    let expires_in = payload.get("expires_in").and_then(Value::as_u64);
    let scope = payload
        .get("scope")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .or_else(|| current.scope.clone());

    Ok(OAuthGrant {
        access_token,
        refresh_token: Some(rotated_refresh),
        obtained_at_ms,
        expires_at_ms: expires_at_from_secs(obtained_at_ms, expires_in),
        scope,
        account_id: current.account_id.clone(),
        plan_type: current.plan_type.clone(),
    })
}

pub fn grok_request_headers(
    grant: &OAuthGrant,
    config: &GrokOAuthConfig,
    model_id: &str,
    conversation_id: Option<&str>,
) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    headers.insert("accept".to_string(), "text/event-stream".to_string());
    headers.insert("X-XAI-Token-Auth".to_string(), "xai-grok-cli".to_string());
    headers.insert(
        "x-authenticateresponse".to_string(),
        "authenticate-response".to_string(),
    );
    headers.insert(
        "x-grok-client-version".to_string(),
        config.client_version.clone(),
    );
    headers.insert(
        "x-grok-client-identifier".to_string(),
        GROK_CLIENT_IDENTIFIER.to_string(),
    );
    headers.insert("x-grok-model-override".to_string(), model_id.to_string());

    if let Some(account_id) = grant.account_id.as_deref().filter(|s| !s.is_empty()) {
        headers.insert("x-grok-user-id".to_string(), account_id.to_string());
    }
    if let Some(conv_id) = conversation_id.filter(|s| !s.is_empty()) {
        headers.insert("x-grok-conv-id".to_string(), conv_id.to_string());
    }
    headers
}

pub fn grok_catalog_headers(
    grant: &OAuthGrant,
    config: &GrokOAuthConfig,
) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    headers.insert("X-XAI-Token-Auth".to_string(), "xai-grok-cli".to_string());
    headers.insert(
        "x-grok-client-identifier".to_string(),
        GROK_CLIENT_IDENTIFIER.to_string(),
    );
    headers.insert(
        "x-grok-client-version".to_string(),
        config.client_version.clone(),
    );
    if let Some(account_id) = grant.account_id.as_deref().filter(|s| !s.is_empty()) {
        headers.insert("x-userid".to_string(), account_id.to_string());
    }
    headers
}

pub fn parse_grok_models_payload(body: &Value) -> Vec<CatalogModel> {
    let items: &[Value] = if let Some(arr) = body.as_array() {
        arr
    } else if let Some(arr) = body
        .get("data")
        .or_else(|| body.get("models"))
        .and_then(Value::as_array)
    {
        arr
    } else {
        return Vec::new();
    };

    let mut models = Vec::new();
    for item in items {
        let (id, display_name) = if let Some(id) = item.as_str().filter(|s| !s.is_empty()) {
            (id.to_string(), id.to_string())
        } else if let Some(obj) = item.as_object() {
            let Some(id) = obj
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let display_name = obj
                .get("displayName")
                .or_else(|| obj.get("display_name"))
                .or_else(|| obj.get("name"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            (id.to_string(), display_name.to_string())
        } else {
            continue;
        };

        models.push(CatalogModel {
            provider_id: GROK_PROVIDER_ID.to_string(),
            model_id: id,
            display_name,
            credential_kind: CredentialKind::Subscription,
            context_window: DEFAULT_GROK_CONTEXT_WINDOW,
            max_output_tokens: DEFAULT_GROK_MAX_OUTPUT_TOKENS,
            supports_tool_calling: true,
            supports_vision: true,
            reasoning: ReasoningSupport::Toggle,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: crate::capabilities::ModelTier::default(),
        });
    }
    models
}

pub fn apply_grok_catalog_overlay(catalog: &mut CatalogService, models: Vec<CatalogModel>) {
    if models.is_empty() {
        return;
    }
    let enriched = models
        .into_iter()
        .map(|mut model| {
            if let Some(existing) =
                catalog.find_model(GROK_PROVIDER_ID, &model.model_id, CredentialKind::ApiKey)
            {
                if model.display_name == model.model_id {
                    model.display_name = existing.display_name.clone();
                }
                model.context_window = existing.context_window;
                model.max_output_tokens = existing.max_output_tokens;
                model.supports_tool_calling = existing.supports_tool_calling;
                model.supports_vision = existing.supports_vision;
                model.reasoning = existing.reasoning.clone();
            }
            model.credential_kind = CredentialKind::Subscription;
            model.pricing = None;
            model
        })
        .collect();
    catalog.apply_subscription_overlay(GROK_PROVIDER_ID, enriched);
}

pub async fn fetch_grok_catalog_models(
    session_mgr: &OAuthSessionManager,
    config: &GrokOAuthConfig,
    cancel: CancellationToken,
) -> Result<Vec<CatalogModel>, ProviderError> {
    fetch_grok_catalog_models_for_slot(session_mgr, GROK_PROVIDER_ID, config, cancel).await
}

pub async fn fetch_grok_catalog_models_for_slot(
    session_mgr: &OAuthSessionManager,
    secret_id: &str,
    config: &GrokOAuthConfig,
    cancel: CancellationToken,
) -> Result<Vec<CatalogModel>, ProviderError> {
    let url = join_endpoint(&config.proxy_base_url, "/models");
    let http_for_refresh = session_mgr.http_client().clone();
    let cfg_for_refresh = config.clone();
    let cancel_for_refresh = cancel.clone();

    let response = session_mgr
        .execute_authed_for_slot(
            GROK_PROVIDER_ID,
            secret_id,
            |http, grant| {
                let headers = grok_catalog_headers(grant, config);
                apply_extra_headers(http.get(&url), &headers)
            },
            move |current| async move {
                refresh_grok_grant(
                    &http_for_refresh,
                    &cfg_for_refresh,
                    &current,
                    &cancel_for_refresh,
                )
                .await
            },
            cancel,
        )
        .await?;

    let (status, body) = parse_json_or_error_body(response).await;
    if !status.is_success() {
        return Err(ProviderError::HttpStatus {
            status: status.as_u16(),
            message: format!(
                "Grok /models request failed with status {}",
                status.as_u16()
            ),
        });
    }

    Ok(parse_grok_models_payload(&body))
}

fn required_str(payload: &Value, field: &str) -> Result<String, ProviderError> {
    payload
        .get(field)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| ProviderError::Protocol(format!("xAI OAuth payload missing '{field}'")))
}

fn oauth_error_description(payload: &Value, fallback: &str) -> String {
    payload
        .get("error_description")
        .or_else(|| payload.get("error"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback)
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex as StdMutex};

    use seri_storage::secrets::MemorySecretStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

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
    fn pin_same_origin_rejects_downgrade_cross_host_and_port_mismatch() {
        let https_issuer = Url::parse("https://auth.x.ai").unwrap();
        assert!(pin_same_origin(
            &https_issuer,
            "token_endpoint",
            "https://auth.x.ai/oauth2/token"
        )
        .is_ok());
        assert!(pin_same_origin(
            &https_issuer,
            "token_endpoint",
            "https://auth.x.ai:443/oauth2/token"
        )
        .is_ok());

        let downgrade = pin_same_origin(
            &https_issuer,
            "token_endpoint",
            "http://auth.x.ai/oauth2/token",
        );
        assert!(matches!(downgrade, Err(ProviderError::Protocol(_))));

        let cross_host = pin_same_origin(
            &https_issuer,
            "token_endpoint",
            "https://evil.example/oauth2/token",
        );
        assert!(matches!(cross_host, Err(ProviderError::Protocol(_))));

        let wrong_port = pin_same_origin(
            &https_issuer,
            "token_endpoint",
            "https://auth.x.ai:8443/oauth2/token",
        );
        assert!(matches!(wrong_port, Err(ProviderError::Protocol(_))));
    }

    #[tokio::test]
    async fn oidc_discovery_rejects_cross_origin_endpoint_over_tcp() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let issuer = format!("http://{addr}");

        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let _ = read_request(&mut socket).await;
                let doc = format!(
                    r#"{{"device_authorization_endpoint":"{issuer}/device","token_endpoint":"http://evil.example/token","userinfo_endpoint":"{issuer}/userinfo"}}"#
                );
                write_json(&mut socket, "200 OK", &doc).await;
            }
        });

        let err = discover_grok_endpoints(
            &Client::new(),
            &format!("http://{addr}"),
            &CancellationToken::new(),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ProviderError::Protocol(_)));
    }

    #[tokio::test]
    async fn device_flow_handles_pending_slow_down_success_userinfo_and_models_overlay() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let poll_attempts = Arc::new(AtomicUsize::new(0));
        let poll_attempts_srv = Arc::clone(&poll_attempts);
        let models_headers = Arc::new(StdMutex::new(String::new()));
        let models_headers_srv = Arc::clone(&models_headers);

        let base_srv = base.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let base_srv = base_srv.clone();
                let poll_attempts = Arc::clone(&poll_attempts_srv);
                let models_headers = Arc::clone(&models_headers_srv);
                tokio::spawn(async move {
                    let req = read_request(&mut socket).await;
                    let first_line = req.lines().next().unwrap_or("");
                    if first_line.starts_with("GET /.well-known/openid-configuration ") {
                        let doc = format!(
                            r#"{{"device_authorization_endpoint":"{base_srv}/oauth2/device","token_endpoint":"{base_srv}/oauth2/token","userinfo_endpoint":"{base_srv}/oauth2/userinfo"}}"#
                        );
                        write_json(&mut socket, "200 OK", &doc).await;
                    } else if first_line.starts_with("POST /oauth2/device ") {
                        write_json(
                            &mut socket,
                            "200 OK",
                            r#"{"device_code":"dev-code-1","user_code":"ABCD-EFGH","verification_uri":"https://auth.x.ai/device","verification_uri_complete":"https://auth.x.ai/device?user_code=ABCD-EFGH","expires_in":600,"interval":5}"#,
                        )
                        .await;
                    } else if first_line.starts_with("POST /oauth2/token ") {
                        let attempt = poll_attempts.fetch_add(1, Ordering::SeqCst);
                        match attempt {
                            0 => write_json(&mut socket, "400 Bad Request", r#"{"error":"authorization_pending"}"#).await,
                            1 => write_json(&mut socket, "400 Bad Request", r#"{"error":"slow_down"}"#).await,
                            _ => write_json(
                                &mut socket,
                                "200 OK",
                                r#"{"access_token":"grok-access-1","refresh_token":"grok-refresh-1","expires_in":3600,"scope":"openid offline_access"}"#,
                            )
                            .await,
                        }
                    } else if first_line.starts_with("GET /oauth2/userinfo ") {
                        write_json(&mut socket, "200 OK", r#"{"sub":"xai-user-42"}"#).await;
                    } else if first_line.starts_with("GET /v1/models ") {
                        *models_headers.lock().unwrap() = req.clone();
                        write_json(
                            &mut socket,
                            "200 OK",
                            r#"{"data":[{"id":"grok-3"},{"id":"grok-4-preview","display_name":"Grok 4 Preview"}]}"#,
                        )
                        .await;
                    } else {
                        write_json(&mut socket, "404 Not Found", r#"{"error":"not_found"}"#).await;
                    }
                });
            }
        });

        let config = GrokOAuthConfig {
            issuer: base.clone(),
            client_id: "test-grok-client".to_string(),
            proxy_base_url: format!("{base}/v1"),
            client_version: GROK_CLIENT_VERSION_DEFAULT.to_string(),
        };

        let secrets = Arc::new(MemorySecretStore::new());
        let mgr = OAuthSessionManager::new(secrets, Client::new());

        let (challenge, endpoints) =
            start_grok_device_flow(mgr.http_client(), &config, &CancellationToken::new())
                .await
                .unwrap();
        assert_eq!(challenge.user_code, "ABCD-EFGH");
        assert_eq!(challenge.interval_secs, 5);

        let recorded_sleeps = Arc::new(StdMutex::new(Vec::new()));
        let sleeps_ref = Arc::clone(&recorded_sleeps);

        let grant = poll_grok_device_flow_with_sleep(
            &mgr,
            GROK_PROVIDER_ID,
            &config,
            &challenge,
            &endpoints,
            CancellationToken::new(),
            move |d| {
                sleeps_ref.lock().unwrap().push(d);
                async { true }
            },
        )
        .await
        .unwrap();

        assert_eq!(grant.access_token, "grok-access-1");
        assert_eq!(grant.refresh_token.as_deref(), Some("grok-refresh-1"));
        assert_eq!(grant.account_id.as_deref(), Some("xai-user-42"));
        assert_eq!(
            *recorded_sleeps.lock().unwrap(),
            vec![
                Duration::from_secs(5),
                Duration::from_secs(5),
                Duration::from_secs(10),
            ]
        );

        let stored = mgr.load_grant(GROK_PROVIDER_ID).unwrap().unwrap();
        assert_eq!(stored.account_id.as_deref(), Some("xai-user-42"));

        let req_headers = grok_request_headers(&stored, &config, "grok-3", Some("conv-9"));
        assert_eq!(
            req_headers.get("X-XAI-Token-Auth").map(String::as_str),
            Some("xai-grok-cli")
        );
        assert_eq!(
            req_headers.get("x-grok-user-id").map(String::as_str),
            Some("xai-user-42")
        );
        assert_eq!(
            req_headers.get("x-grok-conv-id").map(String::as_str),
            Some("conv-9")
        );
        assert_eq!(
            req_headers.get("x-grok-model-override").map(String::as_str),
            Some("grok-3")
        );

        let models = fetch_grok_catalog_models(&mgr, &config, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].model_id, "grok-3");
        assert_eq!(models[1].display_name, "Grok 4 Preview");

        let captured = models_headers.lock().unwrap().to_ascii_lowercase();
        assert!(captured.contains("authorization: bearer grok-access-1"));
        assert!(captured.contains("x-xai-token-auth: xai-grok-cli"));
        assert!(captured.contains("x-userid: xai-user-42"));

        let mut catalog = CatalogService::from_bundled().unwrap();
        apply_grok_catalog_overlay(&mut catalog, models);
        let sub_grok = catalog
            .find_model("xai", "grok-3", CredentialKind::Subscription)
            .unwrap();
        assert_eq!(sub_grok.credential_kind, CredentialKind::Subscription);
        assert!(sub_grok.pricing.is_none());
    }

    #[test]
    fn valid_grok_account_id_enforces_printable_non_whitespace_ascii() {
        assert!(valid_grok_account_id("user_123-abc:xyz"));
        assert!(!valid_grok_account_id(""));
        assert!(!valid_grok_account_id("user with space"));
        assert!(!valid_grok_account_id("user\r\nheader-inject"));
        assert!(!valid_grok_account_id("user\x7f"));
    }

    #[tokio::test]
    async fn device_flow_maps_tier_denied_expired_and_access_denied() {
        let cases = [
            (
                "403 Forbidden",
                r#"{"error_description":"SuperGrok required"}"#,
                SubscriptionFailureKind::TierDenied,
            ),
            (
                "400 Bad Request",
                r#"{"error":"expired_token"}"#,
                SubscriptionFailureKind::Expired,
            ),
            (
                "400 Bad Request",
                r#"{"error":"access_denied"}"#,
                SubscriptionFailureKind::Cancelled,
            ),
        ];

        for (status, body, expected_kind) in cases {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let status_s = status.to_string();
            let body_s = body.to_string();
            tokio::spawn(async move {
                if let Ok((mut socket, _)) = listener.accept().await {
                    let _ = read_request(&mut socket).await;
                    write_json(&mut socket, &status_s, &body_s).await;
                }
            });

            let base = format!("http://{addr}");
            let config = GrokOAuthConfig {
                issuer: base.clone(),
                client_id: "c".to_string(),
                proxy_base_url: base.clone(),
                client_version: GROK_CLIENT_VERSION_DEFAULT.to_string(),
            };
            let endpoints = GrokOidcEndpoints {
                device_authorization_endpoint: format!("{base}/device"),
                token_endpoint: format!("{base}/token"),
                userinfo_endpoint: format!("{base}/userinfo"),
            };
            let challenge = DeviceFlowChallenge {
                user_code: "U".to_string(),
                verification_uri: format!("{base}/verify"),
                verification_uri_complete: format!("{base}/verify"),
                device_code: "D".to_string(),
                interval_secs: 1,
                expires_in_secs: 60,
            };
            let mgr = OAuthSessionManager::new(Arc::new(MemorySecretStore::new()), Client::new());
            let err = poll_grok_device_flow_with_sleep(
                &mgr,
                GROK_PROVIDER_ID,
                &config,
                &challenge,
                &endpoints,
                CancellationToken::new(),
                |_| async { true },
            )
            .await
            .unwrap_err();
            assert!(
                matches!(
                    err,
                    ProviderError::SubscriptionFailed {
                        ref provider_id,
                        kind,
                        ..
                    } if provider_id == "xai" && kind == expected_kind
                ),
                "expected {expected_kind:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn ensure_min_grok_client_version_upgrades_stale_defaults_and_preserves_newer() {
        assert_eq!(
            ensure_min_grok_client_version("1.0.6"),
            GROK_CLIENT_VERSION_DEFAULT
        );
        assert_eq!(
            ensure_min_grok_client_version("1.0.12"),
            GROK_CLIENT_VERSION_DEFAULT
        );
        assert_eq!(
            ensure_min_grok_client_version(""),
            GROK_CLIENT_VERSION_DEFAULT
        );
        assert_eq!(
            ensure_min_grok_client_version(GROK_CLIENT_VERSION_DEFAULT),
            GROK_CLIENT_VERSION_DEFAULT
        );
        assert_eq!(ensure_min_grok_client_version("2.0.0"), "2.0.0");
    }
}
