//! MCP Apps sandbox host protocol (`seri-mcp-app://`), dynamic CSP compiler,
//! SQLite/ArtifactStore view persistence, and safe host actions.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_extensions::{McpUiCsp, McpUiResource};
use seri_storage::error::StorageError;
use seri_storage::models::{McpAppViewRecord, UpsertMcpAppViewInput};
use specta_typescript::Number;
use tauri::http::{header, Response, StatusCode};
use url::Url;

use crate::state::AppState;

pub const MCP_APP_VIEW_EVENT: &str = "seri:mcp-app-view";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpAppViewSummary {
    pub id: String,
    pub session_id: String,
    pub project_id: String,
    pub tool_call_id: String,
    pub source_kind: String,
    pub server_key: String,
    pub connector_id: Option<String>,
    pub account_id: Option<String>,
    pub tool_name: String,
    pub resource_uri: String,
    pub title: String,
    pub frame_url: String,
    pub input_json: String,
    pub result_json: String,
    pub prefers_border: bool,
    pub is_error: bool,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

pub fn mcp_app_frame_url(view_id: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        format!("http://seri-mcp-app.localhost/{view_id}/index.html")
    }
    #[cfg(not(target_os = "windows"))]
    {
        format!("seri-mcp-app://localhost/{view_id}/index.html")
    }
}

pub fn view_record_to_summary(record: McpAppViewRecord) -> McpAppViewSummary {
    let frame_url = mcp_app_frame_url(&record.id);
    McpAppViewSummary {
        id: record.id,
        session_id: record.session_id,
        project_id: record.project_id,
        tool_call_id: record.tool_call_id,
        source_kind: record.source_kind,
        server_key: record.server_key,
        connector_id: record.connector_id,
        account_id: record.account_id,
        tool_name: record.tool_name,
        resource_uri: record.resource_uri,
        title: record.title,
        frame_url,
        input_json: record.input_json,
        result_json: record.result_json,
        prefers_border: record.prefers_border,
        is_error: record.is_error,
        created_at_ms: record.created_at_ms,
    }
}

pub fn parse_mcp_app_uri(uri: &str) -> Option<&str> {
    let without_fragment = uri.split('#').next()?;
    let without_query = without_fragment.split('?').next()?;

    let remainder = without_query
        .strip_prefix("seri-mcp-app://")
        .map(|rest| rest.strip_prefix("localhost/").unwrap_or(rest))
        .or_else(|| without_query.strip_prefix("http://seri-mcp-app.localhost/"))
        .or_else(|| without_query.strip_prefix("https://seri-mcp-app.localhost/"))?;

    let view_id = remainder.split('/').next()?;
    if view_id.is_empty()
        || view_id.len() > 128
        || !view_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    Some(view_id)
}

fn is_non_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || v4.is_multicast()
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

/// Validates and normalizes a single MCP App CSP origin entry.
///
/// Only `https://` public origins (no wildcards, no credentials, no private/loopback IPs,
/// no control/delimiter chars) are accepted so third-party apps cannot widen CSP or SSRF local services.
pub fn sanitize_csp_origin(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 256
        || trimmed.contains('*')
        || trimmed.contains(';')
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return None;
    }
    if let Ok(ip) = host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
    {
        if is_non_public_ip(ip) {
            return None;
        }
    }
    match parsed.port() {
        Some(port) => Some(format!("https://{host}:{port}")),
        None => Some(format!("https://{host}")),
    }
}

fn sanitize_domain_list(domains: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in domains {
        if let Some(origin) = sanitize_csp_origin(raw) {
            if !out.contains(&origin) {
                out.push(origin);
            }
        }
    }
    out
}

