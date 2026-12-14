use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot, Notify};
use tokio_tungstenite::tungstenite::Message;
use tokio_util::sync::CancellationToken;

use crate::browser::safety::validate_intercepted_browser_request;
use crate::browser::types::{BrowserPageSummary, BrowserScrollResult, ScrollDirection};
use crate::error::ToolError;

pub const DEFAULT_CDP_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const PAGE_LOAD_WAIT_TIMEOUT: Duration = Duration::from_secs(12);

struct CdpClientInner {
    next_id: AtomicU64,
    alive: AtomicBool,
    allow_localhost: AtomicBool,
    write_tx: mpsc::UnboundedSender<String>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    last_blocked_reason: Mutex<Option<String>>,
    load_gen: AtomicU64,
    load_notify: Notify,
}

#[derive(Clone)]
pub struct CdpClient {
    inner: Arc<CdpClientInner>,
}

impl CdpClient {
    pub async fn connect(ws_url: &str, timeout: Duration) -> Result<Self, ToolError> {
        let (ws_stream, _) =
            tokio::time::timeout(timeout, tokio_tungstenite::connect_async(ws_url))
                .await
                .map_err(|_| {
                    ToolError::Execution(format!("CDP WebSocket connect timed out ({ws_url})"))
                })?
                .map_err(|err| {
                    ToolError::Execution(format!("CDP WebSocket connect failed ({ws_url}): {err}"))
                })?;

        let (mut ws_write, mut ws_read) = ws_stream.split();
        let (write_tx, mut write_rx) = mpsc::unbounded_channel::<String>();

        let inner = Arc::new(CdpClientInner {
            next_id: AtomicU64::new(1),
            alive: AtomicBool::new(true),
            allow_localhost: AtomicBool::new(false),
            write_tx,
            pending: Mutex::new(HashMap::new()),
            last_blocked_reason: Mutex::new(None),
            load_gen: AtomicU64::new(0),
            load_notify: Notify::new(),
        });

        let writer_inner = Arc::clone(&inner);
        tokio::spawn(async move {
            while let Some(payload) = write_rx.recv().await {
                if ws_write.send(Message::Text(payload.into())).await.is_err() {
                    break;
                }
            }
            let _ = ws_write.close().await;
            writer_inner.alive.store(false, Ordering::SeqCst);
        });

        let reader_inner = Arc::clone(&inner);
        tokio::spawn(async move {
            while let Some(frame) = ws_read.next().await {
                match frame {
                    Ok(Message::Text(text)) => {
                        if let Ok(val) = serde_json::from_str::<Value>(&text) {
                            handle_cdp_message(&reader_inner, val);
                        }
                    }
                    Ok(Message::Close(_)) => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
            }

            reader_inner.alive.store(false, Ordering::SeqCst);
            let drained: Vec<_> = {
                let mut guard = reader_inner.pending.lock().expect("cdp pending lock");
                guard.drain().map(|(_, tx)| tx).collect()
            };
            for tx in drained {
                let _ = tx.send(Err("CDP WebSocket closed".to_string()));
            }
            reader_inner.load_notify.notify_waiters();
        });

        Ok(Self { inner })
    }

    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }

