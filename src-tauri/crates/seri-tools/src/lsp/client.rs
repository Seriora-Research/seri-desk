use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use seri_core::{AcpProcessTreeGuard, StderrRingBuffer};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio_util::sync::CancellationToken;

use crate::error::ToolError;
use crate::lsp::types::{
    file_uri_to_path, normalize_uri_key, path_to_file_uri, LspDiagnostic, LspLanguage, LspLocation,
    LspSeverity,
};

pub const DEFAULT_LSP_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_LSP_FRAME_BYTES: usize = 16 * 1024 * 1024;

struct LspProcessHandle {
    child: Mutex<Option<Child>>,
    tree_guard: Mutex<Option<AcpProcessTreeGuard>>,
}

impl LspProcessHandle {
    fn kill_and_cleanup(&self) {
        if let Some(guard) = self.tree_guard.lock().expect("lsp tree lock").take() {
            guard.kill_tree();
        }
        if let Some(mut child) = self.child.lock().expect("lsp child lock").take() {
            let _ = child.start_kill();
        }
    }
}

impl Drop for LspProcessHandle {
    fn drop(&mut self) {
        self.kill_and_cleanup();
    }
}

struct DiagnosticEntry {
    generation: u64,
    diagnostics: Vec<LspDiagnostic>,
}

const RACY_MTIME_WINDOW_NS: u128 = 2_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileDiskStamp {
    pub(crate) mtime_ns: Option<u128>,
    pub(crate) len: u64,
}

impl FileDiskStamp {
    pub(crate) fn from_metadata(meta: &std::fs::Metadata) -> Self {
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos());
        Self {
            mtime_ns,
            len: meta.len(),
        }
    }

    pub(crate) fn is_outside_racy_window(&self) -> bool {
        let Some(mtime_ns) = self.mtime_ns else {
            return false;
        };
        let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
            return false;
        };
        now.as_nanos().saturating_sub(mtime_ns) >= RACY_MTIME_WINDOW_NS
    }
}

struct SyncedDocument {
    version: i32,
    content_hash: [u8; 32],
    disk_stamp: Option<FileDiskStamp>,
}

struct LspClientInner {
    language: LspLanguage,
    server_name: String,
    workspace_root: PathBuf,
    next_id: AtomicU64,
    alive: AtomicBool,
    write_tx: mpsc::UnboundedSender<String>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    opened_docs: Mutex<HashMap<String, SyncedDocument>>,
    diagnostics: Mutex<HashMap<String, DiagnosticEntry>>,
    diag_gen_counter: AtomicU64,
    diag_notify: Notify,
    stderr: StderrRingBuffer,
    process: Option<LspProcessHandle>,
}

#[derive(Clone)]
pub struct LspClient {
    inner: Arc<LspClientInner>,
}

impl LspClient {
    pub fn spawn(
        program: &Path,
        args: &[&str],
        workspace_root: &Path,
        language: LspLanguage,
    ) -> Result<Self, ToolError> {
        let mut cmd = Command::new(program);
        cmd.args(args)
            .current_dir(workspace_root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }

        #[cfg(unix)]
        {
            unsafe {
                cmd.pre_exec(|| {
                    libc::setpgid(0, 0);
                    Ok(())
                });
            }
        }

        let mut child = cmd.spawn().map_err(|err| {
            ToolError::Execution(format!(
                "failed to spawn LSP server '{}': {err}",
                program.display()
            ))
        })?;
        let tree_guard = AcpProcessTreeGuard::attach(&child);
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| ToolError::Execution("LSP server missing stdin pipe".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ToolError::Execution("LSP server missing stdout pipe".to_string()))?;
        let stderr_ring = StderrRingBuffer::default();
        if let Some(mut stderr) = child.stderr.take() {
            let buf = stderr_ring.clone();
            tokio::spawn(async move {
                let mut chunk = [0u8; 4096];
                loop {
                    match stderr.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.push_bytes(&chunk[..n]),
                    }
                }
            });
        }

        let server_name = program
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(language.id())
            .to_string();

