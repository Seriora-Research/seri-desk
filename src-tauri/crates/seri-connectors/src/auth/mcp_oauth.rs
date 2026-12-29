use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::header::{ACCEPT, WWW_AUTHENTICATE};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_extensions::{redact_mcp_text, McpOAuthConfig};
use seri_providers::oauth::loopback::{
    LoopbackCallbackOutcome, LoopbackServer, LoopbackServerConfig, DEFAULT_LOOPBACK_TIMEOUT,
};
use seri_providers::oauth::OAuthGrant;
use seri_tools::tools::web::build_ssrf_pinned_client;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::descriptor::{
    DEFAULT_CIMD_CLIENT_ID_URL, DEFAULT_OAUTH_CALLBACK_PATH, DEFAULT_OAUTH_LOOPBACK_PORT,
};
use crate::error::ConnectorError;

const OAUTH_HTTP_TIMEOUT: Duration = Duration::from_secs(20);
const CIMD_ENV_OVERRIDE: &str = "SERI_OAUTH_CIMD_URL";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OAuthDiscoveryMetadata {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub client_id_metadata_document_supported: bool,
    pub scopes_supported: Vec<String>,
    pub resource: Option<String>,
}

#[derive(Debug, Clone)]
pub struct McpOAuthFlowOptions {
    pub mcp_endpoint_url: String,
    pub fallback_scopes: Vec<String>,
    pub custom_client_id: Option<String>,
    pub cimd_url: Option<String>,
    pub allow_http_loopback: bool,
    pub timeout: Duration,
}

impl McpOAuthFlowOptions {
    pub fn new(mcp_endpoint_url: impl Into<String>) -> Self {
        Self {
            mcp_endpoint_url: mcp_endpoint_url.into(),
            fallback_scopes: Vec::new(),
            custom_client_id: None,
            cimd_url: std::env::var(CIMD_ENV_OVERRIDE)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| Some(DEFAULT_CIMD_CLIENT_ID_URL.to_string())),
            allow_http_loopback: false,
            timeout: DEFAULT_LOOPBACK_TIMEOUT,
        }
    }
}

#[derive(Debug, Clone)]
pub struct McpOAuthFlowResult {
    pub grant: OAuthGrant,
    pub oauth_config: McpOAuthConfig,
    pub used_cimd: bool,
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

fn parse_www_authenticate_resource_metadata(header_val: &str) -> Option<String> {
    let lower = header_val.to_ascii_lowercase();
    let idx = lower.find("resource_metadata=")?;
    let rest = &header_val[idx + "resource_metadata=".len()..];
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        Some(quoted[..end].to_string())
    } else {
        let end = rest.find([',', ' ', ';']).unwrap_or(rest.len());
        let val = rest[..end].trim();
        (!val.is_empty()).then(|| val.to_string())
    }
}

fn origin_of(url: &Url) -> Result<String, ConnectorError> {
    let host = url
        .host_str()
        .ok_or_else(|| ConnectorError::InvalidInput("URL missing host".to_string()))?;
    match url.port() {
        Some(port) => Ok(format!("{}://{host}:{port}", url.scheme())),
        None => Ok(format!("{}://{host}", url.scheme())),
    }
}

async fn fetch_json_ssrf_safe(
    raw_url: &str,
    allow_http_loopback: bool,
    cancel: &CancellationToken,
) -> Result<Option<Value>, ConnectorError> {
    let (_validated, client) =
        build_ssrf_pinned_client(raw_url, allow_http_loopback, OAUTH_HTTP_TIMEOUT, cancel)
            .await
            .map_err(|err| {
                ConnectorError::Auth(redact_mcp_text(&format!(
                    "OAuth metadata endpoint '{raw_url}' blocked: {err}"
                )))
            })?;

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = client.get(raw_url).header(ACCEPT, "application/json").send() => {
            res.map_err(|err| ConnectorError::Http(redact_mcp_text(&format!(
                "OAuth metadata fetch failed ({raw_url}): {err}"
            ))))?
        }
    };

    if !resp.status().is_success() {
        return Ok(None);
    }
    let body = resp.text().await.map_err(|err| {
        ConnectorError::Http(format!("failed reading OAuth metadata body: {err}"))
    })?;
    serde_json::from_str::<Value>(&body)
        .map(Some)
        .map_err(|err| ConnectorError::Protocol(format!("invalid OAuth metadata JSON: {err}")))
}

