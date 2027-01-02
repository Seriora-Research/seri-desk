use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, State as AxumState};
use axum::http::{header, HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::any;
use axum::Router;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use specta_typescript::Number;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message as TungWsMessage;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::auth::constant_time_eq;
use crate::config::{detect_primary_lan_ipv4, RemoteBindMode};
use crate::error::RemoteError;

pub const DEFAULT_PREVIEW_TTL_SECS: u64 = 60 * 60;
pub const MAX_PREVIEW_TTL_SECS: u64 = 6 * 60 * 60;
const MAX_PREVIEW_BODY_BYTES: usize = 16 * 1024 * 1024;
const PREVIEW_AUTH_PATH: &str = "/_seri_auth";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreatePreviewTunnelInput {
    pub target_port: u16,
    #[serde(default)]
    pub target_host: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub ttl_seconds: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTunnelView {
    pub id: String,
    #[serde(default)]
    pub session_id: Option<String>,
    pub target_port: u16,
    pub listen_port: u16,
    #[serde(default)]
    pub label: Option<String>,
    /// Dedicated isolated-origin URLs (`http://<host>:<listen_port>/_seri_auth?ticket=...`).
    pub preview_urls: Vec<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
    #[specta(type = Number)]
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WebAuthnStatusView {
    pub eligible: bool,
    #[serde(default)]
    pub rp_id: Option<String>,
    pub reason: String,
}

/// Evaluates whether a configured `public_base_url` satisfies browser WebAuthn Secure Context rules:
/// MUST be `https://` AND MUST use a valid DNS hostname (browsers forbid IP addresses as `rpId`).
pub fn evaluate_webauthn_eligibility(public_base_url: Option<&str>) -> WebAuthnStatusView {
    let Some(raw) = public_base_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return WebAuthnStatusView {
            eligible: false,
            rp_id: None,
            reason: "WebAuthn biometric approval requires an HTTPS domain (for example Tailscale Serve *.ts.net).".to_string(),
        };
    };

    let Ok(parsed) = Url::parse(raw) else {
        return WebAuthnStatusView {
            eligible: false,
            rp_id: None,
            reason: "Invalid public base URL.".to_string(),
        };
    };

    if parsed.scheme() != "https" {
        return WebAuthnStatusView {
            eligible: false,
            rp_id: None,
            reason: "WebAuthn requires HTTPS; plain HTTP LAN URLs are unsupported by browsers."
                .to_string(),
        };
    }

    let Some(host) = parsed.host_str() else {
        return WebAuthnStatusView {
            eligible: false,
            rp_id: None,
            reason: "Public base URL is missing a domain hostname.".to_string(),
        };
    };

    let unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    if unbracketed.parse::<IpAddr>().is_ok() {
        return WebAuthnStatusView {
            eligible: false,
            rp_id: None,
            reason:
                "Browsers forbid IP addresses as WebAuthn rpId; use a hostname such as *.ts.net."
                    .to_string(),
        };
    }

    WebAuthnStatusView {
        eligible: true,
        rp_id: Some(host.to_ascii_lowercase()),
        reason: format!("Biometric WebAuthn enabled for {host}."),
    }
}

/// Strictly validates that a preview tunnel target is loopback-only (`127.0.0.1`, `::1`, or `localhost`)
/// and uses a non-privileged port (`1024..=65535`). Hard-blocks LAN IPs and cloud IMDS (`169.254.169.254`).
pub fn validate_loopback_preview_target(
    target_host: Option<&str>,
    target_port: u16,
) -> Result<SocketAddr, RemoteError> {
    if target_port < 1024 {
        return Err(RemoteError::Forbidden(
            "Preview tunnels only allow non-privileged loopback ports (1024-65535).".to_string(),
        ));
    }

    let raw_host = target_host
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("127.0.0.1");

    if raw_host.eq_ignore_ascii_case("localhost") {
        return Ok(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            target_port,
        ));
    }

    let unbracketed = raw_host.trim_start_matches('[').trim_end_matches(']');
    let parsed_ip = unbracketed.parse::<IpAddr>().map_err(|_| {
        RemoteError::Forbidden(format!(
            "Preview tunnel target '{raw_host}' must be a loopback address (127.0.0.1, ::1, or localhost)."
        ))
    })?;

    if !parsed_ip.is_loopback() {
        return Err(RemoteError::Forbidden(format!(
            "Refusing non-loopback preview tunnel target '{raw_host}' (SSRF/IMDS containment)."
        )));
    }

    Ok(SocketAddr::new(parsed_ip, target_port))
}

fn generate_hex_secret() -> Result<String, RemoteError> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|err| RemoteError::Protocol(format!("CSPRNG: {err}")))?;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

