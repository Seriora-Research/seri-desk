use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot};

use crate::acp::process::{spawn_acp_process, spawn_stderr_drain, StderrRingBuffer};
use crate::acp::types::AcpSpawnSpec;
use crate::codex_app_server::types::{
    CodexAccountInfo, CodexApprovalDecision, CodexApprovalKind, CodexApprovalRequest,
    CodexClientInfo, CodexDynamicToolCallRequest, CodexError, CodexInitializeResult,
    CodexLoginStartResult, CodexModelInfo, CodexModelListPage, CodexPlanEntry, CodexThreadHandle,
    CodexThreadStartParams, CodexTurnHandle, CodexTurnStartParams,
};
use crate::process::ProcessTreeGuard;

pub const DEFAULT_CODEX_REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_MODEL_LIST_PAGES: usize = 16;

pub struct CodexApprovalResponder {
    rpc_id: Value,
    write_tx: mpsc::UnboundedSender<String>,
    replied: bool,
}

impl CodexApprovalResponder {
    fn new(rpc_id: Value, write_tx: mpsc::UnboundedSender<String>) -> Self {
        Self {
            rpc_id,
            write_tx,
            replied: false,
        }
    }

    pub fn respond(mut self, decision: CodexApprovalDecision) -> Result<(), CodexError> {
        self.replied = true;
        send_rpc_response(&self.write_tx, &self.rpc_id, decision.to_rpc_result())
    }
}

impl Drop for CodexApprovalResponder {
    fn drop(&mut self) {
        if !self.replied {
            let _ = send_rpc_response(
                &self.write_tx,
                &self.rpc_id,
                CodexApprovalDecision::Cancel.to_rpc_result(),
            );
        }
    }
}

pub struct CodexDynamicToolCallResponder {
    rpc_id: Value,
    write_tx: mpsc::UnboundedSender<String>,
    replied: bool,
}

impl CodexDynamicToolCallResponder {
    fn new(rpc_id: Value, write_tx: mpsc::UnboundedSender<String>) -> Self {
        Self {
            rpc_id,
            write_tx,
            replied: false,
        }
    }

    pub fn respond(mut self, success: bool, text: String) -> Result<(), CodexError> {
        self.replied = true;
        send_rpc_response(
            &self.write_tx,
            &self.rpc_id,
            json!({
                "success": success,
                "contentItems": [{
                    "type": "inputText",
                    "text": text,
                }]
            }),
        )
    }
}

impl Drop for CodexDynamicToolCallResponder {
    fn drop(&mut self) {
        if !self.replied {
            let _ = send_rpc_response(
                &self.write_tx,
                &self.rpc_id,
                json!({
                    "success": false,
                    "contentItems": [{
                        "type": "inputText",
                        "text": "Dynamic tool call cancelled."
                    }]
                }),
            );
        }
    }
}

pub enum CodexInboundEvent {
    AgentMessageDelta {
        thread_id: String,
        turn_id: String,
        item_id: String,
        text: String,
    },
    ReasoningDelta {
        thread_id: String,
        turn_id: String,
        item_id: String,
        text: String,
    },
    ItemStarted {
        thread_id: String,
        turn_id: String,
        item_id: String,
        item_type: String,
        title: String,
        arguments_json: String,
    },
    ItemCompleted {
        thread_id: String,
        turn_id: String,
        item_id: String,
        item_type: String,
        output_preview: String,
        is_error: bool,
    },
    PlanUpdated {
        thread_id: String,
        entries: Vec<CodexPlanEntry>,
    },
    TurnCompleted {
        thread_id: String,
        turn_id: String,
        status: String,
        error_message: Option<String>,
        input_tokens: u64,
        output_tokens: u64,
    },
    AccountLoginCompleted {
        login_id: Option<String>,
        success: bool,
        error: Option<String>,
    },
    ApprovalRequest {
        request: CodexApprovalRequest,
        responder: CodexApprovalResponder,
    },
    DynamicToolCall {
        request: CodexDynamicToolCallRequest,
        responder: CodexDynamicToolCallResponder,
    },
    TransportClosed {
        exit_code: Option<i32>,
        stderr_tail: String,
    },
}

struct CodexProcessHandle {
    child: Mutex<Option<Child>>,
    tree_guard: Mutex<Option<ProcessTreeGuard>>,
}

impl CodexProcessHandle {
    fn kill_and_cleanup(&self) {
        if let Some(guard) = self.tree_guard.lock().expect("codex tree lock").take() {
            guard.kill_tree();
        }
        if let Some(mut child) = self.child.lock().expect("codex child lock").take() {
            let _ = child.start_kill();
        }
    }
}

