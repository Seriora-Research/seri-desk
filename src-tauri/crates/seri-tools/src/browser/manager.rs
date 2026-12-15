use std::collections::{HashMap, HashSet};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use seri_core::{AcpProcessTreeGuard, StderrRingBuffer};
use tokio::io::AsyncReadExt;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::browser::cdp::{
    CdpClient, CdpScreencastFrame, DEFAULT_CDP_REQUEST_TIMEOUT, DEFAULT_VIEWPORT_HEIGHT,
    DEFAULT_VIEWPORT_WIDTH,
};
use crate::browser::detect::{detect_chromium_browser, install_hint_for_platform};
use crate::browser::proxy::BrowserProxyHandle;
use crate::browser::safety::{register_active_cdp_port, validate_browser_url, ActiveCdpPortGuard};
use crate::browser::snapshot::build_ax_snapshot;
use crate::browser::types::{
    ActiveBrowserSessionView, BrowserActionEvent, BrowserConfig, BrowserInputEvent,
    BrowserNavDirection, BrowserPageSummary, BrowserRuntimeStatus, BrowserScreencastFrame,
    BrowserScreenshot, BrowserScrollResult, BrowserSnapshot, BrowserViewportState, ScrollDirection,
    DEFAULT_AX_SNAPSHOT_MAX_CHARS, MAX_CONCURRENT_BROWSER_SESSIONS,
};
use crate::error::ToolError;

pub type BrowserActionCallback = Arc<dyn Fn(BrowserActionEvent) + Send + Sync>;
pub type BrowserUrlCallback = Arc<dyn Fn(&str, &str) + Send + Sync>;

const BROWSER_IDLE_REAPER_TIMEOUT_MS: u64 = 5 * 60 * 1_000;
const BROWSER_IDLE_REAPER_POLL: Duration = Duration::from_secs(30);
const CDP_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(12);

struct EphemeralProfileGuard {
    dir: PathBuf,
    cleaned: AtomicBool,
}

impl EphemeralProfileGuard {
    async fn create(session_id: &str) -> Result<Self, ToolError> {
        let safe_session: String = session_id
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(32)
            .collect();
        let dir = std::env::temp_dir().join(format!(
            "seri-browser-{}-{}",
            if safe_session.is_empty() {
                "session"
            } else {
                &safe_session
            },
            Uuid::new_v4()
        ));
        tokio::fs::create_dir_all(&dir).await.map_err(|err| {
            ToolError::Execution(format!(
                "Failed creating ephemeral browser profile '{}': {err}",
                dir.display()
            ))
        })?;
        Ok(Self {
            dir,
            cleaned: AtomicBool::new(false),
        })
    }

    fn from_existing(dir: PathBuf) -> Self {
        Self {
            dir,
            cleaned: AtomicBool::new(false),
        }
    }

    async fn cleanup_async(&self) {
        if self.cleaned.swap(true, Ordering::SeqCst) {
            return;
        }
        remove_dir_all_blocking_with_retries(self.dir.clone()).await;
    }

    fn cleanup_on_drop(&self) {
        if self.cleaned.swap(true, Ordering::SeqCst) {
            return;
        }
        let dir = self.dir.clone();
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                remove_dir_all_blocking_with_retries(dir).await;
            });
        } else {
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
}

impl Drop for EphemeralProfileGuard {
    fn drop(&mut self) {
        self.cleanup_on_drop();
    }
}

async fn remove_dir_all_blocking_with_retries(dir: PathBuf) {
    for attempt in 0..5 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(75)).await;
        }
        let target = dir.clone();
        let still_exists = tokio::task::spawn_blocking(move || {
            let _ = std::fs::remove_dir_all(&target);
            target.exists()
        })
        .await
        .unwrap_or(false);
        if !still_exists {
            break;
        }
    }
}

struct BrowserProcessHandle {
    child: StdMutex<Option<tokio::process::Child>>,
    guard: StdMutex<Option<AcpProcessTreeGuard>>,
    cdp_port_guard: StdMutex<Option<ActiveCdpPortGuard>>,
    proxy: StdMutex<Option<BrowserProxyHandle>>,
    profile: EphemeralProfileGuard,
    #[allow(dead_code)]
    stderr: StderrRingBuffer,
}

