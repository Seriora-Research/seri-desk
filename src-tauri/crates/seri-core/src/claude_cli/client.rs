use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot, Mutex as AsyncMutex};
use uuid::Uuid;

use crate::acp::process::{spawn_acp_process, spawn_stderr_drain, StderrRingBuffer};
use crate::acp::AcpSpawnSpec;
use crate::claude_cli::types::{
    build_claude_spawn_args, parse_claude_auth_status, ClaudeAuthStatus, ClaudeError,
    ClaudeInitInfo, ClaudeModelInfo, ClaudePermissionDecision, ClaudePermissionRequest,
    ClaudeSpawnOptions, ClaudeTurnResult,
};
use crate::process::ProcessTreeGuard;

pub const DEFAULT_CLAUDE_AUTH_TIMEOUT: Duration = Duration::from_secs(5);
pub const DEFAULT_CLAUDE_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug)]
pub enum ClaudeInboundEvent {
    SystemInit(ClaudeInitInfo),
    TextDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    ToolUse {
        call_id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        call_id: String,
        content: String,
        is_error: bool,
    },
    PermissionRequest {
        request: ClaudePermissionRequest,
        responder: ClaudePermissionResponder,
    },
    TurnResult(ClaudeTurnResult),
    TransportClosed {
        exit_code: Option<i32>,
        stderr_tail: String,
    },
}

/// Fail-closed one-shot responder for a Claude Code CLI `control_request` (`can_use_tool`).
/// Dropping without responding automatically sends a `deny` response so the CLI never stalls
/// or escalates permissions silently.
#[derive(Debug)]
pub struct ClaudePermissionResponder {
    tx: Option<oneshot::Sender<ClaudePermissionDecision>>,
}

impl ClaudePermissionResponder {
    pub fn respond(mut self, decision: ClaudePermissionDecision) -> Result<(), ClaudeError> {
        let Some(tx) = self.tx.take() else {
            return Err(ClaudeError::Protocol(
                "permission responder already used".to_string(),
            ));
        };
        tx.send(decision)
            .map_err(|_| ClaudeError::Io("Claude CLI transport closed".to_string()))
    }
}

impl Drop for ClaudePermissionResponder {
    fn drop(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(ClaudePermissionDecision::Deny {
                message: "Permission request was cancelled.".to_string(),
            });
        }
    }
}

struct ChildLifecycle {
    child: AsyncMutex<Option<Child>>,
    tree_guard: StdMutex<Option<ProcessTreeGuard>>,
}

struct ClaudeClientInner {
    outbound_tx: mpsc::UnboundedSender<String>,
    stderr: StderrRingBuffer,
    alive: AtomicBool,
    lifecycle: Option<Arc<ChildLifecycle>>,
}

#[derive(Clone)]
pub struct ClaudeStreamJsonClient {
    inner: Arc<ClaudeClientInner>,
}

impl ClaudeStreamJsonClient {
    pub fn spawn(
        spec: &AcpSpawnSpec,
    ) -> Result<(Self, mpsc::UnboundedReceiver<ClaudeInboundEvent>), ClaudeError> {
        let mut spawned =
            spawn_acp_process(spec).map_err(|err| ClaudeError::SpawnFailed(err.to_string()))?;
        let stdin = spawned.child.stdin.take().ok_or_else(|| {
            ClaudeError::SpawnFailed("failed to capture Claude CLI stdin".to_string())
        })?;
        let stdout = spawned.child.stdout.take().ok_or_else(|| {
            ClaudeError::SpawnFailed("failed to capture Claude CLI stdout".to_string())
        })?;
        let stderr_pipe = spawned.child.stderr.take().ok_or_else(|| {
            ClaudeError::SpawnFailed("failed to capture Claude CLI stderr".to_string())
        })?;

        let stderr = StderrRingBuffer::default();
        spawn_stderr_drain(stderr_pipe, stderr.clone());

        let lifecycle = Arc::new(ChildLifecycle {
            child: AsyncMutex::new(Some(spawned.child)),
            tree_guard: StdMutex::new(spawned.tree_guard),
        });

        Ok(Self::from_io_with_lifecycle(
            stdout,
            stdin,
            stderr,
            Some(lifecycle),
        ))
    }

