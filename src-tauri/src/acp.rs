use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use seri_core::{
    AcpAuthMethod, AcpClient, AcpClientInfo, AcpError, AcpInboundEvent, AcpModelInfo,
    AcpPermissionOutcome, AcpPermissionRequest, AcpPermissionResponder, AcpSessionNewParams,
    AcpSessionUpdate, AcpSpawnSpec, DEFAULT_ACP_REQUEST_TIMEOUT,
};
use seri_providers::{classify_model_tier, CatalogModel, CredentialKind, ReasoningSupport};
use seri_storage::db::Database;
use tokio::sync::{mpsc, Mutex as AsyncMutex};

use crate::state::AppState;

pub const ANTIGRAVITY_ACP_PROVIDER_ID: &str = "antigravity-acp";
pub const ANTIGRAVITY_ACP_AGENT_ID: &str = "antigravity";
pub const ACP_BINARY_PATH_SETTING_KEY: &str = "acp.antigravity.binary_path";
pub const ACP_MODELS_CACHE_KEY: &str = "acp.antigravity.models_cache";

const ACP_IDLE_REAPER_TIMEOUT_MS: u64 = 10 * 60 * 1_000;
const ACP_IDLE_REAPER_POLL_INTERVAL: Duration = Duration::from_secs(30);
const ACP_VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const ACP_LOGIN_TIMEOUT: Duration = Duration::from_secs(120);
const ACP_INSTALL_HINT: &str =
    "Install Google Antigravity CLI (agy) from https://antigravity.google/docs/cli/acp/ and sign in with `agy acp --login`, or set a custom binary path in Settings.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AcpAuthMethodView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AcpRuntimeStatus {
    pub agent_id: String,
    pub provider_id: String,
    pub binary_found: bool,
    pub binary_path: Option<String>,
    pub custom_binary_path: Option<String>,
    pub version: Option<String>,
    pub running: bool,
    pub authenticated: bool,
    pub auth_methods: Vec<AcpAuthMethodView>,
    pub cached_model_count: u32,
    pub last_error: Option<String>,
    pub install_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AcpLoginOutcome {
    pub authenticated: bool,
    pub status: AcpRuntimeStatus,
    pub message: String,
}

pub enum AcpSessionEvent {
    SessionUpdate(AcpSessionUpdate),
    PermissionRequest {
        request: AcpPermissionRequest,
        responder: AcpPermissionResponder,
    },
    TransportClosed {
        exit_code: Option<i32>,
        stderr_tail: String,
    },
}

pub struct AcpTurnRegistration {
    acp_session_id: String,
    subscribers: Arc<StdMutex<HashMap<String, mpsc::UnboundedSender<AcpSessionEvent>>>>,
    active_turns: Arc<AtomicUsize>,
    last_activity_ms: Arc<AtomicU64>,
}

impl Drop for AcpTurnRegistration {
    fn drop(&mut self) {
        if let Ok(mut map) = self.subscribers.lock() {
            map.remove(&self.acp_session_id);
        }
        self.active_turns.fetch_sub(1, Ordering::SeqCst);
        self.last_activity_ms.store(now_ms_u64(), Ordering::SeqCst);
    }
}

struct LiveAcpConnection {
    client: AcpClient,
    binary_path: String,
}

#[cfg(test)]
pub(crate) type TestAcpConnector = Arc<
    dyn Fn() -> Result<(AcpClient, mpsc::UnboundedReceiver<AcpInboundEvent>), AcpError>
        + Send
        + Sync,
>;

struct AcpManagerInner {
    conn: AsyncMutex<Option<LiveAcpConnection>>,
    running: AtomicBool,
    subscribers: Arc<StdMutex<HashMap<String, mpsc::UnboundedSender<AcpSessionEvent>>>>,
    known_sessions: Arc<StdMutex<HashSet<String>>>,
    active_turns: Arc<AtomicUsize>,
    last_activity_ms: Arc<AtomicU64>,
    reaper_started: AtomicBool,
    last_auth_methods: StdMutex<Vec<AcpAuthMethod>>,
    last_authenticated: AtomicBool,
    last_error: StdMutex<Option<String>>,
    #[cfg(test)]
    test_connector: StdMutex<Option<TestAcpConnector>>,
}

#[derive(Clone)]
pub struct AcpRuntimeManager {
    inner: Arc<AcpManagerInner>,
}