impl Drop for CodexProcessHandle {
    fn drop(&mut self) {
        self.kill_and_cleanup();
    }
}

struct CodexClientInner {
    next_id: AtomicU64,
    alive: AtomicBool,
    write_tx: mpsc::UnboundedSender<String>,
    pending: Mutex<HashMap<String, oneshot::Sender<Result<Value, CodexError>>>>,
    stderr: StderrRingBuffer,
    process: Option<CodexProcessHandle>,
}

#[derive(Clone)]
pub struct CodexAppServerClient {
    inner: Arc<CodexClientInner>,
}

impl CodexAppServerClient {
    pub fn spawn(
        spec: &AcpSpawnSpec,
    ) -> Result<(Self, mpsc::UnboundedReceiver<CodexInboundEvent>), CodexError> {
        let mut spawned =
            spawn_acp_process(spec).map_err(|err| CodexError::SpawnFailed(err.to_string()))?;
        let stdin = spawned.child.stdin.take().ok_or_else(|| {
            CodexError::SpawnFailed("Codex app-server child missing stdin pipe".to_string())
        })?;
        let stdout = spawned.child.stdout.take().ok_or_else(|| {
            CodexError::SpawnFailed("Codex app-server child missing stdout pipe".to_string())
        })?;
        let stderr_ring = StderrRingBuffer::default();
        if let Some(stderr) = spawned.child.stderr.take() {
            spawn_stderr_drain(stderr, stderr_ring.clone());
        }

        let process = CodexProcessHandle {
            child: Mutex::new(Some(spawned.child)),
            tree_guard: Mutex::new(spawned.tree_guard),
        };

        Ok(Self::from_io_with_process(
            stdout,
            stdin,
            stderr_ring,
            Some(process),
        ))
    }

