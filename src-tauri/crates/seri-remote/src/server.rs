use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{DefaultBodyLimit, Path as AxumPath, State as AxumState};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use seri_storage::models::PairedDeviceRecord;
use seri_storage::Database;
use tokio::net::TcpListener;
use tokio::sync::{broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::auth::{
    hash_device_token, now_ms, PairingPollOutcome, PendingRemoteDevice, RemotePairingChallenge,
    RemotePairingManager,
};
use crate::config::{detect_connect_urls, RemoteHostConfig, UpdateRemoteConfigInput};
use crate::dlp::sanitize_remote_json;
use crate::error::RemoteError;
use crate::guard::enforce_remote_rpc_policy;
use crate::protocol::{
    ArtifactResponse, HostHealthResponse, PairPollBody, PairPollResponse, PairRequestBody,
    PairRequestResponse, RemoteHostStatus, RpcRequest, RpcResponse, StaticAsset, WsClientFrame,
    WsServerFrame,
};

const MAX_RPC_BODY_BYTES: usize = 10 * 1024 * 1024;
const BROADCAST_CAPACITY: usize = 256;
const ARTIFACT_COOKIE_NAME: &str = "seri_remote_session";
const REMOTE_CSP: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self' ws: wss:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'";

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;
pub type StreamEventSink = Arc<dyn Fn(Value) + Send + Sync>;

pub trait RemoteHostBridge: Send + Sync + 'static {
    fn db(&self) -> &Database;
    fn app_version(&self) -> String;
    fn known_secret_literals(&self) -> Vec<String>;
    fn call_rpc(&self, method: String, params: Value) -> BoxFuture<Result<Value, String>>;
    fn start_stream_rpc(
        &self,
        method: String,
        params: Value,
        on_event: StreamEventSink,
    ) -> BoxFuture<Result<Value, String>>;
    fn read_artifact(&self, session_id: &str, sha256: &str) -> Result<ArtifactResponse, String>;
    fn resolve_static_asset(&self, path: &str) -> Option<StaticAsset>;
    fn on_status_changed(&self, status: RemoteHostStatus);
}

#[derive(Clone)]
struct BroadcastEnvelope {
    event: String,
    payload: Value,
}