        let process = LspProcessHandle {
            child: Mutex::new(Some(child)),
            tree_guard: Mutex::new(tree_guard),
        };

        Ok(Self::from_io_with_process(
            stdout,
            stdin,
            workspace_root.to_path_buf(),
            language,
            server_name,
            stderr_ring,
            Some(process),
        ))
    }

    pub fn from_io<R, W>(
        reader: R,
        writer: W,
        workspace_root: PathBuf,
        language: LspLanguage,
        server_name: impl Into<String>,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_process(
            reader,
            writer,
            workspace_root,
            language,
            server_name.into(),
            StderrRingBuffer::default(),
            None,
        )
    }

    fn from_io_with_process<R, W>(
        reader: R,
        mut writer: W,
        workspace_root: PathBuf,
        language: LspLanguage,
        server_name: String,
        stderr: StderrRingBuffer,
        process: Option<LspProcessHandle>,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<String>();

        let inner = Arc::new(LspClientInner {
            language,
            server_name,
            workspace_root,
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            write_tx: write_tx.clone(),
            pending: Mutex::new(HashMap::new()),
            opened_docs: Mutex::new(HashMap::new()),
            diagnostics: Mutex::new(HashMap::new()),
            diag_gen_counter: AtomicU64::new(1),
            diag_notify: Notify::new(),
            stderr,
            process,
        });

        // Serialized Content-Length frame writer
        tokio::spawn(async move {
            while let Some(payload) = write_rx.recv().await {
                let header = format!("Content-Length: {}\r\n\r\n", payload.len());
                if writer.write_all(header.as_bytes()).await.is_err() {
                    break;
                }
                if writer.write_all(payload.as_bytes()).await.is_err() {
                    break;
                }
                if writer.flush().await.is_err() {
                    break;
                }
            }
            let _ = writer.shutdown().await;
        });

        // Concurrent Content-Length frame reader
        let reader_inner = Arc::clone(&inner);
        tokio::spawn(async move {
            let mut buf_reader = BufReader::new(reader);
            while let Ok(Some(msg)) = read_lsp_frame(&mut buf_reader).await {
                handle_inbound_lsp_message(&reader_inner, &write_tx, msg);
            }

            reader_inner.alive.store(false, Ordering::SeqCst);
            let tail = reader_inner.stderr.redacted_tail();
            let reason = if tail.is_empty() {
                "LSP server closed stdout".to_string()
            } else {
                format!("LSP server closed stdout: {tail}")
            };
            let drained: Vec<_> = {
                let mut guard = reader_inner.pending.lock().expect("lsp pending lock");
                guard.drain().map(|(_, tx)| tx).collect()
            };
            for tx in drained {
                let _ = tx.send(Err(reason.clone()));
            }
            reader_inner.diag_notify.notify_waiters();
        });

        Self { inner }
    }

    pub fn language(&self) -> LspLanguage {
        self.inner.language
    }

    pub fn server_name(&self) -> &str {
        &self.inner.server_name
    }

    pub fn workspace_root(&self) -> &Path {
        &self.inner.workspace_root
    }

    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }

    pub fn stderr_tail(&self) -> String {
        self.inner.stderr.redacted_tail()
    }

    pub async fn initialize(&self, timeout: Duration) -> Result<(), ToolError> {
        let root_uri = path_to_file_uri(&self.inner.workspace_root)?;
        let root_name = self
            .inner
            .workspace_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("workspace");
        let params = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": "seri-desk",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "rootUri": root_uri,
            "workspaceFolders": [{
                "uri": root_uri,
                "name": root_name,
            }],
            "capabilities": {
                "textDocument": {
                    "synchronization": {
                        "dynamicRegistration": false,
                        "didSave": true
                    },
                    "publishDiagnostics": {
                        "relatedInformation": false
                    },
                    "hover": {
                        "contentFormat": ["markdown", "plaintext"]
                    },
                    "definition": {
                        "linkSupport": true
                    },
                    "references": {}
                },
                "workspace": {
                    "workspaceFolders": true
                }
            }
        });
        let _ = self.call("initialize", params, timeout).await?;
        self.notify("initialized", json!({}))?;
        Ok(())
    }

    pub fn sync_document(&self, path: &Path, text: &str) -> Result<String, ToolError> {
        let (uri, _) = self.sync_document_with_stamp(path, text, None)?;
        Ok(uri)
    }

    pub(crate) fn is_disk_stamp_synced(&self, path: &Path, stamp: FileDiskStamp) -> bool {
        if !stamp.is_outside_racy_window() {
            return false;
        }
        let Ok(uri) = path_to_file_uri(path) else {
            return false;
        };
        let key = normalize_uri_key(&uri);
        self.inner
            .opened_docs
            .lock()
            .expect("lsp opened_docs lock")
            .get(&key)
            .and_then(|doc| doc.disk_stamp)
            == Some(stamp)
    }

    pub(crate) fn sync_document_with_stamp(
        &self,
        path: &Path,
        text: &str,
        disk_stamp: Option<FileDiskStamp>,
    ) -> Result<(String, bool), ToolError> {
        let uri = path_to_file_uri(path)?;
        let key = normalize_uri_key(&uri);
        let content_hash = *blake3::hash(text.as_bytes()).as_bytes();

        enum SyncAction {
            Open,
            Change(i32),
            Unchanged,
        }

        let action = {
            let mut opened = self.inner.opened_docs.lock().expect("lsp opened_docs lock");
            if let Some(doc) = opened.get_mut(&key) {
                if doc.content_hash == content_hash {
                    if disk_stamp.is_some() {
                        doc.disk_stamp = disk_stamp;
                    }
                    SyncAction::Unchanged
                } else {
                    doc.version += 1;
                    doc.content_hash = content_hash;
                    doc.disk_stamp = disk_stamp;
                    SyncAction::Change(doc.version)
                }
            } else {
                opened.insert(
                    key,
                    SyncedDocument {
                        version: 1,
                        content_hash,
                        disk_stamp,
                    },
                );
                SyncAction::Open
            }
        };

        match action {
            SyncAction::Unchanged => Ok((uri, false)),
            SyncAction::Change(version) => {
                self.notify(
                    "textDocument/didChange",
                    json!({
                        "textDocument": {
                            "uri": uri,
                            "version": version,
                        },
                        "contentChanges": [{ "text": text }],
                    }),
                )?;
                self.notify(
                    "textDocument/didSave",
                    json!({
                        "textDocument": { "uri": uri },
                        "text": text,
                    }),
                )?;
                Ok((uri, true))
            }
            SyncAction::Open => {
                let lang_id = self.inner.language.lsp_language_id(path);
                self.notify(
                    "textDocument/didOpen",
                    json!({
                        "textDocument": {
                            "uri": uri,
                            "languageId": lang_id,
                            "version": 1,
                            "text": text,
                        }
                    }),
                )?;
                Ok((uri, true))
            }
        }
    }

    pub fn cached_diagnostics(&self, uri: &str) -> Vec<LspDiagnostic> {
        let key = normalize_uri_key(uri);
        self.inner
            .diagnostics
            .lock()
            .expect("lsp diag lock")
            .get(&key)
            .map(|entry| entry.diagnostics.clone())
            .unwrap_or_default()
    }

    pub async fn sync_and_wait_diagnostics(
        &self,
        path: &Path,
        text: &str,
        wait_timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Vec<LspDiagnostic>, ToolError> {
        self.sync_and_wait_diagnostics_with_stamp(path, text, None, wait_timeout, cancel)
            .await
    }

    pub(crate) async fn sync_and_wait_diagnostics_with_stamp(
        &self,
        path: &Path,
        text: &str,
        disk_stamp: Option<FileDiskStamp>,
        wait_timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<Vec<LspDiagnostic>, ToolError> {
        let uri = path_to_file_uri(path)?;
        let key = normalize_uri_key(&uri);
        let gen_before = self
            .inner
            .diagnostics
            .lock()
            .expect("lsp diag lock")
            .get(&key)
            .map(|e| e.generation)
            .unwrap_or(0);

        let notified = self.inner.diag_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let (_, changed) = self.sync_document_with_stamp(path, text, disk_stamp)?;
        if !changed && gen_before > 0 {
            return Ok(self.cached_diagnostics(&uri));
        }

        let deadline = tokio::time::sleep(wait_timeout);
        tokio::pin!(deadline);

        loop {
            let updated = {
                let guard = self.inner.diagnostics.lock().expect("lsp diag lock");
                guard
                    .get(&key)
                    .filter(|e| e.generation > gen_before)
                    .map(|e| e.diagnostics.clone())
            };
            if let Some(diags) = updated {
                return Ok(diags);
            }
            if !self.is_alive() {
                break;
            }
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                () = &mut deadline => break,
                () = &mut notified => {
                    notified.set(self.inner.diag_notify.notified());
                    notified.as_mut().enable();
                }
            }
        }

        Ok(self.cached_diagnostics(&uri))
    }

    pub async fn definition(
        &self,
        path: &Path,
        line_1: u32,
        character_1: u32,
        timeout: Duration,
    ) -> Result<Vec<LspLocation>, ToolError> {
        let uri = path_to_file_uri(path)?;
        let res = self
            .call(
                "textDocument/definition",
                json!({
                    "textDocument": { "uri": uri },
                    "position": {
                        "line": line_1.saturating_sub(1),
                        "character": character_1.saturating_sub(1),
                    }
                }),
                timeout,
            )
            .await?;
        Ok(parse_lsp_locations(&res))
    }

    pub async fn references(
        &self,
        path: &Path,
        line_1: u32,
        character_1: u32,
        include_declaration: bool,
        timeout: Duration,
    ) -> Result<Vec<LspLocation>, ToolError> {
        let uri = path_to_file_uri(path)?;
        let res = self
            .call(
                "textDocument/references",
                json!({
                    "textDocument": { "uri": uri },
                    "position": {
                        "line": line_1.saturating_sub(1),
                        "character": character_1.saturating_sub(1),
                    },
                    "context": {
                        "includeDeclaration": include_declaration,
                    }
                }),
                timeout,
            )
            .await?;
        Ok(parse_lsp_locations(&res))
    }

    pub async fn hover(
        &self,
        path: &Path,
        line_1: u32,
        character_1: u32,
        timeout: Duration,
    ) -> Result<Option<String>, ToolError> {
        let uri = path_to_file_uri(path)?;
        let res = self
            .call(
                "textDocument/hover",
                json!({
                    "textDocument": { "uri": uri },
                    "position": {
                        "line": line_1.saturating_sub(1),
                        "character": character_1.saturating_sub(1),
                    }
                }),
                timeout,
            )
            .await?;
        Ok(parse_hover_contents(&res))
    }

    pub fn shutdown(&self) {
        if self.is_alive() {
            let _ = self.notify("exit", json!({}));
        }
        self.inner.alive.store(false, Ordering::SeqCst);
        if let Some(process) = &self.inner.process {
            process.kill_and_cleanup();
        }
        let drained: Vec<_> = {
            let mut guard = self.inner.pending.lock().expect("lsp pending lock");
            guard.drain().map(|(_, tx)| tx).collect()
        };
        for tx in drained {
            let _ = tx.send(Err("LSP client shut down".to_string()));
        }
        self.inner.diag_notify.notify_waiters();
    }

    pub async fn call(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ToolError> {
        if !self.is_alive() {
            return Err(ToolError::Execution(
                "LSP server is not running".to_string(),
            ));
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            self.inner
                .pending
                .lock()
                .expect("lsp pending lock")
                .insert(id, tx);
        }
        let payload = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .map_err(|err| ToolError::Execution(format!("failed serializing LSP request: {err}")))?;

        if self.inner.write_tx.send(payload).is_err() {
            self.inner
                .pending
                .lock()
                .expect("lsp pending lock")
                .remove(&id);
            return Err(ToolError::Execution(
                "LSP writer channel closed".to_string(),
            ));
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(val))) => Ok(val),
            Ok(Ok(Err(err))) => Err(ToolError::Execution(err)),
            Ok(Err(_)) => Err(ToolError::Execution(
                "LSP response channel dropped".to_string(),
            )),
            Err(_) => {
                self.inner
                    .pending
                    .lock()
                    .expect("lsp pending lock")
                    .remove(&id);
                Err(ToolError::Execution(format!(
                    "LSP request '{method}' timed out after {}ms",
                    timeout.as_millis()
                )))
            }
        }
    }

    pub fn notify(&self, method: &str, params: Value) -> Result<(), ToolError> {
        if !self.is_alive() {
            return Err(ToolError::Execution(
                "LSP server is not running".to_string(),
            ));
        }
        let payload = serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }))
        .map_err(|err| {
            ToolError::Execution(format!("failed serializing LSP notification: {err}"))
        })?;
        self.inner
            .write_tx
            .send(payload)
            .map_err(|_| ToolError::Execution("LSP writer channel closed".to_string()))
    }
}