struct TunnelRuntimeState {
    id: String,
    target_addr: SocketAddr,
    cookie_name: String,
    session_cookie_value: String,
    /// Single-use auth ticket consumed at `/_seri_auth?ticket=...`.
    pending_ticket: Mutex<Option<String>>,
    expires_at_ms: i64,
    http_client: reqwest::Client,
}

impl TunnelRuntimeState {
    fn is_expired(&self) -> bool {
        now_ms() >= self.expires_at_ms
    }

    fn is_authorized(&self, headers: &HeaderMap) -> bool {
        if self.is_expired() {
            return false;
        }
        if let Some(raw_cookie) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
            for part in raw_cookie.split(';') {
                if let Some((k, v)) = part.split_once('=') {
                    if k.trim() == self.cookie_name
                        && constant_time_eq(
                            v.trim().as_bytes(),
                            self.session_cookie_value.as_bytes(),
                        )
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
}

struct ActivePreviewTunnel {
    view: PreviewTunnelView,
    cancel: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

/// Manages ephemeral isolated-origin Preview Tunnels.
/// Every tunnel listens on its OWN dedicated ephemeral TCP port (`:0`), strictly isolated
/// from the Seri Companion Host port (`47892`) so previewed JS can never read Seri `localStorage`
/// or call Seri `/api/*` endpoints.
#[derive(Default)]
pub struct PreviewTunnelManager {
    tunnels: tokio::sync::Mutex<HashMap<String, ActivePreviewTunnel>>,
}

impl PreviewTunnelManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn create_tunnel(
        &self,
        input: CreatePreviewTunnelInput,
        bind_mode: RemoteBindMode,
    ) -> Result<PreviewTunnelView, RemoteError> {
        let target_addr =
            validate_loopback_preview_target(input.target_host.as_deref(), input.target_port)?;
        let ttl_secs = u64::from(input.ttl_seconds.unwrap_or(DEFAULT_PREVIEW_TTL_SECS as u32))
            .clamp(60, MAX_PREVIEW_TTL_SECS);

        let id = Uuid::new_v4().to_string();
        let short_id = &id[..8];
        let ticket = generate_hex_secret()?;
        let session_cookie_value = generate_hex_secret()?;
        let cookie_name = format!("seri_preview_{short_id}");

        let bind_ip = bind_mode.bind_ip();
        let listener = TcpListener::bind(format!("{bind_ip}:0"))
            .await
            .map_err(|err| {
                RemoteError::Bind(format!("Failed binding preview tunnel port: {err}"))
            })?;
        let listen_port = listener
            .local_addr()
            .map_err(|err| RemoteError::Bind(err.to_string()))?
            .port();

        let created_at_ms = now_ms();
        let expires_at_ms = created_at_ms.saturating_add((ttl_secs * 1_000) as i64);

        let http_client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| RemoteError::Protocol(err.to_string()))?;

        let runtime = Arc::new(TunnelRuntimeState {
            id: id.clone(),
            target_addr,
            cookie_name,
            session_cookie_value,
            pending_ticket: Mutex::new(Some(ticket.clone())),
            expires_at_ms,
            http_client,
        });

        let router = Router::new()
            .fallback(any(handle_preview_request))
            .with_state(Arc::clone(&runtime));

        let cancel = CancellationToken::new();
        let cancel_for_serve = cancel.clone();
        let task = tokio::spawn(async move {
            let server = axum::serve(listener, router).with_graceful_shutdown(async move {
                cancel_for_serve.cancelled().await;
            });
            let _ = server.await;
        });

        let mut preview_urls = Vec::new();
        if bind_mode == RemoteBindMode::Lan {
            if let Some(lan_ip) = detect_primary_lan_ipv4() {
                preview_urls.push(format!(
                    "http://{lan_ip}:{listen_port}{PREVIEW_AUTH_PATH}?ticket={ticket}"
                ));
            }
        }
        preview_urls.push(format!(
            "http://127.0.0.1:{listen_port}{PREVIEW_AUTH_PATH}?ticket={ticket}"
        ));

        let view = PreviewTunnelView {
            id: id.clone(),
            session_id: input.session_id.filter(|s| !s.trim().is_empty()),
            target_port: input.target_port,
            listen_port,
            label: input
                .label
                .map(|l| l.trim().chars().take(64).collect::<String>())
                .filter(|l| !l.is_empty()),
            preview_urls,
            created_at_ms,
            expires_at_ms,
        };

        let mut guard = self.tunnels.lock().await;
        guard.insert(
            id,
            ActivePreviewTunnel {
                view: view.clone(),
                cancel,
                task,
            },
        );
        Ok(view)
    }

    pub async fn list_active(&self) -> Vec<PreviewTunnelView> {
        let mut guard = self.tunnels.lock().await;
        let now = now_ms();
        let expired_ids: Vec<String> = guard
            .iter()
            .filter(|(_, entry)| entry.view.expires_at_ms <= now)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired_ids {
            if let Some(entry) = guard.remove(&id) {
                entry.cancel.cancel();
                entry.task.abort();
            }
        }
        let mut list: Vec<PreviewTunnelView> = guard.values().map(|e| e.view.clone()).collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
        list
    }

    pub async fn revoke(&self, tunnel_id: &str) -> bool {
        let mut guard = self.tunnels.lock().await;
        if let Some(entry) = guard.remove(tunnel_id.trim()) {
            entry.cancel.cancel();
            entry.task.abort();
            return true;
        }
        false
    }

    pub async fn shutdown_all(&self) {
        let mut guard = self.tunnels.lock().await;
        for (_, entry) in guard.drain() {
            entry.cancel.cancel();
            entry.task.abort();
        }
    }
}

fn extract_ticket_param(uri: &Uri) -> Option<String> {
    let parsed = Url::parse(&format!("http://localhost{uri}")).ok()?;
    parsed
        .query_pairs()
        .find(|(k, _)| k == "ticket")
        .map(|(_, v)| v.into_owned())
}

async fn handle_preview_request(
    AxumState(state): AxumState<Arc<TunnelRuntimeState>>,
    req: Request<Body>,
) -> Response {
    if state.is_expired() {
        return (StatusCode::GONE, "Preview tunnel expired.").into_response();
    }

    let uri: Uri = req.uri().clone();
    if uri.path() == PREVIEW_AUTH_PATH {
        let provided = extract_ticket_param(&uri).unwrap_or_default();
        let accepted = {
            let mut guard = match state.pending_ticket.lock() {
                Ok(g) => g,
                Err(_) => return StatusCode::INTERNAL_SERVER_ERROR.into_response(),
            };
            match guard.as_ref() {
                Some(expected)
                    if !provided.is_empty()
                        && constant_time_eq(expected.as_bytes(), provided.as_bytes()) =>
                {
                    // Single-use ticket consumed; browser receives an isolated tunnel-only cookie.
                    *guard = None;
                    true
                }
                _ => false,
            }
        };

        if !accepted {
            return (
                StatusCode::UNAUTHORIZED,
                "Invalid or already used preview ticket.",
            )
                .into_response();
        }

        let cookie = format!(
            "{}={}; HttpOnly; SameSite=Lax; Path=/",
            state.cookie_name, state.session_cookie_value
        );
        let mut resp = Redirect::temporary("/").into_response();
        if let Ok(val) = HeaderValue::from_str(&cookie) {
            resp.headers_mut().insert(header::SET_COOKIE, val);
        }
        return resp;
    }

    if !state.is_authorized(req.headers()) {
        return (
            StatusCode::UNAUTHORIZED,
            "Preview tunnel authorization required. Open the preview link from Seri.",
        )
            .into_response();
    }

    let is_ws_upgrade = req
        .headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));