struct RunningServer {
    cancel: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

struct ActiveConnectionEntry {
    device_id: String,
    cancel: CancellationToken,
}

pub struct RemoteAccessManager {
    config: RwLock<RemoteHostConfig>,
    pairing: RemotePairingManager,
    broadcast_tx: broadcast::Sender<BroadcastEnvelope>,
    running: tokio::sync::Mutex<Option<RunningServer>>,
    bound_addr_snapshot: RwLock<Option<SocketAddr>>,
    last_error: RwLock<Option<String>>,
    connections: Mutex<HashMap<String, ActiveConnectionEntry>>,
    bridge: RwLock<Option<Arc<dyn RemoteHostBridge>>>,
}

impl RemoteAccessManager {
    pub fn new(initial_config: RemoteHostConfig) -> Self {
        let (broadcast_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        Self {
            config: RwLock::new(initial_config),
            pairing: RemotePairingManager::default(),
            broadcast_tx,
            running: tokio::sync::Mutex::new(None),
            bound_addr_snapshot: RwLock::new(None),
            last_error: RwLock::new(None),
            connections: Mutex::new(HashMap::new()),
            bridge: RwLock::new(None),
        }
    }

    pub fn set_bridge(&self, bridge: Arc<dyn RemoteHostBridge>) {
        if let Ok(mut guard) = self.bridge.write() {
            *guard = Some(bridge);
        }
    }

    fn bridge(&self) -> Option<Arc<dyn RemoteHostBridge>> {
        self.bridge.read().ok().and_then(|g| g.clone())
    }

    pub fn config(&self) -> RemoteHostConfig {
        self.config.read().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn status(&self) -> RemoteHostStatus {
        let config = self.config();
        let bound_addr = self.bound_addr_snapshot.read().ok().and_then(|g| *g);
        let running = bound_addr.is_some();
        let port = bound_addr.map(|a| a.port()).unwrap_or(config.port);
        let connect_urls = if running {
            detect_connect_urls(port, config.bind_mode, config.public_base_url.as_deref())
        } else {
            Vec::new()
        };
        let (active_connections, online_device_ids) = self.connection_snapshot();
        let paired_devices = self
            .bridge()
            .and_then(|b| b.db().list_paired_devices(false).ok())
            .unwrap_or_default();
        let pending_pairings = self.pairing.list_pending();
        let active_pairing = self.pairing.active_challenge();
        let last_error = self.last_error.read().ok().and_then(|g| g.clone());

        RemoteHostStatus {
            config,
            running,
            bound_addr: bound_addr.map(|a| a.to_string()),
            connect_urls,
            active_connections,
            online_device_ids,
            paired_devices,
            pending_pairings,
            active_pairing,
            last_error,
        }
    }

    fn connection_snapshot(&self) -> (u32, Vec<String>) {
        let Ok(guard) = self.connections.lock() else {
            return (0, Vec::new());
        };
        let count = u32::try_from(guard.len()).unwrap_or(u32::MAX);
        let unique: HashSet<String> = guard.values().map(|e| e.device_id.clone()).collect();
        let mut ids: Vec<String> = unique.into_iter().collect();
        ids.sort();
        (count, ids)
    }

    fn emit_status_changed(&self) {
        if let Some(bridge) = self.bridge() {
            bridge.on_status_changed(self.status());
        }
    }

    pub fn broadcast_event(&self, event: &str, mut payload: Value) {
        if self.broadcast_tx.receiver_count() == 0 {
            return;
        }
        let known = self
            .bridge()
            .map(|b| b.known_secret_literals())
            .unwrap_or_default();
        sanitize_remote_json(&mut payload, &known);
        let _ = self.broadcast_tx.send(BroadcastEnvelope {
            event: event.to_string(),
            payload,
        });
    }

    pub async fn apply_config(
        self: &Arc<Self>,
        input: UpdateRemoteConfigInput,
    ) -> Result<RemoteHostStatus, RemoteError> {
        let next = {
            let mut guard = self
                .config
                .write()
                .map_err(|_| RemoteError::Protocol("config lock poisoned".to_string()))?;
            let mut candidate = guard.clone();
            candidate.apply_update(input)?;
            *guard = candidate.clone();
            candidate
        };

        if next.enabled {
            self.restart_server().await?;
        } else {
            self.stop_server().await;
            self.pairing.cancel_pairing();
        }
        let status = self.status();
        self.emit_status_changed();
        Ok(status)
    }

    pub async fn ensure_started_if_enabled(
        self: &Arc<Self>,
    ) -> Result<RemoteHostStatus, RemoteError> {
        if self.config().enabled {
            self.restart_server().await?;
        }
        Ok(self.status())
    }

    pub async fn start_pairing(self: &Arc<Self>) -> Result<RemotePairingChallenge, RemoteError> {
        let needs_start = {
            let cfg = self.config();
            !cfg.enabled
                || self
                    .bound_addr_snapshot
                    .read()
                    .ok()
                    .and_then(|g| *g)
                    .is_none()
        };
        if needs_start {
            self.apply_config(UpdateRemoteConfigInput {
                enabled: Some(true),
                ..Default::default()
            })
            .await?;
        }
        let status = self.status();
        let base_url = status
            .connect_urls
            .first()
            .cloned()
            .ok_or_else(|| RemoteError::Bind("Remote host is not listening.".to_string()))?;
        let challenge = self.pairing.start_pairing(&base_url)?;
        self.emit_status_changed();
        Ok(challenge)
    }

    pub fn cancel_pairing(&self) {
        self.pairing.cancel_pairing();
        self.emit_status_changed();
    }

    pub fn confirm_pairing(
        &self,
        request_id: &str,
        device_name: Option<&str>,
    ) -> Result<PairedDeviceRecord, RemoteError> {
        let bridge = self
            .bridge()
            .ok_or_else(|| RemoteError::Protocol("Remote bridge not initialized.".to_string()))?;
        let host_name = self.config().host_name;
        let new_device = self
            .pairing
            .approve_request(request_id, device_name, &host_name)?;
        let record = bridge.db().insert_paired_device(new_device)?;
        self.emit_status_changed();
        Ok(record)
    }

    pub fn reject_pairing(&self, request_id: &str) -> bool {
        let rejected = self.pairing.reject_request(request_id);
        if rejected {
            self.emit_status_changed();
        }
        rejected
    }

    pub fn rename_device(
        &self,
        device_id: &str,
        name: &str,
    ) -> Result<PairedDeviceRecord, RemoteError> {
        let bridge = self
            .bridge()
            .ok_or_else(|| RemoteError::Protocol("Remote bridge not initialized.".to_string()))?;
        let updated = bridge
            .db()
            .rename_paired_device(device_id, name)?
            .ok_or_else(|| RemoteError::NotFound("Paired device not found.".to_string()))?;
        self.emit_status_changed();
        Ok(updated)
    }

    pub fn revoke_device(&self, device_id: &str) -> Result<bool, RemoteError> {
        let bridge = self
            .bridge()
            .ok_or_else(|| RemoteError::Protocol("Remote bridge not initialized.".to_string()))?;
        let revoked = bridge.db().revoke_paired_device(device_id)?;
        self.kick_device_connections(device_id);
        self.emit_status_changed();
        Ok(revoked)
    }

    pub fn list_pending_pairings(&self) -> Vec<PendingRemoteDevice> {
        self.pairing.list_pending()
    }

    fn kick_device_connections(&self, device_id: &str) {
        let trimmed = device_id.trim();
        if let Ok(mut guard) = self.connections.lock() {
            let mut to_cancel = Vec::new();
            guard.retain(|_, entry| {
                if entry.device_id == trimmed {
                    to_cancel.push(entry.cancel.clone());
                    false
                } else {
                    true
                }
            });
            for token in to_cancel {
                token.cancel();
            }
        }
    }

    fn register_connection(&self, device_id: String) -> (String, CancellationToken) {
        let conn_id = Uuid::new_v4().to_string();
        let cancel = CancellationToken::new();
        if let Ok(mut guard) = self.connections.lock() {
            guard.insert(
                conn_id.clone(),
                ActiveConnectionEntry {
                    device_id,
                    cancel: cancel.clone(),
                },
            );
        }
        self.emit_status_changed();
        (conn_id, cancel)
    }

    fn unregister_connection(&self, conn_id: &str) {
        let removed = self
            .connections
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(conn_id))
            .is_some();
        if removed {
            self.emit_status_changed();
        }
    }

    pub async fn stop_server(&self) {
        let prev = {
            let mut guard = self.running.lock().await;
            guard.take()
        };
        if let Some(running) = prev {
            running.cancel.cancel();
            let _ = running.task.await;
        }
        if let Ok(mut guard) = self.bound_addr_snapshot.write() {
            *guard = None;
        }
        if let Ok(mut guard) = self.connections.lock() {
            for (_, entry) in guard.drain() {
                entry.cancel.cancel();
            }
        }
    }

    async fn restart_server(self: &Arc<Self>) -> Result<(), RemoteError> {
        self.stop_server().await;

        let cfg = self.config();
        let addr = cfg.bind_addr()?;
        let listener = match TcpListener::bind(addr).await {
            Ok(listener) => listener,
            Err(err) => {
                let message = format!(
                    "Port {} is unavailable ({err}). Pick another port in Advanced settings.",
                    cfg.port
                );
                if let Ok(mut guard) = self.last_error.write() {
                    *guard = Some(message.clone());
                }
                self.emit_status_changed();
                return Err(RemoteError::Bind(message));
            }
        };

        let bound_addr = listener.local_addr()?;
        if let Ok(mut guard) = self.bound_addr_snapshot.write() {
            *guard = Some(bound_addr);
        }
        if let Ok(mut guard) = self.last_error.write() {
            *guard = None;
        }

        let cancel = CancellationToken::new();
        let shutdown = cancel.clone();
        let router = build_router(Arc::clone(self));

        let task = tokio::spawn(async move {
            let server = axum::serve(listener, router).with_graceful_shutdown(async move {
                shutdown.cancelled().await;
            });
            let _ = server.await;
        });

        let mut guard = self.running.lock().await;
        *guard = Some(RunningServer { cancel, task });
        Ok(())
    }

    fn authenticate_token(&self, token: &str) -> Result<PairedDeviceRecord, RemoteError> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err(RemoteError::Unauthorized(
                "Missing device token.".to_string(),
            ));
        }
        let bridge = self
            .bridge()
            .ok_or_else(|| RemoteError::Protocol("Remote host unavailable.".to_string()))?;
        let token_hash = hash_device_token(trimmed);
        let device = bridge
            .db()
            .find_active_paired_device_by_token_hash(&token_hash)?
            .ok_or_else(|| {
                RemoteError::Unauthorized(
                    "Device access was revoked or token is invalid.".to_string(),
                )
            })?;
        let _ = bridge
            .db()
            .touch_paired_device_last_seen(&device.id, now_ms());
        Ok(device)
    }
}

