use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::Child;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use crate::acp::process::{spawn_acp_process, spawn_stderr_drain, StderrRingBuffer};
use crate::acp::types::{
    AcpClientInfo, AcpConfigOption, AcpError, AcpInitializeResult, AcpPermissionOutcome,
    AcpPermissionRequest, AcpPromptBlock, AcpPromptResult, AcpSessionNewParams,
    AcpSessionNewResult, AcpSessionUpdate, AcpSpawnSpec, ACP_PROTOCOL_VERSION,
};
use crate::process::ProcessTreeGuard;

pub const DEFAULT_ACP_REQUEST_TIMEOUT: Duration = Duration::from_secs(45);
const CANCEL_GRACE_TIMEOUT: Duration = Duration::from_secs(2);

pub struct AcpPermissionResponder {
    rpc_id: Value,
    write_tx: mpsc::UnboundedSender<String>,
    replied: bool,
}

impl AcpPermissionResponder {
    fn new(rpc_id: Value, write_tx: mpsc::UnboundedSender<String>) -> Self {
        Self {
            rpc_id,
            write_tx,
            replied: false,
        }
    }

    pub fn respond(mut self, outcome: AcpPermissionOutcome) -> Result<(), AcpError> {
        self.replied = true;
        send_rpc_response(&self.write_tx, &self.rpc_id, outcome.to_rpc_result())
    }
}

impl Drop for AcpPermissionResponder {
    fn drop(&mut self) {
        if !self.replied {
            let _ = send_rpc_response(
                &self.write_tx,
                &self.rpc_id,
                AcpPermissionOutcome::Cancelled.to_rpc_result(),
            );
        }
    }
}

pub enum AcpInboundEvent {
    SessionUpdate {
        session_id: String,
        update: AcpSessionUpdate,
    },
    PermissionRequest {
        request: AcpPermissionRequest,
        responder: AcpPermissionResponder,
    },
    TransportClosed {
        exit_code: Option<i32>,
        stderr_tail: String,
    },
}

struct AcpProcessHandle {
    child: Mutex<Option<Child>>,
    tree_guard: Mutex<Option<ProcessTreeGuard>>,
}

impl AcpProcessHandle {
    fn kill_and_cleanup(&self) {
        if let Some(guard) = self.tree_guard.lock().expect("acp tree lock").take() {
            guard.kill_tree();
        }
        if let Some(mut child) = self.child.lock().expect("acp child lock").take() {
            let _ = child.start_kill();
        }
    }
}

impl Drop for AcpProcessHandle {
    fn drop(&mut self) {
        self.kill_and_cleanup();
    }
}

struct AcpClientInner {
    next_id: AtomicU64,
    alive: AtomicBool,
    write_tx: mpsc::UnboundedSender<String>,
    pending: Mutex<HashMap<String, oneshot::Sender<Result<Value, AcpError>>>>,
    stderr: StderrRingBuffer,
    process: Option<AcpProcessHandle>,
}

#[derive(Clone)]
pub struct AcpClient {
    inner: Arc<AcpClientInner>,
}

impl AcpClient {
    pub fn spawn(
        spec: &AcpSpawnSpec,
    ) -> Result<(Self, mpsc::UnboundedReceiver<AcpInboundEvent>), AcpError> {
        let mut spawned = spawn_acp_process(spec)?;
        let stdin = spawned
            .child
            .stdin
            .take()
            .ok_or_else(|| AcpError::SpawnFailed("ACP child missing stdin pipe".to_string()))?;
        let stdout =
            spawned.child.stdout.take().ok_or_else(|| {
                AcpError::SpawnFailed("ACP child missing stdout pipe".to_string())
            })?;
        let stderr_ring = StderrRingBuffer::default();
        if let Some(stderr) = spawned.child.stderr.take() {
            spawn_stderr_drain(stderr, stderr_ring.clone());
        }

        let process = AcpProcessHandle {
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
    ) -> (Self, mpsc::UnboundedReceiver<AcpInboundEvent>)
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
        process: Option<AcpProcessHandle>,
    ) -> (Self, mpsc::UnboundedReceiver<AcpInboundEvent>)
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<String>();
        let (event_tx, event_rx) = mpsc::unbounded_channel::<AcpInboundEvent>();

        let inner = Arc::new(AcpClientInner {
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            write_tx: write_tx.clone(),
            pending: Mutex::new(HashMap::new()),
            stderr,
            process,
        });

        // Writer task serializes every outbound JSON-RPC line sequentially onto stdin.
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

