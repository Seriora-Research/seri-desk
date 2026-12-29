use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_providers::oauth::loopback::{
    LoopbackCallbackOutcome, LoopbackServer, LoopbackServerConfig, DEFAULT_LOOPBACK_TIMEOUT,
};
use seri_providers::oauth::OAuthGrant;
use seri_tools::tools::web::build_ssrf_pinned_client;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::descriptor::DEFAULT_OAUTH_CALLBACK_PATH;
use crate::error::ConnectorError;

const OAUTH_HTTP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct StandardOAuthPkceOptions {
    pub authorize_url: String,
    pub token_url: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub scopes: Vec<String>,
    pub extra_auth_params: Vec<(String, String)>,
    pub allow_http_loopback: bool,
    pub timeout: Duration,
}

impl StandardOAuthPkceOptions {
    pub fn new(
        authorize_url: impl Into<String>,
        token_url: impl Into<String>,
        client_id: impl Into<String>,
        scopes: Vec<String>,
    ) -> Self {
        Self {
            authorize_url: authorize_url.into(),
            token_url: token_url.into(),
            client_id: client_id.into(),
            client_secret: None,
            scopes,
            extra_auth_params: Vec::new(),
            allow_http_loopback: false,
            timeout: DEFAULT_LOOPBACK_TIMEOUT,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandardOAuthTokenResponse {
    pub grant: OAuthGrant,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn random_base64url(byte_len: usize) -> Result<String, ConnectorError> {
    let mut bytes = vec![0u8; byte_len];
    getrandom::fill(&mut bytes)
        .map_err(|err| ConnectorError::Auth(format!("CSPRNG failed: {err}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn pkce_s256_challenge(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

fn parse_grant_from_token_body(
    body: &Value,
    existing_refresh_token: Option<&str>,
) -> Result<OAuthGrant, ConnectorError> {
    let access_token = body
        .get("access_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ConnectorError::Auth("OAuth token response missing access_token.".to_string())
        })?
        .to_string();

    let refresh_token = body
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| existing_refresh_token.map(ToOwned::to_owned));

    let now = now_ms();
    let expires_in_secs = body.get("expires_in").and_then(|v| v.as_i64());
    let expires_at_ms = expires_in_secs.map(|secs| now + secs.saturating_mul(1_000));

    let scope = body
        .get("scope")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned);

    Ok(OAuthGrant {
        access_token,
        refresh_token,
        expires_at_ms,
        obtained_at_ms: now,
        scope,
        account_id: None,
        plan_type: None,
    })
}

/// Runs a standard OAuth 2.0 Authorization Code + PKCE (S256) flow over an ephemeral
/// `127.0.0.1` loopback listener (compatible with Google Desktop App OAuth clients).
pub async fn run_standard_oauth_pkce_flow<F>(
    opts: StandardOAuthPkceOptions,
    on_authorize_url: F,
    cancel: CancellationToken,
) -> Result<OAuthGrant, ConnectorError>
where
    F: Fn(&str) -> Result<(), ConnectorError> + Send + Sync,
{
    if opts.client_id.trim().is_empty() {
        return Err(ConnectorError::Auth(
            "OAuth Client ID is not configured.".to_string(),
        ));
    }

    let mut auth_url = Url::parse(&opts.authorize_url).map_err(|err| {
        ConnectorError::InvalidInput(format!("Invalid OAuth authorize URL: {err}"))
    })?;
    let is_auth_loopback = auth_url
        .host_str()
        .is_some_and(|h| matches!(h, "127.0.0.1" | "localhost" | "::1"));
    if auth_url.scheme() != "https" && !(opts.allow_http_loopback && is_auth_loopback) {
        return Err(ConnectorError::InvalidInput(
            "OAuth authorize URL must use HTTPS.".to_string(),
        ));
    }

    let state = random_base64url(24)?;
    let verifier = random_base64url(32)?;
    let challenge = pkce_s256_challenge(&verifier);

    // Ephemeral loopback port works natively with Google Desktop OAuth clients.
    let loopback = LoopbackServer::bind(LoopbackServerConfig {
        preferred_ports: Vec::new(),
        callback_path: DEFAULT_OAUTH_CALLBACK_PATH.to_string(),
        redirect_host: "127.0.0.1".to_string(),
        fallback_ephemeral: true,
    })
    .await
    .map_err(|err| ConnectorError::Auth(format!("Failed to bind local OAuth callback: {err}")))?;

    let redirect_uri = loopback.redirect_uri().to_string();
    {
        let mut pairs = auth_url.query_pairs_mut();
        pairs.append_pair("response_type", "code");
        pairs.append_pair("client_id", opts.client_id.trim());
        pairs.append_pair("redirect_uri", &redirect_uri);
        pairs.append_pair("state", &state);
        pairs.append_pair("code_challenge", &challenge);
        pairs.append_pair("code_challenge_method", "S256");
        if !opts.scopes.is_empty() {
            pairs.append_pair("scope", &opts.scopes.join(" "));
        }
        for (k, v) in &opts.extra_auth_params {
            pairs.append_pair(k, v);
        }
    }

    on_authorize_url(auth_url.as_str())?;

    let code = match loopback
        .wait_for_callback(&state, opts.timeout, cancel.clone())
        .await
    {
        Ok(LoopbackCallbackOutcome::Code { code, .. }) => code,
        Ok(LoopbackCallbackOutcome::Denied { error, description }) => {
            let detail = description
                .map(|d| format!("{error}: {d}"))
                .unwrap_or(error);
            return Err(ConnectorError::Auth(format!(
                "OAuth authorization declined: {detail}"
            )));
        }
        Ok(LoopbackCallbackOutcome::Cancelled) => return Err(ConnectorError::Cancelled),
        Ok(LoopbackCallbackOutcome::Timeout) => {
            return Err(ConnectorError::Auth(
                "Timed out waiting for OAuth callback in browser.".to_string(),
            ));
        }
        Err(err) => {
            return Err(ConnectorError::Auth(format!(
                "OAuth loopback callback failed: {err}"
            )));
        }
    };

    let (_validated, client) = build_ssrf_pinned_client(
        &opts.token_url,
        opts.allow_http_loopback,
        OAUTH_HTTP_TIMEOUT,
        &cancel,
    )
    .await
    .map_err(|err| ConnectorError::Auth(format!("OAuth token URL validation failed: {err}")))?;

    let mut form = vec![
        ("grant_type", "authorization_code".to_string()),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", opts.client_id.trim().to_string()),
        ("code_verifier", verifier),
    ];
    if let Some(secret) = opts
        .client_secret
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        form.push(("client_secret", secret.to_string()));
    }

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = client.post(&opts.token_url).form(&form).send() => {
            res.map_err(|err| ConnectorError::Http(format!("OAuth token exchange failed: {err}")))?
        }
    };
    let status = resp.status();
    let body_text = resp.text().await.map_err(|err| {
        ConnectorError::Http(format!("Failed reading OAuth token response: {err}"))
    })?;
    if !status.is_success() {
        return Err(ConnectorError::Auth(format!(
            "OAuth token exchange rejected (HTTP {status}): {}",
            seri_storage::redact::redact_text(&body_text).text
        )));
    }
    let body: Value = serde_json::from_str(&body_text)
        .map_err(|err| ConnectorError::Protocol(format!("Invalid OAuth token JSON: {err}")))?;

    parse_grant_from_token_body(&body, None)
}

/// Refreshes an expired OAuth 2.0 access token using its `refresh_token`.
pub async fn refresh_standard_oauth_token(
    token_url: &str,
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
    allow_http_loopback: bool,
    cancel: CancellationToken,
) -> Result<OAuthGrant, ConnectorError> {
    let (_validated, client) =
        build_ssrf_pinned_client(token_url, allow_http_loopback, OAUTH_HTTP_TIMEOUT, &cancel)
            .await
            .map_err(|err| {
                ConnectorError::Auth(format!("OAuth refresh URL validation failed: {err}"))
            })?;

    let mut form = vec![
        ("grant_type", "refresh_token".to_string()),
        ("client_id", client_id.trim().to_string()),
        ("refresh_token", refresh_token.trim().to_string()),
    ];
    if let Some(secret) = client_secret.map(str::trim).filter(|s| !s.is_empty()) {
        form.push(("client_secret", secret.to_string()));
    }

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = client.post(token_url).form(&form).send() => {
            res.map_err(|err| ConnectorError::Http(format!("OAuth token refresh failed: {err}")))?
        }
    };
    let status = resp.status();
    let body_text = resp
        .text()
        .await
        .map_err(|err| ConnectorError::Http(format!("Failed reading refresh response: {err}")))?;
    if !status.is_success() {
        return Err(ConnectorError::Auth(format!(
            "OAuth token refresh failed (HTTP {status}): {}",
            seri_storage::redact::redact_text(&body_text).text
        )));
    }
    let body: Value = serde_json::from_str(&body_text)
        .map_err(|err| ConnectorError::Protocol(format!("Invalid refresh JSON: {err}")))?;

    parse_grant_from_token_body(&body, Some(refresh_token))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn standard_oauth_pkce_exchanges_code_and_refreshes_token() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let token_url = format!("http://{addr}/token");
        let auth_url = format!("http://{addr}/authorize");

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let body = if req.contains("grant_type=refresh_token") {
                        json!({
                            "access_token": "ya29.refreshed_test_tok",
                            "expires_in": 3600,
                            "token_type": "Bearer"
                        })
                    } else {
                        json!({
                            "access_token": "ya29.initial_test_tok",
                            "refresh_token": "1//refresh_test_tok",
                            "expires_in": 3600,
                            "token_type": "Bearer",
                            "scope": "openid email"
                        })
                    }
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let mut opts = StandardOAuthPkceOptions::new(
            auth_url,
            token_url.clone(),
            "test-client-id.apps.googleusercontent.com",
            vec!["openid".to_string(), "email".to_string()],
        );
        opts.client_secret = Some("test-desktop-secret".to_string());
        opts.extra_auth_params = vec![("access_type".to_string(), "offline".to_string())];
        opts.allow_http_loopback = true;

        let grant = run_standard_oauth_pkce_flow(
            opts,
            |authorize_url| {
                let parsed = Url::parse(authorize_url).unwrap();
                let mut redirect_uri = String::new();
                let mut state = String::new();
                for (k, v) in parsed.query_pairs() {
                    if k == "redirect_uri" {
                        redirect_uri = v.into_owned();
                    } else if k == "state" {
                        state = v.into_owned();
                    }
                }
                tokio::spawn(async move {
                    let cb = format!("{redirect_uri}?code=test-auth-code&state={state}");
                    let _ = reqwest::Client::new().get(cb).send().await;
                });
                Ok(())
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(grant.access_token, "ya29.initial_test_tok");
        assert_eq!(grant.refresh_token.as_deref(), Some("1//refresh_test_tok"));

        let refreshed = refresh_standard_oauth_token(
            &token_url,
            "test-client-id.apps.googleusercontent.com",
            Some("test-desktop-secret"),
            grant.refresh_token.as_deref().unwrap(),
            true,
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(refreshed.access_token, "ya29.refreshed_test_tok");
        assert_eq!(
            refreshed.refresh_token.as_deref(),
            Some("1//refresh_test_tok")
        );

        server.abort();
    }
}