fn build_router(manager: Arc<RemoteAccessManager>) -> Router {
    Router::new()
        .route("/api/health", get(handle_health))
        .route("/api/pair/request", post(handle_pair_request))
        .route("/api/pair/poll", post(handle_pair_poll))
        .route("/api/session-cookie", post(handle_session_cookie))
        .route(
            "/api/rpc",
            post(handle_rpc).layer(DefaultBodyLimit::max(MAX_RPC_BODY_BYTES)),
        )
        .route("/api/ws", get(handle_ws_upgrade))
        .route("/api/artifacts/{session_id}/{sha256}", get(handle_artifact))
        .route("/", get(handle_static_root))
        .route("/{*path}", get(handle_static_path))
        .with_state(manager)
}

fn apply_security_headers(response: &mut Response) {
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(REMOTE_CSP),
        );
    }
}

fn with_security_headers(mut response: Response) -> Response {
    apply_security_headers(&mut response);
    response
}

fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn extract_cookie<'a>(headers: &'a HeaderMap, cookie_name: &str) -> Option<&'a str> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in raw.split(';') {
        let trimmed = pair.trim();
        if let Some((name, val)) = trimmed.split_once('=') {
            if name.trim() == cookie_name {
                let cleaned = val.trim();
                if !cleaned.is_empty() {
                    return Some(cleaned);
                }
            }
        }
    }
    None
}

