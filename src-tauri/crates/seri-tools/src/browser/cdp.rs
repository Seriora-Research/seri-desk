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
use crate::browser::types::{
    BrowserInputEvent, BrowserNavDirection, BrowserPageSummary, BrowserScrollResult,
    ScrollDirection,
};
use crate::error::ToolError;

pub const DEFAULT_CDP_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const AX_TREE_TIMEOUT: Duration = Duration::from_secs(10);
const PAGE_LOAD_WAIT_TIMEOUT: Duration = Duration::from_secs(12);
const POST_DOM_LOAD_SETTLE_TIMEOUT: Duration = Duration::from_millis(1_500);
const ACTION_NAV_DETECT_WINDOW: Duration = Duration::from_millis(120);
const ACTION_NAV_SETTLE_TIMEOUT: Duration = Duration::from_millis(3_500);
const TYPE_AUTOCOMPLETE_SETTLE: Duration = Duration::from_millis(250);
pub const MAX_BROWSER_WAIT_MS: u64 = 25_000;
const HEADLESS_DEVICE_SCALE_FACTOR: f64 = 2.0;
pub const DEFAULT_VIEWPORT_WIDTH: u32 = 1280;
pub const DEFAULT_VIEWPORT_HEIGHT: u32 = 800;

fn screencast_capture_bounds(width: u32, height: u32, emulate_viewport: bool) -> (u32, u32) {
    if emulate_viewport {
        (
            width.saturating_mul(2).min(2400),
            height.saturating_mul(2).min(1920),
        )
    } else {
        (2400, 1800)
    }
}

#[derive(Debug, Clone)]
pub struct CdpScreencastFrame {
    pub data_base64: String,
    pub device_width: u32,
    pub device_height: u32,
    pub page_scale_factor: f64,
    pub scroll_offset_x: f64,
    pub scroll_offset_y: f64,
    pub timestamp_ms: i64,
}

pub type CdpNavUrlCallback = Arc<dyn Fn(&str) + Send + Sync>;