    pub fn from_io<R, W>(
        reader: R,
        writer: W,
        stderr: StderrRingBuffer,
    ) -> (Self, mpsc::UnboundedReceiver<CodexInboundEvent>)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_process(reader, writer, stderr, None)
    }

    fn from_io_with_process<R, W>(
        reader: R,
        mut writer: W,
        stderr: StderrRingBuffer,
        process: Option<CodexProcessHandle>,
    ) -> (Self, mpsc::UnboundedReceiver<CodexInboundEvent>)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<String>();
        let (event_tx, event_rx) = mpsc::unbounded_channel::<CodexInboundEvent>();

        let inner = Arc::new(CodexClientInner {
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            write_tx: write_tx.clone(),
            pending: Mutex::new(HashMap::new()),
            stderr,
            process,
        });

        tokio::spawn(async move {
            while let Some(line) = write_rx.recv().await {
                if writer.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
                if writer.write_all(b"\n").await.is_err() {
                    break;
                }
                if writer.flush().await.is_err() {
                    break;
                }
            }
            let _ = writer.shutdown().await;
        });

        let reader_inner = Arc::clone(&inner);
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                handle_inbound_message(&reader_inner, &write_tx, &event_tx, msg);
            }

            reader_inner.alive.store(false, Ordering::SeqCst);
            let exit_code = reader_inner.process.as_ref().and_then(|proc| {
                proc.child
                    .lock()
                    .expect("codex child lock")
                    .as_mut()
                    .and_then(|child| child.try_wait().ok().flatten())
                    .and_then(|status| status.code())
            });
            let stderr_tail = reader_inner.stderr.redacted_tail();
            let reason = if stderr_tail.is_empty() {
                "Codex app-server closed stdout".to_string()
            } else {
                format!("Codex app-server closed stdout: {stderr_tail}")
            };
            let drained: Vec<_> = {
                let mut guard = reader_inner.pending.lock().expect("codex pending lock");
                guard.drain().map(|(_, tx)| tx).collect()
            };
            for tx in drained {
                let _ = tx.send(Err(CodexError::TransportClosed(reason.clone())));
            }
            let _ = event_tx.send(CodexInboundEvent::TransportClosed {
                exit_code,
                stderr_tail,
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

    pub fn shutdown(&self) {
        self.inner.alive.store(false, Ordering::SeqCst);
        if let Some(process) = &self.inner.process {
            process.kill_and_cleanup();
        }
        let drained: Vec<_> = {
            let mut guard = self.inner.pending.lock().expect("codex pending lock");
            guard.drain().map(|(_, tx)| tx).collect()
        };
        for tx in drained {
            let _ = tx.send(Err(CodexError::TransportClosed(
                "Codex app-server client shut down".to_string(),
            )));
        }
    }

    pub async fn initialize(
        &self,
        client_info: CodexClientInfo,
        timeout: Duration,
    ) -> Result<CodexInitializeResult, CodexError> {
        if client_info.name.trim().is_empty() {
            return Err(CodexError::InvalidInput(
                "clientInfo.name must not be empty".to_string(),
            ));
        }
        let value = self
            .call(
                "initialize",
                json!({
                    "clientInfo": {
                        "name": client_info.name,
                        "title": client_info.title,
                        "version": client_info.version,
                    },
                    "capabilities": {
                        "experimentalApi": true,
                    }
                }),
                timeout,
            )
            .await?;
        self.notify("initialized", json!({}))?;
        Ok(CodexInitializeResult::from_rpc_value(value))
    }

    pub async fn account_read(
        &self,
        refresh_token: bool,
        timeout: Duration,
    ) -> Result<CodexAccountInfo, CodexError> {
        let value = self
            .call(
                "account/read",
                json!({ "refreshToken": refresh_token }),
                timeout,
            )
            .await?;
        Ok(CodexAccountInfo::from_rpc_value(&value))
    }

    pub async fn account_login_start_chatgpt(
        &self,
        timeout: Duration,
    ) -> Result<CodexLoginStartResult, CodexError> {
        let value = self
            .call("account/login/start", json!({ "type": "chatgpt" }), timeout)
            .await?;
        CodexLoginStartResult::from_rpc_value(&value)
    }

    pub async fn account_logout(&self, timeout: Duration) -> Result<(), CodexError> {
        self.call("account/logout", json!({}), timeout).await?;
        Ok(())
    }

    pub async fn model_list(&self, timeout: Duration) -> Result<Vec<CodexModelInfo>, CodexError> {
        let mut models = Vec::new();
        let mut cursor: Option<String> = None;

        for _ in 0..MAX_MODEL_LIST_PAGES {
            let params = match &cursor {
                Some(c) => json!({ "cursor": c }),
                None => json!({}),
            };
            let value = self.call("model/list", params, timeout).await?;
            let page = CodexModelListPage::from_rpc_value(&value);
            models.extend(page.models);
            match page.next_cursor {
                Some(next) if Some(&next) != cursor.as_ref() => cursor = Some(next),
                _ => break,
            }
        }
        Ok(models)
    }

    pub async fn thread_start(
        &self,
        params: CodexThreadStartParams,
        timeout: Duration,
    ) -> Result<CodexThreadHandle, CodexError> {
        if params.cwd.trim().is_empty() {
            return Err(CodexError::InvalidInput(
                "thread/start cwd must not be empty".to_string(),
            ));
        }
        let mut payload = serde_json::Map::new();
        payload.insert("cwd".to_string(), Value::String(params.cwd));
        payload.insert(
            "approvalPolicy".to_string(),
            Value::String(params.approval_policy.as_str().to_string()),
        );
        payload.insert(
            "sandbox".to_string(),
            Value::String(params.sandbox.as_str().to_string()),
        );
        if params.ephemeral {
            payload.insert("ephemeral".to_string(), Value::Bool(true));
        }
        if let Some(model) = params.model.filter(|m| !m.trim().is_empty()) {
            payload.insert("model".to_string(), Value::String(model));
        }
        if let Some(instructions) = params
            .developer_instructions
            .filter(|s| !s.trim().is_empty())
        {
            payload.insert(
                "developerInstructions".to_string(),
                Value::String(instructions),
            );
        }
        if !params.dynamic_tools.is_empty() {
            payload.insert(
                "dynamicTools".to_string(),
                Value::Array(
                    params
                        .dynamic_tools
                        .iter()
                        .map(crate::codex_app_server::types::CodexDynamicToolSpec::to_rpc_value)
                        .collect(),
                ),
            );
        }
        let value = self
            .call("thread/start", Value::Object(payload), timeout)
            .await?;
        CodexThreadHandle::from_rpc_value(&value)
    }

    pub async fn thread_resume(
        &self,
        thread_id: &str,
        cwd: &str,
        timeout: Duration,
    ) -> Result<CodexThreadHandle, CodexError> {
        let value = self
            .call(
                "thread/resume",
                json!({
                    "threadId": thread_id,
                    "cwd": cwd,
                }),
                timeout,
            )
            .await?;
        CodexThreadHandle::from_rpc_value(&value).or_else(|_| {
            Ok(CodexThreadHandle {
                thread_id: thread_id.to_string(),
            })
        })
    }

    pub async fn turn_start(
        &self,
        params: CodexTurnStartParams,
        timeout: Duration,
    ) -> Result<CodexTurnHandle, CodexError> {
        let input: Vec<Value> = params.input.iter().map(|b| b.to_rpc_value()).collect();
        let mut payload = serde_json::Map::new();
        payload.insert("threadId".to_string(), Value::String(params.thread_id));
        payload.insert("input".to_string(), Value::Array(input));
        if let Some(model) = params.model.filter(|m| !m.trim().is_empty()) {
            payload.insert("model".to_string(), Value::String(model));
        }
        if let Some(effort) = params.effort.filter(|e| !e.trim().is_empty()) {
            payload.insert("effort".to_string(), Value::String(effort));
        }
        if let Some(cwd) = params.cwd.filter(|c| !c.trim().is_empty()) {
            payload.insert("cwd".to_string(), Value::String(cwd));
        }
        if let Some(policy) = params.approval_policy {
            payload.insert(
                "approvalPolicy".to_string(),
                Value::String(policy.as_str().to_string()),
            );
        }
        if let Some(sandbox) = params.sandbox {
            payload.insert(
                "sandbox".to_string(),
                Value::String(sandbox.as_str().to_string()),
            );
        }
        let value = self
            .call("turn/start", Value::Object(payload), timeout)
            .await?;
        CodexTurnHandle::from_rpc_value(&value)
    }

    pub async fn turn_interrupt(
        &self,
        thread_id: &str,
        turn_id: &str,
        timeout: Duration,
    ) -> Result<(), CodexError> {
        self.call(
            "turn/interrupt",
            json!({
                "threadId": thread_id,
                "turnId": turn_id,
            }),
            timeout,
        )
        .await?;
        Ok(())
    }

    pub async fn call(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, CodexError> {
        let (id_key, rx) = self.send_request(method, params)?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(CodexError::TransportClosed(
                "Codex app-server response channel dropped".to_string(),
            )),
            Err(_) => {
                self.inner
                    .pending
                    .lock()
                    .expect("codex pending lock")
                    .remove(&id_key);
                Err(CodexError::Timeout(timeout.as_millis() as u64))
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), CodexError> {
        if !self.is_alive() {
            return Err(CodexError::TransportClosed(
                "Codex app-server transport is closed".to_string(),
            ));
        }
        let line = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
        .map_err(|err| CodexError::Protocol(format!("failed to serialize notification: {err}")))?;
        self.inner
            .write_tx
            .send(line)
            .map_err(|_| CodexError::TransportClosed("Codex app-server writer closed".to_string()))
    }

    fn send_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<(String, oneshot::Receiver<Result<Value, CodexError>>), CodexError> {
        if !self.is_alive() {
            return Err(CodexError::TransportClosed(
                "Codex app-server transport is closed".to_string(),
            ));
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let id_key = id.to_string();
        let (tx, rx) = oneshot::channel();
        {
            let mut guard = self.inner.pending.lock().expect("codex pending lock");
            guard.insert(id_key.clone(), tx);
        }
        let payload = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .map_err(|err| CodexError::Protocol(format!("failed to serialize request: {err}")))?;

        if self.inner.write_tx.send(payload).is_err() {
            self.inner
                .pending
                .lock()
                .expect("codex pending lock")
                .remove(&id_key);
            return Err(CodexError::TransportClosed(
                "Codex app-server writer closed".to_string(),
            ));
        }

        Ok((id_key, rx))
    }
}

fn canonical_rpc_id_key(id: &Value) -> Option<String> {
    match id {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

fn send_rpc_response(
    write_tx: &mpsc::UnboundedSender<String>,
    id: &Value,
    result: Value,
) -> Result<(), CodexError> {
    let line = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
    .map_err(|err| CodexError::Protocol(format!("failed to serialize response: {err}")))?;
    write_tx
        .send(line)
        .map_err(|_| CodexError::TransportClosed("Codex app-server writer closed".to_string()))
}

fn send_rpc_error(
    write_tx: &mpsc::UnboundedSender<String>,
    id: &Value,
    code: i64,
    message: &str,
) -> Result<(), CodexError> {
    let line = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    }))
    .map_err(|err| CodexError::Protocol(format!("failed to serialize error response: {err}")))?;
    write_tx
        .send(line)
        .map_err(|_| CodexError::TransportClosed("Codex app-server writer closed".to_string()))
}

fn handle_inbound_message(
    inner: &Arc<CodexClientInner>,
    write_tx: &mpsc::UnboundedSender<String>,
    event_tx: &mpsc::UnboundedSender<CodexInboundEvent>,
    msg: Value,
) {
    let method = msg
        .get("method")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let id = msg.get("id").cloned().filter(|v| !v.is_null());

    match (method, id) {
        (None, Some(rpc_id)) => {
            let Some(key) = canonical_rpc_id_key(&rpc_id) else {
                return;
            };
            let tx = inner
                .pending
                .lock()
                .expect("codex pending lock")
                .remove(&key);
            if let Some(tx) = tx {
                if let Some(err_obj) = msg.get("error").and_then(Value::as_object) {
                    let code = err_obj
                        .get("code")
                        .and_then(Value::as_i64)
                        .unwrap_or(-32000);
                    let message = err_obj
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown Codex app-server error")
                        .to_string();
                    let data = err_obj.get("data").cloned();
                    let _ = tx.send(Err(CodexError::Rpc {
                        code,
                        message,
                        data,
                    }));
                } else {
                    let result = msg.get("result").cloned().unwrap_or(Value::Null);
                    let _ = tx.send(Ok(result));
                }
            }
        }
        (Some(method_name), Some(rpc_id)) => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            let approval_kind = match method_name.as_str() {
                "item/commandExecution/requestApproval" => {
                    Some(CodexApprovalKind::CommandExecution)
                }
                "item/fileChange/requestApproval" => Some(CodexApprovalKind::FileChange),
                _ => None,
            };
            if let Some(kind) = approval_kind {
                match CodexApprovalRequest::from_rpc_params(rpc_id.clone(), kind, &params) {
                    Ok(request) => {
                        let responder = CodexApprovalResponder::new(rpc_id, write_tx.clone());
                        let _ = event_tx
                            .send(CodexInboundEvent::ApprovalRequest { request, responder });
                    }
                    Err(err) => {
                        let _ = send_rpc_error(write_tx, &rpc_id, -32602, &err.to_string());
                    }
                }
            } else if method_name == "item/tool/call" {
                match CodexDynamicToolCallRequest::from_rpc_params(rpc_id.clone(), &params) {
                    Ok(request) => {
                        let responder =
                            CodexDynamicToolCallResponder::new(rpc_id, write_tx.clone());
                        let _ = event_tx
                            .send(CodexInboundEvent::DynamicToolCall { request, responder });
                    }
                    Err(err) => {
                        let _ = send_rpc_error(write_tx, &rpc_id, -32602, &err.to_string());
                    }
                }
            } else {
                let _ = send_rpc_error(
                    write_tx,
                    &rpc_id,
                    -32601,
                    &format!("Method '{method_name}' is not supported by client"),
                );
            }
        }
        (Some(method_name), None) => {
            let params = msg.get("params").cloned().unwrap_or(Value::Null);
            if let Some(event) = parse_notification(&method_name, &params) {
                let _ = event_tx.send(event);
            }
        }
        (None, None) => {}
    }
}

fn str_field(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

fn parse_notification(method: &str, params: &Value) -> Option<CodexInboundEvent> {
    let obj = params.as_object()?;
    let thread_id = str_field(obj, &["threadId", "thread_id"]);
    let turn_id = str_field(obj, &["turnId", "turn_id"]);
    let item_id = str_field(obj, &["itemId", "item_id"]);

    match method {
        "item/agentMessage/delta" => {
            let text = str_field(obj, &["delta", "text"]);
            if text.is_empty() {
                return None;
            }
            Some(CodexInboundEvent::AgentMessageDelta {
                thread_id,
                turn_id,
                item_id,
                text,
            })
        }
        "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
            let text = str_field(obj, &["delta", "text"]);
            if text.is_empty() {
                return None;
            }
            Some(CodexInboundEvent::ReasoningDelta {
                thread_id,
                turn_id,
                item_id,
                text,
            })
        }
        "item/started" => {
            let item = obj.get("item")?.as_object()?;
            let item_type = str_field(item, &["type"]);
            if matches!(
                item_type.as_str(),
                "agentMessage" | "userMessage" | "reasoning" | "dynamicToolCall" | ""
            ) {
                return None;
            }
            let resolved_id = {
                let id = str_field(item, &["id"]);
                if id.is_empty() {
                    item_id
                } else {
                    id
                }
            };
            let title = match item_type.as_str() {
                "commandExecution" => {
                    let cmd = str_field(item, &["command"]);
                    if cmd.is_empty() {
                        "Shell command".to_string()
                    } else {
                        cmd
                    }
                }
                "fileChange" => "Edit files".to_string(),
                "mcpToolCall" => {
                    let tool = str_field(item, &["tool", "name"]);
                    if tool.is_empty() {
                        "MCP tool".to_string()
                    } else {
                        tool
                    }
                }
                other => other.to_string(),
            };
            let arguments_json = serde_json::to_string(item).unwrap_or_else(|_| "{}".to_string());
            Some(CodexInboundEvent::ItemStarted {
                thread_id,
                turn_id,
                item_id: resolved_id,
                item_type,
                title,
                arguments_json,
            })
        }
        "item/completed" => {
            let item = obj.get("item")?.as_object()?;
            let item_type = str_field(item, &["type"]);
            if matches!(
                item_type.as_str(),
                "agentMessage" | "userMessage" | "reasoning" | "dynamicToolCall" | ""
            ) {
                return None;
            }
            let resolved_id = {
                let id = str_field(item, &["id"]);
                if id.is_empty() {
                    item_id
                } else {
                    id
                }
            };
            let status = str_field(item, &["status"]);
            let is_error = matches!(status.as_str(), "failed" | "declined" | "error")
                || item
                    .get("exitCode")
                    .and_then(Value::as_i64)
                    .is_some_and(|c| c != 0);
            let output_preview = item
                .get("aggregatedOutput")
                .or_else(|| item.get("output"))
                .or_else(|| item.get("result"))
                .and_then(|v| {
                    v.as_str()
                        .map(ToString::to_string)
                        .or_else(|| serde_json::to_string(v).ok())
                })
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| {
                    if status.is_empty() {
                        "completed".to_string()
                    } else {
                        status
                    }
                });
            Some(CodexInboundEvent::ItemCompleted {
                thread_id,
                turn_id,
                item_id: resolved_id,
                item_type,
                output_preview,
                is_error,
            })
        }
        "turn/plan/updated" => {
            let entries = obj
                .get("plan")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| {
                            let o = e.as_object()?;
                            let step = str_field(o, &["step", "content"]);
                            if step.is_empty() {
                                return None;
                            }
                            let status = str_field(o, &["status"]);
                            Some(CodexPlanEntry { step, status })
                        })
                        .collect()
                })
                .unwrap_or_default();
            Some(CodexInboundEvent::PlanUpdated { thread_id, entries })
        }
        "turn/completed" => {
            let turn = obj.get("turn").and_then(Value::as_object);
            let resolved_turn_id = turn
                .and_then(|t| t.get("id").and_then(Value::as_str))
                .map(ToString::to_string)
                .filter(|s| !s.is_empty())
                .unwrap_or(turn_id);
            let status = turn
                .and_then(|t| t.get("status").and_then(Value::as_str))
                .or_else(|| obj.get("status").and_then(Value::as_str))
                .unwrap_or("completed")
                .to_string();
            let error_message = turn
                .and_then(|t| t.get("error"))
                .or_else(|| obj.get("error"))
                .and_then(|e| {
                    e.as_str().map(ToString::to_string).or_else(|| {
                        e.get("message")
                            .and_then(Value::as_str)
                            .map(ToString::to_string)
                    })
                });
            let usage = obj
                .get("usage")
                .or_else(|| turn.and_then(|t| t.get("usage")))
                .and_then(Value::as_object);
            let input_tokens = usage
                .and_then(|u| u.get("inputTokens").or_else(|| u.get("input_tokens")))
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output_tokens = usage
                .and_then(|u| u.get("outputTokens").or_else(|| u.get("output_tokens")))
                .and_then(Value::as_u64)
                .unwrap_or(0);

            Some(CodexInboundEvent::TurnCompleted {
                thread_id,
                turn_id: resolved_turn_id,
                status,
                error_message,
                input_tokens,
                output_tokens,
            })
        }
        "account/login/completed" => {
            let login_id = obj
                .get("loginId")
                .or_else(|| obj.get("login_id"))
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let success = obj.get("success").and_then(Value::as_bool).unwrap_or(false);
            let error = obj
                .get("error")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .map(ToString::to_string);
            Some(CodexInboundEvent::AccountLoginCompleted {
                login_id,
                success,
                error,
            })
        }
        _ => None,
    }
}