async fn handle_health(AxumState(manager): AxumState<Arc<RemoteAccessManager>>) -> Response {
    let cfg = manager.config();
    let version = manager
        .bridge()
        .map(|b| b.app_version())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    with_security_headers(
        Json(HostHealthResponse {
            ok: true,
            host_name: cfg.host_name,
            version,
            protocol_version: 1,
        })
        .into_response(),
    )
}

async fn handle_pair_request(
    AxumState(manager): AxumState<Arc<RemoteAccessManager>>,
    Json(body): Json<PairRequestBody>,
) -> Response {
    match manager
        .pairing
        .submit_request(&body.pair_token, &body.device_name, &body.platform)
    {
        Ok(pending) => {
            manager.emit_status_changed();
            with_security_headers(
                Json(PairRequestResponse {
                    request_id: pending.request_id,
                    confirmation_code: pending.confirmation_code,
                    expires_at_ms: pending.expires_at_ms,
                })
                .into_response(),
            )
        }
        Err(RemoteError::Unauthorized(msg)) => with_security_headers(
            (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "error": msg })),
            )
                .into_response(),
        ),
        Err(RemoteError::Forbidden(msg)) => with_security_headers(
            (
                StatusCode::TOO_MANY_REQUESTS,
                Json(serde_json::json!({ "error": msg })),
            )
                .into_response(),
        ),
        Err(err) => with_security_headers(
            (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": err.to_string() })),
            )
                .into_response(),
        ),
    }
}

async fn handle_pair_poll(
    AxumState(manager): AxumState<Arc<RemoteAccessManager>>,
    Json(body): Json<PairPollBody>,
) -> Response {
    let resp = match manager
        .pairing
        .poll_request(&body.request_id, &body.pair_token)
    {
        PairingPollOutcome::Pending => PairPollResponse::Pending,
        PairingPollOutcome::Approved {
            device_id,
            device_name,
            device_token,
            host_name,
        } => PairPollResponse::Approved {
            device_id,
            device_name,
            device_token,
            host_name,
        },
        PairingPollOutcome::Rejected => PairPollResponse::Rejected,
        PairingPollOutcome::Expired => PairPollResponse::Expired,
    };
    with_security_headers(Json(resp).into_response())
}

async fn handle_session_cookie(
    AxumState(manager): AxumState<Arc<RemoteAccessManager>>,
    headers: HeaderMap,
) -> Response {
    let Some(token) = extract_bearer(&headers) else {
        return with_security_headers((StatusCode::UNAUTHORIZED, "missing token").into_response());
    };
    if manager.authenticate_token(token).is_err() {
        return with_security_headers((StatusCode::UNAUTHORIZED, "invalid token").into_response());
    }
    let is_https = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("https"));
    let secure_attr = if is_https { "; Secure" } else { "" };
    let cookie = format!(
        "{ARTIFACT_COOKIE_NAME}={token}; HttpOnly; SameSite=Strict; Path=/api/artifacts{secure_attr}"
    );
    let mut resp = (StatusCode::NO_CONTENT, "").into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        resp.headers_mut().insert(header::SET_COOKIE, val);
    }
    with_security_headers(resp)
}