/// Discovers OAuth 2.1 metadata for a Streamable HTTP MCP server using:
/// 1. RFC 9728 Protected Resource Metadata (from `WWW-Authenticate` or `/.well-known/oauth-protected-resource`)
/// 2. RFC 8414 Authorization Server Metadata (`/.well-known/oauth-authorization-server` or OIDC discovery)
pub async fn discover_mcp_oauth_metadata(
    mcp_endpoint_url: &str,
    allow_http_loopback: bool,
    cancel: &CancellationToken,
) -> Result<OAuthDiscoveryMetadata, ConnectorError> {
    let parsed_mcp = Url::parse(mcp_endpoint_url.trim())
        .map_err(|err| ConnectorError::InvalidInput(format!("invalid MCP URL: {err}")))?;
    let mcp_origin = origin_of(&parsed_mcp)?;

    // Step 1: Probe MCP endpoint for 401 WWW-Authenticate resource_metadata URL.
    let mut prm_url: Option<String> = None;
    if let Ok((_validated, probe_client)) = build_ssrf_pinned_client(
        mcp_endpoint_url,
        allow_http_loopback,
        OAUTH_HTTP_TIMEOUT,
        cancel,
    )
    .await
    {
        if let Ok(resp) = tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
            res = probe_client
                .post(mcp_endpoint_url)
                .header(ACCEPT, "application/json, text/event-stream")
                .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }))
                .send() => res,
        } {
            if resp.status() == StatusCode::UNAUTHORIZED {
                for val in resp.headers().get_all(WWW_AUTHENTICATE) {
                    if let Ok(s) = val.to_str() {
                        if let Some(found) = parse_www_authenticate_resource_metadata(s) {
                            prm_url = Some(found);
                            break;
                        }
                    }
                }
            }
        }
    }

    // Step 2: Fetch Protected Resource Metadata (RFC 9728).
    let mut auth_server_url: Option<String> = None;
    let mut prm_scopes: Vec<String> = Vec::new();
    let mut prm_resource: Option<String> = None;

    let mut prm_candidates = Vec::new();
    if let Some(url) = prm_url {
        prm_candidates.push(url);
    }
    let path = parsed_mcp.path().trim_end_matches('/');
    if !path.is_empty() && path != "/" {
        prm_candidates.push(format!(
            "{mcp_origin}/.well-known/oauth-protected-resource{path}"
        ));
    }
    prm_candidates.push(format!("{mcp_origin}/.well-known/oauth-protected-resource"));

    for candidate in prm_candidates {
        if let Ok(Some(doc)) = fetch_json_ssrf_safe(&candidate, allow_http_loopback, cancel).await {
            if let Some(as_list) = doc.get("authorization_servers").and_then(Value::as_array) {
                if let Some(first) = as_list.iter().find_map(Value::as_str) {
                    auth_server_url = Some(first.trim_end_matches('/').to_string());
                }
            }
            if let Some(scopes) = doc.get("scopes_supported").and_then(Value::as_array) {
                prm_scopes = scopes
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
            }
            if let Some(resource) = doc.get("resource").and_then(Value::as_str) {
                prm_resource = Some(resource.to_string());
            }
            if auth_server_url.is_some() {
                break;
            }
        }
    }

    // Step 3: Fetch Authorization Server Metadata (RFC 8414 / OIDC).
    let as_base = auth_server_url.unwrap_or_else(|| mcp_origin.clone());
    let parsed_as = Url::parse(&as_base)
        .map_err(|err| ConnectorError::Protocol(format!("invalid auth server URL: {err}")))?;
    let as_origin = origin_of(&parsed_as)?;
    let as_path = parsed_as.path().trim_end_matches('/');

    let mut as_candidates = Vec::new();
    if !as_path.is_empty() && as_path != "/" {
        as_candidates.push(format!(
            "{as_origin}/.well-known/oauth-authorization-server{as_path}"
        ));
        as_candidates.push(format!(
            "{as_origin}/.well-known/openid-configuration{as_path}"
        ));
        as_candidates.push(format!("{as_base}/.well-known/openid-configuration"));
    }
    as_candidates.push(format!(
        "{as_origin}/.well-known/oauth-authorization-server"
    ));
    as_candidates.push(format!("{as_origin}/.well-known/openid-configuration"));

    for candidate in as_candidates {
        if let Ok(Some(doc)) = fetch_json_ssrf_safe(&candidate, allow_http_loopback, cancel).await {
            let Some(auth_ep) = doc
                .get("authorization_endpoint")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(token_ep) = doc
                .get("token_endpoint")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let registration_endpoint = doc
                .get("registration_endpoint")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            let cimd_supported = doc
                .get("client_id_metadata_document_supported")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let scopes_supported = if !prm_scopes.is_empty() {
                prm_scopes
            } else {
                doc.get("scopes_supported")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(ToOwned::to_owned)
                            .collect()
                    })
                    .unwrap_or_default()
            };

            return Ok(OAuthDiscoveryMetadata {
                authorization_endpoint: auth_ep.to_string(),
                token_endpoint: token_ep.to_string(),
                registration_endpoint,
                client_id_metadata_document_supported: cimd_supported,
                scopes_supported,
                resource: prm_resource.or_else(|| Some(mcp_endpoint_url.to_string())),
            });
        }
    }

    Err(ConnectorError::Auth(redact_mcp_text(&format!(
        "Could not discover OAuth 2.1 metadata for MCP server '{mcp_endpoint_url}'"
    ))))
}