        // Reader task demultiplexes responses, notifications, and Agent->Client requests.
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
                    .expect("acp child lock")
                    .as_mut()
                    .and_then(|child| child.try_wait().ok().flatten())
                    .and_then(|status| status.code())
            });
            let stderr_tail = reader_inner.stderr.redacted_tail();
            let reason = if stderr_tail.is_empty() {
                "ACP process closed stdout".to_string()
            } else {
                format!("ACP process closed stdout: {stderr_tail}")
            };
            let drained: Vec<_> = {
                let mut guard = reader_inner.pending.lock().expect("acp pending lock");
                guard.drain().map(|(_, tx)| tx).collect()
            };
            for tx in drained {
                let _ = tx.send(Err(AcpError::TransportClosed(reason.clone())));
            }
            let _ = event_tx.send(AcpInboundEvent::TransportClosed {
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
            let mut guard = self.inner.pending.lock().expect("acp pending lock");
            guard.drain().map(|(_, tx)| tx).collect()
        };
        for tx in drained {
            let _ = tx.send(Err(AcpError::TransportClosed(
                "ACP client shut down".to_string(),
            )));
        }
    }

    pub async fn initialize(
        &self,
        client_info: AcpClientInfo,
        timeout: Duration,
    ) -> Result<AcpInitializeResult, AcpError> {
        if client_info.name.trim().is_empty() {
            return Err(AcpError::InvalidInput(
                "clientInfo.name must not be empty".to_string(),
            ));
        }
        let params = json!({
            "protocolVersion": ACP_PROTOCOL_VERSION,
            "clientInfo": {
                "name": client_info.name,
                "version": client_info.version,
            },
            "clientCapabilities": {
                "fs": {
                    "readTextFile": false,
                    "writeTextFile": false,
                },
                "terminal": false,
            }
        });
        let value = self.call("initialize", params, timeout).await?;
        AcpInitializeResult::from_rpc_value(value)
    }

    pub async fn authenticate(
        &self,
        method_id: &str,
        timeout: Duration,
    ) -> Result<Value, AcpError> {
        if method_id.trim().is_empty() {
            return Err(AcpError::InvalidInput(
                "authenticate methodId must not be empty".to_string(),
            ));
        }
        self.call(
            "authenticate",
            json!({
                "methodId": method_id,
            }),
            timeout,
        )
        .await
    }

    pub async fn session_new(
        &self,
        params: AcpSessionNewParams,
        timeout: Duration,
    ) -> Result<AcpSessionNewResult, AcpError> {
        if params.cwd.trim().is_empty() {
            return Err(AcpError::InvalidInput(
                "session/new cwd must not be empty".to_string(),
            ));
        }
        let value = self
            .call(
                "session/new",
                json!({
                    "cwd": params.cwd,
                    "mcpServers": params.mcp_servers,
                }),
                timeout,
            )
            .await?;
        AcpSessionNewResult::from_rpc_value(value)
    }

    pub async fn session_set_model(
        &self,
        session_id: &str,
        model_id: &str,
        timeout: Duration,
    ) -> Result<(), AcpError> {
        self.call(
            "session/set_model",
            json!({
                "sessionId": session_id,
                "modelId": model_id,
            }),
            timeout,
        )
        .await?;
        Ok(())
    }

    pub async fn session_set_config_option(
        &self,
        session_id: &str,
        config_id: &str,
        value: &str,
        timeout: Duration,
    ) -> Result<Vec<AcpConfigOption>, AcpError> {
        let res = self
            .call(
                "session/set_config_option",
                json!({
                    "sessionId": session_id,
                    "configId": config_id,
                    "value": value,
                }),
                timeout,
            )
            .await?;
        Ok(res
            .get("configOptions")
            .map(crate::acp::types::parse_config_options)
            .unwrap_or_default())
    }

    pub async fn session_set_mode(
        &self,
        session_id: &str,
        mode_id: &str,
        timeout: Duration,
    ) -> Result<(), AcpError> {
        self.call(
            "session/set_mode",
            json!({
                "sessionId": session_id,
                "modeId": mode_id,
            }),
            timeout,
        )
        .await?;
        Ok(())
    }

    pub fn session_cancel(&self, session_id: &str) -> Result<(), AcpError> {
        self.notify(
            "session/cancel",
            json!({
                "sessionId": session_id,
            }),
        )
    }

    pub async fn session_prompt(
        &self,
        session_id: &str,
        prompt: Vec<AcpPromptBlock>,
        cancel: CancellationToken,
        timeout: Duration,
    ) -> Result<AcpPromptResult, AcpError> {
        if cancel.is_cancelled() {
            return Err(AcpError::Cancelled);
        }
        let (id_key, rx) = self.send_request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": prompt,
            }),
        )?;

        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);
        tokio::pin!(rx);

        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                let _ = self.session_cancel(session_id);
                match tokio::time::timeout(CANCEL_GRACE_TIMEOUT, &mut rx).await {
                    Ok(Ok(Ok(val))) => Ok(AcpPromptResult::from_rpc_value(val)),
                    _ => {
                        self.inner.pending.lock().expect("acp pending lock").remove(&id_key);
                        Err(AcpError::Cancelled)
                    }
                }
            }
            () = &mut deadline => {
                let _ = self.session_cancel(session_id);
                self.inner.pending.lock().expect("acp pending lock").remove(&id_key);
                Err(AcpError::Timeout(timeout.as_millis() as u64))
            }
            res = &mut rx => {
                match res {
                    Ok(Ok(val)) => Ok(AcpPromptResult::from_rpc_value(val)),
                    Ok(Err(err)) => Err(err),
                    Err(_) => Err(AcpError::TransportClosed("ACP response channel dropped".to_string())),
                }
            }
        }
    }

    pub async fn call(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, AcpError> {
        let (id_key, rx) = self.send_request(method, params)?;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(AcpError::TransportClosed(
                "ACP response channel dropped".to_string(),
            )),
            Err(_) => {
                self.inner
                    .pending
                    .lock()
                    .expect("acp pending lock")
                    .remove(&id_key);
                Err(AcpError::Timeout(timeout.as_millis() as u64))
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), AcpError> {
        if !self.is_alive() {
            return Err(AcpError::TransportClosed(
                "ACP transport is closed".to_string(),
            ));
        }
        let line = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
        .map_err(|err| AcpError::Protocol(format!("failed to serialize notification: {err}")))?;
        self.inner
            .write_tx
            .send(line)
            .map_err(|_| AcpError::TransportClosed("ACP writer closed".to_string()))
    }

    fn send_request(
        &self,
        method: &str,
        params: Value,
    ) -> Result<(String, oneshot::Receiver<Result<Value, AcpError>>), AcpError> {
        if !self.is_alive() {
            return Err(AcpError::TransportClosed(
                "ACP transport is closed".to_string(),
            ));
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let id_key = id.to_string();
        let (tx, rx) = oneshot::channel();
        {
            let mut guard = self.inner.pending.lock().expect("acp pending lock");
            guard.insert(id_key.clone(), tx);
        }
        let payload = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .map_err(|err| AcpError::Protocol(format!("failed to serialize request: {err}")))?;

        if self.inner.write_tx.send(payload).is_err() {
            self.inner
                .pending
                .lock()
                .expect("acp pending lock")
                .remove(&id_key);
            return Err(AcpError::TransportClosed("ACP writer closed".to_string()));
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
) -> Result<(), AcpError> {
    let line = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    }))
    .map_err(|err| AcpError::Protocol(format!("failed to serialize response: {err}")))?;
    write_tx
        .send(line)
        .map_err(|_| AcpError::TransportClosed("ACP writer closed".to_string()))
}

fn send_rpc_error(
    write_tx: &mpsc::UnboundedSender<String>,
    id: &Value,
    code: i64,
    message: &str,
) -> Result<(), AcpError> {
    let line = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    }))
    .map_err(|err| AcpError::Protocol(format!("failed to serialize error response: {err}")))?;
    write_tx
        .send(line)
        .map_err(|_| AcpError::TransportClosed("ACP writer closed".to_string()))
}