impl Default for AcpRuntimeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AcpRuntimeManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(AcpManagerInner {
                conn: AsyncMutex::new(None),
                running: AtomicBool::new(false),
                subscribers: Arc::new(StdMutex::new(HashMap::new())),
                known_sessions: Arc::new(StdMutex::new(HashSet::new())),
                active_turns: Arc::new(AtomicUsize::new(0)),
                last_activity_ms: Arc::new(AtomicU64::new(now_ms_u64())),
                reaper_started: AtomicBool::new(false),
                last_auth_methods: StdMutex::new(Vec::new()),
                last_authenticated: AtomicBool::new(false),
                last_error: StdMutex::new(None),
                #[cfg(test)]
                test_connector: StdMutex::new(None),
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_test_connector(&self, connector: TestAcpConnector) {
        if let Ok(mut slot) = self.inner.test_connector.lock() {
            *slot = Some(connector);
        }
    }

    pub fn is_running(&self) -> bool {
        self.inner.running.load(Ordering::SeqCst)
    }

    pub fn touch_activity(&self) {
        self.inner
            .last_activity_ms
            .store(now_ms_u64(), Ordering::SeqCst);
    }

    pub fn is_session_known(&self, acp_session_id: &str) -> bool {
        self.inner
            .known_sessions
            .lock()
            .ok()
            .is_some_and(|set| set.contains(acp_session_id))
    }

    pub fn mark_session_known(&self, acp_session_id: &str) {
        if let Ok(mut set) = self.inner.known_sessions.lock() {
            set.insert(acp_session_id.to_string());
        }
    }

    pub fn register_turn_listener(
        &self,
        acp_session_id: &str,
    ) -> (
        AcpTurnRegistration,
        mpsc::UnboundedReceiver<AcpSessionEvent>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(mut map) = self.inner.subscribers.lock() {
            map.insert(acp_session_id.to_string(), tx);
        }
        self.inner.active_turns.fetch_add(1, Ordering::SeqCst);
        self.touch_activity();
        (
            AcpTurnRegistration {
                acp_session_id: acp_session_id.to_string(),
                subscribers: Arc::clone(&self.inner.subscribers),
                active_turns: Arc::clone(&self.inner.active_turns),
                last_activity_ms: Arc::clone(&self.inner.last_activity_ms),
            },
            rx,
        )
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut slot) = self.inner.last_error.lock() {
            *slot = err;
        }
    }

    pub fn load_custom_binary_path(db: &Database) -> Option<String> {
        db.get_setting(ACP_BINARY_PATH_SETTING_KEY)
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(str::trim).map(ToString::to_string))
            .filter(|s| !s.is_empty())
    }

    pub fn resolve_binary_path(db: &Database) -> Result<Option<PathBuf>, String> {
        if let Some(custom) = Self::load_custom_binary_path(db) {
            let path = PathBuf::from(&custom);
            if path.is_file() {
                return Ok(Some(path));
            }
            return Err(format!(
                "Configured Antigravity CLI path '{custom}' does not exist or is not a file."
            ));
        }
        Ok(find_agy_in_path())
    }

    pub fn load_cached_models(db: &Database) -> Vec<CatalogModel> {
        let mut models = db
            .get_setting(ACP_MODELS_CACHE_KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_value::<Vec<CatalogModel>>(v).ok())
            .unwrap_or_default();
        for model in &mut models {
            model.reasoning = ReasoningSupport::None;
        }
        models
    }

    pub fn save_cached_models(db: &Database, models: &[CatalogModel]) {
        if let Ok(value) = serde_json::to_value(models) {
            let _ = db.set_setting(ACP_MODELS_CACHE_KEY, &value);
        }
    }

    pub async fn status(&self, db: &Database) -> AcpRuntimeStatus {
        let custom_binary_path = Self::load_custom_binary_path(db);
        let cached_models = Self::load_cached_models(db);
        let (binary_path, resolve_err) = match Self::resolve_binary_path(db) {
            Ok(Some(p)) => (Some(p), None),
            Ok(None) => (None, None),
            Err(err) => (None, Some(err)),
        };

        let version = match &binary_path {
            Some(path) => probe_binary_version(path).await,
            None => None,
        };

        let auth_methods = self
            .inner
            .last_auth_methods
            .lock()
            .ok()
            .map(|methods| {
                methods
                    .iter()
                    .map(|m| AcpAuthMethodView {
                        id: m.id.clone(),
                        name: if m.name.trim().is_empty() {
                            m.id.clone()
                        } else {
                            m.name.clone()
                        },
                        description: m.description.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let last_error = resolve_err.or_else(|| {
            self.inner
                .last_error
                .lock()
                .ok()
                .and_then(|slot| slot.clone())
        });

        let authenticated =
            self.inner.last_authenticated.load(Ordering::SeqCst) || !cached_models.is_empty();

        AcpRuntimeStatus {
            agent_id: ANTIGRAVITY_ACP_AGENT_ID.to_string(),
            provider_id: ANTIGRAVITY_ACP_PROVIDER_ID.to_string(),
            binary_found: binary_path.is_some(),
            binary_path: binary_path.map(|p| p.to_string_lossy().to_string()),
            custom_binary_path,
            version,
            running: self.is_running(),
            authenticated,
            auth_methods,
            cached_model_count: u32::try_from(cached_models.len()).unwrap_or(u32::MAX),
            last_error,
            install_hint: ACP_INSTALL_HINT.to_string(),
        }
    }

    pub async fn set_custom_binary_path(
        &self,
        db: &Database,
        path: Option<&str>,
    ) -> Result<AcpRuntimeStatus, String> {
        let trimmed = path.map(str::trim).filter(|s| !s.is_empty());
        if let Some(raw) = trimmed {
            let candidate = Path::new(raw);
            if !candidate.is_file() {
                return Err(format!(
                    "Antigravity CLI binary not found at '{raw}'. Provide the full path to the `agy` executable."
                ));
            }
            db.set_setting(
                ACP_BINARY_PATH_SETTING_KEY,
                &serde_json::Value::String(raw.to_string()),
            )
            .map_err(|err| err.to_string())?;
        } else {
            db.set_setting(
                ACP_BINARY_PATH_SETTING_KEY,
                &serde_json::Value::String(String::new()),
            )
            .map_err(|err| err.to_string())?;
        }
        self.shutdown().await;
        self.set_last_error(None);
        Ok(self.status(db).await)
    }

    pub async fn ensure_connected(&self, db: &Database) -> Result<AcpClient, String> {
        let mut guard = self.inner.conn.lock().await;
        if let Some(live) = guard.as_ref() {
            if live.client.is_alive() {
                self.touch_activity();
                return Ok(live.client.clone());
            }
        }

        // Clear stale connection state before spawning fresh.
        *guard = None;
        self.inner.running.store(false, Ordering::SeqCst);
        if let Ok(mut known) = self.inner.known_sessions.lock() {
            known.clear();
        }

        let (client, events, binary_label) = self.spawn_raw_client(db)?;
        let init = match client
            .initialize(AcpClientInfo::seri_desktop(), DEFAULT_ACP_REQUEST_TIMEOUT)
            .await
        {
            Ok(init) => init,
            Err(err) => {
                client.shutdown();
                let msg = format_acp_error("initialize", &err, &client.stderr_tail());
                self.set_last_error(Some(msg.clone()));
                return Err(msg);
            }
        };

        if let Ok(mut methods) = self.inner.last_auth_methods.lock() {
            *methods = init.auth_methods;
        }
        self.set_last_error(None);
        self.inner.running.store(true, Ordering::SeqCst);
        self.touch_activity();
        self.spawn_inbound_demuxer(events);
        self.ensure_idle_reaper_started();

        *guard = Some(LiveAcpConnection {
            client: client.clone(),
            binary_path: binary_label,
        });
        Ok(client)
    }

    fn spawn_raw_client(
        &self,
        db: &Database,
    ) -> Result<(AcpClient, mpsc::UnboundedReceiver<AcpInboundEvent>, String), String> {
        #[cfg(test)]
        if let Some(connector) = self
            .inner
            .test_connector
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
        {
            let (client, events) = connector().map_err(|err| err.to_string())?;
            return Ok((client, events, "mock-agy".to_string()));
        }

        let binary = Self::resolve_binary_path(db)?.ok_or_else(|| {
            format!("Google Antigravity CLI (`agy`) was not found. {ACP_INSTALL_HINT}")
        })?;
        let label = binary.to_string_lossy().to_string();
        let spec = AcpSpawnSpec::new(binary, vec!["acp".to_string()]);
        let (client, events) = AcpClient::spawn(&spec).map_err(|err| {
            let msg = format!(
                "Failed to launch official Google Antigravity runtime (`{label} acp`): {err}"
            );
            self.set_last_error(Some(msg.clone()));
            msg
        })?;
        Ok((client, events, label))
    }

    fn spawn_inbound_demuxer(&self, mut events: mpsc::UnboundedReceiver<AcpInboundEvent>) {
        let manager = self.clone();
        tokio::spawn(async move {
            while let Some(ev) = events.recv().await {
                match ev {
                    AcpInboundEvent::SessionUpdate { session_id, update } => {
                        manager.touch_activity();
                        let tx = manager
                            .inner
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&session_id).cloned());
                        if let Some(tx) = tx {
                            let _ = tx.send(AcpSessionEvent::SessionUpdate(update));
                        }
                    }
                    AcpInboundEvent::PermissionRequest { request, responder } => {
                        manager.touch_activity();
                        let tx = manager
                            .inner
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&request.session_id).cloned());
                        if let Some(tx) = tx {
                            let _ =
                                tx.send(AcpSessionEvent::PermissionRequest { request, responder });
                        } else {
                            let _ = responder.respond(AcpPermissionOutcome::Cancelled);
                        }
                    }
                    AcpInboundEvent::TransportClosed {
                        exit_code,
                        stderr_tail,
                    } => {
                        manager.inner.running.store(false, Ordering::SeqCst);
                        if let Ok(mut known) = manager.inner.known_sessions.lock() {
                            known.clear();
                        }
                        if !stderr_tail.is_empty() {
                            manager.set_last_error(Some(stderr_tail.clone()));
                        }
                        let listeners: Vec<_> = manager
                            .inner
                            .subscribers
                            .lock()
                            .ok()
                            .map(|map| map.values().cloned().collect())
                            .unwrap_or_default();
                        for tx in listeners {
                            let _ = tx.send(AcpSessionEvent::TransportClosed {
                                exit_code,
                                stderr_tail: stderr_tail.clone(),
                            });
                        }
                        break;
                    }
                }
            }
        });
    }

    fn ensure_idle_reaper_started(&self) {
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
            let mut interval = tokio::time::interval(ACP_IDLE_REAPER_POLL_INTERVAL);
            loop {
                interval.tick().await;
                if !manager.is_running() {
                    continue;
                }
                if manager.inner.active_turns.load(Ordering::SeqCst) > 0 {
                    continue;
                }
                let last = manager.inner.last_activity_ms.load(Ordering::SeqCst);
                let elapsed = now_ms_u64().saturating_sub(last);
                if elapsed >= ACP_IDLE_REAPER_TIMEOUT_MS {
                    manager.shutdown().await;
                }
            }
        });
    }

    pub async fn refresh_models(&self, state: &AppState) -> Result<Vec<CatalogModel>, String> {
        let client = self.ensure_connected(&state.db).await?;
        let probe_cwd = state.data_dir.to_string_lossy().to_string();
        let created = client
            .session_new(
                AcpSessionNewParams {
                    cwd: probe_cwd,
                    mcp_servers: Vec::new(),
                },
                DEFAULT_ACP_REQUEST_TIMEOUT,
            )
            .await
            .map_err(|err| {
                let msg = format_acp_error("session/new", &err, &client.stderr_tail());
                self.set_last_error(Some(msg.clone()));
                msg
            })?;

        self.mark_session_known(&created.session_id);
        self.inner.last_authenticated.store(true, Ordering::SeqCst);
        self.set_last_error(None);

        let catalog_models: Vec<CatalogModel> = created
            .models
            .into_iter()
            .map(acp_model_to_catalog_model)
            .collect();

        Self::save_cached_models(&state.db, &catalog_models);
        state.catalog_cache.invalidate();
        Ok(catalog_models)
    }

    pub async fn start_login(&self, state: &AppState) -> Result<AcpLoginOutcome, String> {
        let client = self.ensure_connected(&state.db).await?;
        let auth_methods = self
            .inner
            .last_auth_methods
            .lock()
            .ok()
            .map(|m| m.clone())
            .unwrap_or_default();

        if let Some(first_method) = auth_methods.first() {
            if let Err(err) = client
                .authenticate(&first_method.id, ACP_LOGIN_TIMEOUT)
                .await
            {
                let msg = format_acp_error("authenticate", &err, &client.stderr_tail());
                self.set_last_error(Some(msg.clone()));
                let status = self.status(&state.db).await;
                return Ok(AcpLoginOutcome {
                    authenticated: false,
                    status,
                    message: format!(
                        "{msg} You can also run `agy acp --login` in a terminal to complete Google sign-in."
                    ),
                });
            }
        }

        match self.refresh_models(state).await {
            Ok(models) => {
                let status = self.status(&state.db).await;
                Ok(AcpLoginOutcome {
                    authenticated: true,
                    status,
                    message: format!(
                        "Connected to Google Antigravity (ACP). Loaded {} model(s).",
                        models.len()
                    ),
                })
            }
            Err(err) => {
                let status = self.status(&state.db).await;
                Ok(AcpLoginOutcome {
                    authenticated: false,
                    status,
                    message: format!(
                        "Antigravity runtime did not complete session setup: {err} Run `agy acp --login` if sign-in is required."
                    ),
                })
            }
        }
    }

    pub async fn shutdown(&self) {
        let mut guard = self.inner.conn.lock().await;
        if let Some(live) = guard.take() {
            let _ = live.binary_path;
            live.client.shutdown();
        }
        self.inner.running.store(false, Ordering::SeqCst);
        if let Ok(mut known) = self.inner.known_sessions.lock() {
            known.clear();
        }
    }
}