    if is_ws_upgrade {
        let (mut parts, body) = req.into_parts();
        if let Ok(ws_upgrade) = WebSocketUpgrade::from_request_parts(&mut parts, &state).await {
            let path_and_query = uri
                .path_and_query()
                .map(|pq| pq.as_str().to_string())
                .unwrap_or_else(|| "/".to_string());
            let target_ws_url = format!("ws://{}{}", state.target_addr, path_and_query);
            return ws_upgrade.on_upgrade(move |socket| proxy_websocket(socket, target_ws_url));
        }
        let rebuilt = Request::from_parts(parts, body);
        return proxy_http_request(&state, rebuilt).await;
    }

    proxy_http_request(&state, req).await
}

async fn proxy_http_request(state: &TunnelRuntimeState, req: Request<Body>) -> Response {
    let method = req.method().clone();
    let path_and_query = req
        .uri()
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let target_url = format!("http://{}{}", state.target_addr, path_and_query);

    let reqwest_method = match Method::from_bytes(method.as_str().as_bytes()) {
        Ok(m) => match reqwest::Method::from_bytes(m.as_str().as_bytes()) {
            Ok(rm) => rm,
            Err(_) => return StatusCode::BAD_REQUEST.into_response(),
        },
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };

    let (parts, body) = req.into_parts();
    let body_bytes = match axum::body::to_bytes(body, MAX_PREVIEW_BODY_BYTES).await {
        Ok(b) => b,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };

    let mut builder = state.http_client.request(reqwest_method, &target_url);
    for (name, value) in &parts.headers {
        let lower = name.as_str().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "connection" | "transfer-encoding" | "content-length" | "cookie"
        ) {
            continue;
        }
        if let Ok(val_str) = value.to_str() {
            builder = builder.header(name.as_str(), val_str);
        }
    }
    if !body_bytes.is_empty() {
        builder = builder.body(body_bytes);
    }

    let upstream = match builder.send().await {
        Ok(r) => r,
        Err(err) => {
            return (
                StatusCode::BAD_GATEWAY,
                format!(
                    "Local dev server on {} unreachable: {err}",
                    state.target_addr
                ),
            )
                .into_response();
        }
    };

    let status =
        StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let upstream_headers = upstream.headers().clone();
    let resp_bytes = match upstream.bytes().await {
        Ok(b) => b,
        Err(_) => return StatusCode::BAD_GATEWAY.into_response(),
    };

    let mut response = Response::builder().status(status);
    for (name, value) in &upstream_headers {
        let lower = name.as_str().to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "connection" | "transfer-encoding" | "content-length"
        ) {
            continue;
        }
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(name.as_str().as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) {
            response = response.header(hn, hv);
        }
    }
    // Tag isolated preview responses without leaking Seri tokens.
    response = response.header("x-seri-preview-tunnel", &state.id);

    response
        .body(Body::from(resp_bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn proxy_websocket(client_ws: WebSocket, target_ws_url: String) {
    let Ok((upstream_ws, _)) = tokio_tungstenite::connect_async(&target_ws_url).await else {
        return;
    };

    let (mut client_tx, mut client_rx) = client_ws.split();
    let (mut up_tx, mut up_rx) = upstream_ws.split();

    let c_to_u = async {
        while let Some(Ok(msg)) = client_rx.next().await {
            let mapped = match msg {
                AxumWsMessage::Text(t) => TungWsMessage::Text(t.to_string().into()),
                AxumWsMessage::Binary(b) => TungWsMessage::Binary(b),
                AxumWsMessage::Ping(p) => TungWsMessage::Ping(p),
                AxumWsMessage::Pong(p) => TungWsMessage::Pong(p),
                AxumWsMessage::Close(_) => break,
            };
            if up_tx.send(mapped).await.is_err() {
                break;
            }
        }
    };

    let u_to_c = async {
        while let Some(Ok(msg)) = up_rx.next().await {
            let mapped = match msg {
                TungWsMessage::Text(t) => AxumWsMessage::Text(t.to_string().into()),
                TungWsMessage::Binary(b) => AxumWsMessage::Binary(b),
                TungWsMessage::Ping(p) => AxumWsMessage::Ping(p),
                TungWsMessage::Pong(p) => AxumWsMessage::Pong(p),
                TungWsMessage::Close(_) => break,
                _ => continue,
            };
            if client_tx.send(mapped).await.is_err() {
                break;
            }
        }
    };

    tokio::select! {
        _ = c_to_u => {}
        _ = u_to_c => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;

    #[test]
    fn loopback_validator_blocks_imds_lan_and_privileged_ports() {
        assert!(validate_loopback_preview_target(None, 5173).is_ok());
        assert!(validate_loopback_preview_target(Some("localhost"), 3000).is_ok());
        assert!(validate_loopback_preview_target(Some("127.0.0.1"), 8080).is_ok());
        assert!(validate_loopback_preview_target(Some("::1"), 8080).is_ok());

        // Privileged ports blocked.
        assert!(validate_loopback_preview_target(Some("127.0.0.1"), 80).is_err());
        assert!(validate_loopback_preview_target(Some("127.0.0.1"), 22).is_err());
        // Cloud IMDS & LAN SSRF blocked.
        assert!(validate_loopback_preview_target(Some("169.254.169.254"), 8080).is_err());
        assert!(validate_loopback_preview_target(Some("192.168.1.10"), 3000).is_err());
        assert!(validate_loopback_preview_target(Some("10.0.0.5"), 3000).is_err());
        assert!(validate_loopback_preview_target(Some("example.com"), 3000).is_err());
    }

    #[test]
    fn webauthn_eligibility_requires_https_domain_and_rejects_http_or_ip() {
        assert!(!evaluate_webauthn_eligibility(None).eligible);
        assert!(!evaluate_webauthn_eligibility(Some("http://192.168.1.20:47892")).eligible);
        assert!(!evaluate_webauthn_eligibility(Some("https://192.168.1.20:47892")).eligible);
        assert!(!evaluate_webauthn_eligibility(Some("http://mac-mini.ts.net")).eligible);

        let ok = evaluate_webauthn_eligibility(Some("https://mac-mini.your-tailnet.ts.net"));
        assert!(ok.eligible);
        assert_eq!(ok.rp_id.as_deref(), Some("mac-mini.your-tailnet.ts.net"));
    }

    #[tokio::test]
    async fn isolated_preview_tunnel_serves_root_with_single_use_ticket_and_revokes_cleanly() {
        // Spin up a real local dev server on 127.0.0.1:0.
        let dev_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let dev_port = dev_listener.local_addr().unwrap().port();
        let dev_app = Router::new()
            .route("/", get(|| async { "<h1>Hello from Vite root</h1>" }))
            .route("/api/ping", get(|| async { "pong" }));
        let dev_task = tokio::spawn(async move {
            let _ = axum::serve(dev_listener, dev_app).await;
        });

        let mgr = PreviewTunnelManager::new();
        let view = mgr
            .create_tunnel(
                CreatePreviewTunnelInput {
                    target_port: dev_port,
                    target_host: Some("127.0.0.1".to_string()),
                    session_id: Some("sess-1".to_string()),
                    label: Some("Vite dev".to_string()),
                    ttl_seconds: Some(300),
                },
                RemoteBindMode::Loopback,
            )
            .await
            .unwrap();

        assert_ne!(view.listen_port, dev_port);
        let auth_url = view.preview_urls.first().unwrap().clone();
        let base_url = format!("http://127.0.0.1:{}", view.listen_port);

        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        // Direct unauthenticated request is rejected.
        let unauth = http.get(format!("{base_url}/")).send().await.unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        // Single-use ticket issues an isolated tunnel cookie and redirects to `/`.
        let auth_resp = http.get(&auth_url).send().await.unwrap();
        assert_eq!(auth_resp.status(), StatusCode::TEMPORARY_REDIRECT);
        let cookie_header = auth_resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(cookie_header.contains("HttpOnly"));
        assert!(cookie_header.contains("seri_preview_"));
        let cookie_pair = cookie_header.split(';').next().unwrap().to_string();

        // Reusing the single-use ticket fails.
        let reuse = http.get(&auth_url).send().await.unwrap();
        assert_eq!(reuse.status(), StatusCode::UNAUTHORIZED);

        // Root `/` and `/api/ping` proxy cleanly with the isolated cookie.
        let root_resp = http
            .get(format!("{base_url}/"))
            .header(header::COOKIE, &cookie_pair)
            .send()
            .await
            .unwrap();
        assert_eq!(root_resp.status(), StatusCode::OK);
        assert_eq!(
            root_resp.text().await.unwrap(),
            "<h1>Hello from Vite root</h1>"
        );

        let api_resp = http
            .get(format!("{base_url}/api/ping"))
            .header(header::COOKIE, &cookie_pair)
            .send()
            .await
            .unwrap();
        assert_eq!(api_resp.text().await.unwrap(), "pong");

        // Revoking kills the tunnel immediately.
        assert!(mgr.revoke(&view.id).await);
        assert!(mgr.list_active().await.is_empty());

        dev_task.abort();
    }
}