/// Compiles a strict default-deny HTTP `Content-Security-Policy` header from an MCP App's
/// declarative `_meta.ui.csp` metadata.
pub fn build_mcp_app_csp_header(csp: &McpUiCsp) -> String {
    let resources = sanitize_domain_list(&csp.resource_domains);
    let connects = sanitize_domain_list(&csp.connect_domains);
    let frames = sanitize_domain_list(&csp.frame_domains);
    let base_uris = sanitize_domain_list(&csp.base_uri_domains);

    let join_with = |base: &str, extra: &[String]| -> String {
        if extra.is_empty() {
            base.to_string()
        } else if base.is_empty() {
            extra.join(" ")
        } else {
            format!("{base} {}", extra.join(" "))
        }
    };

    let script_src = join_with("'unsafe-inline'", &resources);
    let style_src = join_with("'unsafe-inline'", &resources);
    let img_src = join_with("data: blob:", &resources);
    let font_src = join_with("data:", &resources);
    let media_src = join_with("data: blob:", &resources);
    let connect_src = if connects.is_empty() {
        "'none'".to_string()
    } else {
        connects.join(" ")
    };
    let frame_src = if frames.is_empty() {
        "'none'".to_string()
    } else {
        frames.join(" ")
    };
    let base_uri = if base_uris.is_empty() {
        "'none'".to_string()
    } else {
        base_uris.join(" ")
    };

    format!(
        "default-src 'none'; script-src {script_src}; style-src {style_src}; img-src {img_src}; font-src {font_src}; media-src {media_src}; connect-src {connect_src}; frame-src {frame_src}; base-uri {base_uri}; object-src 'none'; form-action 'none'; frame-ancestors http://localhost:1420 http://127.0.0.1:1420 http://tauri.localhost https://tauri.localhost tauri://localhost"
    )
}

pub struct RecordMcpAppViewParams {
    pub session_id: String,
    pub project_id: String,
    pub tool_call_id: String,
    pub source_kind: String,
    pub server_key: String,
    pub connector_id: Option<String>,
    pub account_id: Option<String>,
    pub tool_name: String,
    pub title: String,
    pub input_arguments: Value,
    pub content: Value,
    pub structured_content: Option<Value>,
    pub result_meta: Option<Value>,
    pub is_error: bool,
    pub resource: McpUiResource,
}

/// Persists an MCP App HTML bundle into `ArtifactStore`, upserts its view record in SQLite,
/// and broadcasts `seri:mcp-app-view` so the active chat renders the sandboxed widget live.
pub fn record_mcp_app_view(
    state: &AppState,
    params: RecordMcpAppViewParams,
) -> Result<McpAppViewSummary, String> {
    let artifact = state
        .artifacts
        .store_bytes(
            &state.db,
            &params.session_id,
            "text/html",
            params.resource.html.as_bytes(),
        )
        .map_err(|err| format!("failed to store MCP App HTML artifact: {err}"))?;

    let input_json = serde_json::to_string(&params.input_arguments).unwrap_or_else(|_| "{}".into());
    let mut result_obj = serde_json::Map::new();
    result_obj.insert("content".to_string(), params.content);
    result_obj.insert("isError".to_string(), json!(params.is_error));
    if let Some(sc) = params.structured_content {
        result_obj.insert("structuredContent".to_string(), sc);
    }
    if let Some(meta) = params.result_meta {
        result_obj.insert("_meta".to_string(), meta);
    }
    let result_json = serde_json::to_string(&Value::Object(result_obj))
        .unwrap_or_else(|_| "{\"content\":[]}".into());
    let csp_json = serde_json::to_string(&params.resource.meta.csp).unwrap_or_else(|_| "{}".into());
    let permissions_json =
        serde_json::to_string(&params.resource.meta.permissions).unwrap_or_else(|_| "{}".into());

    let record = state
        .db
        .upsert_mcp_app_view(UpsertMcpAppViewInput {
            id: None,
            session_id: params.session_id,
            project_id: params.project_id,
            tool_call_id: params.tool_call_id,
            source_kind: params.source_kind,
            server_key: params.server_key,
            connector_id: params.connector_id,
            account_id: params.account_id,
            tool_name: params.tool_name,
            resource_uri: params.resource.uri,
            title: params.title,
            html_sha256: artifact.sha256,
            input_json,
            result_json,
            csp_json,
            permissions_json,
            prefers_border: params.resource.meta.prefers_border.unwrap_or(true),
            is_error: params.is_error,
        })
        .map_err(|err| format!("failed to persist MCP App view: {err}"))?;

    let summary = view_record_to_summary(record);
    state.emit_ui_event(MCP_APP_VIEW_EVENT, &summary);
    Ok(summary)
}