async fn handle_rpc(
    AxumState(manager): AxumState<Arc<RemoteAccessManager>>,
    headers: HeaderMap,
    Json(mut req): Json<RpcRequest>,
) -> Response {
    let Some(token) = extract_bearer(&headers) else {
        return with_security_headers(
            (
                StatusCode::UNAUTHORIZED,
                Json(RpcResponse {
                    ok: false,
                    result: None,
                    error: Some("Missing device authorization.".to_string()),
                }),
            )
                .into_response(),
        );
    };
    if let Err(err) = manager.authenticate_token(token) {
        return with_security_headers(
            (
                StatusCode::UNAUTHORIZED,
                Json(RpcResponse {
                    ok: false,
                    result: None,
                    error: Some(err.to_string()),
                }),
            )
                .into_response(),
        );
    }

    if let Err(err) = enforce_remote_rpc_policy(&req.method, &mut req.params) {
        let status = match err {
            RemoteError::Forbidden(_) => StatusCode::FORBIDDEN,
            _ => StatusCode::BAD_REQUEST,
        };
        return with_security_headers(
            (
                status,
                Json(RpcResponse {
                    ok: false,
                    result: None,
                    error: Some(err.to_string()),
                }),
            )
                .into_response(),
        );
    }

    let Some(bridge) = manager.bridge() else {
        return with_security_headers(
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(RpcResponse {
                    ok: false,
                    result: None,
                    error: Some("Host runtime is unavailable.".to_string()),
                }),
            )
                .into_response(),
        );
    };

    match bridge.call_rpc(req.method, req.params).await {
        Ok(mut result) => {
            let known = bridge.known_secret_literals();
            sanitize_remote_json(&mut result, &known);
            with_security_headers(
                Json(RpcResponse {
                    ok: true,
                    result: Some(result),
                    error: None,
                })
                .into_response(),
            )
        }
        Err(err) => {
            let mut err_val = Value::String(err);
            let known = bridge.known_secret_literals();
            sanitize_remote_json(&mut err_val, &known);
            with_security_headers(
                Json(RpcResponse {
                    ok: false,
                    result: None,
                    error: err_val.as_str().map(ToOwned::to_owned),
                })
                .into_response(),
            )
        }
    }
}

async fn handle_ws_upgrade(
    AxumState(manager): AxumState<Arc<RemoteAccessManager>>,
    ws: WebSocketUpgrade,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws_connection(manager, socket))
}

