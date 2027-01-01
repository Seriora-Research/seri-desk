//! Ephemeral loopback Streamable HTTP MCP bridge and shared tool-conversion helpers
//! for external runtimes (Codex App-Server dynamic tools, Antigravity ACP, Grok Build ACP).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use seri_core::{CodexDynamicToolSpec, ToolCallContext, ToolExecutionOutcome, ToolExecutor};
use seri_providers::ToolDefinition;
use tokio::net::TcpListener;
use tokio::sync::{oneshot, RwLock};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
const BRIDGE_SERVER_NAME: &str = "seri-tools";

#[derive(Debug, Default)]
pub struct RecordedToolEvents {
    pub calls: Vec<(String, String, String)>,
    pub results: Vec<(String, String, bool)>,
}

#[derive(Debug, Clone)]
pub struct BridgedToolReply {
    pub success: bool,
    pub text: String,
    pub preview: String,
    pub is_error: bool,
    pub withhold_arguments: bool,
}

pub fn tool_outcome_to_bridge_reply(outcome: ToolExecutionOutcome) -> BridgedToolReply {
    match outcome {
        ToolExecutionOutcome::Ok {
            output,
            output_preview,
        }
        | ToolExecutionOutcome::OkWithImages {
            output,
            output_preview,
            ..
        }
        | ToolExecutionOutcome::OkWithUsage {
            output,
            output_preview,
            ..
        }
        | ToolExecutionOutcome::PlanSubmitted {
            output,
            output_preview,
        } => BridgedToolReply {
            success: true,
            text: output,
            preview: output_preview,
            is_error: false,
            withhold_arguments: false,
        },
        ToolExecutionOutcome::Error { message } => BridgedToolReply {
            success: false,
            preview: message.chars().take(240).collect(),
            text: message,
            is_error: true,
            withhold_arguments: false,
        },
        ToolExecutionOutcome::Denied {
            reason,
            withhold_arguments,
            ..
        } => BridgedToolReply {
            success: false,
            preview: reason.chars().take(240).collect(),
            text: format!("Tool call denied by Seri security policy: {reason}"),
            is_error: true,
            withhold_arguments,
        },
    }
}

pub fn normalize_tool_input_schema(schema: &Value) -> Value {
    match schema {
        Value::Object(map) => {
            let mut normalized = map.clone();
            if !normalized.contains_key("type") {
                normalized.insert("type".to_string(), Value::String("object".to_string()));
            }
            if normalized.get("type").and_then(Value::as_str) == Some("object")
                && !normalized.contains_key("properties")
            {
                normalized.insert("properties".to_string(), json!({}));
            }
            Value::Object(normalized)
        }
        _ => json!({
            "type": "object",
            "properties": {}
        }),
    }
}

pub fn tool_definitions_to_codex_dynamic_tools(
    defs: &[ToolDefinition],
) -> Vec<CodexDynamicToolSpec> {
    defs.iter()
        .map(|def| CodexDynamicToolSpec {
            name: def.name.clone(),
            description: def.description.clone(),
            input_schema: normalize_tool_input_schema(&def.parameters),
        })
        .collect()
}

pub fn compute_tools_fingerprint(defs: &[ToolDefinition], extra_context: &str) -> String {
    let mut entries: Vec<(&str, &str, String)> = defs
        .iter()
        .map(|d| {
            (
                d.name.as_str(),
                d.description.as_str(),
                serde_json::to_string(&d.parameters).unwrap_or_default(),
            )
        })
        .collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));

    let mut hasher = blake3::Hasher::new();
    hasher.update(extra_context.as_bytes());
    hasher.update(b"\n--tools--\n");
    for (name, desc, schema) in entries {
        hasher.update(name.as_bytes());
        hasher.update(b"\0");
        hasher.update(desc.as_bytes());
        hasher.update(b"\0");
        hasher.update(schema.as_bytes());
        hasher.update(b"\n");
    }
    hasher.finalize().to_hex().to_string()
}

pub struct ActiveBridgeTurn {
    pub executor: Arc<dyn ToolExecutor>,
    pub project_id: String,
    pub session_id: String,
    pub workspace_roots: Vec<PathBuf>,
    pub cancel: CancellationToken,
}