struct CdpClientInner {
    next_id: AtomicU64,
    alive: AtomicBool,
    allow_localhost: AtomicBool,
    write_tx: mpsc::UnboundedSender<String>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    last_blocked_reason: Mutex<Option<String>>,
    main_frame_id: Mutex<Option<String>>,
    load_gen: AtomicU64,
    load_notify: Notify,
    dom_ready_gen: AtomicU64,
    dom_ready_notify: Notify,
    nav_started_gen: AtomicU64,
    nav_started_notify: Notify,
    screencast_tx: Mutex<Option<mpsc::Sender<CdpScreencastFrame>>>,
    screencast_params: Mutex<Option<(u32, u32, u8, bool)>>,
    on_nav_url: Mutex<Option<CdpNavUrlCallback>>,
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
            main_frame_id: Mutex::new(None),
            load_gen: AtomicU64::new(0),
            load_notify: Notify::new(),
            dom_ready_gen: AtomicU64::new(0),
            dom_ready_notify: Notify::new(),
            nav_started_gen: AtomicU64::new(0),
            nav_started_notify: Notify::new(),
            screencast_tx: Mutex::new(None),
            screencast_params: Mutex::new(None),
            on_nav_url: Mutex::new(None),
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
            if let Ok(mut slot) = reader_inner.screencast_tx.lock() {
                slot.take();
            }
        });

        Ok(Self { inner })
    }

    pub fn is_alive(&self) -> bool {
        self.inner.alive.load(Ordering::SeqCst)
    }

    pub fn send_no_wait(&self, method: &str, params: Value) -> Result<(), ToolError> {
        if !self.is_alive() {
            return Err(ToolError::Execution(
                "CDP session is not running".to_string(),
            ));
        }
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let body = json!({
            "id": id,
            "method": method,
            "params": params,
        })
        .to_string();
        self.inner
            .write_tx
            .send(body)
            .map_err(|_| ToolError::Execution("CDP writer channel closed".to_string()))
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

    pub fn set_on_nav_url(&self, callback: CdpNavUrlCallback) {
        if let Ok(mut slot) = self.inner.on_nav_url.lock() {
            *slot = Some(callback);
        }
    }

    pub fn is_screencast_active(&self) -> bool {
        self.inner
            .screencast_tx
            .lock()
            .map(|slot| slot.is_some())
            .unwrap_or(false)
    }

    pub async fn start_screencast(
        &self,
        max_width: u32,
        max_height: u32,
        quality: u8,
        emulate_viewport: bool,
    ) -> Result<
        (
            mpsc::Receiver<CdpScreencastFrame>,
            Option<CdpScreencastFrame>,
        ),
        ToolError,
    > {
        let clamped_w = max_width.clamp(320, 1920);
        let clamped_h = max_height.clamp(240, 1800);
        let clamped_q = quality.clamp(30, 95);

        if emulate_viewport {
            let _ = self
                .call(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": clamped_w,
                        "height": clamped_h,
                        "deviceScaleFactor": HEADLESS_DEVICE_SCALE_FACTOR,
                        "mobile": false,
                    }),
                    Duration::from_secs(3),
                )
                .await;
            tokio::time::sleep(Duration::from_millis(50)).await;
        } else {
            // In visible (non-headless) windows, never lock the viewport with device metrics
            // override so resizing/maximizing the native browser window scales pages full-width.
            let _ = self
                .call(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Duration::from_secs(2),
                )
                .await;
            if self.resize_native_window(clamped_w, clamped_h, false).await {
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
        }

        let (cast_w, cast_h) = screencast_capture_bounds(clamped_w, clamped_h, emulate_viewport);

        let (tx, rx) = mpsc::channel::<CdpScreencastFrame>(2);
        {
            let mut slot = self.inner.screencast_tx.lock().expect("screencast lock");
            *slot = Some(tx);
        }
        if let Ok(mut params_slot) = self.inner.screencast_params.lock() {
            *params_slot = Some((clamped_w, clamped_h, clamped_q, emulate_viewport));
        }

        let start_res = self
            .call(
                "Page.startScreencast",
                json!({
                    "format": "jpeg",
                    "quality": clamped_q,
                    "maxWidth": cast_w,
                    "maxHeight": cast_h,
                    "everyNthFrame": 1,
                }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await;

        if let Err(err) = start_res {
            if let Ok(mut slot) = self.inner.screencast_tx.lock() {
                slot.take();
            }
            if let Ok(mut params_slot) = self.inner.screencast_params.lock() {
                params_slot.take();
            }
            return Err(err);
        }

        let initial_frame = self.capture_jpeg_frame(clamped_q).await.ok();
        Ok((rx, initial_frame))
    }

    pub async fn resize_viewport(
        &self,
        width: u32,
        height: u32,
        quality: u8,
        emulate_viewport: bool,
    ) -> Result<Option<CdpScreencastFrame>, ToolError> {
        let clamped_w = width.clamp(360, 1920);
        let clamped_h = height.clamp(240, 1800);
        let clamped_q = quality.clamp(30, 95);

        if emulate_viewport {
            self.call(
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width": clamped_w,
                    "height": clamped_h,
                    "deviceScaleFactor": HEADLESS_DEVICE_SCALE_FACTOR,
                    "mobile": false,
                }),
                Duration::from_secs(3),
            )
            .await?;
            tokio::time::sleep(Duration::from_millis(50)).await;
        } else {
            let _ = self
                .call(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Duration::from_secs(2),
                )
                .await;
            if self.resize_native_window(clamped_w, clamped_h, true).await {
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
        }

        let (cast_w, cast_h) = screencast_capture_bounds(clamped_w, clamped_h, emulate_viewport);

        if self.is_screencast_active() {
            if let Ok(mut params_slot) = self.inner.screencast_params.lock() {
                *params_slot = Some((clamped_w, clamped_h, clamped_q, emulate_viewport));
            }
            let _ = self
                .call("Page.stopScreencast", json!({}), Duration::from_secs(2))
                .await;
            let _ = self
                .call(
                    "Page.startScreencast",
                    json!({
                        "format": "jpeg",
                        "quality": clamped_q,
                        "maxWidth": cast_w,
                        "maxHeight": cast_h,
                        "everyNthFrame": 1,
                    }),
                    Duration::from_secs(3),
                )
                .await;
        }

        Ok(self.capture_jpeg_frame(clamped_q).await.ok())
    }

    async fn resize_native_window(
        &self,
        target_inner_w: u32,
        target_inner_h: u32,
        allow_restore_maximized: bool,
    ) -> bool {
        let Ok(win_info) = self
            .call(
                "Browser.getWindowForTarget",
                json!({}),
                Duration::from_secs(2),
            )
            .await
        else {
            return false;
        };
        let Some(window_id) = win_info.get("windowId").and_then(Value::as_i64) else {
            return false;
        };
        let window_state = win_info
            .pointer("/bounds/windowState")
            .and_then(Value::as_str)
            .unwrap_or("normal");
        let was_maximized = window_state.eq_ignore_ascii_case("maximized");
        if was_maximized {
            if !allow_restore_maximized {
                return false;
            }
            if self
                .call(
                    "Browser.setWindowBounds",
                    json!({
                        "windowId": window_id,
                        "bounds": { "windowState": "normal" },
                    }),
                    Duration::from_secs(2),
                )
                .await
                .is_err()
            {
                return false;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        } else if !window_state.eq_ignore_ascii_case("normal") {
            return false;
        }

        let metrics = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": "({ innerW: Math.round(window.innerWidth || 0), innerH: Math.round(window.innerHeight || 0), outerW: Math.round(window.outerWidth || 0), outerH: Math.round(window.outerHeight || 0), availW: Math.round(window.screen?.availWidth || 1920), availH: Math.round(window.screen?.availHeight || 1040) })",
                    "returnByValue": true,
                }),
                Duration::from_secs(2),
            )
            .await
            .ok();

        let val = metrics.as_ref().and_then(|r| r.pointer("/result/value"));
        let read_u32 = |key: &str, default: u32| -> u32 {
            val.and_then(|v| v.get(key))
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| n > 0)
                .unwrap_or(default)
        };
        let inner_w = read_u32("innerW", DEFAULT_VIEWPORT_WIDTH);
        let inner_h = read_u32("innerH", DEFAULT_VIEWPORT_HEIGHT);
        let outer_w = read_u32("outerW", inner_w + 16);
        let outer_h = read_u32("outerH", inner_h + 96);
        let avail_w = read_u32("availW", 1920).clamp(640, 3840);
        let avail_h = read_u32("availH", 1040).clamp(480, 2160);

        let chrome_w = outer_w.saturating_sub(inner_w).clamp(0, 80);
        let chrome_h = outer_h.saturating_sub(inner_h).clamp(0, 220);

        let max_inner_w = avail_w.saturating_sub(chrome_w).max(520);
        let max_inner_h = avail_h.saturating_sub(chrome_h).max(400);

        // Scale down proportionally when the requested split-pane viewport is taller or wider
        // than the physical monitor work area so the aspect ratio stays faithful.
        let scale = f64::min(
            1.0,
            f64::min(
                f64::from(max_inner_w) / f64::from(target_inner_w.max(1)),
                f64::from(max_inner_h) / f64::from(target_inner_h.max(1)),
            ),
        );
        let fitted_inner_w =
            ((f64::from(target_inner_w) * scale).round() as u32).clamp(500, max_inner_w);
        let fitted_inner_h =
            ((f64::from(target_inner_h) * scale).round() as u32).clamp(380, max_inner_h);

        let target_outer_w = (fitted_inner_w + chrome_w).min(avail_w);
        let target_outer_h = (fitted_inner_h + chrome_h).min(avail_h);

        let cur_outer_w = win_info
            .pointer("/bounds/width")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(outer_w);
        let cur_outer_h = win_info
            .pointer("/bounds/height")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(outer_h);

        if !was_maximized
            && cur_outer_w.abs_diff(target_outer_w) < 12
            && cur_outer_h.abs_diff(target_outer_h) < 12
        {
            return false;
        }

        self.call(
            "Browser.setWindowBounds",
            json!({
                "windowId": window_id,
                "bounds": {
                    "width": target_outer_w,
                    "height": target_outer_h,
                },
            }),
            Duration::from_secs(2),
        )
        .await
        .is_ok()
    }

    pub async fn refresh_screencast_after_navigation(&self) -> Option<CdpScreencastFrame> {
        let params = self
            .inner
            .screencast_params
            .lock()
            .ok()
            .and_then(|slot| *slot)?;
        let (w, h, q, emulate_viewport) = params;
        let (cast_w, cast_h) = if emulate_viewport {
            // Re-apply HiDPI device metrics cleanly after cross-origin compositor swaps in headless mode.
            let _ = self
                .call(
                    "Emulation.setDeviceMetricsOverride",
                    json!({
                        "width": w,
                        "height": h,
                        "deviceScaleFactor": HEADLESS_DEVICE_SCALE_FACTOR,
                        "mobile": false,
                    }),
                    Duration::from_secs(2),
                )
                .await;
            screencast_capture_bounds(w, h, true)
        } else {
            let _ = self
                .call(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Duration::from_secs(2),
                )
                .await;
            screencast_capture_bounds(w, h, false)
        };
        let _ = self
            .call(
                "Page.startScreencast",
                json!({
                    "format": "jpeg",
                    "quality": q,
                    "maxWidth": cast_w,
                    "maxHeight": cast_h,
                    "everyNthFrame": 1,
                }),
                Duration::from_secs(2),
            )
            .await;
        self.capture_jpeg_frame(q).await.ok()
    }

    pub async fn stop_screencast(&self) {
        let had_stream = self
            .inner
            .screencast_tx
            .lock()
            .ok()
            .and_then(|mut slot| slot.take())
            .is_some();
        if let Ok(mut params_slot) = self.inner.screencast_params.lock() {
            params_slot.take();
        }
        if had_stream && self.is_alive() {
            let _ = self
                .call("Page.stopScreencast", json!({}), Duration::from_secs(3))
                .await;
            let _ = self
                .call(
                    "Emulation.clearDeviceMetricsOverride",
                    json!({}),
                    Duration::from_secs(2),
                )
                .await;
        }
    }

    async fn capture_jpeg_frame(&self, quality: u8) -> Result<CdpScreencastFrame, ToolError> {
        let res = self
            .call(
                "Page.captureScreenshot",
                json!({ "format": "jpeg", "quality": quality }),
                Duration::from_secs(5),
            )
            .await?;
        let data_base64 = res
            .get("data")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ToolError::Execution("CDP captureScreenshot returned no data".into()))?
            .to_string();

        let (vw, vh) = self
            .viewport_dimensions()
            .await
            .unwrap_or((DEFAULT_VIEWPORT_WIDTH, DEFAULT_VIEWPORT_HEIGHT));

        Ok(CdpScreencastFrame {
            data_base64,
            device_width: vw,
            device_height: vh,
            page_scale_factor: 1.0,
            scroll_offset_x: 0.0,
            scroll_offset_y: 0.0,
            timestamp_ms: now_ms_i64(),
        })
    }

    pub async fn viewport_dimensions(&self) -> Result<(u32, u32), ToolError> {
        let res = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": "({ w: Math.round(window.innerWidth || 1280), h: Math.round(window.innerHeight || 800) })",
                    "returnByValue": true,
                }),
                Duration::from_secs(3),
            )
            .await?;
        let val = res.pointer("/result/value");
        let w = val
            .and_then(|v| v.get("w"))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n >= 200)
            .unwrap_or(DEFAULT_VIEWPORT_WIDTH);
        let h = val
            .and_then(|v| v.get("h"))
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n >= 200)
            .unwrap_or(DEFAULT_VIEWPORT_HEIGHT);
        Ok((w, h))
    }

    pub async fn navigation_history(&self) -> Result<(bool, bool), ToolError> {
        let res = self
            .call(
                "Page.getNavigationHistory",
                json!({}),
                Duration::from_secs(5),
            )
            .await?;
        let current_idx = res.get("currentIndex").and_then(Value::as_i64).unwrap_or(0);
        let len = res
            .get("entries")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0) as i64;
        Ok((current_idx > 0, current_idx + 1 < len))
    }

    pub async fn navigate_history(
        &self,
        direction: BrowserNavDirection,
    ) -> Result<BrowserPageSummary, ToolError> {
        let _ = self.take_last_blocked_reason();
        let gen_before = self.inner.load_gen.load(Ordering::SeqCst);
        let notified = self.inner.load_notify.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        match direction {
            BrowserNavDirection::Reload => {
                self.call("Page.reload", json!({}), DEFAULT_CDP_REQUEST_TIMEOUT)
                    .await?;
            }
            BrowserNavDirection::Back | BrowserNavDirection::Forward => {
                let res = self
                    .call(
                        "Page.getNavigationHistory",
                        json!({}),
                        DEFAULT_CDP_REQUEST_TIMEOUT,
                    )
                    .await?;
                let current_idx = res.get("currentIndex").and_then(Value::as_i64).unwrap_or(0);
                let delta = match direction {
                    BrowserNavDirection::Back => -1,
                    BrowserNavDirection::Forward => 1,
                    BrowserNavDirection::Reload => 0,
                };
                let target_idx = current_idx + delta;
                let entry_id = res
                    .get("entries")
                    .and_then(Value::as_array)
                    .and_then(|entries| {
                        usize::try_from(target_idx)
                            .ok()
                            .and_then(|i| entries.get(i))
                    })
                    .and_then(|entry| entry.get("id"))
                    .and_then(Value::as_i64);

                let Some(entry_id) = entry_id else {
                    return self.page_meta().await;
                };

                self.call(
                    "Page.navigateToHistoryEntry",
                    json!({ "entryId": entry_id }),
                    DEFAULT_CDP_REQUEST_TIMEOUT,
                )
                .await?;
            }
        }

        if self.inner.load_gen.load(Ordering::SeqCst) == gen_before {
            let _ = tokio::time::timeout(Duration::from_secs(4), notified).await;
        }
        if let Some(blocked) = self.take_last_blocked_reason() {
            return Err(ToolError::Containment(blocked));
        }
        self.page_meta().await
    }

    pub async fn dispatch_input(&self, event: &BrowserInputEvent) -> Result<(), ToolError> {
        match event {
            BrowserInputEvent::MouseMove { x, y, buttons } => {
                if !x.is_finite() || !y.is_finite() {
                    return Err(ToolError::InvalidInput(
                        "Non-finite pointer coordinates".into(),
                    ));
                }
                self.send_no_wait(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": "mouseMoved",
                        "x": x,
                        "y": y,
                        "buttons": (*buttons).max(0),
                    }),
                )?;
            }
            BrowserInputEvent::MouseDown {
                x,
                y,
                button,
                click_count,
            } => {
                if !x.is_finite() || !y.is_finite() {
                    return Err(ToolError::InvalidInput(
                        "Non-finite pointer coordinates".into(),
                    ));
                }
                let btn = normalize_mouse_button(button);
                let count = (*click_count).clamp(1, 3);
                self.send_no_wait(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": "mousePressed",
                        "x": x,
                        "y": y,
                        "button": btn,
                        "clickCount": count,
                    }),
                )?;
            }
            BrowserInputEvent::MouseUp {
                x,
                y,
                button,
                click_count,
            } => {
                if !x.is_finite() || !y.is_finite() {
                    return Err(ToolError::InvalidInput(
                        "Non-finite pointer coordinates".into(),
                    ));
                }
                let btn = normalize_mouse_button(button);
                let count = (*click_count).clamp(1, 3);
                self.send_no_wait(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": "mouseReleased",
                        "x": x,
                        "y": y,
                        "button": btn,
                        "clickCount": count,
                    }),
                )?;
            }
            BrowserInputEvent::Wheel {
                x,
                y,
                delta_x,
                delta_y,
            } => {
                if !x.is_finite() || !y.is_finite() || !delta_x.is_finite() || !delta_y.is_finite()
                {
                    return Err(ToolError::InvalidInput(
                        "Non-finite wheel coordinates".into(),
                    ));
                }
                self.send_no_wait(
                    "Input.dispatchMouseEvent",
                    json!({
                        "type": "mouseWheel",
                        "x": x,
                        "y": y,
                        "deltaX": delta_x.clamp(-2_000.0, 2_000.0),
                        "deltaY": delta_y.clamp(-2_000.0, 2_000.0),
                    }),
                )?;
            }
            BrowserInputEvent::KeyDown {
                key,
                code,
                text,
                modifiers,
            } => {
                let mut params = json!({
                    "type": if text.as_deref().is_some_and(|t| !t.is_empty()) { "keyDown" } else { "rawKeyDown" },
                    "key": key,
                    "code": code,
                    "modifiers": modifiers & 0x0f,
                });
                if let Some(vk) = virtual_key_code(key) {
                    params["windowsVirtualKeyCode"] = json!(vk);
                    params["nativeVirtualKeyCode"] = json!(vk);
                }
                if let Some(txt) = text.as_deref().filter(|t| !t.is_empty()) {
                    params["text"] = json!(txt);
                    params["unmodifiedText"] = json!(txt);
                }
                self.send_no_wait("Input.dispatchKeyEvent", params)?;
            }
            BrowserInputEvent::KeyUp {
                key,
                code,
                modifiers,
            } => {
                let mut params = json!({
                    "type": "keyUp",
                    "key": key,
                    "code": code,
                    "modifiers": modifiers & 0x0f,
                });
                if let Some(vk) = virtual_key_code(key) {
                    params["windowsVirtualKeyCode"] = json!(vk);
                    params["nativeVirtualKeyCode"] = json!(vk);
                }
                self.send_no_wait("Input.dispatchKeyEvent", params)?;
            }
            BrowserInputEvent::InsertText { text } => {
                if !text.is_empty() {
                    self.send_no_wait("Input.insertText", json!({ "text": text }))?;
                }
            }
        }
        Ok(())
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
        if let Ok(frame_tree) = self
            .call("Page.getFrameTree", json!({}), Duration::from_secs(2))
            .await
        {
            if let Some(fid) = frame_tree
                .pointer("/frameTree/frame/id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                if let Ok(mut slot) = self.inner.main_frame_id.lock() {
                    *slot = Some(fid.to_string());
                }
            }
        }
        // Keep target="_blank" and window.open links inside the single active split-view tab.
        let _ = self
            .call(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({
                    "source": "(() => { const origOpen = window.open; window.open = function(u) { if (typeof u === 'string' && u.length > 0) { window.location.assign(u); return window; } return origOpen ? origOpen.apply(window, arguments) : null; }; document.addEventListener('click', (e) => { const a = e.target && e.target.closest ? e.target.closest('a[target=\"_blank\"]') : null; if (a && a.href) { a.removeAttribute('target'); } }, true); })();"
                }),
                Duration::from_secs(3),
            )
            .await;
        Ok(())
    }

    async fn wait_for_document_ready(
        &self,
        load_before: u64,
        dom_before: u64,
        overall_timeout: Duration,
        post_dom_settle: Duration,
    ) {
        if self.inner.load_gen.load(Ordering::SeqCst) != load_before {
            return;
        }
        let load_notified = self.inner.load_notify.notified();
        let dom_notified = self.inner.dom_ready_notify.notified();
        tokio::pin!(load_notified);
        tokio::pin!(dom_notified);
        load_notified.as_mut().enable();
        dom_notified.as_mut().enable();

        if self.inner.load_gen.load(Ordering::SeqCst) != load_before {
            return;
        }
        if self.inner.dom_ready_gen.load(Ordering::SeqCst) == dom_before {
            let _ = tokio::time::timeout(overall_timeout, async {
                tokio::select! {
                    biased;
                    () = &mut load_notified => {}
                    () = &mut dom_notified => {}
                }
            })
            .await;
        }
        if self.inner.load_gen.load(Ordering::SeqCst) == load_before {
            let _ = tokio::time::timeout(post_dom_settle, load_notified).await;
        }
    }

    async fn wait_after_action(&self, nav_before: u64, load_before: u64, dom_before: u64) {
        if self.inner.load_gen.load(Ordering::SeqCst) != load_before {
            return;
        }
        let nav_notified = self.inner.nav_started_notify.notified();
        let load_notified = self.inner.load_notify.notified();
        let dom_notified = self.inner.dom_ready_notify.notified();
        tokio::pin!(nav_notified);
        tokio::pin!(load_notified);
        tokio::pin!(dom_notified);
        nav_notified.as_mut().enable();
        load_notified.as_mut().enable();
        dom_notified.as_mut().enable();

        let nav_already_started = self.inner.nav_started_gen.load(Ordering::SeqCst) != nav_before
            || self.inner.dom_ready_gen.load(Ordering::SeqCst) != dom_before;

        if !nav_already_started {
            let _ = tokio::time::timeout(ACTION_NAV_DETECT_WINDOW, async {
                tokio::select! {
                    biased;
                    () = &mut load_notified => {}
                    () = &mut dom_notified => {}
                    () = &mut nav_notified => {}
                }
            })
            .await;
        }

        if self.inner.load_gen.load(Ordering::SeqCst) != load_before {
            return;
        }
        let triggered_nav = self.inner.nav_started_gen.load(Ordering::SeqCst) != nav_before
            || self.inner.dom_ready_gen.load(Ordering::SeqCst) != dom_before;
        if triggered_nav {
            self.wait_for_document_ready(
                load_before,
                dom_before,
                ACTION_NAV_SETTLE_TIMEOUT,
                Duration::from_millis(900),
            )
            .await;
        }
    }

    pub async fn navigate(&self, url: &str) -> Result<BrowserPageSummary, ToolError> {
        let _ = self.take_last_blocked_reason();
        let load_before = self.inner.load_gen.load(Ordering::SeqCst);
        let dom_before = self.inner.dom_ready_gen.load(Ordering::SeqCst);

        let nav_res = self
            .call(
                "Page.navigate",
                json!({ "url": url }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;

        if let Some(fid) = nav_res
            .get("frameId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if let Ok(mut slot) = self.inner.main_frame_id.lock() {
                *slot = Some(fid.to_string());
            }
        }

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

        // Wait for DOMContentLoaded (plus a short load settle) so ad-heavy sites become interactive fast.
        self.wait_for_document_ready(
            load_before,
            dom_before,
            PAGE_LOAD_WAIT_TIMEOUT,
            POST_DOM_LOAD_SETTLE_TIMEOUT,
        )
        .await;

        if let Some(blocked) = self.take_last_blocked_reason() {
            return Err(ToolError::Containment(blocked));
        }

        self.page_meta().await
    }

    pub async fn page_meta(&self) -> Result<BrowserPageSummary, ToolError> {
        let eval_res = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": "({ url: location.href || '', title: document.title || '' })",
                    "returnByValue": true,
                }),
                Duration::from_secs(4),
            )
            .await;

        if let Ok(res) = eval_res {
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
            if !url.is_empty() || !title.is_empty() {
                return Ok(BrowserPageSummary { url, title });
            }
        }

        // Fallback via Page.getNavigationHistory (never hangs when a click triggers document unload).
        let hist = self
            .call(
                "Page.getNavigationHistory",
                json!({}),
                Duration::from_secs(4),
            )
            .await?;
        let current_idx = hist
            .get("currentIndex")
            .and_then(Value::as_i64)
            .and_then(|i| usize::try_from(i).ok())
            .unwrap_or(0);
        let entry = hist
            .get("entries")
            .and_then(Value::as_array)
            .and_then(|arr| arr.get(current_idx));
        let url = entry
            .and_then(|e| e.get("url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title = entry
            .and_then(|e| e.get("title"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(BrowserPageSummary { url, title })
    }

    pub async fn get_full_ax_tree(&self) -> Result<Vec<Value>, ToolError> {
        let res = self
            .call("Accessibility.getFullAXTree", json!({}), AX_TREE_TIMEOUT)
            .await?;
        Ok(res
            .get("nodes")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    pub async fn extract_visible_text_fallback(&self, max_chars: usize) -> Option<String> {
        let cap = max_chars.clamp(500, 12_000);
        let expr = format!(
            "(() => {{ const txt = (document.body && (document.body.innerText || document.body.textContent)) || ''; return txt.replace(/[ \\t]+/g, ' ').replace(/\\n{{3,}}/g, '\\n\\n').trim().slice(0, {cap}); }})()"
        );
        let res = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expr, "returnByValue": true }),
                Duration::from_secs(3),
            )
            .await
            .ok()?;
        let text = res
            .pointer("/result/value")
            .and_then(Value::as_str)?
            .trim()
            .to_string();
        (!text.is_empty()).then_some(text)
    }

    pub async fn click_backend_node(&self, backend_node_id: i64) -> Result<(f64, f64), ToolError> {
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

        let nav_before = self.inner.nav_started_gen.load(Ordering::SeqCst);
        let load_before = self.inner.load_gen.load(Ordering::SeqCst);
        let dom_before = self.inner.dom_ready_gen.load(Ordering::SeqCst);

        self.send_no_wait(
            "Input.dispatchMouseEvent",
            json!({ "type": "mouseMoved", "x": x, "y": y }),
        )?;
        self.send_no_wait(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mousePressed",
                "x": x,
                "y": y,
                "button": "left",
                "clickCount": 1
            }),
        )?;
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

        self.wait_after_action(nav_before, load_before, dom_before)
            .await;
        Ok((x, y))
    }

    pub async fn click_point(&self, x: f64, y: f64) -> Result<(f64, f64), ToolError> {
        if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 {
            return Err(ToolError::InvalidInput(
                "browser_click_point requires finite non-negative x and y coordinates.".to_string(),
            ));
        }
        let nav_before = self.inner.nav_started_gen.load(Ordering::SeqCst);
        let load_before = self.inner.load_gen.load(Ordering::SeqCst);
        let dom_before = self.inner.dom_ready_gen.load(Ordering::SeqCst);

        self.send_no_wait(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseMoved",
                "x": x,
                "y": y,
                "button": "none",
                "clickCount": 0,
            }),
        )?;
        self.send_no_wait(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mousePressed",
                "x": x,
                "y": y,
                "button": "left",
                "clickCount": 1,
            }),
        )?;
        self.call(
            "Input.dispatchMouseEvent",
            json!({
                "type": "mouseReleased",
                "x": x,
                "y": y,
                "button": "left",
                "clickCount": 1,
            }),
            DEFAULT_CDP_REQUEST_TIMEOUT,
        )
        .await?;

        self.wait_after_action(nav_before, load_before, dom_before)
            .await;
        Ok((x, y))
    }

    pub async fn press_key(&self, raw_key: &str, modifiers: i32) -> Result<(), ToolError> {
        let trimmed = raw_key.trim();
        if trimmed.is_empty() {
            return Err(ToolError::InvalidInput(
                "browser_press_key requires a non-empty \"key\" name (e.g. \"Enter\", \"Escape\", \"ArrowDown\")."
                    .to_string(),
            ));
        }
        let (key, code, text) = normalize_key_spec(trimmed);
        let vk = virtual_key_code(&key);
        let nav_before = self.inner.nav_started_gen.load(Ordering::SeqCst);
        let load_before = self.inner.load_gen.load(Ordering::SeqCst);
        let dom_before = self.inner.dom_ready_gen.load(Ordering::SeqCst);

        let mut down = json!({
            "type": if text.is_some() { "keyDown" } else { "rawKeyDown" },
            "key": key,
            "code": code,
            "modifiers": modifiers & 0x0f,
        });
        let mut up = json!({
            "type": "keyUp",
            "key": key,
            "code": code,
            "modifiers": modifiers & 0x0f,
        });
        if let Some(code_num) = vk {
            down["windowsVirtualKeyCode"] = json!(code_num);
            down["nativeVirtualKeyCode"] = json!(code_num);
            up["windowsVirtualKeyCode"] = json!(code_num);
            up["nativeVirtualKeyCode"] = json!(code_num);
        }
        if let Some(txt) = text {
            down["text"] = json!(txt);
            down["unmodifiedText"] = json!(txt);
        }
        self.send_no_wait("Input.dispatchKeyEvent", down)?;
        self.call("Input.dispatchKeyEvent", up, DEFAULT_CDP_REQUEST_TIMEOUT)
            .await?;

        if key == "Enter" || key == " " {
            self.wait_after_action(nav_before, load_before, dom_before)
                .await;
        }
        Ok(())
    }

    pub async fn select_option_backend_node(
        &self,
        backend_node_id: i64,
        option: &str,
    ) -> Result<(Option<(f64, f64)>, String), ToolError> {
        let target = option.trim();
        if target.is_empty() {
            return Err(ToolError::InvalidInput(
                "browser_select requires a non-empty \"value\" option string.".to_string(),
            ));
        }

        let _ = self
            .call(
                "DOM.scrollIntoViewIfNeeded",
                json!({ "backendNodeId": backend_node_id }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await;

        let center = self
            .call(
                "DOM.getBoxModel",
                json!({ "backendNodeId": backend_node_id }),
                Duration::from_secs(3),
            )
            .await
            .ok()
            .and_then(|res| extract_box_center(&res));

        let resolved = self
            .call(
                "DOM.resolveNode",
                json!({ "backendNodeId": backend_node_id }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;
        let object_id = resolved
            .pointer("/object/objectId")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                ToolError::Execution("Target element could not be resolved in DOM.".to_string())
            })?;

        let fn_decl = r#"function(desired) {
            const needle = String(desired || '').trim().toLowerCase();
            if (this && this.tagName && this.tagName.toLowerCase() === 'select') {
                const opts = Array.from(this.options || []);
                const match = opts.find(o => String(o.value || '').trim().toLowerCase() === needle)
                    || opts.find(o => String(o.textContent || '').trim().toLowerCase() === needle)
                    || opts.find(o => String(o.textContent || '').trim().toLowerCase().includes(needle));
                if (!match) {
                    const available = opts.slice(0, 12).map(o => String(o.textContent || o.value || '').trim()).join(', ');
                    return { ok: false, error: 'Option not found. Available: ' + available };
                }
                this.focus();
                this.value = match.value;
                this.dispatchEvent(new Event('input', { bubbles: true }));
                this.dispatchEvent(new Event('change', { bubbles: true }));
                return { ok: true, selected: String(match.textContent || match.value || '').trim() };
            }
            if (this && typeof this.click === 'function') {
                this.focus?.();
                this.click();
                return { ok: true, selected: 'opened custom combobox (use browser_snapshot + browser_click to pick an option)' };
            }
            return { ok: false, error: 'Element is neither a <select> nor clickable combobox.' };
        }"#;

        let call_res = self
            .call(
                "Runtime.callFunctionOn",
                json!({
                    "objectId": object_id,
                    "functionDeclaration": fn_decl,
                    "arguments": [{ "value": target }],
                    "returnByValue": true,
                }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;

        let val = call_res.pointer("/result/value");
        let ok = val
            .and_then(|v| v.get("ok"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !ok {
            let msg = val
                .and_then(|v| v.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("Failed selecting option on target element");
            return Err(ToolError::Execution(msg.to_string()));
        }
        let selected = val
            .and_then(|v| v.get("selected"))
            .and_then(Value::as_str)
            .unwrap_or(target)
            .to_string();
        Ok((center, selected))
    }

    pub async fn wait_for(
        &self,
        text: Option<&str>,
        text_gone: Option<&str>,
        url_contains: Option<&str>,
        timeout_ms: u64,
        cancel: &CancellationToken,
    ) -> Result<BrowserPageSummary, ToolError> {
        if let (Some(t), Some(g)) = (text, text_gone) {
            if !t.trim().is_empty() && t.trim().eq_ignore_ascii_case(g.trim()) {
                return Err(ToolError::InvalidInput(
                    "browser_wait received identical \"text\" and \"text_gone\" conditions (impossible to satisfy simultaneously); pass only one or distinct substrings."
                        .to_string(),
                ));
            }
        }
        let clamped_ms = timeout_ms.clamp(200, MAX_BROWSER_WAIT_MS);
        let deadline = tokio::time::Instant::now() + Duration::from_millis(clamped_ms);

        // Pure bounded delay when no condition is supplied.
        if text.is_none() && text_gone.is_none() && url_contains.is_none() {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                () = tokio::time::sleep(Duration::from_millis(clamped_ms)) => {}
            }
            return self.page_meta().await;
        }

        let needle_text_json = serde_json::to_string(&text.map(|s| s.to_ascii_lowercase()))
            .unwrap_or_else(|_| "null".to_string());
        let needle_gone_json = serde_json::to_string(&text_gone.map(|s| s.to_ascii_lowercase()))
            .unwrap_or_else(|_| "null".to_string());
        let needle_url_json = serde_json::to_string(&url_contains.map(|s| s.to_ascii_lowercase()))
            .unwrap_or_else(|_| "null".to_string());
        let check_expr = format!(
            "(() => {{ const u = location.href || ''; const t = document.title || ''; const nt = {needle_text_json}; const ng = {needle_gone_json}; const nu = {needle_url_json}; const urlOk = !nu || u.toLowerCase().includes(nu); if (!urlOk) return {{ ok: false, url: u, title: t }}; if (!nt && !ng) return {{ ok: true, url: u, title: t }}; const raw = document.body ? (document.body.textContent || '') : ''; const lower = raw.toLowerCase(); const textOk = !nt || lower.includes(nt); let goneOk = true; if (ng && lower.includes(ng)) {{ const vis = (document.body && document.body.innerText ? document.body.innerText : raw).toLowerCase(); goneOk = !vis.includes(ng); }} return {{ ok: textOk && goneOk, url: u, title: t }}; }})()"
        );

        loop {
            if cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let probe = self
                .call(
                    "Runtime.evaluate",
                    json!({
                        "expression": check_expr,
                        "returnByValue": true,
                    }),
                    Duration::from_secs(3),
                )
                .await;

            if let Ok(res) = probe {
                let val = res.pointer("/result/value");
                let ok = val
                    .and_then(|v| v.get("ok"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if ok {
                    let url = val
                        .and_then(|v| v.get("url"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let title = val
                        .and_then(|v| v.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    return Ok(BrowserPageSummary { url, title });
                }
            }

            if tokio::time::Instant::now() >= deadline {
                return Err(ToolError::Execution(format!(
                    "Timed out after {clamped_ms}ms waiting for page condition."
                )));
            }

            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(ToolError::Cancelled),
                () = tokio::time::sleep(Duration::from_millis(120)) => {}
            }
        }
    }

    pub async fn type_into_backend_node(
        &self,
        backend_node_id: i64,
        text: &str,
        submit: bool,
        clear: bool,
    ) -> Result<Option<(f64, f64)>, ToolError> {
        let _ = self
            .call(
                "DOM.scrollIntoViewIfNeeded",
                json!({ "backendNodeId": backend_node_id }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await;

        let center = self
            .call(
                "DOM.getBoxModel",
                json!({ "backendNodeId": backend_node_id }),
                Duration::from_secs(3),
            )
            .await
            .ok()
            .and_then(|res| extract_box_center(&res));

        self.call(
            "DOM.focus",
            json!({ "backendNodeId": backend_node_id }),
            DEFAULT_CDP_REQUEST_TIMEOUT,
        )
        .await?;

        if clear {
            if let Ok(resolved) = self
                .call(
                    "DOM.resolveNode",
                    json!({ "backendNodeId": backend_node_id }),
                    Duration::from_secs(3),
                )
                .await
            {
                if let Some(object_id) =
                    resolved.pointer("/object/objectId").and_then(Value::as_str)
                {
                    let clear_fn = r#"function() {
                        if (!this) return;
                        this.focus?.();
                        const tag = (this.tagName || '').toLowerCase();
                        if (tag === 'input' || tag === 'textarea') {
                            const proto = tag === 'textarea'
                                ? window.HTMLTextAreaElement?.prototype
                                : window.HTMLInputElement?.prototype;
                            const setter = proto && Object.getOwnPropertyDescriptor(proto, 'value')?.set;
                            if (setter) {
                                setter.call(this, '');
                            } else {
                                this.value = '';
                            }
                            this.dispatchEvent(new Event('input', { bubbles: true }));
                        } else if (this.isContentEditable) {
                            try {
                                document.execCommand('selectAll', false);
                                document.execCommand('delete', false);
                            } catch (_) {}
                        }
                    }"#;
                    let _ = self
                        .call(
                            "Runtime.callFunctionOn",
                            json!({
                                "objectId": object_id,
                                "functionDeclaration": clear_fn,
                                "returnByValue": true,
                            }),
                            Duration::from_secs(3),
                        )
                        .await;
                }
            }
        }

        if !text.is_empty() {
            self.call(
                "Input.insertText",
                json!({ "text": text }),
                DEFAULT_CDP_REQUEST_TIMEOUT,
            )
            .await?;
            if !submit {
                let last_key = text
                    .chars()
                    .last()
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                let key_json = serde_json::to_string(&last_key).unwrap_or_else(|_| "\"\"".into());
                let _ = self
                    .call(
                        "Runtime.evaluate",
                        json!({
                            "expression": format!(
                                "(() => {{ const el = document.activeElement; if (el) {{ el.dispatchEvent(new KeyboardEvent('keyup', {{ bubbles: true, key: {key_json} }})); }} }})()"
                            ),
                            "returnByValue": true,
                        }),
                        Duration::from_secs(2),
                    )
                    .await;
                tokio::time::sleep(TYPE_AUTOCOMPLETE_SETTLE).await;
            }
        }

        if submit {
            let nav_before = self.inner.nav_started_gen.load(Ordering::SeqCst);
            let load_before = self.inner.load_gen.load(Ordering::SeqCst);
            let dom_before = self.inner.dom_ready_gen.load(Ordering::SeqCst);
            self.send_no_wait(
                "Input.dispatchKeyEvent",
                json!({
                    "type": "keyDown",
                    "key": "Enter",
                    "code": "Enter",
                    "windowsVirtualKeyCode": 13,
                    "nativeVirtualKeyCode": 13,
                }),
            )?;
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
            self.wait_after_action(nav_before, load_before, dom_before)
                .await;
        }
        Ok(center)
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
                Duration::from_secs(5),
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

    pub async fn close_page(&self) {
        if self.is_alive() {
            let _ = self
                .call("Page.close", json!({}), Duration::from_secs(2))
                .await;
        }
        self.inner.alive.store(false, Ordering::SeqCst);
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
        if method == "Page.domContentEventFired" {
            inner.dom_ready_gen.fetch_add(1, Ordering::SeqCst);
            inner.dom_ready_notify.notify_waiters();
        } else if method == "Page.frameStartedLoading" {
            inner.nav_started_gen.fetch_add(1, Ordering::SeqCst);
            inner.nav_started_notify.notify_waiters();
        } else if method == "Page.loadEventFired" {
            inner.load_gen.fetch_add(1, Ordering::SeqCst);
            inner.load_notify.notify_waiters();
            if inner
                .screencast_tx
                .lock()
                .map(|slot| slot.is_some())
                .unwrap_or(false)
            {
                let client = CdpClient {
                    inner: Arc::clone(inner),
                };
                tokio::spawn(async move {
                    if let Some(frame) = client.refresh_screencast_after_navigation().await {
                        if let Ok(slot) = client.inner.screencast_tx.lock() {
                            if let Some(tx) = slot.as_ref() {
                                let _ = tx.try_send(frame);
                            }
                        }
                    }
                });
            }
        } else if method == "Page.screencastFrame" {
            let session_id = msg.pointer("/params/sessionId").and_then(Value::as_i64);
            let data = msg
                .pointer("/params/data")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let meta = msg.pointer("/params/metadata");

            if let Some(sid) = session_id {
                let client = CdpClient {
                    inner: Arc::clone(inner),
                };
                let _ = client.send_no_wait("Page.screencastFrameAck", json!({ "sessionId": sid }));
            }

            if let Some(data_base64) = data.filter(|s| !s.is_empty()) {
                // When headless emulation renders at HiDPI (2x), Chromium reports physical
                // pixels in metadata.deviceWidth/deviceHeight, whereas CDP Input.dispatchMouseEvent
                // expects CSS pixels; report the emulated CSS viewport so pointer mapping stays 1:1.
                let emulated_css_dims = inner
                    .screencast_params
                    .lock()
                    .ok()
                    .and_then(|slot| *slot)
                    .and_then(|(w, h, _, emulate)| emulate.then_some((w, h)));
                let (device_width, device_height) = match emulated_css_dims {
                    Some((w, h)) => (w, h),
                    None => (
                        meta.and_then(|m| m.get("deviceWidth"))
                            .and_then(Value::as_f64)
                            .map(|v| v.round().clamp(1.0, 7680.0) as u32)
                            .unwrap_or(DEFAULT_VIEWPORT_WIDTH),
                        meta.and_then(|m| m.get("deviceHeight"))
                            .and_then(Value::as_f64)
                            .map(|v| v.round().clamp(1.0, 4320.0) as u32)
                            .unwrap_or(DEFAULT_VIEWPORT_HEIGHT),
                    ),
                };
                let frame = CdpScreencastFrame {
                    data_base64,
                    device_width,
                    device_height,
                    page_scale_factor: meta
                        .and_then(|m| m.get("pageScaleFactor"))
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite() && *v > 0.0)
                        .unwrap_or(1.0),
                    scroll_offset_x: meta
                        .and_then(|m| m.get("scrollOffsetX"))
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.0),
                    scroll_offset_y: meta
                        .and_then(|m| m.get("scrollOffsetY"))
                        .and_then(Value::as_f64)
                        .filter(|v| v.is_finite())
                        .unwrap_or(0.0),
                    timestamp_ms: now_ms_i64(),
                };
                if let Ok(slot) = inner.screencast_tx.lock() {
                    if let Some(tx) = slot.as_ref() {
                        let _ = tx.try_send(frame);
                    }
                }
            }
        } else if method == "Page.frameNavigated" {
            let is_top_frame = msg
                .pointer("/params/frame/parentId")
                .and_then(Value::as_str)
                .is_none();
            if is_top_frame {
                if let Some(fid) = msg
                    .pointer("/params/frame/id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    if let Ok(mut slot) = inner.main_frame_id.lock() {
                        *slot = Some(fid.to_string());
                    }
                }
                if let Some(url) = msg
                    .pointer("/params/frame/url")
                    .and_then(Value::as_str)
                    .filter(|u| !u.is_empty())
                {
                    let cb = inner.on_nav_url.lock().ok().and_then(|slot| slot.clone());
                    if let Some(cb) = cb {
                        cb(url);
                    }
                }
            }
        } else if method == "Page.navigatedWithinDocument" {
            if let Some(url) = msg
                .pointer("/params/url")
                .and_then(Value::as_str)
                .filter(|u| !u.is_empty())
            {
                let cb = inner.on_nav_url.lock().ok().and_then(|slot| slot.clone());
                if let Some(cb) = cb {
                    cb(url);
                }
            }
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
            let frame_id = msg
                .pointer("/params/frameId")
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
                let validation = tokio::time::timeout(
                    Duration::from_secs(4),
                    validate_intercepted_browser_request(
                        &req_url,
                        &resource_type,
                        allow_localhost,
                        &cancel,
                    ),
                )
                .await
                .unwrap_or_else(|_| {
                    cancel.cancel();
                    Err(ToolError::Execution(format!(
                        "DNS validation timed out for \"{req_url}\""
                    )))
                });
                match validation {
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
                        let is_main_frame = if child_session_id.is_some() {
                            false
                        } else {
                            let tracked = client
                                .inner
                                .main_frame_id
                                .lock()
                                .ok()
                                .and_then(|slot| slot.clone());
                            match (frame_id.as_deref(), tracked.as_deref()) {
                                (Some(fid), Some(main_id)) => fid == main_id,
                                _ => true,
                            }
                        };
                        if resource_type.eq_ignore_ascii_case("Document")
                            && is_main_frame
                            && matches!(err, ToolError::Containment(_))
                        {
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

fn normalize_mouse_button(raw: &str) -> &'static str {
    match raw {
        "right" => "right",
        "middle" => "middle",
        "back" => "back",
        "forward" => "forward",
        _ => "left",
    }
}

fn normalize_key_spec(raw: &str) -> (String, String, Option<String>) {
    match raw {
        "Enter" | "Return" | "enter" => ("Enter".into(), "Enter".into(), Some("\r".into())),
        "Escape" | "Esc" | "escape" | "esc" => ("Escape".into(), "Escape".into(), None),
        "Tab" | "tab" => ("Tab".into(), "Tab".into(), None),
        "Backspace" | "backspace" => ("Backspace".into(), "Backspace".into(), None),
        "Delete" | "Del" | "delete" => ("Delete".into(), "Delete".into(), None),
        "Space" | "Spacebar" | " " | "space" => (" ".into(), "Space".into(), Some(" ".into())),
        "ArrowUp" | "Up" => ("ArrowUp".into(), "ArrowUp".into(), None),
        "ArrowDown" | "Down" => ("ArrowDown".into(), "ArrowDown".into(), None),
        "ArrowLeft" | "Left" => ("ArrowLeft".into(), "ArrowLeft".into(), None),
        "ArrowRight" | "Right" => ("ArrowRight".into(), "ArrowRight".into(), None),
        "Home" => ("Home".into(), "Home".into(), None),
        "End" => ("End".into(), "End".into(), None),
        "PageUp" => ("PageUp".into(), "PageUp".into(), None),
        "PageDown" => ("PageDown".into(), "PageDown".into(), None),
        other => {
            if other.chars().count() == 1 {
                let ch = other.chars().next().unwrap();
                let code = if ch.is_ascii_alphabetic() {
                    format!("Key{}", ch.to_ascii_uppercase())
                } else if ch.is_ascii_digit() {
                    format!("Digit{ch}")
                } else {
                    other.to_string()
                };
                (other.to_string(), code, Some(other.to_string()))
            } else {
                (other.to_string(), other.to_string(), None)
            }
        }
    }
}

fn virtual_key_code(key: &str) -> Option<i32> {
    match key {
        "Backspace" => Some(8),
        "Tab" => Some(9),
        "Enter" => Some(13),
        "Escape" => Some(27),
        " " | "Spacebar" => Some(32),
        "PageUp" => Some(33),
        "PageDown" => Some(34),
        "End" => Some(35),
        "Home" => Some(36),
        "ArrowLeft" => Some(37),
        "ArrowUp" => Some(38),
        "ArrowRight" => Some(39),
        "ArrowDown" => Some(40),
        "Delete" => Some(46),
        other if other.len() == 1 => {
            let b = other.as_bytes()[0];
            if b.is_ascii_alphabetic() {
                Some(i32::from(b.to_ascii_uppercase()))
            } else if b.is_ascii_digit() {
                Some(i32::from(b))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn now_ms_i64() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