pub fn list_session_mcp_app_views_impl(
    state: &AppState,
    session_id: &str,
) -> Result<Vec<McpAppViewSummary>, String> {
    let rows = state
        .db
        .list_mcp_app_views_for_session(session_id)
        .map_err(|err| err.to_string())?;
    Ok(rows.into_iter().map(view_record_to_summary).collect())
}

/// Validates and opens an external URL requested by a sandboxed MCP App via `ui/open-link`.
/// Only public `https://` URLs are permitted.
pub fn validate_mcp_app_external_url(raw_url: &str) -> Result<String, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("URL must be non-empty and under 2048 characters.".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|err| format!("Invalid URL: {err}"))?;
    if parsed.scheme() != "https" {
        return Err("MCP Apps may only open external https:// links.".to_string());
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("URLs with embedded credentials are not allowed.".to_string());
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "URL must include a host.".to_string())?
        .to_ascii_lowercase();
    if host == "localhost" || host.ends_with(".localhost") || host.ends_with(".local") {
        return Err("MCP Apps cannot open local or loopback URLs.".to_string());
    }
    if let Ok(ip) = host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
    {
        if is_non_public_ip(ip) {
            return Err("MCP Apps cannot open private or loopback IP addresses.".to_string());
        }
    }
    Ok(parsed.to_string())
}

pub fn open_mcp_app_link_impl(app: &tauri::AppHandle, url: &str) -> Result<String, String> {
    use tauri_plugin_opener::OpenerExt;
    let validated = validate_mcp_app_external_url(url)?;
    if std::env::var_os("SERI_DISABLE_BROWSER_OPEN").is_none() {
        app.opener()
            .open_url(&validated, None::<&str>)
            .map_err(|err| format!("Failed to open link: {err}"))?;
    }
    Ok(validated)
}

pub fn handle_mcp_app_request(state: &AppState, uri: &str) -> Response<Vec<u8>> {
    let Some(view_id) = parse_mcp_app_uri(uri) else {
        return mcp_app_error_response(StatusCode::BAD_REQUEST, "invalid MCP App URI");
    };

    let view = match state.db.get_mcp_app_view(view_id) {
        Ok(Some(v)) => v,
        Ok(None) => return mcp_app_error_response(StatusCode::NOT_FOUND, "MCP App view not found"),
        Err(_) => {
            return mcp_app_error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to load MCP App view",
            )
        }
    };

    let bytes = match state
        .artifacts
        .read_artifact(&state.db, &view.session_id, &view.html_sha256)
    {
        Ok((_mime, bytes)) => bytes,
        Err(StorageError::NotFound(_)) => {
            return mcp_app_error_response(StatusCode::NOT_FOUND, "MCP App HTML artifact not found")
        }
        Err(_) => {
            return mcp_app_error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to read MCP App HTML artifact",
            )
        }
    };

    let csp: McpUiCsp = serde_json::from_str(&view.csp_json).unwrap_or_default();
    let csp_header = build_mcp_app_csp_header(&csp);

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header("referrer-policy", "no-referrer")
        .header("content-security-policy", csp_header)
        .header(header::CACHE_CONTROL, "no-store")
        .body(bytes)
        .unwrap_or_else(|_| {
            mcp_app_error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "failed to build MCP App response",
            )
        })
}

pub fn mcp_app_error_response(status: StatusCode, body: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(body.as_bytes().to_vec())
        .expect("static MCP App error response builds")
}

#[cfg(test)]
mod tests {
    use super::*;
    use seri_extensions::{McpUiPermissions, McpUiResourceMeta};

    #[test]
    fn build_mcp_app_csp_header_enforces_default_deny_and_filters_unsafe_origins() {
        let csp = McpUiCsp {
            connect_domains: vec![
                "https://api.amplitude.com/v2".to_string(),
                "http://127.0.0.1:8080".to_string(),
                "https://localhost:3000".to_string(),
                "https://*.evil.example".to_string(),
                "https://ok.example; script-src *".to_string(),
            ],
            resource_domains: vec![
                "https://img.clerk.com".to_string(),
                "javascript:alert(1)".to_string(),
                "https://169.254.169.254".to_string(),
            ],
            frame_domains: vec![],
            base_uri_domains: vec![],
        };
        let header = build_mcp_app_csp_header(&csp);
        assert!(header.contains("default-src 'none'"));
        assert!(header.contains("connect-src https://api.amplitude.com;"));
        assert!(header.contains("script-src 'unsafe-inline' https://img.clerk.com;"));
        assert!(header.contains("img-src data: blob: https://img.clerk.com;"));
        assert!(header.contains("frame-src 'none';"));
        assert!(header.contains("object-src 'none';"));
        assert!(!header.contains("127.0.0.1:8080"));
        assert!(!header.contains("169.254.169.254"));
        assert!(!header.contains("javascript:"));
        assert!(!header.contains("evil.example"));
    }