pub fn acp_model_to_catalog_model(model: AcpModelInfo) -> CatalogModel {
    let display_name = if model.name.trim().is_empty() {
        model.id.clone()
    } else {
        model.name
    };
    let model_tier = classify_model_tier(
        ANTIGRAVITY_ACP_PROVIDER_ID,
        &model.id,
        CredentialKind::Subscription,
    );
    CatalogModel {
        provider_id: ANTIGRAVITY_ACP_PROVIDER_ID.to_string(),
        model_id: model.id,
        display_name,
        credential_kind: CredentialKind::Subscription,
        context_window: 1_000_000,
        max_output_tokens: 65_536,
        supports_tool_calling: true,
        supports_vision: true,
        reasoning: ReasoningSupport::None,
        pricing: None,
        context_tiers: Vec::new(),
        speed_tiers: Vec::new(),
        model_tier,
    }
}

pub fn format_acp_error(stage: &str, err: &AcpError, stderr_tail: &str) -> String {
    let base = match err {
        AcpError::Rpc { code, message, .. } => {
            format!("Antigravity ACP {stage} failed (RPC {code}): {message}")
        }
        other => format!("Antigravity ACP {stage} failed: {other}"),
    };
    let tail = stderr_tail.trim();
    if tail.is_empty() || base.contains(tail) {
        base
    } else {
        let snippet: String = tail.chars().take(400).collect();
        format!("{base} ({snippet})")
    }
}