impl BrowserProcessHandle {
    fn stop_process_and_proxy(&self) {
        if let Ok(mut guard) = self.guard.lock() {
            if let Some(tree_guard) = guard.take() {
                tree_guard.kill_tree();
            }
        }
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.start_kill();
            }
        }
        if let Ok(mut port_guard) = self.cdp_port_guard.lock() {
            port_guard.take();
        }
        if let Ok(mut proxy_guard) = self.proxy.lock() {
            if let Some(proxy) = proxy_guard.take() {
                proxy.shutdown();
            }
        }
    }

    fn set_allow_localhost(&self, allow_localhost: bool) {
        if let Ok(proxy_guard) = self.proxy.lock() {
            if let Some(proxy) = proxy_guard.as_ref() {
                proxy.set_allow_localhost(allow_localhost);
            }
        }
    }

    async fn terminate_async(&self) {
        self.stop_process_and_proxy();
        self.profile.cleanup_async().await;
    }
}

impl Drop for BrowserProcessHandle {
    fn drop(&mut self) {
        self.stop_process_and_proxy();
    }
}

struct ManagedBrowserSession {
    client: CdpClient,
    headless: bool,
    started_at_ms: i64,
    last_used_ms: AtomicU64,
    current_url: StdMutex<String>,
    current_title: StdMutex<String>,
    last_refs: StdMutex<HashMap<String, i64>>,
    process: Option<BrowserProcessHandle>,
    test_profile: Option<EphemeralProfileGuard>,
}

impl ManagedBrowserSession {
    fn touch(&self) {
        self.last_used_ms.store(now_ms_u64(), Ordering::SeqCst);
    }

    fn idle_ms(&self) -> u64 {
        now_ms_u64().saturating_sub(self.last_used_ms.load(Ordering::SeqCst))
    }

    fn set_meta(&self, meta: &BrowserPageSummary) {
        if let Ok(mut u) = self.current_url.lock() {
            *u = meta.url.clone();
        }
        if let Ok(mut t) = self.current_title.lock() {
            *t = meta.title.clone();
        }
    }