    #[test]
    fn validate_mcp_app_external_url_allows_public_https_only() {
        assert!(validate_mcp_app_external_url("https://clerk.com/docs").is_ok());
        assert!(validate_mcp_app_external_url("http://clerk.com/docs").is_err());
        assert!(validate_mcp_app_external_url("javascript:alert(1)").is_err());
        assert!(validate_mcp_app_external_url("file:///C:/Windows/System32/cmd.exe").is_err());
        assert!(validate_mcp_app_external_url("https://127.0.0.1/admin").is_err());
        assert!(validate_mcp_app_external_url("https://localhost/admin").is_err());
    }

    #[test]
    fn parse_mcp_app_uri_accepts_windows_and_unix_schemes_and_rejects_traversal() {
        assert_eq!(
            parse_mcp_app_uri("http://seri-mcp-app.localhost/view-123_abc/index.html?x=1"),
            Some("view-123_abc")
        );
        assert_eq!(
            parse_mcp_app_uri("seri-mcp-app://localhost/view-123/index.html"),
            Some("view-123")
        );
        assert_eq!(
            parse_mcp_app_uri("seri-mcp-app://localhost/../etc/passwd"),
            None
        );
        assert_eq!(parse_mcp_app_uri("https://evil.example/view-123"), None);
    }

    #[test]
    fn record_and_serve_mcp_app_view_roundtrips_with_csp_header() {
        let dir = tempfile::TempDir::new().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            std::sync::Arc::new(seri_storage::secrets::MemorySecretStore::new()),
        )
        .unwrap();
        let session = state
            .db
            .create_session(seri_storage::models::CreateSessionInput {
                project_id: "general".to_string(),
                title: Some("MCP App Test".to_string()),
            })
            .unwrap();

        let summary = record_mcp_app_view(
            &state,
            RecordMcpAppViewParams {
                session_id: session.id.clone(),
                project_id: "general".to_string(),
                tool_call_id: "call-ui-1".to_string(),
                source_kind: "connector".to_string(),
                server_key: "conn_clerk".to_string(),
                connector_id: Some("clerk".to_string()),
                account_id: Some("acct-1".to_string()),
                tool_name: "get_user_activity".to_string(),
                title: "Clerk · get_user_activity".to_string(),
                input_arguments: json!({ "days": 30 }),
                content: json!([{ "type": "text", "text": "30-day metrics" }]),
                structured_content: Some(json!({ "activeUsers": 42 })),
                result_meta: None,
                is_error: false,
                resource: McpUiResource {
                    uri: "ui://clerk/metrics-v1.html".to_string(),
                    mime_type: seri_extensions::MCP_APP_MIME_TYPE.to_string(),
                    html: "<!doctype html><html><body>Clerk Metrics</body></html>".to_string(),
                    meta: McpUiResourceMeta {
                        csp: McpUiCsp {
                            resource_domains: vec!["https://img.clerk.com".to_string()],
                            ..Default::default()
                        },
                        permissions: McpUiPermissions::default(),
                        domain: None,
                        prefers_border: Some(true),
                    },
                },
            },
        )
        .unwrap();

        let resp = handle_mcp_app_request(&state, &summary.frame_url);
        assert_eq!(resp.status(), StatusCode::OK);
        let csp = resp
            .headers()
            .get("content-security-policy")
            .unwrap()
            .to_str()
            .unwrap();
        assert!(csp.contains("https://img.clerk.com"));
        assert!(csp.contains("connect-src 'none'"));
        let body = String::from_utf8(resp.into_body()).unwrap();
        assert!(body.contains("Clerk Metrics"));
    }
}