async fn dynamic_register_client(
    registration_endpoint: &str,
    redirect_uri: &str,
    allow_http_loopback: bool,
    cancel: &CancellationToken,
) -> Result<String, ConnectorError> {
    let (_validated, client) = build_ssrf_pinned_client(
        registration_endpoint,
        allow_http_loopback,
        OAUTH_HTTP_TIMEOUT,
        cancel,
    )
    .await
    .map_err(|err| {
        ConnectorError::Auth(redact_mcp_text(&format!(
            "OAuth DCR endpoint blocked: {err}"
        )))
    })?;

    let body = json!({
        "client_name": "Seri Desktop",
        "client_uri": "https://seri-agent.seriora.ai",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = client
            .post(registration_endpoint)
            .header(ACCEPT, "application/json")
            .json(&body)
            .send() => {
            res.map_err(|err| ConnectorError::Http(format!("OAuth DCR request failed: {err}")))?
        }
    };

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|err| ConnectorError::Http(format!("OAuth DCR read failed: {err}")))?;
    if !status.is_success() {
        return Err(ConnectorError::Auth(format!(
            "OAuth dynamic client registration failed with HTTP {status}: {}",
            redact_mcp_text(&text)
        )));
    }
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|err| ConnectorError::Protocol(format!("invalid OAuth DCR JSON: {err}")))?;
    parsed
        .get("client_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| ConnectorError::Protocol("OAuth DCR response missing client_id".to_string()))
}