pub async fn read_lsp_frame<R: AsyncBufRead + Unpin>(
    reader: &mut R,
) -> std::io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();

    loop {
        line.clear();
        let bytes_read = reader.read_line(&mut line).await?;
        if bytes_read == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, val)) = trimmed.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(len) = val.trim().parse::<usize>() {
                    content_length = Some(len);
                }
            }
        }
    }

    let len = content_length.unwrap_or(0);
    if len == 0 || len > MAX_LSP_FRAME_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("invalid LSP Content-Length: {len}"),
        ));
    }

    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await?;
    let value: Value = serde_json::from_slice(&body)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    Ok(Some(value))
}

fn send_lsp_response(write_tx: &mpsc::UnboundedSender<String>, id: &Value, result: Value) {
    if let Ok(line) = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })) {
        let _ = write_tx.send(line);
    }
}

fn handle_inbound_lsp_message(
    inner: &Arc<LspClientInner>,
    write_tx: &mpsc::UnboundedSender<String>,
    msg: Value,
) {
    let method = msg
        .get("method")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let id = msg.get("id").cloned().filter(|v| !v.is_null());

    match (method, id) {
        // Response to Client -> Server request
        (None, Some(rpc_id)) => {
            let Some(num_id) = rpc_id.as_u64() else {
                return;
            };
            let tx = inner
                .pending
                .lock()
                .expect("lsp pending lock")
                .remove(&num_id);
            if let Some(tx) = tx {
                if let Some(err) = msg.get("error").and_then(Value::as_object) {
                    let code = err.get("code").and_then(Value::as_i64).unwrap_or(-32000);
                    let message = err
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("LSP error");
                    let _ = tx.send(Err(format!("LSP error ({code}): {message}")));
                } else {
                    let _ = tx.send(Ok(msg.get("result").cloned().unwrap_or(Value::Null)));
                }
            }
        }
        // Server -> Client request (must reply so server never stalls)
        (Some(method_name), Some(rpc_id)) => match method_name.as_str() {
            "workspace/configuration" => {
                let count = msg
                    .get("params")
                    .and_then(|p| p.get("items"))
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                let nulls = vec![Value::Null; count];
                send_lsp_response(write_tx, &rpc_id, Value::Array(nulls));
            }
            "client/registerCapability"
            | "client/unregisterCapability"
            | "window/workDoneProgress/create" => {
                send_lsp_response(write_tx, &rpc_id, Value::Null);
            }
            _ => {
                if let Ok(line) = serde_json::to_string(&json!({
                    "jsonrpc": "2.0",
                    "id": rpc_id,
                    "error": {
                        "code": -32601,
                        "message": format!("Unsupported client method '{method_name}'")
                    }
                })) {
                    let _ = write_tx.send(line);
                }
            }
        },
        // Server -> Client notification
        (Some(method_name), None) => {
            if method_name == "textDocument/publishDiagnostics" {
                if let Some(params) = msg.get("params").and_then(Value::as_object) {
                    if let Some(uri) = params.get("uri").and_then(Value::as_str) {
                        let key = normalize_uri_key(uri);
                        let mut diags = params
                            .get("diagnostics")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(parse_lsp_diagnostic).collect())
                            .unwrap_or_else(Vec::new);
                        diags.sort_by_key(|d| (d.severity, d.line, d.character));
                        let gen = inner.diag_gen_counter.fetch_add(1, Ordering::SeqCst);
                        inner.diagnostics.lock().expect("lsp diag lock").insert(
                            key,
                            DiagnosticEntry {
                                generation: gen,
                                diagnostics: diags,
                            },
                        );
                        inner.diag_notify.notify_waiters();
                    }
                }
            }
        }
        (None, None) => {}
    }
}