    pub fn from_io<R, W>(
        reader: R,
        writer: W,
        stderr: StderrRingBuffer,
    ) -> (Self, mpsc::UnboundedReceiver<ClaudeInboundEvent>)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_lifecycle(reader, writer, stderr, None)
    }

    fn from_io_with_lifecycle<R, W>(
        reader: R,
        mut writer: W,
        stderr: StderrRingBuffer,
        lifecycle: Option<Arc<ChildLifecycle>>,
    ) -> (Self, mpsc::UnboundedReceiver<ClaudeInboundEvent>)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<String>();
        let (event_tx, event_rx) = mpsc::unbounded_channel::<ClaudeInboundEvent>();

        let inner = Arc::new(ClaudeClientInner {
            outbound_tx,
            stderr,
            alive: AtomicBool::new(true),
            lifecycle,
        });

        let writer_inner = Arc::clone(&inner);
        tokio::spawn(async move {
            while let Some(line) = outbound_rx.recv().await {
                if writer.write_all(line.as_bytes()).await.is_err()
                    || writer.write_all(b"\n").await.is_err()
                    || writer.flush().await.is_err()
                {
                    writer_inner.alive.store(false, Ordering::SeqCst);
                    break;
                }
            }
        });

        let reader_inner = Arc::clone(&inner);
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(raw_line)) = lines.next_line().await {
                let trimmed = raw_line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                handle_inbound_value(&reader_inner, &event_tx, value);
            }

            reader_inner.alive.store(false, Ordering::SeqCst);
            let exit_code = if let Some(lifecycle) = &reader_inner.lifecycle {
                let mut guard = lifecycle.child.lock().await;
                if let Some(child) = guard.as_mut() {
                    child.try_wait().ok().flatten().and_then(|s| s.code())
                } else {
                    None
                }
            } else {
                None
            };
            let _ = event_tx.send(ClaudeInboundEvent::TransportClosed {
                exit_code,
                stderr_tail: reader_inner.stderr.redacted_tail(),
            });
        });

        (Self { inner }, event_rx)
    }

    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }

    pub fn stderr_tail(&self) -> String {
        self.inner.stderr.redacted_tail()
    }

    pub fn send_user_message(
        &self,
        text: &str,
        images: &[(String, String)],
    ) -> Result<(), ClaudeError> {
        let mut content = Vec::new();
        if !text.is_empty() {
            content.push(json!({
                "type": "text",
                "text": text,
            }));
        }
        for (mime, b64) in images {
            content.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": mime,
                    "data": b64,
                }
            }));
        }
        if content.is_empty() {
            content.push(json!({ "type": "text", "text": " " }));
        }

        let payload = json!({
            "type": "user",
            "message": {
                "role": "user",
                "content": content,
            }
        });
        let encoded =
            serde_json::to_string(&payload).map_err(|err| ClaudeError::Json(err.to_string()))?;
        self.inner
            .outbound_tx
            .send(encoded)
            .map_err(|_| ClaudeError::Io("Claude CLI stdin channel closed".to_string()))
    }

    pub fn send_interrupt(&self) -> Result<(), ClaudeError> {
        let payload = json!({
            "type": "control_request",
            "request_id": format!("int-{}", Uuid::new_v4()),
            "request": {
                "subtype": "interrupt"
            }
        });
        let encoded =
            serde_json::to_string(&payload).map_err(|err| ClaudeError::Json(err.to_string()))?;
        self.inner
            .outbound_tx
            .send(encoded)
            .map_err(|_| ClaudeError::Io("Claude CLI stdin channel closed".to_string()))
    }

    pub fn shutdown(&self) {
        self.inner.alive.store(false, Ordering::SeqCst);
        if let Some(lifecycle) = &self.inner.lifecycle {
            if let Ok(mut guard) = lifecycle.tree_guard.lock() {
                drop(guard.take());
            }
            let lifecycle = Arc::clone(lifecycle);
            tokio::spawn(async move {
                let mut child_guard = lifecycle.child.lock().await;
                if let Some(mut child) = child_guard.take() {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            });
        }
    }
}