    pub async fn call(
        &self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ToolError> {
        self.call_with_session(None, method, params, timeout).await
    }

    pub(crate) async fn call_with_session(
        &self,
        session_id: Option<&str>,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, ToolError> {
        if !self.is_alive() {
            return Err(ToolError::Execution(
                "CDP session is not running".to_string(),
            ));
        }

        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        {
            let mut guard = self.inner.pending.lock().expect("cdp pending lock");
            guard.insert(id, tx);
        }

        let body = match session_id {
            Some(sid) => json!({
                "id": id,
                "sessionId": sid,
                "method": method,
                "params": params,
            })
            .to_string(),
            None => json!({
                "id": id,
                "method": method,
                "params": params,
            })
            .to_string(),
        };

        if self.inner.write_tx.send(body).is_err() {
            let mut guard = self.inner.pending.lock().expect("cdp pending lock");
            guard.remove(&id);
            return Err(ToolError::Execution(
                "CDP writer channel closed".to_string(),
            ));
        }

        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(val))) => Ok(val),
            Ok(Ok(Err(err))) => Err(ToolError::Execution(format!("CDP {method} failed: {err}"))),
            Ok(Err(_)) => Err(ToolError::Execution(format!(
                "CDP {method} aborted: connection closed"
            ))),
            Err(_) => {
                let mut guard = self.inner.pending.lock().expect("cdp pending lock");
                guard.remove(&id);
                Err(ToolError::Execution(format!(
                    "CDP {method} timed out after {}s",
                    timeout.as_secs()
                )))
            }
        }
    }

    pub fn set_allow_localhost(&self, allow_localhost: bool) {
        self.inner
            .allow_localhost
            .store(allow_localhost, Ordering::SeqCst);
    }

    pub fn take_last_blocked_reason(&self) -> Option<String> {
        self.inner
            .last_blocked_reason
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
    }

    pub async fn enable_domains(&self, allow_localhost: bool) -> Result<(), ToolError> {
        self.set_allow_localhost(allow_localhost);
        // Network-level SSRF and DNS-rebinding rails are enforced process-wide by the local
        // IP-pinned HTTP/CONNECT proxy; keep Fetch.enable scoped strictly to Document
        // navigations (eliminating 50-200x per-subresource CDP round-trips while still
        // catching non-HTTP schemes and recording Document redirect blocks) and auto-attach
        // child targets for defense-in-depth.
        let fetch_params = document_fetch_enable_params();
        let auto_attach_params = json!({
            "autoAttach": true,
            "waitForDebuggerOnStart": false,
            "flatten": true,
        });
        let (page_res, dom_res, ax_res, runtime_res, fetch_res, auto_attach_res) = tokio::join!(
            self.call("Page.enable", json!({}), DEFAULT_CDP_REQUEST_TIMEOUT),
            self.call("DOM.enable", json!({}), DEFAULT_CDP_REQUEST_TIMEOUT),
            self.call(
                "Accessibility.enable",
                json!({}),
                DEFAULT_CDP_REQUEST_TIMEOUT
            ),
            self.call("Runtime.enable", json!({}), DEFAULT_CDP_REQUEST_TIMEOUT),
            self.call("Fetch.enable", fetch_params, DEFAULT_CDP_REQUEST_TIMEOUT),
            self.call(
                "Target.setAutoAttach",
                auto_attach_params,
                DEFAULT_CDP_REQUEST_TIMEOUT
            ),
        );
        let _ = page_res?;
        let _ = dom_res?;
        let _ = ax_res?;
        let _ = runtime_res?;
        let _ = fetch_res?;
        let _ = auto_attach_res?;
        Ok(())
    }

    pub async fn navigate(&self, url: &str) -> Result<BrowserPageSummary, ToolError> {
        let _ = self.take_last_blocked_reason();
        let gen_before = self.inner.load_gen.load(Ordering::SeqCst);
        let notified = self.inner.load_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let nav_res = self
            .call(
                "Page.navigate",
                json!({ "url": url }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;

        if let Some(err_text) = nav_res
            .get("errorText")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            if let Some(blocked) = self.take_last_blocked_reason() {
                return Err(ToolError::Containment(blocked));
            }
            return Err(ToolError::Execution(format!(
                "Browser navigation error: {err_text}"
            )));
        }

        // Wait for Page.loadEventFired (bounded timeout so SPA / instant pages still resolve cleanly).
        if self.inner.load_gen.load(Ordering::SeqCst) == gen_before {
            let _ = tokio::time::timeout(PAGE_LOAD_WAIT_TIMEOUT, notified).await;
        }

        if let Some(blocked) = self.take_last_blocked_reason() {
            return Err(ToolError::Containment(blocked));
        }

        self.page_meta().await
    }

    pub async fn page_meta(&self) -> Result<BrowserPageSummary, ToolError> {
        let res = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": "({ url: location.href || '', title: document.title || '' })",
                    "returnByValue": true,
                }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;

        let val = res.pointer("/result/value");
        let url = val
            .and_then(|v| v.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title = val
            .and_then(|v| v.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(BrowserPageSummary { url, title })
    }

    pub async fn get_full_ax_tree(&self) -> Result<Vec<Value>, ToolError> {
        let res = self
            .call(
                "Accessibility.getFullAXTree",
                json!({}),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;
        Ok(res
            .get("nodes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    pub async fn click_backend_node(&self, backend_node_id: i64) -> Result<(), ToolError> {
        let _ = self
            .call(
                "DOM.scrollIntoViewIfNeeded",
                json!({ "backendNodeId": backend_node_id }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await;

        let box_res = self
            .call(
                "DOM.getBoxModel",
                json!({ "backendNodeId": backend_node_id }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;

        let (x, y) = extract_box_center(&box_res).ok_or_else(|| {
            ToolError::Execution(
                "Target element has no visible layout box (may be hidden or detached)".to_string(),
            )
        })?;

        self.call(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
            DEFAULT_CDP_REQUEST_TIMEOUT,
        )
        .await?;
        self.call(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mousePressed",
                "x": x,
                "y": y,
                "button": "left",
                "clickCount": 1
            }),
            DEFAULT_CDP_REQUEST_TIMEOUT,
        )
        .await?;
        self.call(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseReleased",
                "x": x,
                "y": y,
                "button": "left",
                "clickCount": 1
            }),
            DEFAULT_CDP_REQUEST_TIMEOUT,
        )
        .await?;
        Ok(())
    }

    pub async fn type_into_backend_node(
        &self,
        backend_node_id: i64,
        text: &str,
        submit: bool,
    ) -> Result<(), ToolError> {
        let _ = self
            .call(
                "DOM.scrollIntoViewIfNeeded",
                json!({ "backendNodeId": backend_node_id }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await;

        self.call(
            "DOM.focus",
            json!({ "backendNodeId": backend_node_id }),
            DEFAULT_CDP_REQUEST_TIMEOUT,
        )
        .await?;

        if !text.is_empty() {
            self.call(
                "Input.insertText",
                json!({ "text": text }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;
        }

        if submit {
            self.call(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "keyDown",
                    "key": "Enter",
                    "code": "Enter",
                    "windowsVirtualKeyCode": 13,
                    "nativeVirtualKeyCode": 13,
                }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;
            self.call(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "keyUp",
                    "key": "Enter",
                    "code": "Enter",
                    "windowsVirtualKeyCode": 13,
                    "nativeVirtualKeyCode": 13,
                }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;
        }
        Ok(())
    }

    pub async fn scroll(
        &self,
        direction: ScrollDirection,
        pixels: u32,
    ) -> Result<BrowserScrollResult, ToolError> {
        let clamped = pixels.clamp(50, 4_000) as i64;
        let delta = match direction {
            ScrollDirection::Down => clamped,
            ScrollDirection::Up => -clamped,
        };
        let expr = format!(
            "(() => {{ window.scrollBy(0, {delta}); return {{ scrollY: Math.round(window.scrollY || 0), scrollHeight: Math.round(document.documentElement.scrollHeight || 0), viewportHeight: Math.round(window.innerHeight || 0) }}; }})()"
        );
        let res = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expr, "returnByValue": true }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;

        let val = res.pointer("/result/value");
        Ok(BrowserScrollResult {
            scroll_y: val
                .and_then(|v| v.get("scrollY"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            scroll_height: val
                .and_then(|v| v.get("scrollHeight"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
            viewport_height: val
                .and_then(|v| v.get("viewportHeight"))
                .and_then(Value::as_i64)
                .unwrap_or(0),
        })
    }

    pub async fn capture_screenshot(&self) -> Result<Vec<u8>, ToolError> {
        let res = self
            .call(
                "Page.captureScreenshot",
                json!({ "format": "png" }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;
        let data = res.get("data").and_then(Value::as_str).ok_or_else(|| {
            ToolError::Execution("CDP captureScreenshot returned no image data".to_string())
        })?;
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|err| {
                ToolError::Execution(format!("Failed decoding screenshot base64: {err}"))
            })
    }

    pub async fn close_browser(&self) {
        if self.is_alive() {
            let _ = self
                .call("Browser.close", json!({}), Duration::from_secs(2))
                .await;
        }
        self.inner.alive.store(false, Ordering::SeqCst);
    }
}

fn handle_cdp_message(inner: &Arc<CdpClientInner>, msg: Value) {
    if let Some(id) = msg.get("id").and_then(Value::as_u64) {
        let tx = {
            let mut guard = inner.pending.lock().expect("cdp pending lock");
            guard.remove(&id)
        };
        if let Some(tx) = tx {
            if let Some(err) = msg.get("error") {
                let message = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown CDP error")
                    .to_string();
                let _ = tx.send(Err(message));
            } else {
                let _ = tx.send(Ok(msg.get("result").cloned().unwrap_or(Value::Null)));
            }
        }
        return;
    }

    if let Some(method) = msg.get("method").and_then(Value::as_str) {
        if method == "Page.loadEventFired" {
            inner.load_gen.fetch_add(1, Ordering::SeqCst);
            inner.load_notify.notify_waiters();
        } else if method == "Target.attachedToTarget" {
            let Some(child_session_id) = msg
                .pointer("/params/sessionId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
            else {
                return;
            };
            let target_type = msg
                .pointer("/params/targetInfo/type")
                .and_then(Value::as_str)
                .unwrap_or("");
            if target_type == "page" || target_type == "iframe" {
                let client = CdpClient {
                    inner: Arc::clone(inner),
                };
                tokio::spawn(async move {
                    let _ = client
                        .call_with_session(
                            Some(&child_session_id),
                            "Fetch.enable",
                            document_fetch_enable_params(),
                            Duration::from_secs(5),
                        )
                        .await;
                });
            }
        } else if method == "Fetch.requestPaused" {
            let Some(request_id) = msg
                .pointer("/params/requestId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
            else {
                return;
            };
            let child_session_id = msg
                .get("sessionId")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let req_url = msg
                .pointer("/params/request/url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let resource_type = msg
                .pointer("/params/resourceType")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let client = CdpClient {
                inner: Arc::clone(inner),
            };
            tokio::spawn(async move {
                let allow_localhost = client.inner.allow_localhost.load(Ordering::SeqCst);
                let cancel = CancellationToken::new();
                match validate_intercepted_browser_request(
                    &req_url,
                    &resource_type,
                    allow_localhost,
                    &cancel,
                )
                .await
                {
                    Ok(()) => {
                        let _ = client
                            .call_with_session(
                                child_session_id.as_deref(),
                                "Fetch.continueRequest",
                                json!({ "requestId": request_id }),
                                Duration::from_secs(5),
                            )
                            .await;
                    }
                    Err(err) => {
                        if resource_type.eq_ignore_ascii_case("Document") {
                            if let Ok(mut slot) = client.inner.last_blocked_reason.lock() {
                                *slot = Some(err.to_string());
                            }
                        }
                        let _ = client
                            .call_with_session(
                                child_session_id.as_deref(),
                                "Fetch.failRequest",
                                json!({
                                    "requestId": request_id,
                                    "errorReason": "BlockedByClient",
                                }),
                                Duration::from_secs(5),
                            )
                            .await;
                    }
                }
            });
        }
    }
}

fn document_fetch_enable_params() -> Value {
    json!({
        "patterns": [{
            "urlPattern": "*",
            "resourceType": "Document",
            "requestStage": "Request"
        }]
    })
}

fn extract_box_center(box_res: &Value) -> Option<(f64, f64)> {
    let quad = box_res
        .pointer("/model/content")
        .or_else(|| box_res.pointer("/model/border"))
        .and_then(Value::as_array)?;
    if quad.len() < 8 {
        return None;
    }
    let xs = [
        quad[0].as_f64()?,
        quad[2].as_f64()?,
        quad[4].as_f64()?,
        quad[6].as_f64()?,
    ];
    let ys = [
        quad[1].as_f64()?,
        quad[3].as_f64()?,
        quad[5].as_f64()?,
        quad[7].as_f64()?,
    ];
    let x = xs.iter().sum::<f64>() / 4.0;
    let y = ys.iter().sum::<f64>() / 4.0;
    Some((x, y))
}