async fn handle_ws_connection(manager: Arc<RemoteAccessManager>, socket: WebSocket) {
    let (mut ws_tx, mut ws_rx) = socket.split();

    // First frame must authenticate with a valid device token (tokens never travel in WS URLs).
    let auth_timeout = tokio::time::Duration::from_secs(10);
    let first_msg = match tokio::time::timeout(auth_timeout, ws_rx.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => text,
        _ => {
            let _ = ws_tx.close().await;
            return;
        }
    };

    let device = match serde_json::from_str::<WsClientFrame>(&first_msg) {
        Ok(WsClientFrame::Auth { token }) => match manager.authenticate_token(&token) {
            Ok(device) => device,
            Err(err) => {
                let frame = WsServerFrame::AuthError {
                    message: err.to_string(),
                };
                if let Ok(raw) = serde_json::to_string(&frame) {
                    let _ = ws_tx.send(Message::Text(raw.into())).await;
                }
                let _ = ws_tx.close().await;
                return;
            }
        },
        _ => {
            let frame = WsServerFrame::AuthError {
                message: "Expected auth frame.".to_string(),
            };
            if let Ok(raw) = serde_json::to_string(&frame) {
                let _ = ws_tx.send(Message::Text(raw.into())).await;
            }
            let _ = ws_tx.close().await;
            return;
        }
    };

    let host_name = manager.config().host_name;
    let auth_ok = WsServerFrame::AuthOk {
        device_id: device.id.clone(),
        device_name: device.name.clone(),
        host_name,
    };
    if let Ok(raw) = serde_json::to_string(&auth_ok) {
        if ws_tx.send(Message::Text(raw.into())).await.is_err() {
            return;
        }
    }

    let (conn_id, conn_cancel) = manager.register_connection(device.id.clone());
    let mut broadcast_rx = manager.broadcast_tx.subscribe();
    let (out_tx, mut out_rx) = mpsc::channel::<WsServerFrame>(128);

    loop {
        tokio::select! {
            _ = conn_cancel.cancelled() => {
                let _ = ws_tx.close().await;
                break;
            }
            outbound = out_rx.recv() => {
                let Some(frame) = outbound else {
                    break;
                };
                if let Ok(raw) = serde_json::to_string(&frame) {
                    if ws_tx.send(Message::Text(raw.into())).await.is_err() {
                        break;
                    }
                }
            }
            broadcast_res = broadcast_rx.recv() => {
                match broadcast_res {
                    Ok(env) => {
                        let frame = WsServerFrame::Event {
                            event: env.event,
                            payload: env.payload,
                        };
                        if let Ok(raw) = serde_json::to_string(&frame) {
                            if ws_tx.send(Message::Text(raw.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        match serde_json::from_str::<WsClientFrame>(&text) {
                            Ok(WsClientFrame::Ping) => {
                                let _ = out_tx.try_send(WsServerFrame::Pong);
                            }
                            Ok(WsClientFrame::StreamStart { id, method, mut params }) => {
                                if let Err(err) = enforce_remote_rpc_policy(&method, &mut params) {
                                    let _ = out_tx.send(WsServerFrame::StreamEnd {
                                        id,
                                        ok: false,
                                        result: None,
                                        error: Some(err.to_string()),
                                    }).await;
                                    continue;
                                }
                                let Some(bridge) = manager.bridge() else {
                                    let _ = out_tx.send(WsServerFrame::StreamEnd {
                                        id,
                                        ok: false,
                                        result: None,
                                        error: Some("Host runtime is unavailable.".to_string()),
                                    }).await;
                                    continue;
                                };
                                let stream_tx = out_tx.clone();
                                let stream_id = id.clone();
                                let bridge_for_events = Arc::clone(&bridge);
                                tokio::spawn(async move {
                                    let tx_for_cb = stream_tx.clone();
                                    let id_for_cb = stream_id.clone();
                                    let b_for_cb = Arc::clone(&bridge_for_events);
                                    let sink: StreamEventSink = Arc::new(move |mut ev| {
                                        let known = b_for_cb.known_secret_literals();
                                        sanitize_remote_json(&mut ev, &known);
                                        let _ = tx_for_cb.try_send(WsServerFrame::StreamEvent {
                                            id: id_for_cb.clone(),
                                            event: ev,
                                        });
                                    });
                                    match bridge.start_stream_rpc(method, params, sink).await {
                                        Ok(mut result) => {
                                            let known = bridge.known_secret_literals();
                                            sanitize_remote_json(&mut result, &known);
                                            let _ = stream_tx.send(WsServerFrame::StreamEnd {
                                                id: stream_id,
                                                ok: true,
                                                result: Some(result),
                                                error: None,
                                            }).await;
                                        }
                                        Err(err) => {
                                            let mut ev = Value::String(err);
                                            let known = bridge.known_secret_literals();
                                            sanitize_remote_json(&mut ev, &known);
                                            let _ = stream_tx.send(WsServerFrame::StreamEnd {
                                                id: stream_id,
                                                ok: false,
                                                result: None,
                                                error: ev.as_str().map(ToOwned::to_owned),
                                            }).await;
                                        }
                                    }
                                });
                            }
                            Ok(WsClientFrame::Auth { .. }) | Err(_) => {}
                        }
                    }
                    Some(Ok(Message::Ping(data))) => {
                        if ws_tx.send(Message::Pong(data)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                    _ => {}
                }
            }
        }
    }

    manager.unregister_connection(&conn_id);
}

fn is_active_artifact_mime(mime: &str) -> bool {
    let lower = mime.trim().to_ascii_lowercase();
    lower.contains("svg")
        || lower.contains("html")
        || lower.contains("javascript")
        || lower.contains("ecmascript")
        || lower.contains("xml")
}

async fn handle_artifact(
    AxumState(manager): AxumState<Arc<RemoteAccessManager>>,
    AxumPath((session_id, sha256)): AxumPath<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let token = extract_bearer(&headers).or_else(|| extract_cookie(&headers, ARTIFACT_COOKIE_NAME));
    let Some(token) = token else {
        return with_security_headers((StatusCode::UNAUTHORIZED, "unauthorized").into_response());
    };
    if manager.authenticate_token(token).is_err() {
        return with_security_headers((StatusCode::UNAUTHORIZED, "unauthorized").into_response());
    }
    let Some(bridge) = manager.bridge() else {
        return with_security_headers(
            (StatusCode::SERVICE_UNAVAILABLE, "host unavailable").into_response(),
        );
    };
    match bridge.read_artifact(&session_id, &sha256) {
        Ok(artifact) => {
            let mut resp = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_SECURITY_POLICY, "sandbox")
                .header(header::CACHE_CONTROL, "private, max-age=3600");
            if is_active_artifact_mime(&artifact.mime) {
                resp = resp
                    .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                    .header(header::CONTENT_DISPOSITION, "attachment");
            } else {
                resp = resp.header(header::CONTENT_TYPE, artifact.mime);
            }
            let built = resp
                .body(axum::body::Body::from(artifact.bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            with_security_headers(built)
        }
        Err(_) => {
            with_security_headers((StatusCode::NOT_FOUND, "artifact not found").into_response())
        }
    }
}

async fn handle_static_root(AxumState(manager): AxumState<Arc<RemoteAccessManager>>) -> Response {
    serve_static(&manager, "index.html")
}

async fn handle_static_path(
    AxumState(manager): AxumState<Arc<RemoteAccessManager>>,
    AxumPath(path): AxumPath<String>,
) -> Response {
    if path.starts_with("api/") || path == "api" {
        return with_security_headers((StatusCode::NOT_FOUND, "not found").into_response());
    }
    serve_static(&manager, &path)
}

fn serve_static(manager: &RemoteAccessManager, raw_path: &str) -> Response {
    let Some(bridge) = manager.bridge() else {
        return with_security_headers(
            (StatusCode::SERVICE_UNAVAILABLE, "Seri host is starting...").into_response(),
        );
    };

    let clean = raw_path.trim_start_matches('/');
    if clean.contains("..") || clean.contains('\\') {
        return with_security_headers((StatusCode::BAD_REQUEST, "invalid path").into_response());
    }

    let asset = bridge.resolve_static_asset(clean).or_else(|| {
        if !clean.contains('.') {
            bridge.resolve_static_asset("index.html")
        } else {
            None
        }
    });

    match asset {
        Some(asset) => {
            let cache_control = if clean.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            let built = Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, asset.mime)
                .header(header::CACHE_CONTROL, cache_control)
                .body(axum::body::Body::from(asset.bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            with_security_headers(built)
        }
        None => with_security_headers((StatusCode::NOT_FOUND, "not found").into_response()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::RemoteBindMode;
    use serde_json::json;
    use tokio_tungstenite::tungstenite::Message as TungMessage;

    struct FakeBridge {
        db: Database,
    }

    impl FakeBridge {
        fn new() -> Self {
            Self {
                db: Database::open_in_memory().unwrap(),
            }
        }
    }

    impl RemoteHostBridge for FakeBridge {
        fn db(&self) -> &Database {
            &self.db
        }

        fn app_version(&self) -> String {
            "0.6.1-test".to_string()
        }

        fn known_secret_literals(&self) -> Vec<String> {
            vec!["SUPER-SECRET-KEY-987654321".to_string()]
        }

        fn call_rpc(&self, method: String, params: Value) -> BoxFuture<Result<Value, String>> {
            Box::pin(async move {
                match method.as_str() {
                    "app_info" => Ok(json!({
                        "name": "Seri",
                        "version": "0.6.1-test",
                        "note": "leaked SUPER-SECRET-KEY-987654321"
                    })),
                    "resolve_interrupt" => Ok(json!({ "resolved": true, "params": params })),
                    _ => Ok(json!({ "echo": method })),
                }
            })
        }

        fn start_stream_rpc(
            &self,
            _method: String,
            _params: Value,
            on_event: StreamEventSink,
        ) -> BoxFuture<Result<Value, String>> {
            Box::pin(async move {
                on_event(json!({
                    "type": "text-delta",
                    "text": "hello SUPER-SECRET-KEY-987654321"
                }));
                Ok(json!({ "done": true }))
            })
        }

        fn read_artifact(
            &self,
            session_id: &str,
            sha256: &str,
        ) -> Result<ArtifactResponse, String> {
            if session_id == "s1" && sha256 == "abc" {
                Ok(ArtifactResponse {
                    mime: "image/png".to_string(),
                    bytes: vec![1, 2, 3, 4],
                })
            } else {
                Err("not found".to_string())
            }
        }

        fn resolve_static_asset(&self, path: &str) -> Option<StaticAsset> {
            if path == "index.html" {
                Some(StaticAsset {
                    mime: "text/html; charset=utf-8".to_string(),
                    bytes: b"<html><body>Seri PWA</body></html>".to_vec(),
                })
            } else {
                None
            }
        }

        fn on_status_changed(&self, _status: RemoteHostStatus) {}
    }

    #[tokio::test]
    async fn full_remote_host_pairing_rpc_stream_dlp_and_revocation_flow() {
        let bridge = Arc::new(FakeBridge::new());
        let manager = Arc::new(RemoteAccessManager::new(RemoteHostConfig {
            enabled: false,
            bind_mode: RemoteBindMode::Loopback,
            port: 0,
            host_name: "Test Host".to_string(),
            public_base_url: None,
        }));
        manager.set_bridge(bridge);

        let challenge = manager.start_pairing().await.unwrap();
        let status = manager.status();
        assert!(status.running);
        let base_url = format!("http://{}", status.bound_addr.unwrap());
        let pair_token = challenge
            .pair_url
            .split("?pair=")
            .nth(1)
            .unwrap()
            .to_string();

        let http = reqwest::Client::new();

        // 1. Health & static PWA root work unauthenticated; RPC & artifacts require auth.
        let health: HostHealthResponse = http
            .get(format!("{base_url}/api/health"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(health.ok);
        assert_eq!(health.host_name, "Test Host");

        let unauth_rpc = http
            .post(format!("{base_url}/api/rpc"))
            .json(&json!({ "method": "app_info", "params": {} }))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth_rpc.status(), StatusCode::UNAUTHORIZED);

        // 2. Phone submits pairing request, Desktop approves, Phone polls once for device token.
        let pair_req: PairRequestResponse = http
            .post(format!("{base_url}/api/pair/request"))
            .json(&json!({
                "pairToken": pair_token,
                "deviceName": "My iPhone",
                "platform": "iOS"
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let paired = manager.confirm_pairing(&pair_req.request_id, None).unwrap();
        assert_eq!(paired.name, "My iPhone");

        let poll_resp: PairPollResponse = http
            .post(format!("{base_url}/api/pair/poll"))
            .json(&json!({
                "requestId": pair_req.request_id,
                "pairToken": pair_token
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();

        let device_token = match poll_resp {
            PairPollResponse::Approved { device_token, .. } => device_token,
            other => panic!("expected Approved, got {other:?}"),
        };

        // 3. Authenticated RPC succeeds and redacts known secrets via DLP.
        let rpc_resp: RpcResponse = http
            .post(format!("{base_url}/api/rpc"))
            .bearer_auth(&device_token)
            .json(&json!({ "method": "app_info", "params": {} }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert!(rpc_resp.ok);
        let note = rpc_resp.result.unwrap()["note"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(!note.contains("SUPER-SECRET-KEY-987654321"));

        // 4. Forbidden RPC and escalated interrupt decision are blocked with 403.
        let forbidden = http
            .post(format!("{base_url}/api/rpc"))
            .bearer_auth(&device_token)
            .json(&json!({ "method": "add_api_key_account", "params": {} }))
            .send()
            .await
            .unwrap();
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

        let escalated = http
            .post(format!("{base_url}/api/rpc"))
            .bearer_auth(&device_token)
            .json(&json!({
                "method": "resolve_interrupt",
                "params": {
                    "sessionId": "s1",
                    "response": { "kind": "permission-decision", "decision": "allow-project" }
                }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(escalated.status(), StatusCode::FORBIDDEN);

        // 5. Session cookie unlocks artifact fetches without tokens in URLs.
        let cookie_resp = http
            .post(format!("{base_url}/api/session-cookie"))
            .bearer_auth(&device_token)
            .send()
            .await
            .unwrap();
        assert_eq!(cookie_resp.status(), StatusCode::NO_CONTENT);
        let set_cookie = cookie_resp
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("SameSite=Strict"));
        assert!(set_cookie.contains("Path=/api/artifacts"));
        let cookie_pair = set_cookie.split(';').next().unwrap().to_string();

        let art_resp = http
            .get(format!("{base_url}/api/artifacts/s1/abc"))
            .header(header::COOKIE, &cookie_pair)
            .send()
            .await
            .unwrap();
        assert_eq!(art_resp.status(), StatusCode::OK);
        assert_eq!(art_resp.bytes().await.unwrap().as_ref(), &[1, 2, 3, 4]);

        // 6. WebSocket authenticates via first frame, streams redacted events, and disconnects on revoke.
        let ws_url = format!("{}/api/ws", base_url.replace("http://", "ws://"));
        let (mut ws, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
        ws.send(TungMessage::Text(
            serde_json::to_string(&WsClientFrame::Auth {
                token: device_token.clone(),
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();

        let auth_reply = ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(auth_reply.contains("auth-ok"));

        ws.send(TungMessage::Text(
            serde_json::to_string(&WsClientFrame::StreamStart {
                id: "turn-1".to_string(),
                method: "send_chat_message".to_string(),
                params: json!({}),
            })
            .unwrap()
            .into(),
        ))
        .await
        .unwrap();

        let ev_raw = ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(ev_raw.contains("stream-event"));
        assert!(!ev_raw.contains("SUPER-SECRET-KEY-987654321"));

        let end_raw = ws.next().await.unwrap().unwrap().into_text().unwrap();
        assert!(end_raw.contains("stream-end"));

        // 7. Revoking device immediately kicks WS and blocks future RPCs & artifacts.
        assert!(manager.revoke_device(&paired.id).unwrap());

        let post_revoke = http
            .post(format!("{base_url}/api/rpc"))
            .bearer_auth(&device_token)
            .json(&json!({ "method": "app_info", "params": {} }))
            .send()
            .await
            .unwrap();
        assert_eq!(post_revoke.status(), StatusCode::UNAUTHORIZED);

        let post_revoke_art = http
            .get(format!("{base_url}/api/artifacts/s1/abc"))
            .header(header::COOKIE, &cookie_pair)
            .send()
            .await
            .unwrap();
        assert_eq!(post_revoke_art.status(), StatusCode::UNAUTHORIZED);

        manager.stop_server().await;
    }
}
