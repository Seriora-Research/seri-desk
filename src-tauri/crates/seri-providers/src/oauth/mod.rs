pub mod codex;
pub mod grok;
pub mod loopback;

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::header::{HeaderValue, AUTHORIZATION};
use reqwest::{Client, Request, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_storage::secrets::{mask_secret, SecretKey, SecretStore};
use specta_typescript::Number;
use tokio::sync::{watch, Mutex};
use tokio_util::sync::CancellationToken;

use crate::adapters::extract_error_message;
use crate::error::ProviderError;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthGrant {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub obtained_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub scope: Option<String>,
    pub account_id: Option<String>,
    pub plan_type: Option<String>,
}

impl fmt::Debug for OAuthGrant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthGrant")
            .field("access_token", &mask_secret(&self.access_token))
            .field(
                "refresh_token",
                &self.refresh_token.as_deref().map(mask_secret),
            )
            .field("obtained_at_ms", &self.obtained_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("scope", &self.scope)
            .field("account_id", &self.account_id)
            .field("plan_type", &self.plan_type)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum SubscriptionFailureKind {
    TierDenied,
    ReconnectRequired,
    Expired,
    Cancelled,
}

impl fmt::Display for SubscriptionFailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TierDenied => write!(f, "tier-denied"),
            Self::ReconnectRequired => write!(f, "reconnect-required"),
            Self::Expired => write!(f, "expired"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionStatus {
    pub provider_id: String,
    pub connected: bool,
    pub account_id: Option<String>,
    pub plan_type: Option<String>,
    #[specta(type = Option<Number>)]
    pub expires_at_ms: Option<i64>,
    pub borrowed_client_warning: Option<String>,
}

#[derive(Debug, Clone)]
enum RefreshOutcome {
    Ok(OAuthGrant),
    SubscriptionFailed {
        provider_id: String,
        kind: SubscriptionFailureKind,
        message: String,
    },
    HttpStatus {
        status: u16,
        message: String,
    },
    Http(String),
    Protocol(String),
    Storage(String),
    Cancelled,
}

impl RefreshOutcome {
    fn from_error(err: ProviderError) -> Self {
        match err {
            ProviderError::SubscriptionFailed {
                provider_id,
                kind,
                message,
            } => Self::SubscriptionFailed {
                provider_id,
                kind,
                message,
            },
            ProviderError::HttpStatus { status, message } => Self::HttpStatus { status, message },
            ProviderError::Http(message) => Self::Http(message),
            ProviderError::Protocol(message) => Self::Protocol(message),
            ProviderError::Storage(err) => Self::Storage(err.to_string()),
            ProviderError::Cancelled => Self::Cancelled,
            other => Self::Protocol(other.to_string()),
        }
    }

    fn into_result(self) -> Result<OAuthGrant, ProviderError> {
        match self {
            Self::Ok(grant) => Ok(grant),
            Self::SubscriptionFailed {
                provider_id,
                kind,
                message,
            } => Err(ProviderError::SubscriptionFailed {
                provider_id,
                kind,
                message,
            }),
            Self::HttpStatus { status, message } => {
                Err(ProviderError::HttpStatus { status, message })
            }
            Self::Http(message) => Err(ProviderError::Http(message)),
            Self::Protocol(message) => Err(ProviderError::Protocol(message)),
            Self::Storage(message) => Err(ProviderError::Storage(
                seri_storage::StorageError::Keychain(message),
            )),
            Self::Cancelled => Err(ProviderError::Cancelled),
        }
    }
}

type InFlightMap = Arc<Mutex<HashMap<String, watch::Receiver<Option<RefreshOutcome>>>>>;

struct InFlightCleanup {
    in_flight: InFlightMap,
    key: String,
    cleaned: bool,
}

impl InFlightCleanup {
    async fn remove_now(&mut self) {
        if !self.cleaned {
            self.cleaned = true;
            self.in_flight.lock().await.remove(&self.key);
        }
    }
}

impl Drop for InFlightCleanup {
    fn drop(&mut self) {
        if !self.cleaned {
            self.cleaned = true;
            let key = std::mem::take(&mut self.key);
            if let Ok(mut guard) = self.in_flight.try_lock() {
                guard.remove(&key);
            } else if let Ok(handle) = tokio::runtime::Handle::try_current() {
                let in_flight = Arc::clone(&self.in_flight);
                handle.spawn(async move {
                    in_flight.lock().await.remove(&key);
                });
            }
        }
    }
}

#[derive(Clone)]
pub struct OAuthSessionManager {
    secrets: Arc<dyn SecretStore>,
    http: Client,
    in_flight: InFlightMap,
}

impl fmt::Debug for OAuthSessionManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OAuthSessionManager")
            .finish_non_exhaustive()
    }
}

impl OAuthSessionManager {
    pub fn new(secrets: Arc<dyn SecretStore>, http: Client) -> Self {
        Self {
            secrets,
            http,
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn http_client(&self) -> &Client {
        &self.http
    }

    pub fn secrets(&self) -> &Arc<dyn SecretStore> {
        &self.secrets
    }

    pub fn load_grant(&self, provider_id: &str) -> Result<Option<OAuthGrant>, ProviderError> {
        self.load_grant_for_slot(provider_id)
    }

    pub fn load_grant_for_slot(
        &self,
        secret_id: &str,
    ) -> Result<Option<OAuthGrant>, ProviderError> {
        let key = SecretKey::subscription_token(secret_id)?;
        self.load_grant_for_key(&key)
    }

    pub fn load_grant_for_key(&self, key: &SecretKey) -> Result<Option<OAuthGrant>, ProviderError> {
        let Some(raw) = self.secrets.get(key)? else {
            return Ok(None);
        };
        let grant = serde_json::from_str::<OAuthGrant>(&raw).map_err(|err| {
            ProviderError::Protocol(format!(
                "corrupted OAuth grant for key '{}': {err}",
                key.storage_key()
            ))
        })?;
        Ok(Some(grant))
    }

    pub fn save_grant(&self, provider_id: &str, grant: &OAuthGrant) -> Result<(), ProviderError> {
        self.save_grant_for_slot(provider_id, grant)
    }

    pub fn save_grant_for_slot(
        &self,
        secret_id: &str,
        grant: &OAuthGrant,
    ) -> Result<(), ProviderError> {
        let key = SecretKey::subscription_token(secret_id)?;
        self.save_grant_for_key(&key, grant)
    }

    pub fn save_grant_for_key(
        &self,
        key: &SecretKey,
        grant: &OAuthGrant,
    ) -> Result<(), ProviderError> {
        let raw = serde_json::to_string(grant).map_err(|err| {
            ProviderError::Protocol(format!(
                "failed to serialize OAuth grant for key '{}': {err}",
                key.storage_key()
            ))
        })?;
        self.secrets.set(key, &raw)?;
        Ok(())
    }

    pub fn delete_grant(&self, provider_id: &str) -> Result<(), ProviderError> {
        self.delete_grant_for_slot(provider_id)
    }

    pub fn delete_grant_for_slot(&self, secret_id: &str) -> Result<(), ProviderError> {
        let key = SecretKey::subscription_token(secret_id)?;
        self.delete_grant_for_key(&key)
    }

    pub fn delete_grant_for_key(&self, key: &SecretKey) -> Result<(), ProviderError> {
        self.secrets.delete(key)?;
        Ok(())
    }

    pub fn disconnect(&self, provider_id: &str) -> Result<(), ProviderError> {
        self.disconnect_for_slot(provider_id)
    }

    pub fn disconnect_for_slot(&self, secret_id: &str) -> Result<(), ProviderError> {
        self.delete_grant_for_slot(secret_id)
    }

    pub fn subscription_status(
        &self,
        provider_id: &str,
    ) -> Result<SubscriptionStatus, ProviderError> {
        self.subscription_status_for_slot(provider_id, provider_id)
    }

    pub fn subscription_status_for_slot(
        &self,
        provider_id: &str,
        secret_id: &str,
    ) -> Result<SubscriptionStatus, ProviderError> {
        let grant = self.load_grant_for_slot(secret_id)?;
        let borrowed_client_warning =
            borrowed_client_warning_for(provider_id).map(ToOwned::to_owned);
        Ok(match grant {
            Some(grant) => SubscriptionStatus {
                provider_id: provider_id.to_string(),
                connected: true,
                account_id: grant.account_id,
                plan_type: grant.plan_type,
                expires_at_ms: grant.expires_at_ms,
                borrowed_client_warning,
            },
            None => SubscriptionStatus {
                provider_id: provider_id.to_string(),
                connected: false,
                account_id: None,
                plan_type: None,
                expires_at_ms: None,
                borrowed_client_warning,
            },
        })
    }

    pub fn grok_status(&self) -> Result<SubscriptionStatus, ProviderError> {
        self.grok_status_for_slot(grok::GROK_PROVIDER_ID)
    }

    pub fn grok_status_for_slot(
        &self,
        secret_id: &str,
    ) -> Result<SubscriptionStatus, ProviderError> {
        self.subscription_status_for_slot(grok::GROK_PROVIDER_ID, secret_id)
    }

    pub fn codex_status(&self) -> Result<SubscriptionStatus, ProviderError> {
        self.codex_status_for_slot(codex::CODEX_PROVIDER_ID)
    }

    pub fn codex_status_for_slot(
        &self,
        secret_id: &str,
    ) -> Result<SubscriptionStatus, ProviderError> {
        self.subscription_status_for_slot(codex::CODEX_PROVIDER_ID, secret_id)
    }

    pub async fn ensure_fresh_grok_grant(
        &self,
        config: &grok::GrokOAuthConfig,
        refresh_skew_ms: i64,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError> {
        self.ensure_fresh_grok_grant_for_slot(
            grok::GROK_PROVIDER_ID,
            config,
            refresh_skew_ms,
            cancel,
        )
        .await
    }

    pub async fn ensure_fresh_grok_grant_for_slot(
        &self,
        secret_id: &str,
        config: &grok::GrokOAuthConfig,
        refresh_skew_ms: i64,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError> {
        let grant = self.load_grant_for_slot(secret_id)?.ok_or_else(|| {
            ProviderError::SubscriptionFailed {
                provider_id: grok::GROK_PROVIDER_ID.to_string(),
                kind: SubscriptionFailureKind::ReconnectRequired,
                message: format!(
                    "no active consumer subscription connected for provider '{}'",
                    grok::GROK_PROVIDER_ID
                ),
            }
        })?;

        let needs_refresh = grant
            .expires_at_ms
            .is_some_and(|exp| exp <= now_ms().saturating_add(refresh_skew_ms));
        if !needs_refresh {
            return Ok(grant);
        }

        let http = self.http.clone();
        let cfg = config.clone();
        let refresh_cancel = cancel.clone();
        self.refresh_single_flight_for_slot(
            grok::GROK_PROVIDER_ID,
            secret_id,
            move |current| async move {
                grok::refresh_grok_grant(&http, &cfg, &current, &refresh_cancel).await
            },
            cancel,
        )
        .await
    }

    pub async fn ensure_fresh_codex_grant(
        &self,
        config: &codex::CodexOAuthConfig,
        refresh_skew_ms: i64,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError> {
        self.ensure_fresh_codex_grant_for_slot(
            codex::CODEX_PROVIDER_ID,
            config,
            refresh_skew_ms,
            cancel,
        )
        .await
    }

    pub async fn ensure_fresh_codex_grant_for_slot(
        &self,
        secret_id: &str,
        config: &codex::CodexOAuthConfig,
        refresh_skew_ms: i64,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError> {
        let grant = self.load_grant_for_slot(secret_id)?.ok_or_else(|| {
            ProviderError::SubscriptionFailed {
                provider_id: codex::CODEX_PROVIDER_ID.to_string(),
                kind: SubscriptionFailureKind::ReconnectRequired,
                message: format!(
                    "no active consumer subscription connected for provider '{}'",
                    codex::CODEX_PROVIDER_ID
                ),
            }
        })?;

        let needs_refresh = grant
            .expires_at_ms
            .is_some_and(|exp| exp <= now_ms().saturating_add(refresh_skew_ms));
        if !needs_refresh {
            return Ok(grant);
        }

        let http = self.http.clone();
        let cfg = config.clone();
        let refresh_cancel = cancel.clone();
        self.refresh_single_flight_for_slot(
            codex::CODEX_PROVIDER_ID,
            secret_id,
            move |current| async move {
                codex::refresh_codex_grant(&http, &cfg, &current, &refresh_cancel).await
            },
            cancel,
        )
        .await
    }

    pub async fn refresh_single_flight<F, Fut>(
        &self,
        provider_id: &str,
        refresher: F,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError>
    where
        F: FnOnce(OAuthGrant) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OAuthGrant, ProviderError>> + Send + 'static,
    {
        self.refresh_single_flight_for_slot(provider_id, provider_id, refresher, cancel)
            .await
    }

    pub async fn refresh_single_flight_for_slot<F, Fut>(
        &self,
        provider_id: &str,
        secret_id: &str,
        refresher: F,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError>
    where
        F: FnOnce(OAuthGrant) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OAuthGrant, ProviderError>> + Send + 'static,
    {
        let key = SecretKey::subscription_token(secret_id)?;
        self.refresh_single_flight_for_key(provider_id, &key, refresher, cancel)
            .await
    }

    pub async fn refresh_single_flight_for_key<F, Fut>(
        &self,
        provider_id: &str,
        secret_key: &SecretKey,
        refresher: F,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError>
    where
        F: FnOnce(OAuthGrant) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OAuthGrant, ProviderError>> + Send + 'static,
    {
        self.refresh_single_flight_inner(provider_id, secret_key, None, refresher, cancel)
            .await
    }

    async fn refresh_single_flight_inner<F, Fut>(
        &self,
        provider_id: &str,
        secret_key: &SecretKey,
        stale_access_token: Option<&str>,
        refresher: F,
        cancel: CancellationToken,
    ) -> Result<OAuthGrant, ProviderError>
    where
        F: FnOnce(OAuthGrant) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OAuthGrant, ProviderError>> + Send + 'static,
    {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }

        let map_key = secret_key.storage_key();

        let mut rx = {
            let mut guard = self.in_flight.lock().await;
            if let Some(existing) = guard.get(&map_key) {
                existing.clone()
            } else {
                let current = self.load_grant_for_key(secret_key)?.ok_or_else(|| {
                    ProviderError::SubscriptionFailed {
                        provider_id: provider_id.to_string(),
                        kind: SubscriptionFailureKind::ReconnectRequired,
                        message: format!("no OAuth grant connected for '{provider_id}'"),
                    }
                })?;

                if stale_access_token.is_some_and(|stale| current.access_token != stale) {
                    return Ok(current);
                }

                let owned_key = secret_key.clone();
                let (tx, rx) = watch::channel(None);
                guard.insert(map_key.clone(), rx.clone());
                drop(guard);

                let in_flight = Arc::clone(&self.in_flight);
                let secrets = Arc::clone(&self.secrets);
                let key_id = map_key.clone();

                tokio::spawn(async move {
                    let mut cleanup = InFlightCleanup {
                        in_flight,
                        key: key_id.clone(),
                        cleaned: false,
                    };

                    let outcome = match refresher(current).await {
                        Ok(updated) => match serde_json::to_string(&updated) {
                            Ok(serialized) => match secrets.set(&owned_key, &serialized) {
                                Ok(()) => RefreshOutcome::Ok(updated),
                                Err(err) => RefreshOutcome::Storage(err.to_string()),
                            },
                            Err(err) => RefreshOutcome::Protocol(format!(
                                "failed to serialize refreshed OAuth grant for '{key_id}': {err}"
                            )),
                        },
                        Err(err) => RefreshOutcome::from_error(err),
                    };

                    cleanup.remove_now().await;
                    let _ = tx.send(Some(outcome));
                });

                rx
            }
        };

        loop {
            if let Some(outcome) = rx.borrow().clone() {
                return outcome.into_result();
            }
            tokio::select! {
                biased;
                () = cancel.cancelled() => {
                    return Err(ProviderError::Cancelled);
                }
                changed = rx.changed() => {
                    if changed.is_err() {
                        if let Some(outcome) = rx.borrow().clone() {
                            return outcome.into_result();
                        }
                        return Err(ProviderError::Protocol(format!(
                            "OAuth refresh task for '{map_key}' terminated unexpectedly"
                        )));
                    }
                }
            }
        }
    }

    pub async fn execute_authed<B, F, Fut>(
        &self,
        provider_id: &str,
        build_req: B,
        refresher: F,
        cancel: CancellationToken,
    ) -> Result<Response, ProviderError>
    where
        B: Fn(&Client, &OAuthGrant) -> Result<RequestBuilder, ProviderError>,
        F: FnOnce(OAuthGrant) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OAuthGrant, ProviderError>> + Send + 'static,
    {
        self.execute_authed_for_slot(provider_id, provider_id, build_req, refresher, cancel)
            .await
    }

    pub async fn execute_authed_for_slot<B, F, Fut>(
        &self,
        provider_id: &str,
        secret_id: &str,
        build_req: B,
        refresher: F,
        cancel: CancellationToken,
    ) -> Result<Response, ProviderError>
    where
        B: Fn(&Client, &OAuthGrant) -> Result<RequestBuilder, ProviderError>,
        F: FnOnce(OAuthGrant) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OAuthGrant, ProviderError>> + Send + 'static,
    {
        let key = SecretKey::subscription_token(secret_id)?;
        self.execute_authed_for_key(provider_id, &key, build_req, refresher, cancel)
            .await
    }

    pub async fn execute_authed_for_key<B, F, Fut>(
        &self,
        provider_id: &str,
        secret_key: &SecretKey,
        build_req: B,
        refresher: F,
        cancel: CancellationToken,
    ) -> Result<Response, ProviderError>
    where
        B: Fn(&Client, &OAuthGrant) -> Result<RequestBuilder, ProviderError>,
        F: FnOnce(OAuthGrant) -> Fut + Send + 'static,
        Fut: Future<Output = Result<OAuthGrant, ProviderError>> + Send + 'static,
    {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }

        let current = self.load_grant_for_key(secret_key)?.ok_or_else(|| {
            ProviderError::SubscriptionFailed {
                provider_id: provider_id.to_string(),
                kind: SubscriptionFailureKind::ReconnectRequired,
                message: format!("no OAuth grant connected for '{provider_id}'"),
            }
        })?;

        let first_req = attach_bearer(build_req(&self.http, &current)?, &current.access_token)?;
        let first_resp = send_cancellable(&self.http, first_req, &cancel).await?;

        match first_resp.status() {
            StatusCode::FORBIDDEN => {
                let body = first_resp.text().await.unwrap_or_default();
                return Err(ProviderError::SubscriptionFailed {
                    provider_id: provider_id.to_string(),
                    kind: SubscriptionFailureKind::TierDenied,
                    message: extract_error_message(&body, 403),
                });
            }
            StatusCode::UNAUTHORIZED => {}
            _ => return Ok(first_resp),
        }

        let refreshed = self
            .refresh_single_flight_inner(
                provider_id,
                secret_key,
                Some(&current.access_token),
                refresher,
                cancel.clone(),
            )
            .await?;

        let retry_req = attach_bearer(build_req(&self.http, &refreshed)?, &refreshed.access_token)?;
        let retry_resp = send_cancellable(&self.http, retry_req, &cancel).await?;

        match retry_resp.status() {
            StatusCode::FORBIDDEN => {
                let body = retry_resp.text().await.unwrap_or_default();
                Err(ProviderError::SubscriptionFailed {
                    provider_id: provider_id.to_string(),
                    kind: SubscriptionFailureKind::TierDenied,
                    message: extract_error_message(&body, 403),
                })
            }
            StatusCode::UNAUTHORIZED => {
                let body = retry_resp.text().await.unwrap_or_default();
                Err(ProviderError::SubscriptionFailed {
                    provider_id: provider_id.to_string(),
                    kind: SubscriptionFailureKind::ReconnectRequired,
                    message: extract_error_message(&body, 401),
                })
            }
            _ => Ok(retry_resp),
        }
    }
}

fn attach_bearer(builder: RequestBuilder, access_token: &str) -> Result<Request, ProviderError> {
    let mut request = builder
        .build()
        .map_err(|err| ProviderError::Http(format!("failed to build OAuth request: {err}")))?;
    let header_value = HeaderValue::from_str(&format!("Bearer {access_token}")).map_err(|err| {
        ProviderError::Protocol(format!("invalid OAuth bearer token header: {err}"))
    })?;
    request.headers_mut().insert(AUTHORIZATION, header_value);
    Ok(request)
}

pub(crate) async fn send_cancellable(
    http: &Client,
    request: Request,
    cancel: &CancellationToken,
) -> Result<Response, ProviderError> {
    if cancel.is_cancelled() {
        return Err(ProviderError::Cancelled);
    }
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(ProviderError::Cancelled),
        result = http.execute(request) => {
            result.map_err(|err| ProviderError::Http(format!("OAuth HTTP request failed: {err}")))
        }
    }
}

pub(crate) async fn parse_json_or_error_body(response: Response) -> (StatusCode, Value) {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let value = serde_json::from_str::<Value>(&text).unwrap_or_else(|_| {
        let snippet: String = text.chars().take(200).collect();
        serde_json::json!({ "error": snippet })
    });
    (status, value)
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn expires_at_from_secs(
    obtained_at_ms: i64,
    expires_in_secs: Option<u64>,
) -> Option<i64> {
    let secs = expires_in_secs?;
    if secs == 0 {
        return None;
    }
    let delta_ms = i64::try_from(secs).ok()?.checked_mul(1_000)?;
    obtained_at_ms.checked_add(delta_ms)
}

pub fn borrowed_client_warning_for(provider_id: &str) -> Option<&'static str> {
    match provider_id {
        grok::GROK_PROVIDER_ID => Some(grok::GROK_BORROWED_CLIENT_WARNING),
        codex::CODEX_PROVIDER_ID => Some(codex::CODEX_BORROWED_CLIENT_WARNING),
        _ => None,
    }
}

pub(crate) fn random_base64url(num_bytes: usize) -> Result<String, ProviderError> {
    let mut bytes = vec![0u8; num_bytes];
    getrandom::fill(&mut bytes).map_err(|err| {
        ProviderError::Protocol(format!(
            "failed to generate cryptographic randomness: {err}"
        ))
    })?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use seri_storage::secrets::MemorySecretStore;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Notify;

    use super::*;

    fn sample_grant(access_token: &str, refresh_token: Option<&str>) -> OAuthGrant {
        OAuthGrant {
            access_token: access_token.to_string(),
            refresh_token: refresh_token.map(ToOwned::to_owned),
            obtained_at_ms: 1_700_000_000_000,
            expires_at_ms: Some(1_700_003_600_000),
            scope: Some("openid offline_access".to_string()),
            account_id: Some("acct_123".to_string()),
            plan_type: None,
        }
    }

    async fn spawn_mock_resource_server(
        expected_fresh_token: &'static str,
    ) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let calls = Arc::clone(&calls_clone);
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    calls.fetch_add(1, Ordering::SeqCst);

                    let authed = req.lines().any(|line| {
                        line.eq_ignore_ascii_case(&format!(
                            "authorization: Bearer {expected_fresh_token}"
                        ))
                    });
                    let forbidden = req.lines().any(|line| {
                        line.eq_ignore_ascii_case("authorization: Bearer forbidden-token")
                    });

                    let (status, body) = if forbidden {
                        (
                            "403 Forbidden",
                            r#"{"error":{"message":"SuperGrok tier required"}}"#,
                        )
                    } else if authed {
                        ("200 OK", r#"{"ok":true}"#)
                    } else {
                        ("401 Unauthorized", r#"{"error":"token_expired"}"#)
                    };

                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });

        (format!("http://{addr}/v1/data"), calls)
    }

    #[tokio::test]
    async fn single_flight_refresh_deduplicates_three_concurrent_401s() {
        let (url, resource_calls) = spawn_mock_resource_server("fresh-token").await;
        let secrets = Arc::new(MemorySecretStore::new());
        let mgr = Arc::new(OAuthSessionManager::new(secrets, Client::new()));
        mgr.save_grant("xai", &sample_grant("stale-token", Some("refresh-1")))
            .unwrap();

        let refresh_calls = Arc::new(AtomicUsize::new(0));
        let refresh_started = Arc::new(Notify::new());
        let release_refresh = Arc::new(Notify::new());

        let mut handles = Vec::new();
        for _ in 0..3 {
            let mgr = Arc::clone(&mgr);
            let url = url.clone();
            let refresh_calls = Arc::clone(&refresh_calls);
            let refresh_started = Arc::clone(&refresh_started);
            let release_refresh = Arc::clone(&release_refresh);

            handles.push(tokio::spawn(async move {
                mgr.execute_authed(
                    "xai",
                    |http, _grant| Ok(http.get(&url)),
                    move |current| async move {
                        refresh_calls.fetch_add(1, Ordering::SeqCst);
                        refresh_started.notify_one();
                        release_refresh.notified().await;
                        Ok(OAuthGrant {
                            access_token: "fresh-token".to_string(),
                            refresh_token: Some("refresh-2".to_string()),
                            ..current
                        })
                    },
                    CancellationToken::new(),
                )
                .await
            }));
        }

        refresh_started.notified().await;
        tokio::time::sleep(Duration::from_millis(40)).await;
        release_refresh.notify_waiters();

        for handle in handles {
            let resp = handle.await.unwrap().unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
        }

        assert_eq!(refresh_calls.load(Ordering::SeqCst), 1);
        assert_eq!(resource_calls.load(Ordering::SeqCst), 6);
        let stored = mgr.load_grant("xai").unwrap().unwrap();
        assert_eq!(stored.access_token, "fresh-token");
        assert_eq!(stored.refresh_token.as_deref(), Some("refresh-2"));
    }

    #[tokio::test]
    async fn caller_cancellation_during_refresh_does_not_abort_sibling_refresh() {
        let secrets = Arc::new(MemorySecretStore::new());
        let mgr = Arc::new(OAuthSessionManager::new(secrets, Client::new()));
        mgr.save_grant("openai", &sample_grant("old-token", Some("rt-1")))
            .unwrap();

        let refresh_calls = Arc::new(AtomicUsize::new(0));
        let refresh_started = Arc::new(Notify::new());
        let release_refresh = Arc::new(Notify::new());

        let cancel_a = CancellationToken::new();
        let cancel_b = CancellationToken::new();

        let mgr_a = Arc::clone(&mgr);
        let rc_a = Arc::clone(&refresh_calls);
        let started_a = Arc::clone(&refresh_started);
        let release_a = Arc::clone(&release_refresh);
        let cancel_a_clone = cancel_a.clone();
        let task_a = tokio::spawn(async move {
            mgr_a
                .refresh_single_flight(
                    "openai",
                    move |current| async move {
                        rc_a.fetch_add(1, Ordering::SeqCst);
                        started_a.notify_one();
                        release_a.notified().await;
                        Ok(OAuthGrant {
                            access_token: "rotated-token".to_string(),
                            ..current
                        })
                    },
                    cancel_a_clone,
                )
                .await
        });

        refresh_started.notified().await;

        let mgr_b = Arc::clone(&mgr);
        let rc_b = Arc::clone(&refresh_calls);
        let task_b = tokio::spawn(async move {
            mgr_b
                .refresh_single_flight(
                    "openai",
                    move |current| async move {
                        rc_b.fetch_add(1, Ordering::SeqCst);
                        Ok(current)
                    },
                    cancel_b,
                )
                .await
        });

        tokio::time::sleep(Duration::from_millis(30)).await;
        cancel_a.cancel();

        let res_a = task_a.await.unwrap();
        assert!(matches!(res_a, Err(ProviderError::Cancelled)));

        release_refresh.notify_waiters();
        let res_b = task_b.await.unwrap().unwrap();
        assert_eq!(res_b.access_token, "rotated-token");
        assert_eq!(refresh_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            mgr.load_grant("openai").unwrap().unwrap().access_token,
            "rotated-token"
        );
    }

    #[tokio::test]
    async fn tier_denied_403_and_invalid_grant_fail_loudly_without_fallback() {
        let (url, _) = spawn_mock_resource_server("fresh-token").await;
        let secrets = Arc::new(MemorySecretStore::new());
        // Store a BYOK API key alongside the subscription to verify zero silent fallback.
        secrets
            .set(&SecretKey::provider_api_key("xai").unwrap(), "sk-paid-key")
            .unwrap();
        let mgr = OAuthSessionManager::new(secrets, Client::new());

        mgr.save_grant("xai", &sample_grant("forbidden-token", Some("rt")))
            .unwrap();
        let err_403 = mgr
            .execute_authed(
                "xai",
                |http, _grant| Ok(http.get(&url)),
                |current| async move { Ok(current) },
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_403,
            ProviderError::SubscriptionFailed {
                provider_id,
                kind: SubscriptionFailureKind::TierDenied,
                ..
            } if provider_id == "xai"
        ));

        mgr.save_grant("xai", &sample_grant("expired-token", Some("rt-dead")))
            .unwrap();
        let err_reconnect = mgr
            .execute_authed(
                "xai",
                |http, _grant| Ok(http.get(&url)),
                |_current| async move {
                    Err(ProviderError::SubscriptionFailed {
                        provider_id: "xai".to_string(),
                        kind: SubscriptionFailureKind::ReconnectRequired,
                        message: "invalid_grant".to_string(),
                    })
                },
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err_reconnect,
            ProviderError::SubscriptionFailed {
                provider_id,
                kind: SubscriptionFailureKind::ReconnectRequired,
                ..
            } if provider_id == "xai"
        ));
    }

    #[test]
    fn oauth_grant_debug_masks_secret_tokens() {
        let grant = sample_grant(
            "eyJhbGciOiJSUzI1NiJ9.supersecretpayload.sig",
            Some("rt-very-secret-token-value"),
        );
        let debug_str = format!("{grant:?}");
        assert!(!debug_str.contains("supersecretpayload"));
        assert!(!debug_str.contains("very-secret-token"));
        assert!(debug_str.contains("acct_123"));
    }

    #[tokio::test]
    async fn multi_slot_codex_and_grok_grants_refresh_and_disconnect_independently() {
        let secrets = Arc::new(MemorySecretStore::new());
        let mgr = Arc::new(OAuthSessionManager::new(secrets, Client::new()));

        let codex_slots = ["openai.acc_1", "openai.acc_2", "openai.acc_3"];
        for (idx, slot) in codex_slots.iter().enumerate() {
            let mut grant = sample_grant(
                &format!("codex-stale-{idx}"),
                Some(&format!("codex-rt-{idx}")),
            );
            grant.account_id = Some(format!("acct_codex_{idx}"));
            mgr.save_grant_for_slot(slot, &grant).unwrap();
        }

        let grok_slots = ["xai.acc_1", "xai.acc_2"];
        for (idx, slot) in grok_slots.iter().enumerate() {
            let mut grant = sample_grant(
                &format!("grok-stale-{idx}"),
                Some(&format!("grok-rt-{idx}")),
            );
            grant.account_id = Some(format!("acct_grok_{idx}"));
            mgr.save_grant_for_slot(slot, &grant).unwrap();
        }

        let barrier = Arc::new(tokio::sync::Barrier::new(codex_slots.len()));
        let mut handles = Vec::new();
        for (idx, slot) in codex_slots.iter().enumerate() {
            let mgr = Arc::clone(&mgr);
            let slot = (*slot).to_string();
            let barrier = Arc::clone(&barrier);
            handles.push(tokio::spawn(async move {
                mgr.refresh_single_flight_for_slot(
                    "openai",
                    &slot,
                    move |current| async move {
                        barrier.wait().await;
                        Ok(OAuthGrant {
                            access_token: format!("codex-fresh-{idx}"),
                            refresh_token: Some(format!("codex-rt-rotated-{idx}")),
                            ..current
                        })
                    },
                    CancellationToken::new(),
                )
                .await
                .unwrap()
            }));
        }

        for (idx, handle) in handles.into_iter().enumerate() {
            let refreshed = handle.await.unwrap();
            assert_eq!(refreshed.access_token, format!("codex-fresh-{idx}"));
            assert_eq!(
                mgr.load_grant_for_slot(codex_slots[idx])
                    .unwrap()
                    .unwrap()
                    .access_token,
                format!("codex-fresh-{idx}")
            );
            let status = mgr.codex_status_for_slot(codex_slots[idx]).unwrap();
            assert!(status.connected);
            assert_eq!(status.provider_id, "openai");
            assert_eq!(
                status.account_id.as_deref(),
                Some(format!("acct_codex_{idx}").as_str())
            );
        }

        let grok_refreshed = mgr
            .refresh_single_flight_for_slot(
                "xai",
                grok_slots[0],
                |current| async move {
                    Ok(OAuthGrant {
                        access_token: "grok-fresh-0".to_string(),
                        ..current
                    })
                },
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(grok_refreshed.access_token, "grok-fresh-0");
        assert_eq!(
            mgr.load_grant_for_slot(grok_slots[1])
                .unwrap()
                .unwrap()
                .access_token,
            "grok-stale-1",
            "refreshing grok slot 0 must not alter grok slot 1"
        );

        mgr.disconnect_for_slot(codex_slots[1]).unwrap();
        assert!(!mgr.codex_status_for_slot(codex_slots[1]).unwrap().connected);
        assert!(mgr.codex_status_for_slot(codex_slots[0]).unwrap().connected);
        assert!(mgr.codex_status_for_slot(codex_slots[2]).unwrap().connected);

        mgr.disconnect_for_slot(grok_slots[0]).unwrap();
        assert!(!mgr.grok_status_for_slot(grok_slots[0]).unwrap().connected);
        assert!(mgr.grok_status_for_slot(grok_slots[1]).unwrap().connected);
    }

    #[tokio::test]
    async fn key_generalized_refresh_isolates_mcp_connector_and_subscription_namespaces() {
        let secrets = Arc::new(MemorySecretStore::new());
        let mgr = OAuthSessionManager::new(secrets, Client::new());

        let sub_key = SecretKey::subscription_token("linear").unwrap();
        let mcp_key = SecretKey::mcp_oauth_token("linear").unwrap();
        let conn_key = SecretKey::connector_credential("linear").unwrap();

        mgr.save_grant_for_key(&sub_key, &sample_grant("sub-tok", Some("rt-sub")))
            .unwrap();
        mgr.save_grant_for_key(&mcp_key, &sample_grant("mcp-tok", Some("rt-mcp")))
            .unwrap();
        mgr.save_grant_for_key(&conn_key, &sample_grant("conn-tok", Some("rt-conn")))
            .unwrap();

        let refreshed_mcp = mgr
            .refresh_single_flight_for_key(
                "linear",
                &mcp_key,
                |cur| async move {
                    Ok(OAuthGrant {
                        access_token: "mcp-fresh".to_string(),
                        ..cur
                    })
                },
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(refreshed_mcp.access_token, "mcp-fresh");
        assert_eq!(
            mgr.load_grant_for_key(&sub_key)
                .unwrap()
                .unwrap()
                .access_token,
            "sub-tok"
        );
        assert_eq!(
            mgr.load_grant_for_key(&conn_key)
                .unwrap()
                .unwrap()
                .access_token,
            "conn-tok"
        );
    }
}
