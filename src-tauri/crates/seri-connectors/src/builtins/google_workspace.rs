use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_extensions::compute_tool_fingerprint;
use seri_storage::redact::redact_text;
use seri_storage::secrets::{mask_secret, SecretKey};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::auth::refresh_standard_oauth_token;
use crate::descriptor::{
    AuthFlowSpec, ConnectorAuthMode, ConnectorBackendKind, ConnectorCapabilities,
    ConnectorCategory, ConnectorDescriptor,
};
use crate::error::ConnectorError;
use crate::runtime::outbound::sanitize_outbound_text;
use crate::traits::{
    BoxFuture, Connector, ConnectorContext, ConnectorToolResult, ConnectorToolSpec, ToolAdapter,
    VerifiedIdentity,
};

pub const GOOGLE_AUTHORIZE_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const DEFAULT_GOOGLE_USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const DEFAULT_GMAIL_API_BASE: &str = "https://gmail.googleapis.com";
const DEFAULT_CALENDAR_API_BASE: &str = "https://www.googleapis.com";
const DEFAULT_DRIVE_API_BASE: &str = "https://www.googleapis.com";
const DEFAULT_TASKS_API_BASE: &str = "https://tasks.googleapis.com";

const MAX_DRIVE_EXPORT_BYTES: usize = 512 * 1024;
const TOKEN_REFRESH_SKEW_MS: i64 = 60_000;

/// Compile-time Desktop App OAuth credentials injected from GitHub Actions Secrets in release builds.
/// Overridable at runtime via env vars or per-account BYO credentials in Advanced OAuth options.
const COMPILE_TIME_GOOGLE_CLIENT_ID: Option<&str> = option_env!("SERI_GOOGLE_OAUTH_CLIENT_ID");
const COMPILE_TIME_GOOGLE_CLIENT_SECRET: Option<&str> =
    option_env!("SERI_GOOGLE_OAUTH_CLIENT_SECRET");

pub fn resolve_google_oauth_client(
    custom_client_id: Option<&str>,
    custom_client_secret: Option<&str>,
) -> (Option<String>, Option<String>) {
    let custom_id = custom_client_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let custom_secret = custom_client_secret
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    if custom_id.is_some() {
        return (custom_id, custom_secret);
    }

    let env_id = std::env::var("SERI_GOOGLE_OAUTH_CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            COMPILE_TIME_GOOGLE_CLIENT_ID
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });
    let env_secret = std::env::var("SERI_GOOGLE_OAUTH_CLIENT_SECRET")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            COMPILE_TIME_GOOGLE_CLIENT_SECRET
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
        });

    (env_id, custom_secret.or(env_secret))
}