fn parse_lsp_diagnostic(item: &Value) -> Option<LspDiagnostic> {
    let obj = item.as_object()?;
    let range = obj.get("range")?.as_object()?;
    let start = range.get("start")?.as_object()?;
    let end = range.get("end")?.as_object()?;
    let line = start.get("line")?.as_u64()? as u32 + 1;
    let character = start.get("character")?.as_u64()? as u32 + 1;
    let end_line = end.get("line").and_then(Value::as_u64).unwrap_or(0) as u32 + 1;
    let end_character = end.get("character").and_then(Value::as_u64).unwrap_or(0) as u32 + 1;
    let severity = obj
        .get("severity")
        .and_then(Value::as_u64)
        .map(LspSeverity::from_lsp_number)
        .unwrap_or(LspSeverity::Error);
    let code = obj.get("code").and_then(|c| match c {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    });
    let source = obj
        .get("source")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    let message = obj.get("message")?.as_str()?.to_string();
    Some(LspDiagnostic {
        line,
        character,
        end_line,
        end_character,
        severity,
        code,
        source,
        message,
    })
}

fn parse_lsp_locations(val: &Value) -> Vec<LspLocation> {
    let mut out = Vec::new();
    match val {
        Value::Array(items) => {
            for item in items {
                if let Some(loc) = parse_single_location(item) {
                    out.push(loc);
                }
            }
        }
        Value::Object(_) => {
            if let Some(loc) = parse_single_location(val) {
                out.push(loc);
            }
        }
        _ => {}
    }
    out
}