fn handle_inbound_value(
    inner: &Arc<ClaudeClientInner>,
    event_tx: &mpsc::UnboundedSender<ClaudeInboundEvent>,
    value: Value,
) {
    let msg_type = value.get("type").and_then(Value::as_str).unwrap_or("");
    match msg_type {
        "system" => {
            let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
            if subtype == "init" {
                let init = parse_system_init(&value);
                let _ = event_tx.send(ClaudeInboundEvent::SystemInit(init));
            }
        }
        "stream_event" => {
            if let Some(event) = value.get("event") {
                handle_stream_event(event_tx, event);
            }
        }
        "assistant" => {
            if let Some(blocks) = value
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_array)
            {
                for block in blocks {
                    let btype = block.get("type").and_then(Value::as_str).unwrap_or("");
                    if btype == "tool_use" {
                        let call_id = block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let name = block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("tool")
                            .to_string();
                        let input = block.get("input").cloned().unwrap_or_else(|| json!({}));
                        let _ = event_tx.send(ClaudeInboundEvent::ToolUse {
                            call_id,
                            name,
                            input,
                        });
                    }
                }
            }
        }
        "user" => {
            if let Some(blocks) = value
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(Value::as_array)
            {
                for block in blocks {
                    if block.get("type").and_then(Value::as_str) == Some("tool_result") {
                        let call_id = block
                            .get("tool_use_id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let is_error = block
                            .get("is_error")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let content = extract_tool_result_text(block.get("content"));
                        let _ = event_tx.send(ClaudeInboundEvent::ToolResult {
                            call_id,
                            content,
                            is_error,
                        });
                    }
                }
            }
        }
        "control_request" => {
            let request_id = value
                .get("request_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let req = value.get("request");
            let subtype = req
                .and_then(|r| r.get("subtype"))
                .and_then(Value::as_str)
                .unwrap_or("");
            if subtype == "can_use_tool" && !request_id.is_empty() {
                let tool_name = req
                    .and_then(|r| r.get("tool_name"))
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_string();
                let input = req
                    .and_then(|r| r.get("input"))
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let description = req
                    .and_then(|r| r.get("description"))
                    .and_then(Value::as_str)
                    .map(ToString::to_string);

                let (tx, rx) = oneshot::channel::<ClaudePermissionDecision>();
                let outbound = inner.outbound_tx.clone();
                let reply_request_id = request_id.clone();
                let original_input = input.clone();
                tokio::spawn(async move {
                    let decision = rx.await.unwrap_or(ClaudePermissionDecision::Deny {
                        message: "Permission request was cancelled.".to_string(),
                    });
                    let response_body = match decision {
                        ClaudePermissionDecision::Allow { updated_input } => json!({
                            "behavior": "allow",
                            "updatedInput": updated_input.unwrap_or(original_input),
                        }),
                        ClaudePermissionDecision::Deny { message } => json!({
                            "behavior": "deny",
                            "message": message,
                        }),
                    };
                    let envelope = json!({
                        "type": "control_response",
                        "response": {
                            "subtype": "success",
                            "request_id": reply_request_id,
                            "response": response_body,
                        }
                    });
                    if let Ok(line) = serde_json::to_string(&envelope) {
                        let _ = outbound.send(line);
                    }
                });

                let _ = event_tx.send(ClaudeInboundEvent::PermissionRequest {
                    request: ClaudePermissionRequest {
                        request_id,
                        tool_name,
                        input,
                        description,
                    },
                    responder: ClaudePermissionResponder { tx: Some(tx) },
                });
            }
        }
        "result" => {
            let session_id = value
                .get("session_id")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let is_error = value
                .get("is_error")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || value
                    .get("subtype")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains("error"));
            let result_text = value
                .get("result")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let total_cost_usd = value
                .get("total_cost_usd")
                .or_else(|| value.get("cost_usd"))
                .and_then(Value::as_f64);
            let usage = value.get("usage");
            let input_tokens = usage
                .and_then(|u| u.get("input_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output_tokens = usage
                .and_then(|u| u.get("output_tokens"))
                .and_then(Value::as_u64)
                .unwrap_or(0);

            let _ = event_tx.send(ClaudeInboundEvent::TurnResult(ClaudeTurnResult {
                session_id,
                is_error,
                result_text,
                total_cost_usd,
                input_tokens,
                output_tokens,
            }));
        }
        _ => {}
    }
}

fn handle_stream_event(event_tx: &mpsc::UnboundedSender<ClaudeInboundEvent>, event: &Value) {
    let ev_type = event.get("type").and_then(Value::as_str).unwrap_or("");
    if ev_type == "content_block_delta" {
        if let Some(delta) = event.get("delta") {
            let dtype = delta.get("type").and_then(Value::as_str).unwrap_or("");
            match dtype {
                "text_delta" => {
                    if let Some(text) = delta.get("text").and_then(Value::as_str) {
                        if !text.is_empty() {
                            let _ = event_tx.send(ClaudeInboundEvent::TextDelta {
                                text: text.to_string(),
                            });
                        }
                    }
                }
                "thinking_delta" => {
                    if let Some(thinking) = delta.get("thinking").and_then(Value::as_str) {
                        if !thinking.is_empty() {
                            let _ = event_tx.send(ClaudeInboundEvent::ReasoningDelta {
                                text: thinking.to_string(),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn parse_system_init(value: &Value) -> ClaudeInitInfo {
    let session_id = value
        .get("session_id")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let active_model = value
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let mut models: Vec<ClaudeModelInfo> = Vec::new();
    if let Some(arr) = value.get("models").and_then(Value::as_array) {
        for item in arr {
            if let Some(s) = item.as_str() {
                let id = s.trim();
                if !id.is_empty() && !models.iter().any(|m| m.id == id) {
                    models.push(ClaudeModelInfo {
                        id: id.to_string(),
                        display_name: format_claude_model_name(id),
                    });
                }
            } else if let Some(obj) = item.as_object() {
                let id = obj
                    .get("id")
                    .or_else(|| obj.get("model"))
                    .or_else(|| obj.get("value"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if !id.is_empty() && !models.iter().any(|m| m.id == id) {
                    let display = obj
                        .get("displayName")
                        .or_else(|| obj.get("display_name"))
                        .or_else(|| obj.get("name"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToString::to_string)
                        .unwrap_or_else(|| format_claude_model_name(id));
                    models.push(ClaudeModelInfo {
                        id: id.to_string(),
                        display_name: display,
                    });
                }
            }
        }
    }

    if let Some(ref model_id) = active_model {
        if !models.iter().any(|m| &m.id == model_id) {
            models.insert(
                0,
                ClaudeModelInfo {
                    id: model_id.clone(),
                    display_name: format_claude_model_name(model_id),
                },
            );
        }
    }

    ClaudeInitInfo {
        session_id,
        model: active_model,
        models,
    }
}

fn format_claude_model_name(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return "Claude".to_string();
    }
    if trimmed.starts_with("claude-") {
        let parts: Vec<String> = trimmed
            .split('-')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let mut chars = p.chars();
                match chars.next() {
                    Some(first) if first.is_ascii_alphabetic() => {
                        format!("{}{}", first.to_ascii_uppercase(), chars.as_str())
                    }
                    _ => p.to_string(),
                }
            })
            .collect();
        return parts.join(" ");
    }
    trimmed.to_string()
}

fn extract_tool_result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                item.get("text")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

pub async fn probe_claude_auth_status(
    binary: &Path,
    claude_config_dir: Option<&Path>,
) -> Result<ClaudeAuthStatus, ClaudeError> {
    #[cfg(windows)]
    let mut cmd = {
        let is_batch = binary
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
        if is_batch {
            let mut c = tokio::process::Command::new("cmd.exe");
            c.arg("/C").arg(binary).args(["auth", "status"]);
            c
        } else {
            let mut c = tokio::process::Command::new(binary);
            c.args(["auth", "status"]);
            c
        }
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = tokio::process::Command::new(binary);
        c.args(["auth", "status"]);
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(dir) = claude_config_dir {
        cmd.env("CLAUDE_CONFIG_DIR", dir);
    }
    #[cfg(windows)]
    {
        cmd.creation_flags(crate::process::CREATE_NO_WINDOW);
    }

    let output = tokio::time::timeout(DEFAULT_CLAUDE_AUTH_TIMEOUT, cmd.output())
        .await
        .map_err(|_| ClaudeError::Timeout(DEFAULT_CLAUDE_AUTH_TIMEOUT.as_millis() as u64))?
        .map_err(|err| ClaudeError::SpawnFailed(err.to_string()))?;

    let stdout = String::from_utf8_lossy(&output.stdout);
    if let Some(status) = parse_claude_auth_status(&stdout) {
        return Ok(status);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    if let Some(status) = parse_claude_auth_status(&stderr) {
        return Ok(status);
    }

    Err(ClaudeError::Protocol(format!(
        "`claude auth status` did not return parseable JSON (exit {:?}).",
        output.status.code()
    )))
}

/// Discovers available models by spawning the official `claude` binary in an empty temporary
/// directory with `--no-session-persistence --setting-sources "" --tools "" --strict-mcp-config`
/// and reading its initial `system:init` frame. Never inspects `~/.claude` directly.
pub async fn discover_claude_models_from_init(
    binary: &Path,
    temp_cwd: &Path,
    claude_config_dir: Option<&Path>,
    timeout: Duration,
) -> Result<Vec<ClaudeModelInfo>, ClaudeError> {
    let args = build_claude_spawn_args(&ClaudeSpawnOptions {
        read_only_no_tools: true,
        ..Default::default()
    });
    let mut spec = AcpSpawnSpec::new(binary.to_path_buf(), args);
    spec.cwd = Some(temp_cwd.to_path_buf());
    spec.env.insert(
        "CLAUDE_CODE_DISABLE_ATTACHMENTS".to_string(),
        "1".to_string(),
    );
    if let Some(dir) = claude_config_dir {
        spec.env.insert(
            "CLAUDE_CONFIG_DIR".to_string(),
            dir.to_string_lossy().to_string(),
        );
    }

    let (client, mut events) = ClaudeStreamJsonClient::spawn(&spec)?;
    let discovered = tokio::time::timeout(timeout, async {
        while let Some(ev) = events.recv().await {
            match ev {
                ClaudeInboundEvent::SystemInit(init) => return Ok(init.models),
                ClaudeInboundEvent::TransportClosed { stderr_tail, .. } => {
                    return Err(ClaudeError::Protocol(if stderr_tail.is_empty() {
                        "Claude CLI exited before emitting system:init.".to_string()
                    } else {
                        format!("Claude CLI exited before emitting system:init: {stderr_tail}")
                    }));
                }
                _ => {}
            }
        }
        Err(ClaudeError::Protocol(
            "Claude CLI closed stdout before emitting system:init.".to_string(),
        ))
    })
    .await
    .map_err(|_| ClaudeError::Timeout(timeout.as_millis() as u64))?;

    client.shutdown();
    discovered
}