struct BridgeState {
    bearer_token: String,
    cached_definitions: RwLock<Vec<ToolDefinition>>,
    active_turn: RwLock<Option<ActiveBridgeTurn>>,
}

pub struct BridgeTurnGuard {
    state: Arc<BridgeState>,
}

impl Drop for BridgeTurnGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.state.active_turn.try_write() {
            *guard = None;
            return;
        }
        let state = Arc::clone(&self.state);
        tokio::spawn(async move {
            let mut guard = state.active_turn.write().await;
            *guard = None;
        });
    }
}

pub struct AcpMcpBridge {
    url: String,
    bearer_token: String,
    state: Arc<BridgeState>,
    shutdown_tx: std::sync::Mutex<Option<oneshot::Sender<()>>>,
}

impl AcpMcpBridge {
    pub async fn start(initial_definitions: Vec<ToolDefinition>) -> Result<Arc<Self>, String> {
        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|err| format!("Failed to bind local ACP MCP bridge: {err}"))?;
        let addr = listener
            .local_addr()
            .map_err(|err| format!("Failed to inspect local ACP MCP bridge address: {err}"))?;
        let bearer_token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        let state = Arc::new(BridgeState {
            bearer_token: bearer_token.clone(),
            cached_definitions: RwLock::new(initial_definitions),
            active_turn: RwLock::new(None),
        });

        let app = Router::new()
            .route("/mcp", post(handle_mcp_post).delete(handle_mcp_delete))
            .with_state(Arc::clone(&state));

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        tokio::spawn(async move {
            let server = axum::serve(listener, app).with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            });
            let _ = server.await;
        });

        Ok(Arc::new(Self {
            url: format!("http://127.0.0.1:{}/mcp", addr.port()),
            bearer_token,
            state,
            shutdown_tx: std::sync::Mutex::new(Some(shutdown_tx)),
        }))
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn acp_mcp_server_entry(&self) -> Value {
        json!({
            "type": "http",
            "name": BRIDGE_SERVER_NAME,
            "url": self.url,
            "headers": [{
                "name": "Authorization",
                "value": format!("Bearer {}", self.bearer_token),
            }]
        })
    }

    pub async fn attach_turn(&self, turn: ActiveBridgeTurn) -> BridgeTurnGuard {
        let defs = turn.executor.definitions();
        {
            let mut cached = self.state.cached_definitions.write().await;
            *cached = defs;
        }
        {
            let mut active = self.state.active_turn.write().await;
            *active = Some(turn);
        }
        BridgeTurnGuard {
            state: Arc::clone(&self.state),
        }
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.shutdown_tx.lock() {
            if let Some(tx) = guard.take() {
                let _ = tx.send(());
            }
        }
    }
}

impl Drop for AcpMcpBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn verify_bearer(headers: &HeaderMap, expected_token: &str) -> bool {
    let Some(raw) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let Some(provided) = raw.strip_prefix("Bearer ") else {
        return false;
    };
    constant_time_eq(provided.trim().as_bytes(), expected_token.as_bytes())
}

async fn handle_mcp_delete(
    State(state): State<Arc<BridgeState>>,
    headers: HeaderMap,
) -> StatusCode {
    if !verify_bearer(&headers, &state.bearer_token) {
        return StatusCode::UNAUTHORIZED;
    }
    StatusCode::OK
}