fn find_agy_in_path() -> Option<PathBuf> {
    #[cfg(windows)]
    let candidate_names: &[&str] = &["agy.exe", "agy.cmd", "agy.bat", "agy"];
    #[cfg(not(windows))]
    let candidate_names: &[&str] = &["agy"];

    if let Some(path_os) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_os) {
            for name in candidate_names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    #[cfg(windows)]
    {
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let user_profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
        for candidate in
            windows_agy_fallback_candidates(local_app_data.as_deref(), user_profile.as_deref())
        {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            for rel in [
                ".agy/bin/agy",
                ".antigravity/bin/agy",
                ".local/bin/agy",
                "/opt/homebrew/bin/agy",
                "/usr/local/bin/agy",
            ] {
                let p = if rel.starts_with('/') {
                    PathBuf::from(rel)
                } else {
                    PathBuf::from(&home).join(rel)
                };
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }

    None
}

#[cfg(any(windows, test))]
fn windows_agy_fallback_candidates(
    local_app_data: Option<&Path>,
    user_profile: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(local) = local_app_data {
        out.push(local.join("agy").join("bin").join("agy.exe"));
        out.push(
            local
                .join("Programs")
                .join("Antigravity")
                .join("bin")
                .join("agy.exe"),
        );
    }
    if let Some(profile) = user_profile {
        out.push(profile.join(".agy").join("bin").join("agy.exe"));
        out.push(profile.join(".antigravity").join("bin").join("agy.exe"));
    }
    out
}

async fn probe_binary_version(path: &Path) -> Option<String> {
    let mut cmd = tokio::process::Command::new(path);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let output = tokio::time::timeout(ACP_VERSION_PROBE_TIMEOUT, cmd.output())
        .await
        .ok()?
        .ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !stdout.is_empty() {
        return stdout.lines().next().map(|l| l.trim().to_string());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !stderr.is_empty() {
        return stderr.lines().next().map(|l| l.trim().to_string());
    }
    None
}

fn now_ms_u64() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_fallback_includes_official_localappdata_agy_bin_first() {
        let local = PathBuf::from(r"C:\Users\tester\AppData\Local");
        let profile = PathBuf::from(r"C:\Users\tester");
        let candidates = windows_agy_fallback_candidates(Some(&local), Some(&profile));

        assert_eq!(
            candidates.first(),
            Some(&local.join("agy").join("bin").join("agy.exe"))
        );
        assert!(candidates.contains(
            &local
                .join("Programs")
                .join("Antigravity")
                .join("bin")
                .join("agy.exe")
        ));
    }

    #[test]
    fn acp_catalog_model_disables_separate_reasoning_toggle() {
        let catalog = acp_model_to_catalog_model(AcpModelInfo {
            id: "gemini-4-neon-high".to_string(),
            name: "Gemini 4 Neon (High)".to_string(),
            description: None,
        });
        assert_eq!(catalog.reasoning, ReasoningSupport::None);
    }
}