    fn current_url(&self) -> String {
        self.current_url
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn current_title(&self) -> String {
        self.current_title
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn set_allow_localhost(&self, allow_localhost: bool) {
        self.client.set_allow_localhost(allow_localhost);
        if let Some(proc_handle) = &self.process {
            proc_handle.set_allow_localhost(allow_localhost);
        }
    }

    async fn close(&self) {
        self.client.stop_screencast().await;
        self.client.close_browser().await;
        if let Some(proc_handle) = &self.process {
            proc_handle.terminate_async().await;
        }
        if let Some(profile) = &self.test_profile {
            profile.cleanup_async().await;
        }
    }
}

struct BrowserManagerInner {
    config: RwLock<BrowserConfig>,
    sessions: AsyncMutex<HashMap<String, Arc<ManagedBrowserSession>>>,
    active_session_ids: RwLock<HashSet<String>>,
    session_state_version: AtomicU64,
    reaper_started: AtomicBool,
    on_action: RwLock<Option<BrowserActionCallback>>,
    on_url_changed: RwLock<Option<BrowserUrlCallback>>,
}

#[derive(Clone)]
pub struct BrowserManager {
    inner: Arc<BrowserManagerInner>,
}

impl Default for BrowserManager {
    fn default() -> Self {
        Self::new(BrowserConfig::default())
    }
}

impl BrowserManager {
    pub fn new(config: BrowserConfig) -> Self {
        Self {
            inner: Arc::new(BrowserManagerInner {
                config: RwLock::new(config),
                sessions: AsyncMutex::new(HashMap::new()),
                active_session_ids: RwLock::new(HashSet::new()),
                session_state_version: AtomicU64::new(0),
                reaper_started: AtomicBool::new(false),
                on_action: RwLock::new(None),
                on_url_changed: RwLock::new(None),
            }),
        }
    }

    pub fn set_on_action(&self, callback: BrowserActionCallback) {
        if let Ok(mut slot) = self.inner.on_action.write() {
            *slot = Some(callback);
        }
    }

    pub fn set_on_url_changed(&self, callback: BrowserUrlCallback) {
        if let Ok(mut slot) = self.inner.on_url_changed.write() {
            *slot = Some(callback);
        }
    }

    fn emit_action(
        &self,
        session_id: &str,
        kind: &str,
        coords: Option<(f64, f64)>,
        label: Option<String>,
    ) {
        let cb = self
            .inner
            .on_action
            .read()
            .ok()
            .and_then(|slot| slot.clone());
        if let Some(cb) = cb {
            cb(BrowserActionEvent {
                session_id: session_id.to_string(),
                kind: kind.to_string(),
                x: coords.map(|(x, _)| x),
                y: coords.map(|(_, y)| y),
                label,
                timestamp_ms: now_ms_i64(),
            });
        }
    }

    fn emit_url_changed(&self, session_id: &str, url: &str) {
        let cb = self
            .inner
            .on_url_changed
            .read()
            .ok()
            .and_then(|slot| slot.clone());
        if let Some(cb) = cb {
            cb(session_id, url);
        }
    }

    fn attach_nav_listener(&self, session_id: &str, entry: &Arc<ManagedBrowserSession>) {
        let weak_entry = Arc::downgrade(entry);
        let manager = self.clone();
        let sid = session_id.to_string();
        entry.client.set_on_nav_url(Arc::new(move |new_url| {
            if let Some(session) = weak_entry.upgrade() {
                if let Ok(mut u) = session.current_url.lock() {
                    if *u == new_url {
                        return;
                    }
                    *u = new_url.to_string();
                }
            }
            manager.emit_url_changed(&sid, new_url);
        }));
    }

    pub fn has_session(&self, session_id: &str) -> bool {
        self.inner
            .active_session_ids
            .read()
            .map(|ids| ids.contains(session_id))
            .unwrap_or(false)
    }

    pub fn session_state_version(&self) -> u64 {
        self.inner.session_state_version.load(Ordering::SeqCst)
    }

    fn mark_session_active(&self, session_id: &str) {
        let inserted = self
            .inner
            .active_session_ids
            .write()
            .map(|mut ids| ids.insert(session_id.to_string()))
            .unwrap_or(false);
        if inserted {
            self.inner
                .session_state_version
                .fetch_add(1, Ordering::SeqCst);
        }
    }

    fn mark_session_inactive(&self, session_id: &str) {
        let removed = self
            .inner
            .active_session_ids
            .write()
            .map(|mut ids| ids.remove(session_id))
            .unwrap_or(false);
        if removed {
            self.inner
                .session_state_version
                .fetch_add(1, Ordering::SeqCst);
        }
    }

    fn clear_active_sessions(&self) {
        let had_any = self
            .inner
            .active_session_ids
            .write()
            .map(|mut ids| {
                let any = !ids.is_empty();
                ids.clear();
                any
            })
            .unwrap_or(false);
        if had_any {
            self.inner
                .session_state_version
                .fetch_add(1, Ordering::SeqCst);
        }
    }

    pub fn config(&self) -> BrowserConfig {
        self.inner
            .config
            .read()
            .expect("browser config read lock")
            .clone()
    }

    pub async fn set_config(&self, next: BrowserConfig) {
        let prev = {
            let mut guard = self
                .inner
                .config
                .write()
                .expect("browser config write lock");
            let prev = guard.clone();
            *guard = next.clone();
            prev
        };

        if !next.enabled
            || prev.headless != next.headless
            || prev.custom_binary_path != next.custom_binary_path
        {
            self.shutdown_all().await;
        } else if prev.allow_localhost != next.allow_localhost {
            let sessions: Vec<_> = {
                let map = self.inner.sessions.lock().await;
                map.values().cloned().collect()
            };
            for session in sessions {
                session.set_allow_localhost(next.allow_localhost);
            }
        }
    }

    pub async fn status(&self) -> BrowserRuntimeStatus {
        let cfg = self.config();
        let detected = detect_chromium_browser(cfg.custom_binary_path.as_deref());
        let active_sessions = {
            let map = self.inner.sessions.lock().await;
            map.iter()
                .filter(|(_, s)| s.client.is_alive())
                .map(|(session_id, s)| ActiveBrowserSessionView {
                    session_id: session_id.clone(),
                    current_url: s.current_url(),
                    title: s.current_title(),
                    headless: s.headless,
                    started_at_ms: s.started_at_ms,
                })
                .collect()
        };

        BrowserRuntimeStatus {
            enabled: cfg.enabled,
            headless: cfg.headless,
            allow_localhost: cfg.allow_localhost,
            binary_found: detected.is_some(),
            browser_kind: detected.as_ref().map(|(k, _)| *k),
            binary_path: detected.map(|(_, p)| p.to_string_lossy().to_string()),
            custom_binary_path: cfg.custom_binary_path,
            active_sessions,
            install_hint: install_hint_for_platform().to_string(),
        }
    }

    pub async fn active_session_count(&self) -> usize {
        let map = self.inner.sessions.lock().await;
        map.values().filter(|s| s.client.is_alive()).count()
    }

    pub async fn current_url_for_session(&self, session_id: &str) -> Option<String> {
        let session = {
            let map = self.inner.sessions.lock().await;
            map.get(session_id).filter(|s| s.client.is_alive()).cloned()
        }?;
        if let Ok(meta) = session.client.page_meta().await {
            if !meta.url.trim().is_empty() {
                session.set_meta(&meta);
                return Some(meta.url);
            }
        }
        Some(session.current_url())
    }

    pub async fn open_url(
        &self,
        session_id: &str,
        raw_url: &str,
        cancel: &CancellationToken,
    ) -> Result<BrowserPageSummary, ToolError> {
        let cfg = self.config();
        if !cfg.enabled {
            return Err(ToolError::Execution(
                "Native Browser is disabled in Settings.".to_string(),
            ));
        }

        let validated = validate_browser_url(raw_url, cfg.allow_localhost, cancel).await?;
        let session = self.get_or_launch_session(session_id, cancel).await?;
        session.set_allow_localhost(cfg.allow_localhost);
        session.touch();
        let meta = session.client.navigate(validated.as_str()).await?;
        validate_post_nav_url(&session, &meta, cfg.allow_localhost, cancel).await?;
        session.set_meta(&meta);
        if let Ok(mut refs) = session.last_refs.lock() {
            refs.clear();
        }
        self.emit_action(session_id, "navigate", None, Some(meta.url.clone()));
        Ok(meta)
    }

    pub async fn snapshot(&self, session_id: &str) -> Result<BrowserSnapshot, ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        let meta = session.client.page_meta().await?;
        session.set_meta(&meta);
        let ax_nodes = session.client.get_full_ax_tree().await?;
        let (tree_text, ref_map, element_count, truncated) =
            build_ax_snapshot(&ax_nodes, DEFAULT_AX_SNAPSHOT_MAX_CHARS);
        if let Ok(mut refs) = session.last_refs.lock() {
            *refs = ref_map;
        }
        Ok(BrowserSnapshot {
            url: meta.url,
            title: meta.title,
            tree_text,
            element_count,
            truncated,
        })
    }

    pub async fn click_ref(
        &self,
        session_id: &str,
        element_ref: &str,
    ) -> Result<BrowserPageSummary, ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        let normalized = normalize_element_ref(element_ref);
        let backend_node_id = session
            .last_refs
            .lock()
            .ok()
            .and_then(|map| map.get(&normalized).copied())
            .ok_or_else(|| {
                ToolError::InvalidInput(format!(
                    "Unknown element ref \"{element_ref}\". Call browser_snapshot first to get fresh [eN] refs."
                ))
            })?;
        let (x, y) = session.client.click_backend_node(backend_node_id).await?;
        self.emit_action(session_id, "click", Some((x, y)), Some(normalized.clone()));
        let meta = session.client.page_meta().await?;
        let cfg = self.config();
        let cancel = CancellationToken::new();
        validate_post_nav_url(&session, &meta, cfg.allow_localhost, &cancel).await?;
        session.set_meta(&meta);
        Ok(meta)
    }