async fn handle_mcp_post(
    State(state): State<Arc<BridgeState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    if !verify_bearer(&headers, &state.bearer_token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32001, "message": "Unauthorized" }
            })),
        )
            .into_response();
    }

    let id = body.get("id").cloned().filter(|v| !v.is_null());
    let method = body
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let params = body.get("params").cloned().unwrap_or_else(|| json!({}));

    if id.is_none() {
        return StatusCode::ACCEPTED.into_response();
    }
    let rpc_id = id.unwrap_or(Value::Null);

    match method.as_str() {
        "initialize" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "result": {
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": BRIDGE_SERVER_NAME,
                        "version": env!("CARGO_PKG_VERSION"),
                    }
                }
            })),
        )
            .into_response(),
        "ping" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "result": {}
            })),
        )
            .into_response(),
        "tools/list" => {
            let defs = state.cached_definitions.read().await.clone();
            let tools: Vec<Value> = defs
                .iter()
                .map(|def| {
                    json!({
                        "name": def.name,
                        "description": def.description,
                        "inputSchema": normalize_tool_input_schema(&def.parameters),
                    })
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "result": { "tools": tools }
                })),
            )
                .into_response()
        }
        "tools/call" => {
            let Some(name) = params
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
            else {
                return (
                    StatusCode::OK,
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": rpc_id,
                        "error": { "code": -32602, "message": "tools/call missing tool name" }
                    })),
                )
                    .into_response();
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            let active = {
                let guard = state.active_turn.read().await;
                guard.as_ref().map(|t| {
                    (
                        Arc::clone(&t.executor),
                        t.project_id.clone(),
                        t.session_id.clone(),
                        t.workspace_roots.clone(),
                        t.cancel.clone(),
                    )
                })
            };

            let Some((executor, project_id, session_id, workspace_roots, cancel)) = active else {
                return (
                    StatusCode::OK,
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": rpc_id,
                        "result": {
                            "content": [{
                                "type": "text",
                                "text": "No active Seri turn is currently attached to this MCP bridge."
                            }],
                            "isError": true
                        }
                    })),
                )
                    .into_response();
            };

            let ctx = ToolCallContext {
                project_id,
                session_id,
                tool_call_id: format!("acp-mcp-{}", Uuid::new_v4()),
                workspace_roots,
            };
            let outcome = executor.execute(&name, &arguments, ctx, cancel).await;
            let reply = tool_outcome_to_bridge_reply(outcome);

            (
                StatusCode::OK,
                Json(json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "result": {
                        "content": [{
                            "type": "text",
                            "text": reply.text
                        }],
                        "isError": !reply.success
                    }
                })),
            )
                .into_response()
        }
        _ => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "error": {
                    "code": -32601,
                    "message": format!("Method '{method}' is not supported by {BRIDGE_SERVER_NAME}")
                }
            })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;

    use super::*;

    struct MockExecutor;

    impl ToolExecutor for MockExecutor {
        fn definitions(&self) -> Vec<ToolDefinition> {
            vec![ToolDefinition {
                name: "google_workspace_gmail_search".to_string(),
                description: "Search Gmail messages.".to_string(),
                parameters: json!({
                    "type": "object",
                    "properties": { "query": { "type": "string" } }
                }),
            }]
        }

        fn is_read_only(&self, _name: &str) -> bool {
            true
        }

        fn execute<'a>(
            &'a self,
            name: &'a str,
            arguments: &'a Value,
            _ctx: ToolCallContext,
            _cancel: CancellationToken,
        ) -> Pin<Box<dyn Future<Output = ToolExecutionOutcome> + Send + 'a>> {
            Box::pin(async move {
                let query = arguments.get("query").and_then(Value::as_str).unwrap_or("");
                ToolExecutionOutcome::Ok {
                    output: format!("Executed {name} with query={query}"),
                    output_preview: "ok".to_string(),
                }
            })
        }
    }

    #[tokio::test]
    async fn acp_mcp_bridge_enforces_bearer_auth_and_executes_tools() {
        let executor = Arc::new(MockExecutor);
        let bridge = AcpMcpBridge::start(executor.definitions())
            .await
            .expect("start bridge");
        let _guard = bridge
            .attach_turn(ActiveBridgeTurn {
                executor,
                project_id: "general".to_string(),
                session_id: "sess-1".to_string(),
                workspace_roots: Vec::new(),
                cancel: CancellationToken::new(),
            })
            .await;

        let http = reqwest::Client::new();

        // Missing auth rejected
        let unauth = http
            .post(bridge.url())
            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        let entry = bridge.acp_mcp_server_entry();
        let auth_header = entry["headers"][0]["value"].as_str().unwrap();

        // tools/list returns normalized tool
        let list_res: Value = http
            .post(bridge.url())
            .header("Authorization", auth_header)
            .json(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            list_res["result"]["tools"][0]["name"],
            "google_workspace_gmail_search"
        );

        // tools/call invokes MockExecutor
        let call_res: Value = http
            .post(bridge.url())
            .header("Authorization", auth_header)
            .json(&json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "google_workspace_gmail_search",
                    "arguments": { "query": "is:unread" }
                }
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(call_res["result"]["isError"], false);
        assert!(call_res["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("query=is:unread"));

        bridge.shutdown();
    }
}