/// Runs a full browser OAuth 2.1 PKCE login flow for an MCP remote server.
/// Prefers CIMD when advertised (or when DCR is absent), with automatic RFC 7591 DCR fallback.
pub async fn run_mcp_oauth_pkce_flow<F>(
    options: McpOAuthFlowOptions,
    secret_key_id: String,
    open_browser: F,
    cancel: CancellationToken,
) -> Result<McpOAuthFlowResult, ConnectorError>
where
    F: FnOnce(&str) -> Result<(), ConnectorError>,
{
    let meta = discover_mcp_oauth_metadata(
        &options.mcp_endpoint_url,
        options.allow_http_loopback,
        &cancel,
    )
    .await?;

    let loopback = LoopbackServer::bind(LoopbackServerConfig {
        preferred_ports: vec![DEFAULT_OAUTH_LOOPBACK_PORT],
        callback_path: DEFAULT_OAUTH_CALLBACK_PATH.to_string(),
        redirect_host: "127.0.0.1".to_string(),
        fallback_ephemeral: true,
    })
    .await?;
    let redirect_uri = loopback.redirect_uri().to_string();

    // Choose client_id: explicit override > CIMD (when supported or no DCR) > RFC 7591 DCR.
    let (client_id, used_cimd) = if let Some(custom) = options
        .custom_client_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        (custom.to_string(), custom.starts_with("https://"))
    } else if meta.client_id_metadata_document_supported {
        if let Some(cimd) = options
            .cimd_url
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("https://"))
        {
            (cimd.to_string(), true)
        } else if let Some(reg_ep) = &meta.registration_endpoint {
            let cid = dynamic_register_client(
                reg_ep,
                &redirect_uri,
                options.allow_http_loopback,
                &cancel,
            )
            .await?;
            (cid, false)
        } else {
            return Err(ConnectorError::Auth(
                "Authorization server requires CIMD or a custom client_id".to_string(),
            ));
        }
    } else if let Some(reg_ep) = &meta.registration_endpoint {
        let cid =
            dynamic_register_client(reg_ep, &redirect_uri, options.allow_http_loopback, &cancel)
                .await?;
        (cid, false)
    } else if let Some(cimd) = options
        .cimd_url
        .as_deref()
        .map(str::trim)
        .filter(|s| s.starts_with("https://"))
    {
        (cimd.to_string(), true)
    } else {
        return Err(ConnectorError::Auth(
            "MCP OAuth server exposes neither DCR nor CIMD; supply a custom Client ID".to_string(),
        ));
    };

    let code_verifier = random_base64url(32)?;
    let code_challenge = pkce_s256_challenge(&code_verifier);
    let state = random_base64url(24)?;

    let scopes: Vec<String> = if !options.fallback_scopes.is_empty() {
        options.fallback_scopes.clone()
    } else {
        meta.scopes_supported.clone()
    };

    let mut auth_url = Url::parse(&meta.authorization_endpoint)
        .map_err(|err| ConnectorError::Protocol(format!("invalid authorize URL: {err}")))?;
    {
        let mut pairs = auth_url.query_pairs_mut();
        pairs.append_pair("response_type", "code");
        pairs.append_pair("client_id", &client_id);
        pairs.append_pair("redirect_uri", &redirect_uri);
        pairs.append_pair("code_challenge", &code_challenge);
        pairs.append_pair("code_challenge_method", "S256");
        pairs.append_pair("state", &state);
        if !scopes.is_empty() {
            pairs.append_pair("scope", &scopes.join(" "));
        }
        if let Some(resource) = &meta.resource {
            pairs.append_pair("resource", resource);
        }
    }

    open_browser(auth_url.as_str())?;

    let code = match loopback
        .wait_for_callback(&state, options.timeout, cancel.clone())
        .await?
    {
        LoopbackCallbackOutcome::Code { code, .. } => code,
        LoopbackCallbackOutcome::Denied { error, description } => {
            let detail = description
                .map(|d| format!("{error}: {d}"))
                .unwrap_or(error);
            return Err(ConnectorError::Auth(format!(
                "Authorization denied: {detail}"
            )));
        }
        LoopbackCallbackOutcome::Timeout => {
            return Err(ConnectorError::Auth(
                "Timed out waiting for browser OAuth callback.".to_string(),
            ));
        }
        LoopbackCallbackOutcome::Cancelled => return Err(ConnectorError::Cancelled),
    };

    let (_validated, token_client) = build_ssrf_pinned_client(
        &meta.token_endpoint,
        options.allow_http_loopback,
        OAUTH_HTTP_TIMEOUT,
        &cancel,
    )
    .await
    .map_err(|err| ConnectorError::Auth(format!("OAuth token endpoint blocked: {err}")))?;

    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &redirect_uri),
        ("client_id", &client_id),
        ("code_verifier", &code_verifier),
    ];
    if let Some(resource) = &meta.resource {
        form.push(("resource", resource));
    }

    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = token_client
            .post(&meta.token_endpoint)
            .header(ACCEPT, "application/json")
            .form(&form)
            .send() => {
            res.map_err(|err| ConnectorError::Http(format!("OAuth token exchange failed: {err}")))?
        }
    };

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|err| ConnectorError::Http(format!("OAuth token read failed: {err}")))?;
    if !status.is_success() {
        return Err(ConnectorError::Auth(format!(
            "OAuth token exchange failed with HTTP {status}: {}",
            redact_mcp_text(&text)
        )));
    }

    let parsed: Value = serde_json::from_str(&text)
        .map_err(|err| ConnectorError::Protocol(format!("invalid OAuth token JSON: {err}")))?;
    let access_token = parsed
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ConnectorError::Protocol("OAuth token response missing access_token".to_string())
        })?
        .to_string();
    let refresh_token = parsed
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let obtained_at_ms = now_ms();
    let expires_at_ms = parsed
        .get("expires_in")
        .and_then(Value::as_i64)
        .filter(|secs| *secs > 0)
        .map(|secs| obtained_at_ms.saturating_add(secs.saturating_mul(1000)));
    let scope = parsed
        .get("scope")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let grant = OAuthGrant {
        access_token,
        refresh_token,
        obtained_at_ms,
        expires_at_ms,
        scope,
        account_id: None,
        plan_type: None,
    };

    let oauth_config = McpOAuthConfig {
        authorize_url: meta.authorization_endpoint,
        token_url: meta.token_endpoint,
        client_id,
        scopes,
        secret_key_id: Some(secret_key_id),
    };

    Ok(McpOAuthFlowResult {
        grant,
        oauth_config,
        used_cimd,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_oauth_server(
        cimd_supported: bool,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let base_clone = base.clone();

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                let first_line = raw.lines().next().unwrap_or("");
                let path = first_line.split_whitespace().nth(1).unwrap_or("/");

                let (status, extra_headers, body) = match path {
                    "/mcp" => (
                        "401 Unauthorized",
                        format!(
                            "WWW-Authenticate: Bearer resource_metadata=\"{base_clone}/.well-known/oauth-protected-resource\"\r\n"
                        ),
                        r#"{"error":"unauthorized"}"#.to_string(),
                    ),
                    "/.well-known/oauth-protected-resource" => (
                        "200 OK",
                        String::new(),
                        json!({
                            "resource": format!("{base_clone}/mcp"),
                            "authorization_servers": [base_clone],
                            "scopes_supported": ["read", "write"]
                        })
                        .to_string(),
                    ),
                    "/.well-known/oauth-authorization-server" => (
                        "200 OK",
                        String::new(),
                        json!({
                            "authorization_endpoint": format!("{base_clone}/authorize"),
                            "token_endpoint": format!("{base_clone}/token"),
                            "registration_endpoint": format!("{base_clone}/register"),
                            "client_id_metadata_document_supported": cimd_supported
                        })
                        .to_string(),
                    ),
                    "/register" => (
                        "201 Created",
                        String::new(),
                        json!({ "client_id": "dcr-registered-client-42" }).to_string(),
                    ),
                    "/token" => (
                        "200 OK",
                        String::new(),
                        json!({
                            "access_token": "mcp-access-999",
                            "refresh_token": "mcp-refresh-999",
                            "expires_in": 3600,
                            "scope": "read write"
                        })
                        .to_string(),
                    ),
                    _ => ("404 Not Found", String::new(), "{}".to_string()),
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra_headers}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        (base, handle)
    }

    #[tokio::test]
    async fn mcp_oauth_pkce_prefers_cimd_and_falls_back_to_dcr() {
        // Case 1: AS advertises CIMD -> uses seri-agent.seriora.ai CIMD client_id without calling /register.
        let (base_cimd, task1) = spawn_mock_oauth_server(true).await;
        let mut opts1 = McpOAuthFlowOptions::new(format!("{base_cimd}/mcp"));
        opts1.allow_http_loopback = true;
        opts1.timeout = Duration::from_secs(10);

        let res1 = run_mcp_oauth_pkce_flow(
            opts1,
            "linear-1".to_string(),
            |authorize_url| {
                let parsed = Url::parse(authorize_url).unwrap();
                let state = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "state")
                    .map(|(_, v)| v.into_owned())
                    .unwrap();
                let redirect_uri = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "redirect_uri")
                    .map(|(_, v)| v.into_owned())
                    .unwrap();
                let cb_url = format!("{redirect_uri}?code=test-code-1&state={state}");
                tokio::spawn(async move {
                    let _ = reqwest::Client::new().get(cb_url).send().await;
                });
                Ok(())
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert!(res1.used_cimd);
        assert_eq!(res1.oauth_config.client_id, DEFAULT_CIMD_CLIENT_ID_URL);
        assert_eq!(res1.grant.access_token, "mcp-access-999");
        assert_eq!(res1.grant.refresh_token.as_deref(), Some("mcp-refresh-999"));
        task1.abort();

        // Case 2: AS does NOT advertise CIMD -> falls back automatically to RFC 7591 DCR.
        let (base_dcr, task2) = spawn_mock_oauth_server(false).await;
        let mut opts2 = McpOAuthFlowOptions::new(format!("{base_dcr}/mcp"));
        opts2.allow_http_loopback = true;
        opts2.timeout = Duration::from_secs(10);

        let res2 = run_mcp_oauth_pkce_flow(
            opts2,
            "notion-1".to_string(),
            |authorize_url| {
                let parsed = Url::parse(authorize_url).unwrap();
                let state = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "state")
                    .map(|(_, v)| v.into_owned())
                    .unwrap();
                let redirect_uri = parsed
                    .query_pairs()
                    .find(|(k, _)| k == "redirect_uri")
                    .map(|(_, v)| v.into_owned())
                    .unwrap();
                let cb_url = format!("{redirect_uri}?code=test-code-2&state={state}");
                tokio::spawn(async move {
                    let _ = reqwest::Client::new().get(cb_url).send().await;
                });
                Ok(())
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();

        assert!(!res2.used_cimd);
        assert_eq!(res2.oauth_config.client_id, "dcr-registered-client-42");
        assert_eq!(res2.grant.access_token, "mcp-access-999");
        task2.abort();
    }
}