    pub async fn type_ref(
        &self,
        session_id: &str,
        element_ref: &str,
        text: &str,
        submit: bool,
    ) -> Result<BrowserPageSummary, ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        let normalized = normalize_element_ref(element_ref);
        let backend_node_id = session
            .last_refs
            .lock()
            .ok()
            .and_then(|map| map.get(&normalized).copied())
            .ok_or_else(|| {
                ToolError::InvalidInput(format!(
                    "Unknown element ref \"{element_ref}\". Call browser_snapshot first to get fresh [eN] refs."
                ))
            })?;
        let coords = session
            .client
            .type_into_backend_node(backend_node_id, text, submit)
            .await?;
        self.emit_action(session_id, "type", coords, Some(normalized));
        let meta = session.client.page_meta().await?;
        let cfg = self.config();
        let cancel = CancellationToken::new();
        validate_post_nav_url(&session, &meta, cfg.allow_localhost, &cancel).await?;
        session.set_meta(&meta);
        Ok(meta)
    }

    pub async fn scroll(
        &self,
        session_id: &str,
        direction: ScrollDirection,
        pixels: u32,
    ) -> Result<BrowserScrollResult, ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        let res = session.client.scroll(direction, pixels).await?;
        self.emit_action(
            session_id,
            "scroll",
            None,
            Some(match direction {
                ScrollDirection::Up => "up".to_string(),
                ScrollDirection::Down => "down".to_string(),
            }),
        );
        Ok(res)
    }

    pub async fn start_screencast(
        &self,
        session_id: &str,
        max_width: Option<u32>,
        max_height: Option<u32>,
        quality: Option<u8>,
    ) -> Result<
        (
            BrowserViewportState,
            tokio::sync::mpsc::Receiver<CdpScreencastFrame>,
            Option<BrowserScreencastFrame>,
        ),
        ToolError,
    > {
        let session = self.require_session(session_id).await?;
        session.touch();
        let width = max_width.unwrap_or(DEFAULT_VIEWPORT_WIDTH);
        let height = max_height.unwrap_or(DEFAULT_VIEWPORT_HEIGHT);
        let jpeg_quality = quality.unwrap_or(72);

        let (rx, initial) = session
            .client
            .start_screencast(width, height, jpeg_quality)
            .await?;
        let viewport = self.build_viewport_state(session_id, &session, true).await;
        let initial_frame =
            initial.map(|frame| self.wrap_screencast_frame(session_id, &session, frame));
        Ok((viewport, rx, initial_frame))
    }

    pub async fn stop_screencast(&self, session_id: &str) {
        let session = {
            let map = self.inner.sessions.lock().await;
            map.get(session_id).cloned()
        };
        if let Some(session) = session {
            session.client.stop_screencast().await;
        }
    }

    pub async fn resize_viewport(
        &self,
        session_id: &str,
        width: u32,
        height: u32,
        quality: Option<u8>,
    ) -> Result<(BrowserViewportState, Option<BrowserScreencastFrame>), ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        let jpeg_quality = quality.unwrap_or(68);
        let frame = session
            .client
            .resize_viewport(width, height, jpeg_quality)
            .await?;
        let streaming = session.client.is_screencast_active();
        let viewport = self
            .build_viewport_state(session_id, &session, streaming)
            .await;
        let wrapped = frame.map(|f| self.wrap_screencast_frame(session_id, &session, f));
        Ok((viewport, wrapped))
    }

    pub async fn decorate_screencast_frame(
        &self,
        session_id: &str,
        frame: CdpScreencastFrame,
    ) -> BrowserScreencastFrame {
        let session = {
            let map = self.inner.sessions.lock().await;
            map.get(session_id).cloned()
        };
        match session {
            Some(s) => self.wrap_screencast_frame(session_id, &s, frame),
            None => BrowserScreencastFrame {
                session_id: session_id.to_string(),
                data_base64: frame.data_base64,
                mime: "image/jpeg".to_string(),
                device_width: frame.device_width,
                device_height: frame.device_height,
                page_scale_factor: frame.page_scale_factor,
                scroll_offset_x: frame.scroll_offset_x,
                scroll_offset_y: frame.scroll_offset_y,
                timestamp_ms: frame.timestamp_ms,
                url: String::new(),
                title: String::new(),
            },
        }
    }

    fn wrap_screencast_frame(
        &self,
        session_id: &str,
        session: &ManagedBrowserSession,
        frame: CdpScreencastFrame,
    ) -> BrowserScreencastFrame {
        BrowserScreencastFrame {
            session_id: session_id.to_string(),
            data_base64: frame.data_base64,
            mime: "image/jpeg".to_string(),
            device_width: frame.device_width,
            device_height: frame.device_height,
            page_scale_factor: frame.page_scale_factor,
            scroll_offset_x: frame.scroll_offset_x,
            scroll_offset_y: frame.scroll_offset_y,
            timestamp_ms: frame.timestamp_ms,
            url: session.current_url(),
            title: session.current_title(),
        }
    }

    async fn build_viewport_state(
        &self,
        session_id: &str,
        session: &ManagedBrowserSession,
        streaming: bool,
    ) -> BrowserViewportState {
        let meta = session
            .client
            .page_meta()
            .await
            .unwrap_or_else(|_| BrowserPageSummary {
                url: session.current_url(),
                title: session.current_title(),
            });
        session.set_meta(&meta);
        let (can_go_back, can_go_forward) = session
            .client
            .navigation_history()
            .await
            .unwrap_or((false, false));
        let (viewport_width, viewport_height) = session
            .client
            .viewport_dimensions()
            .await
            .unwrap_or((DEFAULT_VIEWPORT_WIDTH, DEFAULT_VIEWPORT_HEIGHT));
        BrowserViewportState {
            session_id: session_id.to_string(),
            url: meta.url,
            title: meta.title,
            can_go_back,
            can_go_forward,
            viewport_width,
            viewport_height,
            streaming,
        }
    }

    pub async fn navigate_user_url(
        &self,
        session_id: &str,
        raw_url: &str,
        cancel: &CancellationToken,
    ) -> Result<(BrowserViewportState, Option<BrowserScreencastFrame>), ToolError> {
        let cfg = self.config();
        let validated = validate_browser_url(raw_url, cfg.allow_localhost, cancel).await?;
        let session = self.require_session(session_id).await?;
        session.set_allow_localhost(cfg.allow_localhost);
        session.touch();
        let meta = session.client.navigate(validated.as_str()).await?;
        validate_post_nav_url(&session, &meta, cfg.allow_localhost, cancel).await?;
        session.set_meta(&meta);
        if let Ok(mut refs) = session.last_refs.lock() {
            refs.clear();
        }
        self.emit_url_changed(session_id, &meta.url);
        let streaming = session.client.is_screencast_active();
        let fresh_frame = if streaming {
            session
                .client
                .refresh_screencast_after_navigation()
                .await
                .map(|f| self.wrap_screencast_frame(session_id, &session, f))
        } else {
            None
        };
        let viewport = self
            .build_viewport_state(session_id, &session, streaming)
            .await;
        Ok((viewport, fresh_frame))
    }

    pub async fn navigate_history(
        &self,
        session_id: &str,
        direction: BrowserNavDirection,
    ) -> Result<(BrowserViewportState, Option<BrowserScreencastFrame>), ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        let meta = session.client.navigate_history(direction).await?;
        let cfg = self.config();
        let cancel = CancellationToken::new();
        validate_post_nav_url(&session, &meta, cfg.allow_localhost, &cancel).await?;
        session.set_meta(&meta);
        if let Ok(mut refs) = session.last_refs.lock() {
            refs.clear();
        }
        self.emit_url_changed(session_id, &meta.url);
        let streaming = session.client.is_screencast_active();
        let fresh_frame = if streaming {
            session
                .client
                .refresh_screencast_after_navigation()
                .await
                .map(|f| self.wrap_screencast_frame(session_id, &session, f))
        } else {
            None
        };
        let viewport = self
            .build_viewport_state(session_id, &session, streaming)
            .await;
        Ok((viewport, fresh_frame))
    }

    pub async fn dispatch_input(
        &self,
        session_id: &str,
        event: &BrowserInputEvent,
    ) -> Result<(), ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        session.client.dispatch_input(event).await
    }

    pub async fn screenshot(&self, session_id: &str) -> Result<BrowserScreenshot, ToolError> {
        let session = self.require_session(session_id).await?;
        session.touch();
        let meta = session.client.page_meta().await?;
        session.set_meta(&meta);
        let png_bytes = session.client.capture_screenshot().await?;
        Ok(BrowserScreenshot {
            url: meta.url,
            title: meta.title,
            mime: "image/png".to_string(),
            png_bytes,
        })
    }

    pub async fn close_session(&self, session_id: &str) -> bool {
        let removed = {
            let mut map = self.inner.sessions.lock().await;
            map.remove(session_id)
        };
        if let Some(session) = removed {
            self.mark_session_inactive(session_id);
            session.close().await;
            true
        } else {
            false
        }
    }

    pub async fn shutdown_all(&self) {
        let drained: Vec<_> = {
            let mut map = self.inner.sessions.lock().await;
            map.drain().map(|(_, s)| s).collect()
        };
        self.clear_active_sessions();
        for session in drained {
            session.close().await;
        }
    }

    pub async fn register_session_for_test(
        &self,
        session_id: &str,
        client: CdpClient,
        ephemeral_dir: Option<PathBuf>,
    ) {
        let now = now_ms_i64();
        let entry = Arc::new(ManagedBrowserSession {
            client,
            headless: true,
            started_at_ms: now,
            last_used_ms: AtomicU64::new(now_ms_u64()),
            current_url: StdMutex::new(String::new()),
            current_title: StdMutex::new(String::new()),
            last_refs: StdMutex::new(HashMap::new()),
            process: None,
            test_profile: ephemeral_dir.map(EphemeralProfileGuard::from_existing),
        });
        self.attach_nav_listener(session_id, &entry);
        self.inner
            .sessions
            .lock()
            .await
            .insert(session_id.to_string(), entry);
        self.mark_session_active(session_id);
    }

    async fn require_session(
        &self,
        session_id: &str,
    ) -> Result<Arc<ManagedBrowserSession>, ToolError> {
        let map = self.inner.sessions.lock().await;
        map.get(session_id)
            .filter(|s| s.client.is_alive())
            .cloned()
            .ok_or_else(|| {
                ToolError::Execution(
                    "No active browser session for this conversation. Call browser_open first."
                        .to_string(),
                )
            })
    }

    async fn get_or_launch_session(
        &self,
        session_id: &str,
        cancel: &CancellationToken,
    ) -> Result<Arc<ManagedBrowserSession>, ToolError> {
        {
            let mut map = self.inner.sessions.lock().await;
            if let Some(existing) = map.get(session_id) {
                if existing.client.is_alive() {
                    existing.touch();
                    return Ok(Arc::clone(existing));
                }
                map.remove(session_id);
                self.mark_session_inactive(session_id);
            }
            let alive_count = map.values().filter(|s| s.client.is_alive()).count();
            if alive_count >= MAX_CONCURRENT_BROWSER_SESSIONS {
                return Err(ToolError::Execution(format!(
                    "Maximum of {MAX_CONCURRENT_BROWSER_SESSIONS} concurrent browser sessions reached. Close an active browser session first."
                )));
            }
        }

        let cfg = self.config();
        let (_, binary) =
            detect_chromium_browser(cfg.custom_binary_path.as_deref()).ok_or_else(|| {
                ToolError::Execution(format!(
                    "No Chromium-based browser (Edge, Chrome, Brave, or Chromium) was found. {}",
                    install_hint_for_platform()
                ))
            })?;

        let port = pick_ephemeral_loopback_port()?;
        let cdp_port_guard = register_active_cdp_port(port);
        let proxy = BrowserProxyHandle::start(cfg.allow_localhost).await?;
        let profile = EphemeralProfileGuard::create(session_id).await?;

        let mut cmd = tokio::process::Command::new(&binary);
        cmd.arg(format!("--remote-debugging-port={port}"))
            .arg("--remote-debugging-address=127.0.0.1")
            .arg(format!("--proxy-server={}", proxy.proxy_server_arg()))
            .arg("--proxy-bypass-list=<-loopback>")
            .arg("--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1")
            .arg(format!("--user-data-dir={}", profile.dir.display()))
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-background-networking")
            .arg("--disable-extensions")
            .arg("--disable-sync")
            .arg("--window-size=1280,800");
        if cfg.headless {
            cmd.arg("--headless=new");
        }
        cmd.arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        {
            cmd.creation_flags(0x0800_0000);
        }

        let mut child = cmd.spawn().map_err(|err| {
            ToolError::Execution(format!(
                "Failed launching browser '{}': {err}",
                binary.display()
            ))
        })?;
        let guard = AcpProcessTreeGuard::attach(&child);
        let stderr_buf = StderrRingBuffer::default();
        if let Some(mut stderr) = child.stderr.take() {
            let buf = stderr_buf.clone();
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

        let proc_handle = BrowserProcessHandle {
            child: StdMutex::new(Some(child)),
            guard: StdMutex::new(guard),
            cdp_port_guard: StdMutex::new(Some(cdp_port_guard)),
            proxy: StdMutex::new(Some(proxy)),
            profile,
            stderr: stderr_buf,
        };

        let ws_url = match discover_page_ws_url(port, cancel).await {
            Ok(url) => url,
            Err(err) => {
                proc_handle.terminate_async().await;
                return Err(err);
            }
        };

        let client = match CdpClient::connect(&ws_url, DEFAULT_CDP_REQUEST_TIMEOUT).await {
            Ok(c) => c,
            Err(err) => {
                proc_handle.terminate_async().await;
                return Err(err);
            }
        };

        if let Err(err) = client.enable_domains(cfg.allow_localhost).await {
            client.close_browser().await;
            proc_handle.terminate_async().await;
            return Err(err);
        }

        let entry = Arc::new(ManagedBrowserSession {
            client,
            headless: cfg.headless,
            started_at_ms: now_ms_i64(),
            last_used_ms: AtomicU64::new(now_ms_u64()),
            current_url: StdMutex::new(String::new()),
            current_title: StdMutex::new(String::new()),
            last_refs: StdMutex::new(HashMap::new()),
            process: Some(proc_handle),
            test_profile: None,
        });
        self.attach_nav_listener(session_id, &entry);

        {
            let mut map = self.inner.sessions.lock().await;
            map.insert(session_id.to_string(), Arc::clone(&entry));
        }
        self.mark_session_active(session_id);
        self.ensure_reaper_started();
        Ok(entry)
    }

    fn ensure_reaper_started(&self) {
        if self
            .inner
            .reaper_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let manager = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(BROWSER_IDLE_REAPER_POLL);
            loop {
                interval.tick().await;
                let mut expired = Vec::new();
                {
                    let mut map = manager.inner.sessions.lock().await;
                    let stale_keys: Vec<_> = map
                        .iter()
                        .filter(|(_, s)| {
                            !s.client.is_alive()
                                || (!s.client.is_screencast_active()
                                    && s.idle_ms() >= BROWSER_IDLE_REAPER_TIMEOUT_MS)
                        })
                        .map(|(k, _)| k.clone())
                        .collect();
                    for key in stale_keys {
                        if let Some(session) = map.remove(&key) {
                            manager.mark_session_inactive(&key);
                            expired.push(session);
                        }
                    }
                }
                for session in expired {
                    session.close().await;
                }
            }
        });
    }
}