fn parse_single_location(val: &Value) -> Option<LspLocation> {
    let obj = val.as_object()?;
    // Supports both Location { uri, range } and LocationLink { targetUri, targetSelectionRange / targetRange }
    let uri = obj
        .get("uri")
        .or_else(|| obj.get("targetUri"))
        .and_then(Value::as_str)?;
    let range = obj
        .get("range")
        .or_else(|| obj.get("targetSelectionRange"))
        .or_else(|| obj.get("targetRange"))
        .and_then(Value::as_object)?;
    let start = range.get("start")?.as_object()?;
    let end = range.get("end")?.as_object()?;
    let path = file_uri_to_path(uri)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| uri.to_string());
    Some(LspLocation {
        path,
        line: start.get("line")?.as_u64()? as u32 + 1,
        character: start.get("character")?.as_u64()? as u32 + 1,
        end_line: end.get("line").and_then(Value::as_u64).unwrap_or(0) as u32 + 1,
        end_character: end.get("character").and_then(Value::as_u64).unwrap_or(0) as u32 + 1,
    })
}

fn parse_hover_contents(val: &Value) -> Option<String> {
    let contents = val.as_object()?.get("contents")?;
    let text = extract_hover_value(contents)?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn extract_hover_value(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => Some(s.clone()),
        Value::Object(map) => map
            .get("value")
            .and_then(Value::as_str)
            .map(ToString::to_string),
        Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().filter_map(extract_hover_value).collect();
            if parts.is_empty() {
                None
            } else {
                Some(parts.join("\n\n"))
            }
        }
        _ => None,
    }
}