fn handle_inbound_message(
    inner: &Arc<AcpClientInner>,
    write_tx: &mpsc::UnboundedSender<String>,
    event_tx: &mpsc::UnboundedSender<AcpInboundEvent>,
    msg: Value,
) {
    let method = msg
        .get("method")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let id = msg.get("id").cloned().filter(|v| !v.is_null());

    match (method, id) {
        // Response to a Client -> Agent request
        (None, Some(rpc_id)) => {
            let Some(key) = canonical_rpc_id_key(&rpc_id) else {
                return;
            };
            let tx = inner.pending.lock().expect("acp pending lock").remove(&key);
            if let Some(tx) = tx {
                if let Some(err_obj) = msg.get("error").and_then(Value::as_object) {
                    let code = err_obj
                        .get("code")
                        .and_then(Value::as_i64)
                        .unwrap_or(-32000);
                    let message = err_obj
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown ACP error")
                        .to_string();
                    let data = err_obj.get("data").cloned();
                    let _ = tx.send(Err(AcpError::Rpc {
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
        // Agent -> Client interactive request
        (Some(method_name), Some(rpc_id)) => {
            if method_name == "session/request_permission" {
                let params = msg.get("params").cloned().unwrap_or(Value::Null);
                match AcpPermissionRequest::from_rpc_params(rpc_id.clone(), &params) {
                    Ok(request) => {
                        let responder = AcpPermissionResponder::new(rpc_id, write_tx.clone());
                        let _ = event_tx
                            .send(AcpInboundEvent::PermissionRequest { request, responder });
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
        // Agent -> Client notification
        (Some(method_name), None) => {
            if method_name == "session/update" {
                if let Some(params) = msg.get("params").and_then(Value::as_object) {
                    let session_id = params
                        .get("sessionId")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if let Some(raw_update) = params.get("update").cloned() {
                        let update = AcpSessionUpdate::from_update_value(raw_update);
                        let _ =
                            event_tx.send(AcpInboundEvent::SessionUpdate { session_id, update });
                    }
                }
            }
        }
        (None, None) => {}
    }
}