async fn validate_post_nav_url(
    session: &ManagedBrowserSession,
    meta: &BrowserPageSummary,
    allow_localhost: bool,
    cancel: &CancellationToken,
) -> Result<(), ToolError> {
    if !meta.url.trim().is_empty() && !meta.url.eq_ignore_ascii_case("about:blank") {
        if let Err(err) = validate_browser_url(&meta.url, allow_localhost, cancel).await {
            let _ = session.client.navigate("about:blank").await;
            session.set_meta(&BrowserPageSummary {
                url: "about:blank".to_string(),
                title: String::new(),
            });
            if let Ok(mut refs) = session.last_refs.lock() {
                refs.clear();
            }
            return Err(err);
        }
    }
    Ok(())
}

fn normalize_element_ref(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim()
        .to_ascii_lowercase()
}

fn pick_ephemeral_loopback_port() -> Result<u16, ToolError> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|err| {
        ToolError::Execution(format!("Failed allocating ephemeral CDP port: {err}"))
    })?;
    listener
        .local_addr()
        .map(|addr| addr.port())
        .map_err(|err| ToolError::Execution(format!("Failed reading ephemeral CDP port: {err}")))
}

async fn discover_page_ws_url(port: u16, cancel: &CancellationToken) -> Result<String, ToolError> {
    let http = reqwest::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|err| {
            ToolError::Execution(format!("Failed building CDP discovery client: {err}"))
        })?;

    let list_url = format!("http://127.0.0.1:{port}/json/list");
    let deadline = tokio::time::Instant::now() + CDP_DISCOVERY_TIMEOUT;

    while tokio::time::Instant::now() < deadline {
        if cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        if let Ok(resp) = http.get(&list_url).send().await {
            if let Ok(targets) = resp.json::<Vec<Value>>().await {
                if let Some(ws) = targets.iter().find_map(|t| {
                    let is_page = t.get("type").and_then(Value::as_str) == Some("page");
                    if is_page {
                        t.get("webSocketDebuggerUrl")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    } else {
                        None
                    }
                }) {
                    return Ok(ws);
                }
            }
        }
        tokio::select! {
            biased;
            () = cancel.cancelled() => return Err(ToolError::Cancelled),
            () = tokio::time::sleep(Duration::from_millis(120)) => {}
        }
    }

    Err(ToolError::Execution(format!(
        "Timed out waiting for Chromium CDP endpoint on 127.0.0.1:{port}"
    )))
}

fn now_ms_u64() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn now_ms_i64() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