pub fn google_workspace_scopes(read_only: bool) -> Vec<String> {
    let mut scopes = vec![
        "openid".to_string(),
        "email".to_string(),
        "profile".to_string(),
        "https://www.googleapis.com/auth/gmail.readonly".to_string(),
        "https://www.googleapis.com/auth/calendar.readonly".to_string(),
        "https://www.googleapis.com/auth/drive.readonly".to_string(),
    ];
    if read_only {
        scopes.push("https://www.googleapis.com/auth/tasks.readonly".to_string());
    } else {
        scopes.push("https://www.googleapis.com/auth/gmail.compose".to_string());
        scopes.push("https://www.googleapis.com/auth/calendar.events".to_string());
        scopes.push("https://www.googleapis.com/auth/tasks".to_string());
    }
    scopes
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleWorkspaceAccountConfig {
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub api_base_override: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleWorkspaceSecretRecord {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub token_url: Option<String>,
}

pub struct GoogleWorkspaceConnector {
    descriptor: ConnectorDescriptor,
}

impl Default for GoogleWorkspaceConnector {
    fn default() -> Self {
        Self::new()
    }
}

impl GoogleWorkspaceConnector {
    pub fn new() -> Self {
        let caps = ConnectorCapabilities {
            tools: true,
            ..ConnectorCapabilities::default()
        };
        let (default_client_id, _) = resolve_google_oauth_client(None, None);
        let descriptor = ConnectorDescriptor {
            id: "google-workspace".to_string(),
            display_name: "Google Workspace".to_string(),
            tagline: "Search Gmail & create drafts, inspect Google Calendar, read Drive docs, and manage Tasks.".to_string(),
            category: ConnectorCategory::Productivity,
            backend: ConnectorBackendKind::Native,
            icon_key: "google-workspace".to_string(),
            docs_url: Some("https://developers.google.com/workspace".to_string()),
            capabilities: caps,
            auth_modes: vec![
                ConnectorAuthMode {
                    id: "oauth-pkce".to_string(),
                    label: "Sign in with Google".to_string(),
                    badge: Some("Recommended".to_string()),
                    description: "1-click local OAuth 2.0 PKCE sign-in. Tokens travel directly from Google to your OS Keychain.".to_string(),
                    unlocked_capabilities: caps,
                    flow: AuthFlowSpec::OAuthPkce {
                        authorize_url: GOOGLE_AUTHORIZE_URL.to_string(),
                        token_url: GOOGLE_TOKEN_URL.to_string(),
                        client_id: default_client_id,
                        scopes: google_workspace_scopes(false),
                        scopes_summary: vec![
                            "Search and read Gmail messages, and prepare drafts (never auto-sends)".to_string(),
                            "List Google Calendar events and create events with Permission Gate approval".to_string(),
                            "Search and read Google Drive files, Docs, Sheets, and Tasks".to_string(),
                        ],
                    },
                },
                ConnectorAuthMode {
                    id: "local-import".to_string(),
                    label: "Import from gws / gcloud CLI".to_string(),
                    badge: Some("1-Click".to_string()),
                    description: "Reuse your existing local Google Workspace CLI (`gws`) or `gcloud` ADC session.".to_string(),
                    unlocked_capabilities: caps,
                    flow: AuthFlowSpec::LocalImport {
                        source_label: "Google Workspace CLI (gws / gcloud)".to_string(),
                        command_hint: "gws auth print-access-token".to_string(),
                        description: "Imports an existing local CLI access token into your OS Keychain.".to_string(),
                    },
                },
            ],
            mcp_endpoint_aliases: vec![
                "https://gmailmcp.googleapis.com/mcp/v1".to_string(),
                "https://drivemcp.googleapis.com/mcp/v1".to_string(),
                "https://calendarmcp.googleapis.com/mcp/v1".to_string(),
                "https://docsmcp.googleapis.com/mcp/v1".to_string(),
                "https://sheetsmcp.googleapis.com/mcp/v1".to_string(),
                "https://slidesmcp.googleapis.com/mcp/v1".to_string(),
                "https://tasksmcp.googleapis.com/mcp/v1".to_string(),
                "https://workspacemcp.googleapis.com/mcp/v1".to_string(),
            ],
            account_config_schema: Vec::new(),
            binding_config_schema: Vec::new(),
        };
        Self { descriptor }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn safe_err(raw: &str) -> String {
    redact_text(raw).text
}

fn parse_account_config(ctx: &ConnectorContext) -> GoogleWorkspaceAccountConfig {
    serde_json::from_str(&ctx.account.config_json).unwrap_or_default()
}

fn resolve_base(
    ctx: &ConnectorContext,
    cfg: &GoogleWorkspaceAccountConfig,
    default_base: &str,
) -> Result<String, ConnectorError> {
    match cfg
        .api_base_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => {
            let parsed = Url::parse(custom).map_err(|err| {
                ConnectorError::InvalidInput(format!("Invalid Google API base URL: {err}"))
            })?;
            let is_loopback = parsed
                .host_str()
                .is_some_and(|h| matches!(h, "127.0.0.1" | "localhost" | "::1"));
            if parsed.scheme() != "https" && !(ctx.allow_http_loopback && is_loopback) {
                return Err(ConnectorError::InvalidInput(
                    "Google API base URL must use HTTPS.".to_string(),
                ));
            }
            Ok(custom.trim_end_matches('/').to_string())
        }
        None => Ok(default_base.to_string()),
    }
}

async fn ensure_access_token(
    ctx: &ConnectorContext,
    cancel: CancellationToken,
) -> Result<String, ConnectorError> {
    let key = SecretKey::connector_credential(&ctx.account.secret_id)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?;
    let raw = ctx
        .secrets
        .get(&key)
        .map_err(|err| ConnectorError::Auth(err.to_string()))?
        .ok_or_else(|| {
            ConnectorError::Auth("Google Workspace credentials missing from Keychain.".to_string())
        })?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ConnectorError::Auth(
            "Google Workspace credentials are empty.".to_string(),
        ));
    }

    if let Ok(mut record) = serde_json::from_str::<GoogleWorkspaceSecretRecord>(trimmed) {
        let needs_refresh = record
            .expires_at_ms
            .is_some_and(|exp| now_ms() + TOKEN_REFRESH_SKEW_MS >= exp);
        if needs_refresh {
            if let Some(refresh_tok) = record.refresh_token.as_deref() {
                let (resolved_id, resolved_secret) = resolve_google_oauth_client(
                    record.client_id.as_deref(),
                    record.client_secret.as_deref(),
                );
                let client_id = resolved_id.ok_or_else(|| {
                    ConnectorError::Auth(
                        "Missing Google OAuth Client ID for token refresh. Reconnect Google Workspace."
                            .to_string(),
                    )
                })?;
                let token_url = record.token_url.as_deref().unwrap_or(GOOGLE_TOKEN_URL);
                let refreshed = refresh_standard_oauth_token(
                    token_url,
                    &client_id,
                    resolved_secret.as_deref(),
                    refresh_tok,
                    ctx.allow_http_loopback,
                    cancel,
                )
                .await?;
                record.access_token = refreshed.access_token;
                if refreshed.refresh_token.is_some() {
                    record.refresh_token = refreshed.refresh_token;
                }
                record.expires_at_ms = refreshed.expires_at_ms;
                if let Ok(serialized) = serde_json::to_string(&record) {
                    let _ = ctx.secrets.set(&key, &serialized);
                }
            }
        }
        return Ok(record.access_token);
    }

    // Plain bearer token (e.g., imported from `gws` / `gcloud`)
    if trimmed.starts_with('{') {
        if let Ok(map) = serde_json::from_str::<serde_json::Map<String, Value>>(trimmed) {
            if let Some(tok) = map
                .get("token")
                .or_else(|| map.get("access_token"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Ok(tok.to_string());
            }
        }
    }

    Ok(trimmed.to_string())
}

async fn google_api_json(
    http: &reqwest::Client,
    method: Method,
    url: &str,
    access_token: &str,
    body: Option<Value>,
    cancel: CancellationToken,
) -> Result<Value, ConnectorError> {
    let mut req = http.request(method, url).bearer_auth(access_token);
    if let Some(payload) = body {
        req = req.json(&payload);
    }
    let resp = tokio::select! {
        biased;
        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
        res = req.send() => res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?,
    };
    let status = resp.status();
    if status.as_u16() == 401 {
        return Err(ConnectorError::Auth(
            "Google Workspace token expired or revoked (HTTP 401). Reconnect in Settings -> Integrations."
                .to_string(),
        ));
    }
    if status.as_u16() == 403 {
        let text = resp.text().await.unwrap_or_default();
        return Err(ConnectorError::Auth(safe_err(&format!(
            "Google Workspace permission denied (HTTP 403): {text}"
        ))));
    }
    let text = resp
        .text()
        .await
        .map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?;
    if !status.is_success() {
        return Err(ConnectorError::Protocol(safe_err(&format!(
            "Google API error (HTTP {status}): {text}"
        ))));
    }
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&text).map_err(|err| ConnectorError::Protocol(safe_err(&err.to_string())))
}

fn extract_gmail_header<'a>(headers: &'a [Value], name: &str) -> &'a str {
    headers
        .iter()
        .find(|h| {
            h.get("name")
                .and_then(|v| v.as_str())
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        })
        .and_then(|h| h.get("value"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn decode_gmail_body(payload: &Value) -> String {
    if let Some(data) = payload
        .get("body")
        .and_then(|b| b.get("data"))
        .and_then(|v| v.as_str())
    {
        if let Ok(bytes) = URL_SAFE_NO_PAD.decode(data.trim_end_matches('=')) {
            let text = String::from_utf8_lossy(&bytes).trim().to_string();
            if !text.is_empty() {
                return text;
            }
        }
    }
    if let Some(parts) = payload.get("parts").and_then(|v| v.as_array()) {
        for preferred in ["text/plain", "text/html"] {
            for part in parts {
                if part
                    .get("mimeType")
                    .and_then(|v| v.as_str())
                    .is_some_and(|m| m.eq_ignore_ascii_case(preferred))
                {
                    let decoded = decode_gmail_body(part);
                    if !decoded.is_empty() {
                        return decoded;
                    }
                }
            }
        }
        for part in parts {
            let decoded = decode_gmail_body(part);
            if !decoded.is_empty() {
                return decoded;
            }
        }
    }
    String::new()
}

fn url_encode_query(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

impl Connector for GoogleWorkspaceConnector {
    fn descriptor(&self) -> &ConnectorDescriptor {
        &self.descriptor
    }

    fn verify_account<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<VerifiedIdentity, ConnectorError>> {
        Box::pin(async move {
            let token = ensure_access_token(ctx, cancel.clone()).await?;
            let cfg = parse_account_config(ctx);
            let url = match cfg.api_base_override.as_deref() {
                Some(_) => format!(
                    "{}/v1/userinfo",
                    resolve_base(ctx, &cfg, DEFAULT_GOOGLE_USERINFO_URL)?
                ),
                None => DEFAULT_GOOGLE_USERINFO_URL.to_string(),
            };
            let info = google_api_json(&ctx.http, Method::GET, &url, &token, None, cancel).await?;
            let sub = info
                .get("sub")
                .and_then(|v| v.as_str())
                .unwrap_or("google-user")
                .to_string();
            let email = info
                .get("email")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            let name = info
                .get("name")
                .and_then(|v| v.as_str())
                .map(ToOwned::to_owned);
            let display_name = match (&name, &email) {
                (Some(n), Some(e)) => format!("{n} ({e})"),
                (None, Some(e)) => e.clone(),
                (Some(n), None) => n.clone(),
                (None, None) => "Google Workspace".to_string(),
            };
            Ok(VerifiedIdentity {
                external_id: sub,
                display_name,
                workspace_name: info
                    .get("hd")
                    .and_then(|v| v.as_str())
                    .map(ToOwned::to_owned),
                masked_hint: email.or_else(|| Some(mask_secret(&token))),
            })
        })
    }

    fn as_tools(&self) -> Option<&dyn ToolAdapter> {
        Some(self)
    }
}

impl ToolAdapter for GoogleWorkspaceConnector {
    fn list_tools<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        _cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<Vec<ConnectorToolSpec>, ConnectorError>> {
        Box::pin(async move {
            let cfg = parse_account_config(ctx);
            let mut specs = vec![
                (
                    "gmail_search",
                    "Search Gmail messages using standard Gmail query syntax (e.g. 'is:unread', 'from:alice').",
                    json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Gmail search query." },
                            "max_results": { "type": "integer", "minimum": 1, "maximum": 25 }
                        }
                    }),
                    true,
                ),
                (
                    "gmail_get_message",
                    "Read a specific Gmail message's headers and decoded plain-text body by message_id.",
                    json!({
                        "type": "object",
                        "properties": {
                            "message_id": { "type": "string", "description": "Gmail message ID." }
                        },
                        "required": ["message_id"]
                    }),
                    true,
                ),
                (
                    "calendar_list_events",
                    "List upcoming events from the user's primary Google Calendar.",
                    json!({
                        "type": "object",
                        "properties": {
                            "time_min": { "type": "string", "description": "Optional RFC3339 start timestamp." },
                            "time_max": { "type": "string", "description": "Optional RFC3339 end timestamp." },
                            "max_results": { "type": "integer", "minimum": 1, "maximum": 50 }
                        }
                    }),
                    true,
                ),
                (
                    "drive_search_files",
                    "Search files, Docs, and Sheets in Google Drive.",
                    json!({
                        "type": "object",
                        "properties": {
                            "query": { "type": "string", "description": "Name or text to search for." },
                            "page_size": { "type": "integer", "minimum": 1, "maximum": 30 }
                        }
                    }),
                    true,
                ),
                (
                    "drive_read_file",
                    "Read plain-text content from a Google Doc, Google Sheet (CSV), or text file in Drive by file_id.",
                    json!({
                        "type": "object",
                        "properties": {
                            "file_id": { "type": "string", "description": "Google Drive file ID." }
                        },
                        "required": ["file_id"]
                    }),
                    true,
                ),
                (
                    "tasks_list",
                    "List tasks from the user's default Google Tasks list.",
                    json!({
                        "type": "object",
                        "properties": {
                            "show_completed": { "type": "boolean" },
                            "max_results": { "type": "integer", "minimum": 1, "maximum": 50 }
                        }
                    }),
                    true,
                ),
            ];

            if !cfg.read_only {
                specs.push((
                    "gmail_create_draft",
                    "Create a Gmail draft reply or email (saves as draft only; never sends directly).",
                    json!({
                        "type": "object",
                        "properties": {
                            "to": { "type": "string", "description": "Recipient email address." },
                            "subject": { "type": "string", "description": "Email subject line." },
                            "body": { "type": "string", "description": "Plain-text email body." },
                            "thread_id": { "type": "string", "description": "Optional Gmail thread ID to attach the draft to." }
                        },
                        "required": ["to", "subject", "body"]
                    }),
                    false,
                ));
                specs.push((
                    "calendar_create_event",
                    "Create an event on the user's primary Google Calendar.",
                    json!({
                        "type": "object",
                        "properties": {
                            "summary": { "type": "string", "description": "Event title." },
                            "start_iso": { "type": "string", "description": "RFC3339 start time (e.g. 2026-05-01T15:00:00Z)." },
                            "end_iso": { "type": "string", "description": "RFC3339 end time." },
                            "description": { "type": "string", "description": "Optional event notes." }
                        },
                        "required": ["summary", "start_iso", "end_iso"]
                    }),
                    false,
                ));
                specs.push((
                    "tasks_create",
                    "Create a new task in the user's default Google Tasks list.",
                    json!({
                        "type": "object",
                        "properties": {
                            "title": { "type": "string", "description": "Task title." },
                            "notes": { "type": "string", "description": "Optional task notes." },
                            "due_iso": { "type": "string", "description": "Optional RFC3339 due date." }
                        },
                        "required": ["title"]
                    }),
                    false,
                ));
            }

            Ok(specs
                .into_iter()
                .map(|(name, desc, schema, read_only)| ConnectorToolSpec {
                    name: name.to_string(),
                    description: desc.to_string(),
                    fingerprint: compute_tool_fingerprint(name, desc, &schema),
                    input_schema: schema,
                    read_only,
                })
                .collect())
        })
    }

    fn call_tool<'a>(
        &'a self,
        ctx: &'a ConnectorContext,
        tool_name: &'a str,
        arguments: Value,
        cancel: CancellationToken,
    ) -> BoxFuture<'a, Result<ConnectorToolResult, ConnectorError>> {
        Box::pin(async move {
            let cfg = parse_account_config(ctx);
            if cfg.read_only
                && matches!(
                    tool_name,
                    "gmail_create_draft" | "calendar_create_event" | "tasks_create"
                )
            {
                return Err(ConnectorError::InvalidInput(
                    "Google Workspace account is configured in Read-Only mode.".to_string(),
                ));
            }

            let token = ensure_access_token(ctx, cancel.clone()).await?;
            match tool_name {
                "gmail_search" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_GMAIL_API_BASE)?;
                    let query = arguments
                        .get("query")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let max_results = arguments
                        .get("max_results")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(10)
                        .clamp(1, 25);
                    let mut url =
                        format!("{base}/gmail/v1/users/me/messages?maxResults={max_results}");
                    if !query.is_empty() {
                        url.push_str(&format!("&q={}", url_encode_query(query)));
                    }
                    let list =
                        google_api_json(&ctx.http, Method::GET, &url, &token, None, cancel.clone())
                            .await?;
                    let ids: Vec<String> = list
                        .get("messages")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|m| m.get("id").and_then(|v| v.as_str()))
                                .map(ToOwned::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    if ids.is_empty() {
                        return Ok(ConnectorToolResult {
                            text: "No Gmail messages matched that query.".to_string(),
                            is_error: false,
                        });
                    }
                    let mut lines = Vec::new();
                    for id in ids.into_iter().take(10) {
                        let meta_url = format!(
                            "{base}/gmail/v1/users/me/messages/{id}?format=metadata&metadataHeaders=Subject&metadataHeaders=From&metadataHeaders=Date"
                        );
                        if let Ok(msg) = google_api_json(
                            &ctx.http,
                            Method::GET,
                            &meta_url,
                            &token,
                            None,
                            cancel.clone(),
                        )
                        .await
                        {
                            let headers = msg
                                .get("payload")
                                .and_then(|p| p.get("headers"))
                                .and_then(|h| h.as_array())
                                .cloned()
                                .unwrap_or_default();
                            let subject = extract_gmail_header(&headers, "Subject");
                            let from = extract_gmail_header(&headers, "From");
                            let date = extract_gmail_header(&headers, "Date");
                            let snippet = msg.get("snippet").and_then(|v| v.as_str()).unwrap_or("");
                            lines.push(format!(
                                "- `{id}` | {subject} | From: {from} ({date})\n  {snippet}"
                            ));
                        }
                    }
                    Ok(ConnectorToolResult {
                        text: lines.join("\n"),
                        is_error: false,
                    })
                }
                "gmail_get_message" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_GMAIL_API_BASE)?;
                    let msg_id = arguments
                        .get("message_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput(
                                "Missing required 'message_id'.".to_string(),
                            )
                        })?;
                    let url = format!("{base}/gmail/v1/users/me/messages/{msg_id}?format=full");
                    let msg =
                        google_api_json(&ctx.http, Method::GET, &url, &token, None, cancel).await?;
                    let payload = msg.get("payload").cloned().unwrap_or(Value::Null);
                    let headers = payload
                        .get("headers")
                        .and_then(|h| h.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let subject = extract_gmail_header(&headers, "Subject");
                    let from = extract_gmail_header(&headers, "From");
                    let to = extract_gmail_header(&headers, "To");
                    let date = extract_gmail_header(&headers, "Date");
                    let body = decode_gmail_body(&payload);
                    let fallback = msg.get("snippet").and_then(|v| v.as_str()).unwrap_or("");
                    let content = if body.is_empty() { fallback } else { &body };
                    Ok(ConnectorToolResult {
                        text: format!(
                            "Subject: {subject}\nFrom: {from}\nTo: {to}\nDate: {date}\n\n{content}"
                        ),
                        is_error: false,
                    })
                }
                "gmail_create_draft" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_GMAIL_API_BASE)?;
                    let to = arguments
                        .get("to")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'to'.".to_string())
                        })?;
                    let subject = arguments
                        .get("subject")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'subject'.".to_string())
                        })?;
                    let body = arguments.get("body").and_then(|v| v.as_str()).unwrap_or("");
                    let safe_body = sanitize_outbound_text(body, std::slice::from_ref(&token));
                    let rfc2822 = format!(
                        "To: {to}\r\nSubject: {subject}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{safe_body}"
                    );
                    let raw = URL_SAFE_NO_PAD.encode(rfc2822.as_bytes());
                    let mut message_obj = json!({ "raw": raw });
                    if let Some(tid) = arguments
                        .get("thread_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        message_obj["threadId"] = json!(tid);
                    }
                    let url = format!("{base}/gmail/v1/users/me/drafts");
                    let res = google_api_json(
                        &ctx.http,
                        Method::POST,
                        &url,
                        &token,
                        Some(json!({ "message": message_obj })),
                        cancel,
                    )
                    .await?;
                    let draft_id = res.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
                    Ok(ConnectorToolResult {
                        text: format!("Saved Gmail draft `{draft_id}` to {to} (not sent)."),
                        is_error: false,
                    })
                }
                "calendar_list_events" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_CALENDAR_API_BASE)?;
                    let max_results = arguments
                        .get("max_results")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(15)
                        .clamp(1, 50);
                    let mut url = format!(
                        "{base}/calendar/v3/calendars/primary/events?singleEvents=true&orderBy=startTime&maxResults={max_results}"
                    );
                    if let Some(t) = arguments
                        .get("time_min")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        url.push_str(&format!("&timeMin={}", url_encode_query(t)));
                    }
                    if let Some(t) = arguments
                        .get("time_max")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        url.push_str(&format!("&timeMax={}", url_encode_query(t)));
                    }
                    let res =
                        google_api_json(&ctx.http, Method::GET, &url, &token, None, cancel).await?;
                    let items = res
                        .get("items")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let lines: Vec<String> = items
                        .iter()
                        .map(|ev| {
                            let id = ev.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                            let summary = ev
                                .get("summary")
                                .and_then(|v| v.as_str())
                                .unwrap_or("(No title)");
                            let start = ev
                                .get("start")
                                .and_then(|s| s.get("dateTime").or_else(|| s.get("date")))
                                .and_then(|v| v.as_str())
                                .unwrap_or("");
                            format!("- `{id}` {start} — {summary}")
                        })
                        .collect();
                    Ok(ConnectorToolResult {
                        text: if lines.is_empty() {
                            "No calendar events found.".to_string()
                        } else {
                            lines.join("\n")
                        },
                        is_error: false,
                    })
                }
                "calendar_create_event" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_CALENDAR_API_BASE)?;
                    let summary = arguments
                        .get("summary")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'summary'.".to_string())
                        })?;
                    let start_iso = arguments
                        .get("start_iso")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput(
                                "Missing required 'start_iso'.".to_string(),
                            )
                        })?;
                    let end_iso = arguments
                        .get("end_iso")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'end_iso'.".to_string())
                        })?;
                    let mut body = json!({
                        "summary": summary,
                        "start": { "dateTime": start_iso },
                        "end": { "dateTime": end_iso },
                    });
                    if let Some(desc) = arguments.get("description").and_then(|v| v.as_str()) {
                        body["description"] =
                            json!(sanitize_outbound_text(desc, std::slice::from_ref(&token)));
                    }
                    let url = format!("{base}/calendar/v3/calendars/primary/events");
                    let res =
                        google_api_json(&ctx.http, Method::POST, &url, &token, Some(body), cancel)
                            .await?;
                    let id = res.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
                    Ok(ConnectorToolResult {
                        text: format!("Created calendar event `{id}`: {summary} ({start_iso})."),
                        is_error: false,
                    })
                }
                "drive_search_files" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_DRIVE_API_BASE)?;
                    let page_size = arguments
                        .get("page_size")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(15)
                        .clamp(1, 30);
                    let raw_query = arguments
                        .get("query")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim();
                    let drive_q = if raw_query.is_empty() {
                        "trashed = false".to_string()
                    } else {
                        let escaped = raw_query.replace('\\', "\\\\").replace('\'', "\\'");
                        format!("trashed = false and name contains '{escaped}'")
                    };
                    let url = format!(
                        "{base}/drive/v3/files?pageSize={page_size}&fields=files(id,name,mimeType,modifiedTime)&q={}",
                        url_encode_query(&drive_q)
                    );
                    let res =
                        google_api_json(&ctx.http, Method::GET, &url, &token, None, cancel).await?;
                    let files = res
                        .get("files")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let lines: Vec<String> = files
                        .iter()
                        .map(|f| {
                            let id = f.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                            let name = f.get("name").and_then(|v| v.as_str()).unwrap_or("untitled");
                            let mime = f.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
                            format!("- `{id}` {name} ({mime})")
                        })
                        .collect();
                    Ok(ConnectorToolResult {
                        text: if lines.is_empty() {
                            "No Drive files matched.".to_string()
                        } else {
                            lines.join("\n")
                        },
                        is_error: false,
                    })
                }
                "drive_read_file" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_DRIVE_API_BASE)?;
                    let file_id = arguments
                        .get("file_id")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'file_id'.".to_string())
                        })?;
                    let meta_url =
                        format!("{base}/drive/v3/files/{file_id}?fields=id,name,mimeType");
                    let meta = google_api_json(
                        &ctx.http,
                        Method::GET,
                        &meta_url,
                        &token,
                        None,
                        cancel.clone(),
                    )
                    .await?;
                    let mime = meta.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
                    let content_url = match mime {
                        "application/vnd.google-apps.document" => {
                            format!("{base}/drive/v3/files/{file_id}/export?mimeType=text/plain")
                        }
                        "application/vnd.google-apps.spreadsheet" => {
                            format!("{base}/drive/v3/files/{file_id}/export?mimeType=text/csv")
                        }
                        "application/vnd.google-apps.presentation" => {
                            format!("{base}/drive/v3/files/{file_id}/export?mimeType=text/plain")
                        }
                        _ => format!("{base}/drive/v3/files/{file_id}?alt=media"),
                    };
                    let resp = tokio::select! {
                        biased;
                        () = cancel.cancelled() => return Err(ConnectorError::Cancelled),
                        res = ctx.http.get(&content_url).bearer_auth(&token).send() => {
                            res.map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?
                        }
                    };
                    if !resp.status().is_success() {
                        return Err(ConnectorError::Protocol(format!(
                            "Google Drive read failed (HTTP {}).",
                            resp.status()
                        )));
                    }
                    let bytes = resp
                        .bytes()
                        .await
                        .map_err(|err| ConnectorError::Http(safe_err(&err.to_string())))?;
                    let truncated = bytes.len() > MAX_DRIVE_EXPORT_BYTES;
                    let slice = &bytes[..bytes.len().min(MAX_DRIVE_EXPORT_BYTES)];
                    let mut text = String::from_utf8_lossy(slice).to_string();
                    if truncated {
                        text.push_str("\n...[truncated at 512 KB]");
                    }
                    Ok(ConnectorToolResult {
                        text,
                        is_error: false,
                    })
                }
                "tasks_list" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_TASKS_API_BASE)?;
                    let show_completed = arguments
                        .get("show_completed")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let max_results = arguments
                        .get("max_results")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(20)
                        .clamp(1, 50);
                    let url = format!(
                        "{base}/tasks/v1/lists/@default/tasks?showCompleted={show_completed}&maxResults={max_results}"
                    );
                    let res =
                        google_api_json(&ctx.http, Method::GET, &url, &token, None, cancel).await?;
                    let items = res
                        .get("items")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let lines: Vec<String> = items
                        .iter()
                        .map(|t| {
                            let id = t.get("id").and_then(|v| v.as_str()).unwrap_or("?");
                            let title = t.get("title").and_then(|v| v.as_str()).unwrap_or("");
                            let status = t
                                .get("status")
                                .and_then(|v| v.as_str())
                                .unwrap_or("needsAction");
                            let mark = if status == "completed" { "x" } else { " " };
                            format!("- [{mark}] `{id}` {title}")
                        })
                        .collect();
                    Ok(ConnectorToolResult {
                        text: if lines.is_empty() {
                            "No tasks found.".to_string()
                        } else {
                            lines.join("\n")
                        },
                        is_error: false,
                    })
                }
                "tasks_create" => {
                    let base = resolve_base(ctx, &cfg, DEFAULT_TASKS_API_BASE)?;
                    let title = arguments
                        .get("title")
                        .and_then(|v| v.as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| {
                            ConnectorError::InvalidInput("Missing required 'title'.".to_string())
                        })?;
                    let mut body = json!({ "title": title });
                    if let Some(notes) = arguments.get("notes").and_then(|v| v.as_str()) {
                        body["notes"] =
                            json!(sanitize_outbound_text(notes, std::slice::from_ref(&token)));
                    }
                    if let Some(due) = arguments.get("due_iso").and_then(|v| v.as_str()) {
                        body["due"] = json!(due);
                    }
                    let url = format!("{base}/tasks/v1/lists/@default/tasks");
                    let res =
                        google_api_json(&ctx.http, Method::POST, &url, &token, Some(body), cancel)
                            .await?;
                    let id = res.get("id").and_then(|v| v.as_str()).unwrap_or("unknown");
                    Ok(ConnectorToolResult {
                        text: format!("Created Google Task `{id}`: {title}"),
                        is_error: false,
                    })
                }
                _ => Err(ConnectorError::NotFound(format!(
                    "Unknown Google Workspace tool '{tool_name}'"
                ))),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_extensions::McpClient;
    use seri_providers::OAuthSessionManager;
    use seri_storage::models::CreateConnectorAccountInput;
    use seri_storage::secrets::{MemorySecretStore, SecretStore};
    use seri_storage::Database;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[tokio::test]
    async fn google_workspace_verifies_refreshes_expired_token_and_executes_tools() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://{addr}");
        let token_url = format!("{base_url}/token");

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let body = if first_line.contains("POST /token") {
                        json!({
                            "access_token": "ya29.fresh_unit_token",
                            "expires_in": 3600,
                            "token_type": "Bearer"
                        })
                        .to_string()
                    } else if first_line.contains("GET /v1/userinfo") {
                        json!({
                            "sub": "100200300",
                            "name": "Lionel",
                            "email": "lionel@example.com"
                        })
                        .to_string()
                    } else if first_line.contains("GET /gmail/v1/users/me/messages?") {
                        json!({ "messages": [{ "id": "m-1" }] }).to_string()
                    } else if first_line.contains("GET /gmail/v1/users/me/messages/m-1") {
                        json!({
                            "id": "m-1",
                            "snippet": "Release notes ready",
                            "payload": {
                                "headers": [
                                    { "name": "Subject", "value": "Seri v0.6.0" },
                                    { "name": "From", "value": "team@example.com" },
                                    { "name": "Date", "value": "Tue, 29 Dec 2026" }
                                ]
                            }
                        })
                        .to_string()
                    } else if first_line.contains("POST /gmail/v1/users/me/drafts") {
                        json!({ "id": "draft-99" }).to_string()
                    } else if first_line.contains("GET /calendar/v3/calendars/primary/events") {
                        json!({
                            "items": [{
                                "id": "ev-1",
                                "summary": "Release Sync",
                                "start": { "dateTime": "2026-12-30T14:00:00Z" }
                            }]
                        })
                        .to_string()
                    } else if first_line.contains("GET /drive/v3/files?") {
                        json!({
                            "files": [{
                                "id": "doc-1",
                                "name": "Architecture Spec",
                                "mimeType": "application/vnd.google-apps.document"
                            }]
                        })
                        .to_string()
                    } else if first_line.contains("GET /drive/v3/files/doc-1/export") {
                        let text = "Hello from Google Docs";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                            text.len()
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    } else if first_line.contains("GET /drive/v3/files/doc-1?fields=") {
                        json!({
                            "id": "doc-1",
                            "name": "Architecture Spec",
                            "mimeType": "application/vnd.google-apps.document"
                        })
                        .to_string()
                    } else {
                        "{}".to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let db = Database::open_in_memory().unwrap();
        let secrets = Arc::new(MemorySecretStore::new());
        let expired_secret = GoogleWorkspaceSecretRecord {
            access_token: "ya29.expired_tok".to_string(),
            refresh_token: Some("1//unit_refresh".to_string()),
            expires_at_ms: Some(1), // already expired -> triggers automatic refresh
            client_id: Some("unit-client.apps.googleusercontent.com".to_string()),
            client_secret: Some("unit-secret".to_string()),
            token_url: Some(token_url),
        };
        secrets
            .set(
                &SecretKey::connector_credential("gws-test").unwrap(),
                &serde_json::to_string(&expired_secret).unwrap(),
            )
            .unwrap();

        let account = db
            .create_connector_account(CreateConnectorAccountInput {
                id: Some("acc-gws".to_string()),
                connector_id: "google-workspace".to_string(),
                label: "Google Workspace".to_string(),
                auth_kind: "oauth-pkce".to_string(),
                secret_id: "gws-test".to_string(),
                masked_hint: None,
                external_identity_json: "{}".to_string(),
                config_json: json!({ "readOnly": false, "apiBaseOverride": base_url }).to_string(),
                enabled: true,
                status: "connected".to_string(),
            })
            .unwrap();

        let ctx = ConnectorContext {
            account,
            db,
            secrets: secrets.clone(),
            oauth: OAuthSessionManager::new(secrets.clone(), reqwest::Client::new()),
            mcp: McpClient::new(reqwest::Client::new()),
            http: reqwest::Client::new(),
            allow_http_loopback: true,
        };

        let conn = GoogleWorkspaceConnector::new();
        let id = conn
            .verify_account(&ctx, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(id.display_name, "Lionel (lionel@example.com)");

        // Verify refreshed token was persisted back to Keychain.
        let stored: GoogleWorkspaceSecretRecord = serde_json::from_str(
            &secrets
                .get(&SecretKey::connector_credential("gws-test").unwrap())
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(stored.access_token, "ya29.fresh_unit_token");

        let tools = conn
            .list_tools(&ctx, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(tools.len(), 9);

        let search = conn
            .call_tool(
                &ctx,
                "gmail_search",
                json!({ "query": "is:unread" }),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(search.text.contains("Seri v0.6.0"));

        let draft = conn
            .call_tool(
                &ctx,
                "gmail_create_draft",
                json!({ "to": "a@example.com", "subject": "Hi", "body": "Draft text" }),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(draft.text.contains("draft-99"));

        let cal = conn
            .call_tool(
                &ctx,
                "calendar_list_events",
                json!({}),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(cal.text.contains("Release Sync"));

        let doc = conn
            .call_tool(
                &ctx,
                "drive_read_file",
                json!({ "file_id": "doc-1" }),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(doc.text, "Hello from Google Docs");

        // Read-only mode blocks write tools and hides them from tool discovery.
        let mut ro_ctx = ctx.clone();
        ro_ctx.account.config_json =
            json!({ "readOnly": true, "apiBaseOverride": base_url }).to_string();
        let ro_tools = conn
            .list_tools(&ro_ctx, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(ro_tools.len(), 6);
        assert!(conn
            .call_tool(
                &ro_ctx,
                "gmail_create_draft",
                json!({ "to": "a@example.com", "subject": "Hi", "body": "Nope" }),
                CancellationToken::new(),
            )
            .await
            .is_err());

        server.abort();
    }
}
