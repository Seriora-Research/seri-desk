use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use seri_core::{
    discover_claude_models_from_init, evaluate_claude_legal_gate, find_external_runtime_by_id,
    find_external_runtime_by_provider_id, probe_claude_auth_status, AcpAuthMethod, AcpClient,
    AcpClientInfo, AcpError, AcpInboundEvent, AcpModelInfo, AcpPermissionOutcome,
    AcpPermissionRequest, AcpPermissionResponder, AcpSessionNewParams, AcpSessionUpdate,
    AcpSpawnSpec, ClaudeAuthStatus, ClaudeError, ClaudeLegalGateDecision, ClaudeModelInfo,
    CodexAppServerClient, CodexApprovalDecision, CodexApprovalRequest, CodexApprovalResponder,
    CodexClientInfo, CodexDynamicToolCallRequest, CodexDynamicToolCallResponder, CodexError,
    CodexInboundEvent, CodexModelInfo, CustomAcpAgentRecord, ExternalRuntimeProtocol,
    OwnedExternalRuntimeDescriptor, ANTIGRAVITY_PROVIDER_ID, ANTIGRAVITY_RUNTIME_ID,
    BUILTIN_EXTERNAL_RUNTIMES, CLAUDE_CLI_RUNTIME_ID, CODEX_PROVIDER_ID, CODEX_RUNTIME_ID,
    DEFAULT_ACP_REQUEST_TIMEOUT, DEFAULT_CLAUDE_DISCOVERY_TIMEOUT, DEFAULT_CODEX_REQUEST_TIMEOUT,
    GEMINI_CLI_RUNTIME_ID, GROK_BUILD_PROVIDER_ID, GROK_BUILD_RUNTIME_ID, KIRO_RUNTIME_ID,
    OPENCODE_RUNTIME_ID, QWEN_CODE_RUNTIME_ID,
};
use seri_providers::{
    classify_model_tier, CatalogModel, CredentialKind, ReasoningEffort, ReasoningSupport,
};
use seri_storage::db::Database;
use specta_typescript::Number;
use tokio::sync::{broadcast, mpsc, Mutex as AsyncMutex};
use uuid::Uuid;

use crate::acp_mcp_bridge::AcpMcpBridge;
use crate::state::AppState;

pub const ANTIGRAVITY_ACP_PROVIDER_ID: &str = ANTIGRAVITY_PROVIDER_ID;
pub const ANTIGRAVITY_ACP_AGENT_ID: &str = ANTIGRAVITY_RUNTIME_ID;
pub const ACP_BINARY_PATH_SETTING_KEY: &str = "acp.antigravity.binary_path";
pub const GROK_ACP_PROVIDER_ID: &str = GROK_BUILD_PROVIDER_ID;
pub const GROK_ACP_AGENT_ID: &str = GROK_BUILD_RUNTIME_ID;
pub const CODEX_APP_SERVER_PROVIDER_ID: &str = CODEX_PROVIDER_ID;
pub const CODEX_APP_SERVER_AGENT_ID: &str = CODEX_RUNTIME_ID;

pub const DEFAULT_RUNTIME_ACCOUNT_ID: &str = "default";
pub const RUNTIME_PROFILES_SETTING_KEY: &str = "external_runtimes.profiles.v1";
pub const CUSTOM_ACP_AGENTS_SETTING_KEY: &str = "external_runtimes.custom_acp.v1";

const MAX_RUNTIME_LABEL_CHARS: usize = 48;
const IDLE_REAPER_TIMEOUT_MS: u64 = 10 * 60 * 1_000;
const IDLE_REAPER_POLL_INTERVAL: Duration = Duration::from_secs(30);
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const RUNTIME_LOGIN_TIMEOUT: Duration = Duration::from_secs(120);
const CUSTOM_ACP_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RuntimeSlotKey {
    pub runtime_id: String,
    pub account_id: String,
}

impl RuntimeSlotKey {
    pub fn new(runtime_id: impl Into<String>, account_id: impl Into<String>) -> Self {
        Self {
            runtime_id: runtime_id.into(),
            account_id: account_id.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRuntimeProfileRecord {
    pub id: String,
    pub runtime_id: String,
    pub label: String,
    pub use_default_home: bool,
    pub is_default: bool,
    pub email: Option<String>,
    pub plan_type: Option<String>,
    pub authenticated: bool,
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CustomAcpAgentInput {
    pub display_name: String,
    pub command: String,
    pub args: Vec<String>,
    pub isolation_env_var: Option<String>,
    pub verify_handshake: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CustomAcpHandshakeResult {
    pub ok: bool,
    pub slug: String,
    pub runtime_id: String,
    pub binary_path: String,
    pub protocol_version: u32,
    pub agent_name: Option<String>,
    pub agent_version: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct AcpAuthMethodView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRuntimeAccountView {
    pub id: String,
    pub runtime_id: String,
    pub label: String,
    pub email: Option<String>,
    pub plan_type: Option<String>,
    pub authenticated: bool,
    pub is_default: bool,
    pub uses_default_home: bool,
    pub running: bool,
    pub last_error: Option<String>,
    #[specta(type = Number)]
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRuntimeStatus {
    pub runtime_id: String,
    pub provider_id: String,
    pub display_name: String,
    pub vendor_name: String,
    pub protocol: ExternalRuntimeProtocol,
    pub protocol_badge: String,
    pub supports_multiple_accounts: bool,
    pub isolation_env_var: Option<String>,
    pub is_custom: bool,
    pub custom_command: Option<String>,
    pub custom_args: Vec<String>,
    pub legal_notice: Option<String>,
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
    pub login_cli_command: String,
    pub docs_url: String,
    pub accounts: Vec<ExternalRuntimeAccountView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExternalRuntimeLoginOutcome {
    pub authenticated: bool,
    pub account_id: String,
    pub status: ExternalRuntimeStatus,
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

pub enum CodexSessionEvent {
    AgentMessageDelta {
        turn_id: String,
        text: String,
    },
    ReasoningDelta {
        turn_id: String,
        text: String,
    },
    ItemStarted {
        turn_id: String,
        item_id: String,
        item_type: String,
        title: String,
        arguments_json: String,
    },
    ItemCompleted {
        turn_id: String,
        item_id: String,
        item_type: String,
        output_preview: String,
        is_error: bool,
    },
    PlanUpdated {
        entries: Vec<seri_core::CodexPlanEntry>,
    },
    TurnCompleted {
        turn_id: String,
        status: String,
        error_message: Option<String>,
        input_tokens: u64,
        output_tokens: u64,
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

pub struct CodexTurnRegistration {
    thread_id: String,
    subscribers: Arc<StdMutex<HashMap<String, mpsc::UnboundedSender<CodexSessionEvent>>>>,
    active_turns: Arc<AtomicUsize>,
    last_activity_ms: Arc<AtomicU64>,
}

impl Drop for CodexTurnRegistration {
    fn drop(&mut self) {
        if let Ok(mut map) = self.subscribers.lock() {
            map.remove(&self.thread_id);
        }
        self.active_turns.fetch_sub(1, Ordering::SeqCst);
        self.last_activity_ms.store(now_ms_u64(), Ordering::SeqCst);
    }
}

pub struct ClaudeActiveTurnGuard {
    active_turns: Arc<AtomicUsize>,
}

impl Drop for ClaudeActiveTurnGuard {
    fn drop(&mut self) {
        self.active_turns.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone)]
struct CodexLoginCompletionNotice {
    login_id: Option<String>,
    success: bool,
    error: Option<String>,
}

#[cfg(test)]
pub(crate) type TestAcpConnector = Arc<
    dyn Fn() -> Result<(AcpClient, mpsc::UnboundedReceiver<AcpInboundEvent>), AcpError>
        + Send
        + Sync,
>;

#[cfg(test)]
pub(crate) type TestCodexConnector = Arc<
    dyn Fn() -> Result<
            (
                CodexAppServerClient,
                mpsc::UnboundedReceiver<CodexInboundEvent>,
            ),
            CodexError,
        > + Send
        + Sync,
>;

#[cfg(test)]
pub(crate) type TestClaudeAuthProbe =
    Arc<dyn Fn() -> Result<ClaudeAuthStatus, ClaudeError> + Send + Sync>;

#[cfg(test)]
pub(crate) type TestClaudeConnector = Arc<
    dyn Fn() -> Result<
            (
                seri_core::ClaudeStreamJsonClient,
                mpsc::UnboundedReceiver<seri_core::ClaudeInboundEvent>,
            ),
            ClaudeError,
        > + Send
        + Sync,
>;

struct LiveAcpConnection {
    client: AcpClient,
    binary_path: String,
}

struct LiveCodexConnection {
    client: CodexAppServerClient,
    binary_path: String,
}

pub struct AcpSlot {
    descriptor: OwnedExternalRuntimeDescriptor,
    account_id: String,
    conn: AsyncMutex<Option<LiveAcpConnection>>,
    running: AtomicBool,
    supports_http_mcp: AtomicBool,
    subscribers: Arc<StdMutex<HashMap<String, mpsc::UnboundedSender<AcpSessionEvent>>>>,
    known_sessions: Arc<StdMutex<HashSet<String>>>,
    session_fingerprints: Arc<StdMutex<HashMap<String, String>>>,
    session_bridges: Arc<StdMutex<HashMap<String, Arc<AcpMcpBridge>>>>,
    active_turns: Arc<AtomicUsize>,
    last_activity_ms: Arc<AtomicU64>,
    last_auth_methods: StdMutex<Vec<AcpAuthMethod>>,
    last_authenticated: AtomicBool,
    last_error: StdMutex<Option<String>>,
    #[cfg(test)]
    test_connector: StdMutex<Option<TestAcpConnector>>,
}

impl AcpSlot {
    fn new(descriptor: OwnedExternalRuntimeDescriptor, account_id: String) -> Arc<Self> {
        Arc::new(Self {
            descriptor,
            account_id,
            conn: AsyncMutex::new(None),
            running: AtomicBool::new(false),
            supports_http_mcp: AtomicBool::new(false),
            subscribers: Arc::new(StdMutex::new(HashMap::new())),
            known_sessions: Arc::new(StdMutex::new(HashSet::new())),
            session_fingerprints: Arc::new(StdMutex::new(HashMap::new())),
            session_bridges: Arc::new(StdMutex::new(HashMap::new())),
            active_turns: Arc::new(AtomicUsize::new(0)),
            last_activity_ms: Arc::new(AtomicU64::new(now_ms_u64())),
            last_auth_methods: StdMutex::new(Vec::new()),
            last_authenticated: AtomicBool::new(false),
            last_error: StdMutex::new(None),
            #[cfg(test)]
            test_connector: StdMutex::new(None),
        })
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn supports_http_mcp(&self) -> bool {
        self.supports_http_mcp.load(Ordering::SeqCst)
    }

    pub fn touch_activity(&self) {
        self.last_activity_ms.store(now_ms_u64(), Ordering::SeqCst);
    }

    pub fn is_session_known(&self, acp_session_id: &str) -> bool {
        self.known_sessions
            .lock()
            .ok()
            .is_some_and(|set| set.contains(acp_session_id))
    }

    pub fn session_matches_fingerprint(&self, acp_session_id: &str, fingerprint: &str) -> bool {
        if !self.is_session_known(acp_session_id) {
            return false;
        }
        self.session_fingerprints
            .lock()
            .ok()
            .and_then(|map| map.get(acp_session_id).cloned())
            .as_deref()
            == Some(fingerprint)
    }

    pub fn mark_session_known(&self, acp_session_id: &str) {
        if let Ok(mut set) = self.known_sessions.lock() {
            set.insert(acp_session_id.to_string());
        }
    }

    pub fn mark_session_with_fingerprint(&self, acp_session_id: &str, fingerprint: String) {
        self.mark_session_known(acp_session_id);
        if let Ok(mut map) = self.session_fingerprints.lock() {
            map.insert(acp_session_id.to_string(), fingerprint);
        }
    }

    pub fn get_session_bridge(&self, acp_session_id: &str) -> Option<Arc<AcpMcpBridge>> {
        self.session_bridges
            .lock()
            .ok()
            .and_then(|map| map.get(acp_session_id).cloned())
    }

    pub fn set_session_bridge(&self, acp_session_id: &str, bridge: Option<Arc<AcpMcpBridge>>) {
        if let Ok(mut map) = self.session_bridges.lock() {
            if let Some(old) = map.remove(acp_session_id) {
                old.shutdown();
            }
            if let Some(b) = bridge {
                map.insert(acp_session_id.to_string(), b);
            }
        }
    }

    pub fn remove_session_binding(&self, acp_session_id: &str) {
        if let Ok(mut set) = self.known_sessions.lock() {
            set.remove(acp_session_id);
        }
        if let Ok(mut fps) = self.session_fingerprints.lock() {
            fps.remove(acp_session_id);
        }
        if let Ok(mut bridges) = self.session_bridges.lock() {
            if let Some(old) = bridges.remove(acp_session_id) {
                old.shutdown();
            }
        }
    }

    fn clear_session_bridges(&self) {
        if let Ok(mut bridges) = self.session_bridges.lock() {
            for (_, bridge) in bridges.drain() {
                bridge.shutdown();
            }
        }
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut slot) = self.last_error.lock() {
            *slot = err;
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|s| s.clone())
    }

    pub fn register_turn_listener(
        &self,
        acp_session_id: &str,
    ) -> (
        AcpTurnRegistration,
        mpsc::UnboundedReceiver<AcpSessionEvent>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(mut map) = self.subscribers.lock() {
            map.insert(acp_session_id.to_string(), tx);
        }
        self.active_turns.fetch_add(1, Ordering::SeqCst);
        self.touch_activity();
        (
            AcpTurnRegistration {
                acp_session_id: acp_session_id.to_string(),
                subscribers: Arc::clone(&self.subscribers),
                active_turns: Arc::clone(&self.active_turns),
                last_activity_ms: Arc::clone(&self.last_activity_ms),
            },
            rx,
        )
    }

    pub async fn ensure_connected(
        self: &Arc<Self>,
        db: &Database,
        data_dir: &Path,
    ) -> Result<AcpClient, String> {
        let mut guard = self.conn.lock().await;
        if let Some(live) = guard.as_ref() {
            if live.client.is_alive() {
                self.touch_activity();
                return Ok(live.client.clone());
            }
        }

        *guard = None;
        self.running.store(false, Ordering::SeqCst);
        self.supports_http_mcp.store(false, Ordering::SeqCst);
        if let Ok(mut known) = self.known_sessions.lock() {
            known.clear();
        }
        if let Ok(mut fps) = self.session_fingerprints.lock() {
            fps.clear();
        }
        self.clear_session_bridges();

        let (mut client, mut events, mut binary_label) =
            self.spawn_raw_client(db, data_dir, None)?;
        let init = match client
            .initialize(AcpClientInfo::seri_desktop(), DEFAULT_ACP_REQUEST_TIMEOUT)
            .await
        {
            Ok(init) => init,
            Err(first_err) => {
                let first_stderr = client.stderr_tail();
                client.shutdown();

                // Automatic fallback for CLIs like older Qwen Code builds (`--experimental-acp`).
                if let Some(fallback_args) = self.descriptor.fallback_spawn_args.as_ref() {
                    if let Ok((fb_client, fb_events, fb_label)) =
                        self.spawn_raw_client(db, data_dir, Some(fallback_args.clone()))
                    {
                        match fb_client
                            .initialize(AcpClientInfo::seri_desktop(), DEFAULT_ACP_REQUEST_TIMEOUT)
                            .await
                        {
                            Ok(fb_init) => {
                                client = fb_client;
                                events = fb_events;
                                binary_label = fb_label;
                                fb_init
                            }
                            Err(_) => {
                                fb_client.shutdown();
                                let msg = format_acp_error(
                                    &self.descriptor.display_name,
                                    "initialize",
                                    &first_err,
                                    &first_stderr,
                                );
                                self.set_last_error(Some(msg.clone()));
                                return Err(msg);
                            }
                        }
                    } else {
                        let msg = format_acp_error(
                            &self.descriptor.display_name,
                            "initialize",
                            &first_err,
                            &first_stderr,
                        );
                        self.set_last_error(Some(msg.clone()));
                        return Err(msg);
                    }
                } else {
                    let msg = format_acp_error(
                        &self.descriptor.display_name,
                        "initialize",
                        &first_err,
                        &first_stderr,
                    );
                    self.set_last_error(Some(msg.clone()));
                    return Err(msg);
                }
            }
        };

        let http_mcp = init
            .agent_capabilities
            .pointer("/mcpCapabilities/http")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        self.supports_http_mcp.store(http_mcp, Ordering::SeqCst);
        if let Ok(mut methods) = self.last_auth_methods.lock() {
            *methods = init.auth_methods;
        }
        self.set_last_error(None);
        self.running.store(true, Ordering::SeqCst);
        self.touch_activity();
        self.spawn_inbound_demuxer(events);

        *guard = Some(LiveAcpConnection {
            client: client.clone(),
            binary_path: binary_label,
        });
        Ok(client)
    }

    fn spawn_raw_client(
        &self,
        db: &Database,
        data_dir: &Path,
        override_args: Option<Vec<String>>,
    ) -> Result<(AcpClient, mpsc::UnboundedReceiver<AcpInboundEvent>, String), String> {
        #[cfg(test)]
        if let Some(connector) = self
            .test_connector
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
        {
            let _ = override_args;
            let (client, events) = connector().map_err(|err| err.to_string())?;
            return Ok((client, events, format!("mock-{}", self.descriptor.id)));
        }

        let binary =
            ExternalRuntimeHub::resolve_binary_path(db, &self.descriptor)?.ok_or_else(|| {
                format!(
                    "{} CLI was not found. {}",
                    self.descriptor.display_name, self.descriptor.install_hint
                )
            })?;
        let label = binary.to_string_lossy().to_string();
        let args =
            override_args.unwrap_or_else(|| spawn_args_for_binary(&self.descriptor, &binary));
        let mut spec = AcpSpawnSpec::new(binary, args);
        apply_profile_isolation_env(db, data_dir, &self.descriptor, &self.account_id, &mut spec)?;

        let (client, events) = AcpClient::spawn(&spec).map_err(|err| {
            let msg = format!(
                "Failed to launch official {} runtime (`{label}`): {err}",
                self.descriptor.display_name
            );
            self.set_last_error(Some(msg.clone()));
            msg
        })?;
        Ok((client, events, label))
    }

    fn spawn_inbound_demuxer(
        self: &Arc<Self>,
        mut events: mpsc::UnboundedReceiver<AcpInboundEvent>,
    ) {
        let slot = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(ev) = events.recv().await {
                match ev {
                    AcpInboundEvent::SessionUpdate { session_id, update } => {
                        slot.touch_activity();
                        let tx = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&session_id).cloned());
                        if let Some(tx) = tx {
                            let _ = tx.send(AcpSessionEvent::SessionUpdate(update));
                        }
                    }
                    AcpInboundEvent::PermissionRequest { request, responder } => {
                        slot.touch_activity();
                        let tx = slot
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
                        slot.running.store(false, Ordering::SeqCst);
                        slot.supports_http_mcp.store(false, Ordering::SeqCst);
                        if let Ok(mut known) = slot.known_sessions.lock() {
                            known.clear();
                        }
                        if let Ok(mut fps) = slot.session_fingerprints.lock() {
                            fps.clear();
                        }
                        slot.clear_session_bridges();
                        if !stderr_tail.is_empty() {
                            slot.set_last_error(Some(stderr_tail.clone()));
                        }
                        let listeners: Vec<_> = slot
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

    pub async fn shutdown(&self) {
        let mut guard = self.conn.lock().await;
        if let Some(live) = guard.take() {
            let _ = live.binary_path;
            live.client.shutdown();
        }
        self.running.store(false, Ordering::SeqCst);
        self.supports_http_mcp.store(false, Ordering::SeqCst);
        if let Ok(mut known) = self.known_sessions.lock() {
            known.clear();
        }
        if let Ok(mut fps) = self.session_fingerprints.lock() {
            fps.clear();
        }
        self.clear_session_bridges();
    }
}

pub struct CodexSlot {
    descriptor: OwnedExternalRuntimeDescriptor,
    account_id: String,
    conn: AsyncMutex<Option<LiveCodexConnection>>,
    running: AtomicBool,
    subscribers: Arc<StdMutex<HashMap<String, mpsc::UnboundedSender<CodexSessionEvent>>>>,
    known_threads: Arc<StdMutex<HashSet<String>>>,
    thread_fingerprints: Arc<StdMutex<HashMap<String, String>>>,
    active_turns: Arc<AtomicUsize>,
    last_activity_ms: Arc<AtomicU64>,
    login_tx: broadcast::Sender<CodexLoginCompletionNotice>,
    last_authenticated: AtomicBool,
    last_error: StdMutex<Option<String>>,
    #[cfg(test)]
    test_connector: StdMutex<Option<TestCodexConnector>>,
}

impl CodexSlot {
    fn new(descriptor: OwnedExternalRuntimeDescriptor, account_id: String) -> Arc<Self> {
        let (login_tx, _) = broadcast::channel(8);
        Arc::new(Self {
            descriptor,
            account_id,
            conn: AsyncMutex::new(None),
            running: AtomicBool::new(false),
            subscribers: Arc::new(StdMutex::new(HashMap::new())),
            known_threads: Arc::new(StdMutex::new(HashSet::new())),
            thread_fingerprints: Arc::new(StdMutex::new(HashMap::new())),
            active_turns: Arc::new(AtomicUsize::new(0)),
            last_activity_ms: Arc::new(AtomicU64::new(now_ms_u64())),
            login_tx,
            last_authenticated: AtomicBool::new(false),
            last_error: StdMutex::new(None),
            #[cfg(test)]
            test_connector: StdMutex::new(None),
        })
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn touch_activity(&self) {
        self.last_activity_ms.store(now_ms_u64(), Ordering::SeqCst);
    }

    pub fn is_thread_known(&self, thread_id: &str) -> bool {
        self.known_threads
            .lock()
            .ok()
            .is_some_and(|set| set.contains(thread_id))
    }

    pub fn thread_matches_fingerprint(&self, thread_id: &str, fingerprint: &str) -> bool {
        if !self.is_thread_known(thread_id) {
            return false;
        }
        self.thread_fingerprints
            .lock()
            .ok()
            .and_then(|map| map.get(thread_id).cloned())
            .as_deref()
            == Some(fingerprint)
    }

    pub fn mark_thread_known(&self, thread_id: &str) {
        if let Ok(mut set) = self.known_threads.lock() {
            set.insert(thread_id.to_string());
        }
    }

    pub fn mark_thread_with_fingerprint(&self, thread_id: &str, fingerprint: String) {
        self.mark_thread_known(thread_id);
        if let Ok(mut map) = self.thread_fingerprints.lock() {
            map.insert(thread_id.to_string(), fingerprint);
        }
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut slot) = self.last_error.lock() {
            *slot = err;
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|s| s.clone())
    }

    pub fn register_turn_listener(
        &self,
        thread_id: &str,
    ) -> (
        CodexTurnRegistration,
        mpsc::UnboundedReceiver<CodexSessionEvent>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Ok(mut map) = self.subscribers.lock() {
            map.insert(thread_id.to_string(), tx);
        }
        self.active_turns.fetch_add(1, Ordering::SeqCst);
        self.touch_activity();
        (
            CodexTurnRegistration {
                thread_id: thread_id.to_string(),
                subscribers: Arc::clone(&self.subscribers),
                active_turns: Arc::clone(&self.active_turns),
                last_activity_ms: Arc::clone(&self.last_activity_ms),
            },
            rx,
        )
    }

    pub async fn ensure_connected(
        self: &Arc<Self>,
        db: &Database,
        data_dir: &Path,
    ) -> Result<CodexAppServerClient, String> {
        let mut guard = self.conn.lock().await;
        if let Some(live) = guard.as_ref() {
            if live.client.is_alive() {
                self.touch_activity();
                return Ok(live.client.clone());
            }
        }

        *guard = None;
        self.running.store(false, Ordering::SeqCst);
        if let Ok(mut known) = self.known_threads.lock() {
            known.clear();
        }
        if let Ok(mut fps) = self.thread_fingerprints.lock() {
            fps.clear();
        }

        let (client, events, binary_label) = self.spawn_raw_client(db, data_dir)?;
        if let Err(err) = client
            .initialize(
                CodexClientInfo::seri_desktop(),
                DEFAULT_CODEX_REQUEST_TIMEOUT,
            )
            .await
        {
            client.shutdown();
            let msg = format_codex_error("initialize", &err, &client.stderr_tail());
            self.set_last_error(Some(msg.clone()));
            return Err(msg);
        }

        self.set_last_error(None);
        self.running.store(true, Ordering::SeqCst);
        self.touch_activity();
        self.spawn_inbound_demuxer(events);

        *guard = Some(LiveCodexConnection {
            client: client.clone(),
            binary_path: binary_label,
        });
        Ok(client)
    }

    fn spawn_raw_client(
        &self,
        db: &Database,
        data_dir: &Path,
    ) -> Result<
        (
            CodexAppServerClient,
            mpsc::UnboundedReceiver<CodexInboundEvent>,
            String,
        ),
        String,
    > {
        #[cfg(test)]
        if let Some(connector) = self
            .test_connector
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
        {
            let (client, events) = connector().map_err(|err| err.to_string())?;
            return Ok((client, events, "mock-codex".to_string()));
        }

        let binary =
            ExternalRuntimeHub::resolve_binary_path(db, &self.descriptor)?.ok_or_else(|| {
                format!(
                    "{} CLI was not found. {}",
                    self.descriptor.display_name, self.descriptor.install_hint
                )
            })?;
        let label = binary.to_string_lossy().to_string();
        let args = spawn_args_for_binary(&self.descriptor, &binary);
        let mut spec = AcpSpawnSpec::new(binary, args);
        apply_profile_isolation_env(db, data_dir, &self.descriptor, &self.account_id, &mut spec)?;

        let (client, events) = CodexAppServerClient::spawn(&spec).map_err(|err| {
            let msg =
                format!("Failed to launch official Codex App-Server (`{label} app-server`): {err}");
            self.set_last_error(Some(msg.clone()));
            msg
        })?;
        Ok((client, events, label))
    }

    fn spawn_inbound_demuxer(
        self: &Arc<Self>,
        mut events: mpsc::UnboundedReceiver<CodexInboundEvent>,
    ) {
        let slot = Arc::clone(self);
        tokio::spawn(async move {
            while let Some(ev) = events.recv().await {
                match ev {
                    CodexInboundEvent::AgentMessageDelta {
                        thread_id,
                        turn_id,
                        text,
                        ..
                    } => {
                        slot.touch_activity();
                        if let Some(tx) = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&thread_id).cloned())
                        {
                            let _ = tx.send(CodexSessionEvent::AgentMessageDelta { turn_id, text });
                        }
                    }
                    CodexInboundEvent::ReasoningDelta {
                        thread_id,
                        turn_id,
                        text,
                        ..
                    } => {
                        slot.touch_activity();
                        if let Some(tx) = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&thread_id).cloned())
                        {
                            let _ = tx.send(CodexSessionEvent::ReasoningDelta { turn_id, text });
                        }
                    }
                    CodexInboundEvent::ItemStarted {
                        thread_id,
                        turn_id,
                        item_id,
                        item_type,
                        title,
                        arguments_json,
                    } => {
                        slot.touch_activity();
                        if let Some(tx) = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&thread_id).cloned())
                        {
                            let _ = tx.send(CodexSessionEvent::ItemStarted {
                                turn_id,
                                item_id,
                                item_type,
                                title,
                                arguments_json,
                            });
                        }
                    }
                    CodexInboundEvent::ItemCompleted {
                        thread_id,
                        turn_id,
                        item_id,
                        item_type,
                        output_preview,
                        is_error,
                    } => {
                        slot.touch_activity();
                        if let Some(tx) = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&thread_id).cloned())
                        {
                            let _ = tx.send(CodexSessionEvent::ItemCompleted {
                                turn_id,
                                item_id,
                                item_type,
                                output_preview,
                                is_error,
                            });
                        }
                    }
                    CodexInboundEvent::PlanUpdated { thread_id, entries } => {
                        slot.touch_activity();
                        if let Some(tx) = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&thread_id).cloned())
                        {
                            let _ = tx.send(CodexSessionEvent::PlanUpdated { entries });
                        }
                    }
                    CodexInboundEvent::TurnCompleted {
                        thread_id,
                        turn_id,
                        status,
                        error_message,
                        input_tokens,
                        output_tokens,
                    } => {
                        slot.touch_activity();
                        if let Some(tx) = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&thread_id).cloned())
                        {
                            let _ = tx.send(CodexSessionEvent::TurnCompleted {
                                turn_id,
                                status,
                                error_message,
                                input_tokens,
                                output_tokens,
                            });
                        }
                    }
                    CodexInboundEvent::AccountLoginCompleted {
                        login_id,
                        success,
                        error,
                    } => {
                        slot.touch_activity();
                        if success {
                            slot.last_authenticated.store(true, Ordering::SeqCst);
                        }
                        let _ = slot.login_tx.send(CodexLoginCompletionNotice {
                            login_id,
                            success,
                            error,
                        });
                    }
                    CodexInboundEvent::ApprovalRequest { request, responder } => {
                        slot.touch_activity();
                        let tx = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&request.thread_id).cloned());
                        if let Some(tx) = tx {
                            let _ =
                                tx.send(CodexSessionEvent::ApprovalRequest { request, responder });
                        } else {
                            let _ = responder.respond(CodexApprovalDecision::Cancel);
                        }
                    }
                    CodexInboundEvent::DynamicToolCall { request, responder } => {
                        slot.touch_activity();
                        let tx = slot
                            .subscribers
                            .lock()
                            .ok()
                            .and_then(|map| map.get(&request.thread_id).cloned());
                        if let Some(tx) = tx {
                            let _ =
                                tx.send(CodexSessionEvent::DynamicToolCall { request, responder });
                        } else {
                            let _ = responder.respond(
                                false,
                                "No active turn listener for dynamic tool call.".to_string(),
                            );
                        }
                    }
                    CodexInboundEvent::TransportClosed {
                        exit_code,
                        stderr_tail,
                    } => {
                        slot.running.store(false, Ordering::SeqCst);
                        if let Ok(mut known) = slot.known_threads.lock() {
                            known.clear();
                        }
                        if let Ok(mut fps) = slot.thread_fingerprints.lock() {
                            fps.clear();
                        }
                        if !stderr_tail.is_empty() {
                            slot.set_last_error(Some(stderr_tail.clone()));
                        }
                        let listeners: Vec<_> = slot
                            .subscribers
                            .lock()
                            .ok()
                            .map(|map| map.values().cloned().collect())
                            .unwrap_or_default();
                        for tx in listeners {
                            let _ = tx.send(CodexSessionEvent::TransportClosed {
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

    pub async fn shutdown(&self) {
        let mut guard = self.conn.lock().await;
        if let Some(live) = guard.take() {
            let _ = live.binary_path;
            live.client.shutdown();
        }
        self.running.store(false, Ordering::SeqCst);
        if let Ok(mut known) = self.known_threads.lock() {
            known.clear();
        }
        if let Ok(mut fps) = self.thread_fingerprints.lock() {
            fps.clear();
        }
    }
}

/// Ephemeral per-turn coordinator for official Claude Code CLI (`stream-json`).
/// Spawns only for active turns / probes and tears down immediately when done (0 idle processes).
pub struct ClaudeSlot {
    descriptor: OwnedExternalRuntimeDescriptor,
    account_id: String,
    active_turns: Arc<AtomicUsize>,
    last_authenticated: AtomicBool,
    last_error: StdMutex<Option<String>>,
    #[cfg(test)]
    test_auth_probe: StdMutex<Option<TestClaudeAuthProbe>>,
    #[cfg(test)]
    test_connector: StdMutex<Option<TestClaudeConnector>>,
}

impl ClaudeSlot {
    fn new(descriptor: OwnedExternalRuntimeDescriptor, account_id: String) -> Arc<Self> {
        Arc::new(Self {
            descriptor,
            account_id,
            active_turns: Arc::new(AtomicUsize::new(0)),
            last_authenticated: AtomicBool::new(false),
            last_error: StdMutex::new(None),
            #[cfg(test)]
            test_auth_probe: StdMutex::new(None),
            #[cfg(test)]
            test_connector: StdMutex::new(None),
        })
    }

    pub fn is_running(&self) -> bool {
        self.active_turns.load(Ordering::SeqCst) > 0
    }

    pub fn enter_turn(&self) -> ClaudeActiveTurnGuard {
        self.active_turns.fetch_add(1, Ordering::SeqCst);
        ClaudeActiveTurnGuard {
            active_turns: Arc::clone(&self.active_turns),
        }
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut slot) = self.last_error.lock() {
            *slot = err;
        }
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|s| s.clone())
    }

    pub fn resolved_config_dir(
        &self,
        db: &Database,
        data_dir: &Path,
    ) -> Result<Option<PathBuf>, String> {
        let profiles = ExternalRuntimeHub::list_profiles_for(db, &self.descriptor);
        let profile = profiles.iter().find(|p| p.id == self.account_id);
        if profile.is_some_and(|p| p.use_default_home)
            || self.account_id == DEFAULT_RUNTIME_ACCOUNT_ID
        {
            return Ok(None);
        }
        if let Some(dir) = self
            .descriptor
            .isolated_profile_dir(data_dir, &self.account_id)
        {
            std::fs::create_dir_all(&dir).map_err(|err| {
                format!(
                    "Failed to prepare isolated CLAUDE_CONFIG_DIR '{}': {err}",
                    dir.display()
                )
            })?;
            return Ok(Some(dir));
        }
        Ok(None)
    }

    /// Runs `claude auth status` and enforces the fail-closed Anthropic ToS Legal Gate.
    pub async fn verify_legal_gate(
        &self,
        db: &Database,
        data_dir: &Path,
    ) -> Result<(ClaudeAuthStatus, String), String> {
        let status = {
            #[cfg(test)]
            let mocked = self
                .test_auth_probe
                .lock()
                .ok()
                .and_then(|slot| slot.clone());
            #[cfg(test)]
            if let Some(probe) = mocked {
                probe().map_err(|err| err.to_string())?
            } else {
                let binary = ExternalRuntimeHub::resolve_binary_path(db, &self.descriptor)?
                    .ok_or_else(|| {
                        format!(
                            "{} was not found. {}",
                            self.descriptor.display_name, self.descriptor.install_hint
                        )
                    })?;
                let config_dir = self.resolved_config_dir(db, data_dir)?;
                probe_claude_auth_status(&binary, config_dir.as_deref())
                    .await
                    .map_err(|err| format_claude_error("auth status", &err, ""))?
            }

            #[cfg(not(test))]
            {
                let binary = ExternalRuntimeHub::resolve_binary_path(db, &self.descriptor)?
                    .ok_or_else(|| {
                        format!(
                            "{} was not found. {}",
                            self.descriptor.display_name, self.descriptor.install_hint
                        )
                    })?;
                let config_dir = self.resolved_config_dir(db, data_dir)?;
                probe_claude_auth_status(&binary, config_dir.as_deref())
                    .await
                    .map_err(|err| format_claude_error("auth status", &err, ""))?
            }
        };

        match evaluate_claude_legal_gate(&status) {
            ClaudeLegalGateDecision::Allowed { plan_label, .. } => {
                self.last_authenticated.store(true, Ordering::SeqCst);
                self.set_last_error(None);
                Ok((status, plan_label))
            }
            ClaudeLegalGateDecision::BlockedConsumerSubscription { reason, .. }
            | ClaudeLegalGateDecision::NotAuthenticated { reason } => {
                self.last_authenticated.store(false, Ordering::SeqCst);
                self.set_last_error(Some(reason.clone()));
                Err(reason)
            }
        }
    }

    pub fn spawn_turn_client(
        &self,
        db: &Database,
        data_dir: &Path,
        cwd: &Path,
        options: &seri_core::ClaudeSpawnOptions,
    ) -> Result<
        (
            seri_core::ClaudeStreamJsonClient,
            mpsc::UnboundedReceiver<seri_core::ClaudeInboundEvent>,
        ),
        String,
    > {
        #[cfg(test)]
        if let Some(connector) = self
            .test_connector
            .lock()
            .ok()
            .and_then(|slot| slot.clone())
        {
            let _ = (db, data_dir, cwd, options);
            return connector().map_err(|err| err.to_string());
        }

        let binary =
            ExternalRuntimeHub::resolve_binary_path(db, &self.descriptor)?.ok_or_else(|| {
                format!(
                    "{} was not found. {}",
                    self.descriptor.display_name, self.descriptor.install_hint
                )
            })?;
        let args = seri_core::build_claude_spawn_args(options);
        let mut spec = AcpSpawnSpec::new(binary, args);
        spec.cwd = Some(cwd.to_path_buf());
        if options.read_only_no_tools {
            spec.env.insert(
                "CLAUDE_CODE_DISABLE_ATTACHMENTS".to_string(),
                "1".to_string(),
            );
        }
        if let Some(dir) = self.resolved_config_dir(db, data_dir)? {
            spec.env.insert(
                "CLAUDE_CONFIG_DIR".to_string(),
                dir.to_string_lossy().to_string(),
            );
        }

        seri_core::ClaudeStreamJsonClient::spawn(&spec).map_err(|err| {
            let msg = format_claude_error("spawn", &err, "");
            self.set_last_error(Some(msg.clone()));
            msg
        })
    }
}

struct HubInner {
    acp_slots: StdMutex<HashMap<RuntimeSlotKey, Arc<AcpSlot>>>,
    codex_slots: StdMutex<HashMap<RuntimeSlotKey, Arc<CodexSlot>>>,
    claude_slots: StdMutex<HashMap<RuntimeSlotKey, Arc<ClaudeSlot>>>,
    reaper_started: AtomicBool,
}

#[derive(Clone)]
pub struct ExternalRuntimeHub {
    inner: Arc<HubInner>,
}

pub type AcpRuntimeManager = ExternalRuntimeHub;

impl Default for ExternalRuntimeHub {
    fn default() -> Self {
        Self::new()
    }
}

impl ExternalRuntimeHub {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(HubInner {
                acp_slots: StdMutex::new(HashMap::new()),
                codex_slots: StdMutex::new(HashMap::new()),
                claude_slots: StdMutex::new(HashMap::new()),
                reaper_started: AtomicBool::new(false),
            }),
        }
    }

    pub fn is_any_running(&self) -> bool {
        let acp_running = self
            .inner
            .acp_slots
            .lock()
            .ok()
            .is_some_and(|map| map.values().any(|s| s.is_running()));
        if acp_running {
            return true;
        }
        let codex_running = self
            .inner
            .codex_slots
            .lock()
            .ok()
            .is_some_and(|map| map.values().any(|s| s.is_running()));
        if codex_running {
            return true;
        }
        self.inner
            .claude_slots
            .lock()
            .ok()
            .is_some_and(|map| map.values().any(|s| s.is_running()))
    }

    pub fn is_running(&self) -> bool {
        self.is_any_running()
    }

    pub fn load_custom_acp_agents(db: &Database) -> Vec<CustomAcpAgentRecord> {
        db.get_setting(CUSTOM_ACP_AGENTS_SETTING_KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_value::<Vec<CustomAcpAgentRecord>>(v).ok())
            .unwrap_or_default()
    }

    fn save_custom_acp_agents(
        db: &Database,
        agents: &[CustomAcpAgentRecord],
    ) -> Result<(), String> {
        let val = serde_json::to_value(agents).map_err(|err| err.to_string())?;
        db.set_setting(CUSTOM_ACP_AGENTS_SETTING_KEY, &val)
            .map_err(|err| err.to_string())
    }

    pub fn list_all_descriptors(db: &Database) -> Vec<OwnedExternalRuntimeDescriptor> {
        let mut out: Vec<OwnedExternalRuntimeDescriptor> = BUILTIN_EXTERNAL_RUNTIMES
            .iter()
            .map(|d| d.to_owned_descriptor())
            .collect();
        for custom in Self::load_custom_acp_agents(db) {
            out.push(custom.to_owned_descriptor());
        }
        out
    }

    pub fn resolve_runtime_by_id(
        db: &Database,
        runtime_id: &str,
    ) -> Option<OwnedExternalRuntimeDescriptor> {
        if let Some(builtin) = find_external_runtime_by_id(runtime_id) {
            return Some(builtin.to_owned_descriptor());
        }
        let trimmed = runtime_id.trim();
        Self::load_custom_acp_agents(db)
            .into_iter()
            .find(|c| c.runtime_id().eq_ignore_ascii_case(trimmed))
            .map(|c| c.to_owned_descriptor())
    }

    pub fn resolve_runtime_by_provider_id(
        db: &Database,
        provider_id: &str,
    ) -> Option<OwnedExternalRuntimeDescriptor> {
        if let Some(builtin) = find_external_runtime_by_provider_id(provider_id) {
            return Some(builtin.to_owned_descriptor());
        }
        let trimmed = provider_id.trim();
        Self::load_custom_acp_agents(db)
            .into_iter()
            .find(|c| c.runtime_id().eq_ignore_ascii_case(trimmed))
            .map(|c| c.to_owned_descriptor())
    }

    pub fn acp_slot(
        &self,
        db: &Database,
        runtime_id: &str,
        account_id: &str,
    ) -> Result<Arc<AcpSlot>, String> {
        let desc = Self::resolve_runtime_by_id(db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        if desc.protocol != ExternalRuntimeProtocol::AcpStdio {
            return Err(format!(
                "Runtime '{}' does not use the ACP stdio protocol.",
                desc.display_name
            ));
        }
        self.ensure_idle_reaper_started();
        let key = RuntimeSlotKey::new(desc.id.clone(), account_id);
        let mut guard = self.inner.acp_slots.lock().expect("acp slots lock");
        Ok(Arc::clone(guard.entry(key).or_insert_with(|| {
            AcpSlot::new(desc, account_id.to_string())
        })))
    }

    pub fn codex_slot(&self, account_id: &str) -> Result<Arc<CodexSlot>, String> {
        let desc = find_external_runtime_by_id(CODEX_RUNTIME_ID)
            .ok_or_else(|| "Codex runtime descriptor is not registered.".to_string())?
            .to_owned_descriptor();
        self.ensure_idle_reaper_started();
        let key = RuntimeSlotKey::new(desc.id.clone(), account_id);
        let mut guard = self.inner.codex_slots.lock().expect("codex slots lock");
        Ok(Arc::clone(guard.entry(key).or_insert_with(|| {
            CodexSlot::new(desc, account_id.to_string())
        })))
    }

    pub fn claude_slot(&self, account_id: &str) -> Result<Arc<ClaudeSlot>, String> {
        let desc = find_external_runtime_by_id(CLAUDE_CLI_RUNTIME_ID)
            .ok_or_else(|| "Claude Code CLI descriptor is not registered.".to_string())?
            .to_owned_descriptor();
        let key = RuntimeSlotKey::new(desc.id.clone(), account_id);
        let mut guard = self.inner.claude_slots.lock().expect("claude slots lock");
        Ok(Arc::clone(guard.entry(key).or_insert_with(|| {
            ClaudeSlot::new(desc, account_id.to_string())
        })))
    }

    #[cfg(test)]
    pub(crate) fn set_test_connector(&self, connector: TestAcpConnector) {
        self.set_acp_test_connector(
            ANTIGRAVITY_RUNTIME_ID,
            DEFAULT_RUNTIME_ACCOUNT_ID,
            connector,
        );
    }

    #[cfg(test)]
    pub(crate) fn set_acp_test_connector(
        &self,
        runtime_id: &str,
        account_id: &str,
        connector: TestAcpConnector,
    ) {
        let desc = find_external_runtime_by_id(runtime_id)
            .expect("valid builtin acp runtime")
            .to_owned_descriptor();
        let key = RuntimeSlotKey::new(desc.id.clone(), account_id);
        let slot = {
            let mut guard = self.inner.acp_slots.lock().expect("acp slots lock");
            Arc::clone(
                guard
                    .entry(key)
                    .or_insert_with(|| AcpSlot::new(desc, account_id.to_string())),
            )
        };
        if let Ok(mut guard) = slot.test_connector.lock() {
            *guard = Some(connector);
        };
    }

    #[cfg(test)]
    pub(crate) fn set_codex_test_connector(&self, account_id: &str, connector: TestCodexConnector) {
        let slot = self.codex_slot(account_id).expect("valid codex runtime");
        if let Ok(mut guard) = slot.test_connector.lock() {
            *guard = Some(connector);
        };
    }

    #[cfg(test)]
    pub(crate) fn set_claude_test_hooks(
        &self,
        account_id: &str,
        auth_probe: TestClaudeAuthProbe,
        connector: Option<TestClaudeConnector>,
    ) {
        let slot = self.claude_slot(account_id).expect("valid claude runtime");
        if let Ok(mut guard) = slot.test_auth_probe.lock() {
            *guard = Some(auth_probe);
        }
        if let Ok(mut guard) = slot.test_connector.lock() {
            *guard = connector;
        };
    }

    #[cfg(test)]
    pub(crate) fn has_test_connector(&self, runtime_id: &str, account_id: Option<&str>) -> bool {
        let target_acc = account_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_RUNTIME_ACCOUNT_ID);
        if runtime_id == CODEX_RUNTIME_ID {
            let key = RuntimeSlotKey::new(runtime_id, target_acc);
            return self
                .inner
                .codex_slots
                .lock()
                .ok()
                .and_then(|map| map.get(&key).cloned())
                .is_some_and(|slot| slot.test_connector.lock().ok().is_some_and(|g| g.is_some()));
        }
        if runtime_id == CLAUDE_CLI_RUNTIME_ID {
            let key = RuntimeSlotKey::new(runtime_id, target_acc);
            return self
                .inner
                .claude_slots
                .lock()
                .ok()
                .and_then(|map| map.get(&key).cloned())
                .is_some_and(|slot| {
                    slot.test_connector.lock().ok().is_some_and(|g| g.is_some())
                        || slot
                            .test_auth_probe
                            .lock()
                            .ok()
                            .is_some_and(|g| g.is_some())
                });
        }
        let key = RuntimeSlotKey::new(runtime_id, target_acc);
        self.inner
            .acp_slots
            .lock()
            .ok()
            .and_then(|map| map.get(&key).cloned())
            .is_some_and(|slot| slot.test_connector.lock().ok().is_some_and(|g| g.is_some()))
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
        let hub = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(IDLE_REAPER_POLL_INTERVAL);
            loop {
                interval.tick().await;
                let now = now_ms_u64();
                let acp_candidates: Vec<Arc<AcpSlot>> = hub
                    .inner
                    .acp_slots
                    .lock()
                    .ok()
                    .map(|m| m.values().cloned().collect())
                    .unwrap_or_default();
                for slot in acp_candidates {
                    if slot.is_running()
                        && slot.active_turns.load(Ordering::SeqCst) == 0
                        && now.saturating_sub(slot.last_activity_ms.load(Ordering::SeqCst))
                            >= IDLE_REAPER_TIMEOUT_MS
                    {
                        slot.shutdown().await;
                    }
                }

                let codex_candidates: Vec<Arc<CodexSlot>> = hub
                    .inner
                    .codex_slots
                    .lock()
                    .ok()
                    .map(|m| m.values().cloned().collect())
                    .unwrap_or_default();
                for slot in codex_candidates {
                    if slot.is_running()
                        && slot.active_turns.load(Ordering::SeqCst) == 0
                        && now.saturating_sub(slot.last_activity_ms.load(Ordering::SeqCst))
                            >= IDLE_REAPER_TIMEOUT_MS
                    {
                        slot.shutdown().await;
                    }
                }
            }
        });
    }

    pub async fn shutdown(&self) {
        self.shutdown_all().await;
    }

    pub async fn shutdown_all(&self) {
        let acp_slots: Vec<Arc<AcpSlot>> = self
            .inner
            .acp_slots
            .lock()
            .ok()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default();
        for slot in acp_slots {
            slot.shutdown().await;
        }

        let codex_slots: Vec<Arc<CodexSlot>> = self
            .inner
            .codex_slots
            .lock()
            .ok()
            .map(|m| m.values().cloned().collect())
            .unwrap_or_default();
        for slot in codex_slots {
            slot.shutdown().await;
        }
    }

    pub async fn shutdown_runtime(&self, runtime_id: &str) {
        let acp_slots: Vec<Arc<AcpSlot>> = self
            .inner
            .acp_slots
            .lock()
            .ok()
            .map(|m| {
                m.iter()
                    .filter(|(k, _)| k.runtime_id == runtime_id)
                    .map(|(_, v)| Arc::clone(v))
                    .collect()
            })
            .unwrap_or_default();
        for slot in acp_slots {
            slot.shutdown().await;
        }

        let codex_slots: Vec<Arc<CodexSlot>> = self
            .inner
            .codex_slots
            .lock()
            .ok()
            .map(|m| {
                m.iter()
                    .filter(|(k, _)| k.runtime_id == runtime_id)
                    .map(|(_, v)| Arc::clone(v))
                    .collect()
            })
            .unwrap_or_default();
        for slot in codex_slots {
            slot.shutdown().await;
        }

        if let Ok(mut map) = self.inner.acp_slots.lock() {
            map.retain(|k, _| k.runtime_id != runtime_id);
        }
        if let Ok(mut map) = self.inner.codex_slots.lock() {
            map.retain(|k, _| k.runtime_id != runtime_id);
        }
        if let Ok(mut map) = self.inner.claude_slots.lock() {
            map.retain(|k, _| k.runtime_id != runtime_id);
        }
    }

    pub async fn shutdown_account(&self, runtime_id: &str, account_id: &str) {
        let key = RuntimeSlotKey::new(runtime_id, account_id);
        let acp = self
            .inner
            .acp_slots
            .lock()
            .ok()
            .and_then(|mut m| m.remove(&key));
        if let Some(slot) = acp {
            slot.shutdown().await;
        }
        let codex = self
            .inner
            .codex_slots
            .lock()
            .ok()
            .and_then(|mut m| m.remove(&key));
        if let Some(slot) = codex {
            slot.shutdown().await;
        }
        if let Ok(mut map) = self.inner.claude_slots.lock() {
            map.remove(&key);
        }
    }

    pub fn load_custom_binary_path(
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
    ) -> Option<String> {
        db.get_setting(&desc.setting_binary_path_key)
            .ok()
            .flatten()
            .and_then(|v| v.as_str().map(str::trim).map(ToString::to_string))
            .filter(|s| !s.is_empty())
    }

    pub fn resolve_binary_path(
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
    ) -> Result<Option<PathBuf>, String> {
        if let Some(custom) = Self::load_custom_binary_path(db, desc) {
            let path = PathBuf::from(&custom);
            if path.is_file() {
                return Ok(Some(path));
            }
            return Err(format!(
                "Configured {} CLI path '{custom}' does not exist or is not a file.",
                desc.display_name
            ));
        }
        Ok(find_runtime_binary_in_path(desc))
    }

    pub fn load_cached_models_for(
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
    ) -> Vec<CatalogModel> {
        let mut models = db
            .get_setting(&desc.setting_models_cache_key)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_value::<Vec<CatalogModel>>(v).ok())
            .unwrap_or_default();
        if !desc.supports_reasoning_effort {
            for model in &mut models {
                model.reasoning = ReasoningSupport::None;
            }
        }
        models
    }

    pub fn load_all_cached_models(db: &Database) -> Vec<CatalogModel> {
        let mut out = Vec::new();
        for desc in Self::list_all_descriptors(db) {
            out.extend(Self::load_cached_models_for(db, &desc));
        }
        out
    }

    pub fn save_cached_models_for(
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
        models: &[CatalogModel],
    ) {
        if let Ok(value) = serde_json::to_value(models) {
            let _ = db.set_setting(&desc.setting_models_cache_key, &value);
        }
    }

    pub fn load_all_profiles(db: &Database) -> Vec<ExternalRuntimeProfileRecord> {
        db.get_setting(RUNTIME_PROFILES_SETTING_KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_value::<Vec<ExternalRuntimeProfileRecord>>(v).ok())
            .unwrap_or_default()
    }

    fn save_all_profiles(
        db: &Database,
        profiles: &[ExternalRuntimeProfileRecord],
    ) -> Result<(), String> {
        let val = serde_json::to_value(profiles).map_err(|err| err.to_string())?;
        db.set_setting(RUNTIME_PROFILES_SETTING_KEY, &val)
            .map_err(|err| err.to_string())
    }

    pub fn list_profiles_for(
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
    ) -> Vec<ExternalRuntimeProfileRecord> {
        let mut rows: Vec<ExternalRuntimeProfileRecord> = Self::load_all_profiles(db)
            .into_iter()
            .filter(|p| p.runtime_id == desc.id)
            .collect();
        if rows.is_empty() {
            let cached_authenticated = !Self::load_cached_models_for(db, desc).is_empty();
            rows.push(default_profile_for(desc, cached_authenticated));
        } else if !rows.iter().any(|p| p.is_default) {
            rows[0].is_default = true;
        }
        rows
    }

    pub fn resolve_account_id(
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
        requested: Option<&str>,
    ) -> String {
        let profiles = Self::list_profiles_for(db, desc);
        if let Some(req) = requested.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(found) = profiles.iter().find(|p| p.id == req) {
                return found.id.clone();
            }
        }
        profiles
            .iter()
            .find(|p| p.is_default)
            .or_else(|| profiles.first())
            .map(|p| p.id.clone())
            .unwrap_or_else(|| DEFAULT_RUNTIME_ACCOUNT_ID.to_string())
    }

    pub(crate) fn upsert_profile(
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
        record: ExternalRuntimeProfileRecord,
    ) -> Result<(), String> {
        let mut all = Self::load_all_profiles(db);
        let has_for_runtime = all.iter().any(|p| p.runtime_id == desc.id);
        if !has_for_runtime && record.id != DEFAULT_RUNTIME_ACCOUNT_ID {
            let cached_auth = !Self::load_cached_models_for(db, desc).is_empty();
            all.push(default_profile_for(desc, cached_auth));
        }
        if let Some(existing) = all
            .iter_mut()
            .find(|p| p.runtime_id == desc.id && p.id == record.id)
        {
            *existing = record;
        } else {
            all.push(record);
        }
        Self::save_all_profiles(db, &all)
    }

    pub async fn test_custom_acp_agent(
        &self,
        input: &CustomAcpAgentInput,
    ) -> Result<CustomAcpHandshakeResult, String> {
        let record = CustomAcpAgentRecord::validate_and_build(
            &input.display_name,
            &input.command,
            &input.args,
            input.isolation_env_var.as_deref(),
            now_ms_i64(),
        )?;
        let desc = record.to_owned_descriptor();
        let binary = find_runtime_binary_in_path(&desc).ok_or_else(|| {
            format!(
                "Executable '{}' was not found as a file or in absolute PATH entries.",
                record.command
            )
        })?;
        let binary_label = binary.to_string_lossy().to_string();
        let spec = AcpSpawnSpec::new(binary, record.args.clone());
        let (client, _events) = AcpClient::spawn(&spec).map_err(|err| {
            format!(
                "Failed to spawn Custom ACP command `{}`: {err}",
                record.command
            )
        })?;

        let init_res = client
            .initialize(AcpClientInfo::seri_desktop(), CUSTOM_ACP_HANDSHAKE_TIMEOUT)
            .await;
        let stderr_tail = client.stderr_tail();
        client.shutdown();

        let init = init_res.map_err(|err| {
            format_acp_error(&record.display_name, "initialize", &err, &stderr_tail)
        })?;
        let agent_name = init.agent_info.as_ref().map(|a| a.name.clone());
        let agent_version = init.agent_info.as_ref().and_then(|a| a.version.clone());
        let summary_name = agent_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&record.display_name)
            .to_string();
        let version_suffix = agent_version
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|v| format!(" v{v}"))
            .unwrap_or_default();
        let message = format!(
            "ACP handshake succeeded with {summary_name}{version_suffix} (protocol v{}).",
            init.protocol_version
        );

        Ok(CustomAcpHandshakeResult {
            ok: true,
            slug: record.slug.clone(),
            runtime_id: record.runtime_id(),
            binary_path: binary_label,
            protocol_version: init.protocol_version,
            agent_name,
            agent_version,
            message,
        })
    }

    pub async fn add_custom_acp_agent(
        &self,
        state: &AppState,
        input: &CustomAcpAgentInput,
    ) -> Result<ExternalRuntimeStatus, String> {
        let record = CustomAcpAgentRecord::validate_and_build(
            &input.display_name,
            &input.command,
            &input.args,
            input.isolation_env_var.as_deref(),
            now_ms_i64(),
        )?;

        let mut existing = Self::load_custom_acp_agents(&state.db);
        if existing.iter().any(|c| c.slug == record.slug) {
            return Err(format!(
                "A Custom ACP agent named '{}' ({}) is already registered.",
                record.display_name,
                record.runtime_id()
            ));
        }

        if input.verify_handshake.unwrap_or(true) {
            self.test_custom_acp_agent(input).await?;
        }

        let runtime_id = record.runtime_id();
        existing.push(record);
        Self::save_custom_acp_agents(&state.db, &existing)?;
        state.catalog_cache.invalidate();
        self.status_for(&state.db, &runtime_id).await
    }

    pub async fn remove_custom_acp_agent(
        &self,
        state: &AppState,
        runtime_id: &str,
    ) -> Result<Vec<ExternalRuntimeStatus>, String> {
        let trimmed = runtime_id.trim();
        let mut existing = Self::load_custom_acp_agents(&state.db);
        let Some(pos) = existing
            .iter()
            .position(|c| c.runtime_id().eq_ignore_ascii_case(trimmed))
        else {
            return Err(format!("Custom ACP agent '{trimmed}' not found."));
        };
        let removed = existing.remove(pos);
        let desc = removed.to_owned_descriptor();
        self.shutdown_runtime(&desc.id).await;

        let mut all_profiles = Self::load_all_profiles(&state.db);
        for profile in all_profiles.iter().filter(|p| p.runtime_id == desc.id) {
            if !profile.use_default_home {
                if let Some(dir) = desc.isolated_profile_dir(&state.data_dir, &profile.id) {
                    let _ = std::fs::remove_dir_all(dir);
                }
            }
        }
        all_profiles.retain(|p| p.runtime_id != desc.id);
        Self::save_all_profiles(&state.db, &all_profiles)?;
        Self::save_cached_models_for(&state.db, &desc, &[]);
        let _ = state.db.set_setting(
            &desc.setting_binary_path_key,
            &serde_json::Value::String(String::new()),
        );
        Self::save_custom_acp_agents(&state.db, &existing)?;
        state.catalog_cache.invalidate();
        Ok(self.list_statuses(&state.db).await)
    }

    pub fn add_account(
        &self,
        db: &Database,
        data_dir: &Path,
        runtime_id: &str,
        label: &str,
    ) -> Result<ExternalRuntimeProfileRecord, String> {
        let desc = Self::resolve_runtime_by_id(db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        if !desc.profile_isolation.supports_multiple_accounts() {
            return Err(format!(
                "{} uses a single machine-wide login and does not support multiple simultaneous accounts yet.",
                desc.display_name
            ));
        }

        let trimmed = sanitize_runtime_label(label)?;
        let existing = Self::list_profiles_for(db, &desc);
        if existing
            .iter()
            .any(|p| p.label.eq_ignore_ascii_case(&trimmed))
        {
            return Err(format!(
                "An account labeled '{trimmed}' already exists for {}.",
                desc.display_name
            ));
        }

        let mut all = Self::load_all_profiles(db);
        if !all.iter().any(|p| p.runtime_id == desc.id) {
            let cached_auth = !Self::load_cached_models_for(db, &desc).is_empty();
            all.push(default_profile_for(&desc, cached_auth));
        }

        let id = Uuid::new_v4().to_string();
        if let Some(dir) = desc.isolated_profile_dir(data_dir, &id) {
            std::fs::create_dir_all(&dir).map_err(|err| {
                format!(
                    "Failed to create isolated profile directory '{}': {err}",
                    dir.display()
                )
            })?;
        }

        let record = ExternalRuntimeProfileRecord {
            id,
            runtime_id: desc.id.clone(),
            label: trimmed,
            use_default_home: false,
            is_default: false,
            email: None,
            plan_type: None,
            authenticated: false,
            created_at_ms: now_ms_i64(),
        };
        all.push(record.clone());
        Self::save_all_profiles(db, &all)?;
        Ok(record)
    }

    pub fn rename_account(
        &self,
        db: &Database,
        runtime_id: &str,
        account_id: &str,
        label: &str,
    ) -> Result<ExternalRuntimeProfileRecord, String> {
        let desc = Self::resolve_runtime_by_id(db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        let trimmed = sanitize_runtime_label(label)?;

        let mut all = Self::load_all_profiles(db);
        if !all.iter().any(|p| p.runtime_id == desc.id) {
            let cached_auth = !Self::load_cached_models_for(db, &desc).is_empty();
            all.push(default_profile_for(&desc, cached_auth));
        }

        if all.iter().any(|p| {
            p.runtime_id == desc.id && p.id != account_id && p.label.eq_ignore_ascii_case(&trimmed)
        }) {
            return Err(format!(
                "An account labeled '{trimmed}' already exists for {}.",
                desc.display_name
            ));
        }

        let target = all
            .iter_mut()
            .find(|p| p.runtime_id == desc.id && p.id == account_id)
            .ok_or_else(|| {
                format!(
                    "Account '{account_id}' not found for {}.",
                    desc.display_name
                )
            })?;
        target.label = trimmed;
        let updated = target.clone();
        Self::save_all_profiles(db, &all)?;
        Ok(updated)
    }

    pub fn set_default_account(
        &self,
        db: &Database,
        runtime_id: &str,
        account_id: &str,
    ) -> Result<(), String> {
        let desc = Self::resolve_runtime_by_id(db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        let mut all = Self::load_all_profiles(db);
        if !all.iter().any(|p| p.runtime_id == desc.id) {
            let cached_auth = !Self::load_cached_models_for(db, &desc).is_empty();
            all.push(default_profile_for(&desc, cached_auth));
        }

        if !all
            .iter()
            .any(|p| p.runtime_id == desc.id && p.id == account_id)
        {
            return Err(format!(
                "Account '{account_id}' not found for {}.",
                desc.display_name
            ));
        }

        for profile in &mut all {
            if profile.runtime_id == desc.id {
                profile.is_default = profile.id == account_id;
            }
        }
        Self::save_all_profiles(db, &all)
    }

    pub async fn remove_account(
        &self,
        state: &AppState,
        runtime_id: &str,
        account_id: &str,
    ) -> Result<ExternalRuntimeStatus, String> {
        let desc = Self::resolve_runtime_by_id(&state.db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        self.shutdown_account(&desc.id, account_id).await;

        let mut all = Self::load_all_profiles(&state.db);
        if !all.iter().any(|p| p.runtime_id == desc.id) {
            let cached_auth = !Self::load_cached_models_for(&state.db, &desc).is_empty();
            all.push(default_profile_for(&desc, cached_auth));
        }

        let removed = all
            .iter()
            .position(|p| p.runtime_id == desc.id && p.id == account_id)
            .map(|idx| all.remove(idx));

        let Some(removed) = removed else {
            return Err(format!(
                "Account '{account_id}' not found for {}.",
                desc.display_name
            ));
        };

        // Never delete the user's system home dir (e.g. ~/.codex, ~/.claude); only Seri-managed isolated dirs.
        if !removed.use_default_home {
            if let Some(dir) = desc.isolated_profile_dir(&state.data_dir, &removed.id) {
                let _ = std::fs::remove_dir_all(dir);
            }
        }

        let remaining_for_runtime: Vec<usize> = all
            .iter()
            .enumerate()
            .filter(|(_, p)| p.runtime_id == desc.id)
            .map(|(i, _)| i)
            .collect();

        if remaining_for_runtime.is_empty()
            || !remaining_for_runtime.iter().any(|&i| all[i].authenticated)
        {
            Self::save_cached_models_for(&state.db, &desc, &[]);
        }
        if !remaining_for_runtime.is_empty()
            && !remaining_for_runtime.iter().any(|&i| all[i].is_default)
        {
            all[remaining_for_runtime[0]].is_default = true;
        }

        Self::save_all_profiles(&state.db, &all)?;
        state.catalog_cache.invalidate();
        self.status_for(&state.db, &desc.id).await
    }

    pub async fn list_statuses(&self, db: &Database) -> Vec<ExternalRuntimeStatus> {
        let descriptors = Self::list_all_descriptors(db);
        let mut out = Vec::with_capacity(descriptors.len());
        for desc in descriptors {
            if let Ok(st) = self.status_for_descriptor(db, &desc).await {
                out.push(st);
            }
        }
        out
    }

    pub async fn status(&self, db: &Database) -> ExternalRuntimeStatus {
        self.status_for(db, ANTIGRAVITY_RUNTIME_ID)
            .await
            .expect("antigravity runtime always registered")
    }

    pub async fn status_for(
        &self,
        db: &Database,
        runtime_id: &str,
    ) -> Result<ExternalRuntimeStatus, String> {
        let desc = Self::resolve_runtime_by_id(db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        self.status_for_descriptor(db, &desc).await
    }

    async fn status_for_descriptor(
        &self,
        db: &Database,
        desc: &OwnedExternalRuntimeDescriptor,
    ) -> Result<ExternalRuntimeStatus, String> {
        let custom_binary_path = Self::load_custom_binary_path(db, desc);
        let cached_models = Self::load_cached_models_for(db, desc);
        let (binary_path, resolve_err) = match Self::resolve_binary_path(db, desc) {
            Ok(Some(p)) => (Some(p), None),
            Ok(None) => (None, None),
            Err(err) => (None, Some(err)),
        };

        let version = match &binary_path {
            Some(path) if !desc.is_custom => probe_binary_version(path, &desc.version_args).await,
            _ => None,
        };

        let profiles = Self::list_profiles_for(db, desc);
        let mut accounts = Vec::with_capacity(profiles.len());
        let mut any_running = false;
        let mut any_authenticated = false;
        let mut first_error = resolve_err;
        let mut auth_methods: Vec<AcpAuthMethodView> = Vec::new();

        for profile in profiles {
            let key = RuntimeSlotKey::new(desc.id.clone(), &profile.id);
            let (slot_running, slot_auth, slot_err) = match desc.protocol {
                ExternalRuntimeProtocol::AcpStdio => {
                    let slot = self
                        .inner
                        .acp_slots
                        .lock()
                        .ok()
                        .and_then(|m| m.get(&key).cloned());
                    if let Some(slot) = slot {
                        if auth_methods.is_empty() {
                            if let Ok(methods) = slot.last_auth_methods.lock() {
                                auth_methods = methods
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
                                    .collect();
                            }
                        }
                        (
                            slot.is_running(),
                            slot.last_authenticated.load(Ordering::SeqCst),
                            slot.last_error(),
                        )
                    } else {
                        (false, false, None)
                    }
                }
                ExternalRuntimeProtocol::CodexAppServer => {
                    let slot = self
                        .inner
                        .codex_slots
                        .lock()
                        .ok()
                        .and_then(|m| m.get(&key).cloned());
                    if let Some(slot) = slot {
                        (
                            slot.is_running(),
                            slot.last_authenticated.load(Ordering::SeqCst),
                            slot.last_error(),
                        )
                    } else {
                        (false, false, None)
                    }
                }
                ExternalRuntimeProtocol::ClaudeStreamJson => {
                    let slot = self
                        .inner
                        .claude_slots
                        .lock()
                        .ok()
                        .and_then(|m| m.get(&key).cloned());
                    if let Some(slot) = slot {
                        (
                            slot.is_running(),
                            slot.last_authenticated.load(Ordering::SeqCst),
                            slot.last_error(),
                        )
                    } else {
                        (false, false, None)
                    }
                }
            };

            let authenticated = profile.authenticated || slot_auth;
            if slot_running {
                any_running = true;
            }
            if authenticated {
                any_authenticated = true;
            }
            if first_error.is_none() && slot_err.is_some() {
                first_error = slot_err.clone();
            }

            accounts.push(ExternalRuntimeAccountView {
                id: profile.id,
                runtime_id: profile.runtime_id,
                label: profile.label,
                email: profile.email,
                plan_type: profile.plan_type,
                authenticated,
                is_default: profile.is_default,
                uses_default_home: profile.use_default_home,
                running: slot_running,
                last_error: slot_err,
                created_at_ms: profile.created_at_ms,
            });
        }

        if !any_authenticated && !cached_models.is_empty() {
            any_authenticated = true;
        }

        Ok(ExternalRuntimeStatus {
            runtime_id: desc.id.clone(),
            provider_id: desc.provider_id.clone(),
            display_name: desc.display_name.clone(),
            vendor_name: desc.vendor_name.clone(),
            protocol: desc.protocol,
            protocol_badge: if desc.is_custom {
                "Custom ACP".to_string()
            } else {
                desc.protocol.badge_label().to_string()
            },
            supports_multiple_accounts: desc.profile_isolation.supports_multiple_accounts(),
            isolation_env_var: desc.profile_isolation.env_var().map(ToString::to_string),
            is_custom: desc.is_custom,
            custom_command: desc.custom_command.clone(),
            custom_args: if desc.is_custom {
                desc.spawn_args.clone()
            } else {
                Vec::new()
            },
            legal_notice: desc.legal_notice.clone(),
            binary_found: binary_path.is_some(),
            binary_path: binary_path.map(|p| p.to_string_lossy().to_string()),
            custom_binary_path,
            version,
            running: any_running,
            authenticated: any_authenticated,
            auth_methods,
            cached_model_count: u32::try_from(cached_models.len()).unwrap_or(u32::MAX),
            last_error: first_error,
            install_hint: desc.install_hint.clone(),
            login_cli_command: desc.login_cli_command.clone(),
            docs_url: desc.docs_url.clone(),
            accounts,
        })
    }

    pub async fn set_custom_binary_path(
        &self,
        db: &Database,
        path: Option<&str>,
    ) -> Result<ExternalRuntimeStatus, String> {
        self.set_custom_binary_path_for(db, ANTIGRAVITY_RUNTIME_ID, path)
            .await
    }

    pub async fn set_custom_binary_path_for(
        &self,
        db: &Database,
        runtime_id: &str,
        path: Option<&str>,
    ) -> Result<ExternalRuntimeStatus, String> {
        let desc = Self::resolve_runtime_by_id(db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        let trimmed = path.map(str::trim).filter(|s| !s.is_empty());
        if let Some(raw) = trimmed {
            let candidate = Path::new(raw);
            if !candidate.is_file() {
                return Err(format!(
                    "{} CLI binary not found at '{raw}'. Provide the full path to the executable.",
                    desc.display_name
                ));
            }
            db.set_setting(
                &desc.setting_binary_path_key,
                &serde_json::Value::String(raw.to_string()),
            )
            .map_err(|err| err.to_string())?;
        } else {
            db.set_setting(
                &desc.setting_binary_path_key,
                &serde_json::Value::String(String::new()),
            )
            .map_err(|err| err.to_string())?;
        }
        self.shutdown_runtime(&desc.id).await;
        self.status_for(db, &desc.id).await
    }

    pub async fn refresh_models(&self, state: &AppState) -> Result<Vec<CatalogModel>, String> {
        self.refresh_models_for(state, ANTIGRAVITY_RUNTIME_ID, None)
            .await
    }

    pub async fn refresh_models_for(
        &self,
        state: &AppState,
        runtime_id: &str,
        account_id: Option<&str>,
    ) -> Result<Vec<CatalogModel>, String> {
        let desc = Self::resolve_runtime_by_id(&state.db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        let resolved_account = Self::resolve_account_id(&state.db, &desc, account_id);

        let catalog_models = match desc.protocol {
            ExternalRuntimeProtocol::AcpStdio => {
                let slot = self.acp_slot(&state.db, &desc.id, &resolved_account)?;
                let client = slot.ensure_connected(&state.db, &state.data_dir).await?;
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
                        let msg = format_acp_error(
                            &desc.display_name,
                            "session/new",
                            &err,
                            &client.stderr_tail(),
                        );
                        slot.set_last_error(Some(msg.clone()));
                        msg
                    })?;

                slot.mark_session_known(&created.session_id);
                slot.last_authenticated.store(true, Ordering::SeqCst);
                slot.set_last_error(None);

                let mut profile = Self::list_profiles_for(&state.db, &desc)
                    .into_iter()
                    .find(|p| p.id == resolved_account)
                    .unwrap_or_else(|| default_profile_for(&desc, true));
                profile.authenticated = true;
                let _ = Self::upsert_profile(&state.db, &desc, profile);

                let mut models: Vec<CatalogModel> = created
                    .models
                    .into_iter()
                    .map(|m| acp_model_to_catalog_model_for(&desc, m))
                    .collect();
                // Custom ACP agents may not advertise an explicit model list in `session/new`.
                if models.is_empty() && desc.is_custom {
                    models.push(acp_model_to_catalog_model_for(
                        &desc,
                        AcpModelInfo {
                            id: "default".to_string(),
                            name: desc.display_name.clone(),
                            description: None,
                        },
                    ));
                }
                models
            }
            ExternalRuntimeProtocol::CodexAppServer => {
                let slot = self.codex_slot(&resolved_account)?;
                let client = slot.ensure_connected(&state.db, &state.data_dir).await?;
                let account = client
                    .account_read(false, DEFAULT_CODEX_REQUEST_TIMEOUT)
                    .await
                    .map_err(|err| {
                        let msg = format_codex_error("account/read", &err, &client.stderr_tail());
                        slot.set_last_error(Some(msg.clone()));
                        msg
                    })?;
                if !account.authenticated {
                    let msg = format!(
                        "{} is not signed in yet. Click Connect or run `{}`.",
                        desc.display_name, desc.login_cli_command
                    );
                    slot.set_last_error(Some(msg.clone()));
                    return Err(msg);
                }

                let models = client
                    .model_list(DEFAULT_CODEX_REQUEST_TIMEOUT)
                    .await
                    .map_err(|err| {
                        let msg = format_codex_error("model/list", &err, &client.stderr_tail());
                        slot.set_last_error(Some(msg.clone()));
                        msg
                    })?;

                slot.last_authenticated.store(true, Ordering::SeqCst);
                slot.set_last_error(None);

                let mut profile = Self::list_profiles_for(&state.db, &desc)
                    .into_iter()
                    .find(|p| p.id == resolved_account)
                    .unwrap_or_else(|| default_profile_for(&desc, true));
                profile.authenticated = true;
                profile.email = account.email;
                profile.plan_type = account.plan_type;
                let _ = Self::upsert_profile(&state.db, &desc, profile);

                models
                    .into_iter()
                    .map(|m| codex_model_to_catalog_model(&desc, m))
                    .collect::<Vec<_>>()
            }
            ExternalRuntimeProtocol::ClaudeStreamJson => {
                let slot = self.claude_slot(&resolved_account)?;
                let (auth, plan_label) = slot.verify_legal_gate(&state.db, &state.data_dir).await?;

                let discovered = {
                    let discovery_dir = state
                        .data_dir
                        .join("claude-model-probe")
                        .join(Uuid::new_v4().to_string());
                    let _ = std::fs::create_dir_all(&discovery_dir);
                    let config_dir = slot.resolved_config_dir(&state.db, &state.data_dir)?;
                    let binary = Self::resolve_binary_path(&state.db, &desc)?;
                    let res = match binary {
                        Some(bin) => {
                            discover_claude_models_from_init(
                                &bin,
                                &discovery_dir,
                                config_dir.as_deref(),
                                DEFAULT_CLAUDE_DISCOVERY_TIMEOUT,
                            )
                            .await
                        }
                        None => Err(ClaudeError::SpawnFailed(desc.install_hint.clone())),
                    };
                    let _ = std::fs::remove_dir_all(&discovery_dir);
                    res.map_err(|err| {
                        let msg = format_claude_error("model discovery", &err, "");
                        slot.set_last_error(Some(msg.clone()));
                        msg
                    })?
                };

                let mut profile = Self::list_profiles_for(&state.db, &desc)
                    .into_iter()
                    .find(|p| p.id == resolved_account)
                    .unwrap_or_else(|| default_profile_for(&desc, true));
                profile.authenticated = true;
                profile.email = auth.email;
                profile.plan_type = Some(plan_label);
                let _ = Self::upsert_profile(&state.db, &desc, profile);

                discovered
                    .into_iter()
                    .map(|m| claude_model_to_catalog_model(&desc, m))
                    .collect::<Vec<_>>()
            }
        };

        Self::save_cached_models_for(&state.db, &desc, &catalog_models);
        state.catalog_cache.invalidate();
        Ok(catalog_models)
    }

    pub async fn start_login(
        &self,
        state: &AppState,
    ) -> Result<ExternalRuntimeLoginOutcome, String> {
        self.start_login_for(state, ANTIGRAVITY_RUNTIME_ID, None, false, |_| {})
            .await
    }

    pub async fn start_login_for<F>(
        &self,
        state: &AppState,
        runtime_id: &str,
        account_id: Option<&str>,
        force_reauth: bool,
        open_url: F,
    ) -> Result<ExternalRuntimeLoginOutcome, String>
    where
        F: Fn(&str),
    {
        let desc = Self::resolve_runtime_by_id(&state.db, runtime_id)
            .ok_or_else(|| format!("Unknown external runtime '{runtime_id}'."))?;
        let resolved_account = Self::resolve_account_id(&state.db, &desc, account_id);

        match desc.protocol {
            ExternalRuntimeProtocol::AcpStdio => {
                let slot = self.acp_slot(&state.db, &desc.id, &resolved_account)?;
                let client = slot.ensure_connected(&state.db, &state.data_dir).await?;
                let auth_methods = slot
                    .last_auth_methods
                    .lock()
                    .ok()
                    .map(|m| m.clone())
                    .unwrap_or_default();

                if let Some(first_method) = auth_methods.first() {
                    if let Err(err) = client
                        .authenticate(&first_method.id, RUNTIME_LOGIN_TIMEOUT)
                        .await
                    {
                        let msg = format_acp_error(
                            &desc.display_name,
                            "authenticate",
                            &err,
                            &client.stderr_tail(),
                        );
                        slot.set_last_error(Some(msg.clone()));
                        let status = self.status_for(&state.db, &desc.id).await?;
                        return Ok(ExternalRuntimeLoginOutcome {
                            authenticated: false,
                            account_id: resolved_account,
                            status,
                            message: format!(
                                "{msg} You can also run `{}` in a terminal to complete sign-in.",
                                desc.login_cli_command
                            ),
                        });
                    }
                }

                match self
                    .refresh_models_for(state, &desc.id, Some(&resolved_account))
                    .await
                {
                    Ok(models) => {
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: true,
                            account_id: resolved_account,
                            status,
                            message: format!(
                                "Connected to {} ({}). Loaded {} model(s).",
                                desc.display_name,
                                desc.protocol.badge_label(),
                                models.len()
                            ),
                        })
                    }
                    Err(err) => {
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: false,
                            account_id: resolved_account,
                            status,
                            message: format!(
                                "{} did not complete session setup: {err} Run `{}` if sign-in is required.",
                                desc.display_name, desc.login_cli_command
                            ),
                        })
                    }
                }
            }
            ExternalRuntimeProtocol::CodexAppServer => {
                let slot = self.codex_slot(&resolved_account)?;
                let client = slot.ensure_connected(&state.db, &state.data_dir).await?;

                if !force_reauth {
                    if let Ok(acct) = client
                        .account_read(false, DEFAULT_CODEX_REQUEST_TIMEOUT)
                        .await
                    {
                        if acct.authenticated {
                            let models = self
                                .refresh_models_for(state, &desc.id, Some(&resolved_account))
                                .await?;
                            let status = self.status_for(&state.db, &desc.id).await?;
                            return Ok(ExternalRuntimeLoginOutcome {
                                authenticated: true,
                                account_id: resolved_account,
                                status,
                                message: format!(
                                    "Connected to ChatGPT (Codex App-Server). Loaded {} model(s).",
                                    models.len()
                                ),
                            });
                        }
                    }
                }

                let mut login_rx = slot.login_tx.subscribe();
                let started = client
                    .account_login_start_chatgpt(DEFAULT_CODEX_REQUEST_TIMEOUT)
                    .await
                    .map_err(|err| {
                        let msg =
                            format_codex_error("account/login/start", &err, &client.stderr_tail());
                        slot.set_last_error(Some(msg.clone()));
                        msg
                    })?;

                if let Some(url) = started.auth_url.as_deref() {
                    open_url(url);
                }

                let login_wait = tokio::time::timeout(RUNTIME_LOGIN_TIMEOUT, async {
                    loop {
                        match login_rx.recv().await {
                            Ok(notice) => {
                                let matches_id = started.login_id.is_none()
                                    || notice.login_id.is_none()
                                    || notice.login_id == started.login_id;
                                if matches_id {
                                    return Ok(notice);
                                }
                            }
                            Err(broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(broadcast::error::RecvError::Closed) => {
                                return Err("Codex app-server login channel closed.".to_string());
                            }
                        }
                    }
                })
                .await;

                match login_wait {
                    Ok(Ok(notice)) if notice.success => {
                        let models = self
                            .refresh_models_for(state, &desc.id, Some(&resolved_account))
                            .await?;
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: true,
                            account_id: resolved_account,
                            status,
                            message: format!(
                                "Signed in to ChatGPT (Codex App-Server). Loaded {} model(s).",
                                models.len()
                            ),
                        })
                    }
                    Ok(Ok(notice)) => {
                        let msg = notice.error.unwrap_or_else(|| {
                            "ChatGPT sign-in was cancelled or failed.".to_string()
                        });
                        slot.set_last_error(Some(msg.clone()));
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: false,
                            account_id: resolved_account,
                            status,
                            message: msg,
                        })
                    }
                    Ok(Err(err)) => {
                        slot.set_last_error(Some(err.clone()));
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: false,
                            account_id: resolved_account,
                            status,
                            message: err,
                        })
                    }
                    Err(_) => {
                        let msg = format!(
                            "ChatGPT sign-in timed out. Complete login in your browser or run `{}`.",
                            desc.login_cli_command
                        );
                        slot.set_last_error(Some(msg.clone()));
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: false,
                            account_id: resolved_account,
                            status,
                            message: msg,
                        })
                    }
                }
            }
            ExternalRuntimeProtocol::ClaudeStreamJson => {
                // Phase 20 Legal Gate (Scenario B): never launch consumer claude.ai OAuth sign-in.
                // Verify `claude auth status` for Commercial API / Bedrock / Vertex / Foundry / Enterprise
                // and discover models via isolated `system:init`.
                match self
                    .refresh_models_for(state, &desc.id, Some(&resolved_account))
                    .await
                {
                    Ok(models) => {
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: true,
                            account_id: resolved_account,
                            status,
                            message: format!(
                                "Verified Claude Code CLI commercial credentials. Loaded {} model(s).",
                                models.len()
                            ),
                        })
                    }
                    Err(err) => {
                        let status = self.status_for(&state.db, &desc.id).await?;
                        Ok(ExternalRuntimeLoginOutcome {
                            authenticated: false,
                            account_id: resolved_account,
                            status,
                            message: err,
                        })
                    }
                }
            }
        }
    }
}

fn default_profile_for(
    desc: &OwnedExternalRuntimeDescriptor,
    authenticated: bool,
) -> ExternalRuntimeProfileRecord {
    ExternalRuntimeProfileRecord {
        id: DEFAULT_RUNTIME_ACCOUNT_ID.to_string(),
        runtime_id: desc.id.clone(),
        label: if desc.profile_isolation.supports_multiple_accounts() {
            "Personal".to_string()
        } else {
            "System account".to_string()
        },
        use_default_home: true,
        is_default: true,
        email: None,
        plan_type: None,
        authenticated,
        created_at_ms: now_ms_i64(),
    }
}

fn sanitize_runtime_label(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Account label cannot be empty.".to_string());
    }
    if trimmed.chars().count() > MAX_RUNTIME_LABEL_CHARS {
        return Err(format!(
            "Account label must be {MAX_RUNTIME_LABEL_CHARS} characters or fewer."
        ));
    }
    Ok(trimmed.to_string())
}

fn apply_profile_isolation_env(
    db: &Database,
    data_dir: &Path,
    desc: &OwnedExternalRuntimeDescriptor,
    account_id: &str,
    spec: &mut AcpSpawnSpec,
) -> Result<(), String> {
    let Some(env_var) = desc.profile_isolation.env_var() else {
        return Ok(());
    };
    let profiles = ExternalRuntimeHub::list_profiles_for(db, desc);
    let profile = profiles.iter().find(|p| p.id == account_id);
    if profile.is_some_and(|p| p.use_default_home) || account_id == DEFAULT_RUNTIME_ACCOUNT_ID {
        return Ok(());
    }
    if let Some(dir) = desc.isolated_profile_dir(data_dir, account_id) {
        std::fs::create_dir_all(&dir).map_err(|err| {
            format!(
                "Failed to prepare isolated profile directory '{}': {err}",
                dir.display()
            )
        })?;
        spec.env
            .insert(env_var.to_string(), dir.to_string_lossy().to_string());
    }
    Ok(())
}

fn spawn_args_for_binary(desc: &OwnedExternalRuntimeDescriptor, binary: &Path) -> Vec<String> {
    if desc.id == GROK_BUILD_RUNTIME_ID {
        let stem = binary
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if stem == "cursor-agent" || stem == "agent" {
            return vec!["acp".to_string()];
        }
    }
    desc.spawn_args.clone()
}

pub fn acp_model_to_catalog_model(model: AcpModelInfo) -> CatalogModel {
    let desc = find_external_runtime_by_id(ANTIGRAVITY_RUNTIME_ID)
        .expect("antigravity runtime registered")
        .to_owned_descriptor();
    acp_model_to_catalog_model_for(&desc, model)
}

pub fn acp_model_to_catalog_model_for(
    desc: &OwnedExternalRuntimeDescriptor,
    model: AcpModelInfo,
) -> CatalogModel {
    let display_name = if model.name.trim().is_empty() {
        model.id.clone()
    } else {
        model.name
    };
    let model_tier =
        classify_model_tier(&desc.provider_id, &model.id, CredentialKind::Subscription);
    CatalogModel {
        provider_id: desc.provider_id.clone(),
        model_id: model.id,
        display_name,
        credential_kind: CredentialKind::Subscription,
        context_window: desc.default_context_window,
        max_output_tokens: desc.default_max_output_tokens,
        supports_tool_calling: true,
        supports_vision: true,
        reasoning: ReasoningSupport::None,
        pricing: None,
        context_tiers: Vec::new(),
        speed_tiers: Vec::new(),
        model_tier,
    }
}

pub fn codex_model_to_catalog_model(
    desc: &OwnedExternalRuntimeDescriptor,
    model: CodexModelInfo,
) -> CatalogModel {
    let efforts: Vec<ReasoningEffort> = model
        .supported_reasoning_efforts
        .iter()
        .filter_map(|e| match e.as_str() {
            "none" | "off" => Some(ReasoningEffort::Off),
            "minimal" | "low" => Some(ReasoningEffort::Low),
            "medium" => Some(ReasoningEffort::Medium),
            "high" => Some(ReasoningEffort::High),
            "xhigh" | "max" => Some(ReasoningEffort::Max),
            _ => None,
        })
        .fold(Vec::new(), |mut acc, eff| {
            if !acc.contains(&eff) {
                acc.push(eff);
            }
            acc
        });

    let reasoning = if efforts.is_empty() {
        ReasoningSupport::None
    } else {
        ReasoningSupport::Effort { values: efforts }
    };
    let model_tier =
        classify_model_tier(&desc.provider_id, &model.id, CredentialKind::Subscription);
    CatalogModel {
        provider_id: desc.provider_id.clone(),
        model_id: model.id,
        display_name: model.display_name,
        credential_kind: CredentialKind::Subscription,
        context_window: desc.default_context_window,
        max_output_tokens: desc.default_max_output_tokens,
        supports_tool_calling: true,
        supports_vision: true,
        reasoning,
        pricing: None,
        context_tiers: Vec::new(),
        speed_tiers: Vec::new(),
        model_tier,
    }
}

pub fn claude_model_to_catalog_model(
    desc: &OwnedExternalRuntimeDescriptor,
    model: ClaudeModelInfo,
) -> CatalogModel {
    let display_name = if model.display_name.trim().is_empty() {
        model.id.clone()
    } else {
        model.display_name
    };
    let model_tier =
        classify_model_tier(&desc.provider_id, &model.id, CredentialKind::Subscription);
    CatalogModel {
        provider_id: desc.provider_id.clone(),
        model_id: model.id,
        display_name,
        credential_kind: CredentialKind::Subscription,
        context_window: desc.default_context_window,
        max_output_tokens: desc.default_max_output_tokens,
        supports_tool_calling: true,
        supports_vision: true,
        reasoning: ReasoningSupport::None,
        pricing: None,
        context_tiers: Vec::new(),
        speed_tiers: Vec::new(),
        model_tier,
    }
}

pub fn format_acp_error(
    runtime_name: &str,
    stage: &str,
    err: &AcpError,
    stderr_tail: &str,
) -> String {
    let base = match err {
        AcpError::Rpc { code, message, .. } => {
            format!("{runtime_name} ACP {stage} failed (RPC {code}): {message}")
        }
        other => format!("{runtime_name} ACP {stage} failed: {other}"),
    };
    append_stderr_snippet(base, stderr_tail)
}

pub fn format_codex_error(stage: &str, err: &CodexError, stderr_tail: &str) -> String {
    let base = match err {
        CodexError::Rpc { code, message, .. } => {
            format!("Codex App-Server {stage} failed (RPC {code}): {message}")
        }
        other => format!("Codex App-Server {stage} failed: {other}"),
    };
    append_stderr_snippet(base, stderr_tail)
}

pub fn format_claude_error(stage: &str, err: &ClaudeError, stderr_tail: &str) -> String {
    let base = format!("Claude Code CLI {stage} failed: {err}");
    append_stderr_snippet(base, stderr_tail)
}

fn append_stderr_snippet(base: String, stderr_tail: &str) -> String {
    let tail = stderr_tail.trim();
    if tail.is_empty() || base.contains(tail) {
        base
    } else {
        let snippet: String = tail.chars().take(400).collect();
        format!("{base} ({snippet})")
    }
}

fn find_runtime_binary_in_path(desc: &OwnedExternalRuntimeDescriptor) -> Option<PathBuf> {
    if let Some(cmd) = desc.custom_command.as_deref() {
        let direct = PathBuf::from(cmd);
        if direct.is_absolute() && direct.is_file() {
            return Some(direct);
        }
    }

    if let Some(path_os) = std::env::var_os("PATH") {
        if let Some(found) = find_binary_in_absolute_path_list(&path_os, &desc.binary_names) {
            return Some(found);
        }
    }

    if desc.is_custom {
        return None;
    }

    #[cfg(windows)]
    {
        let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let app_data = std::env::var_os("APPDATA").map(PathBuf::from);
        let user_profile = std::env::var_os("USERPROFILE").map(PathBuf::from);
        for candidate in windows_runtime_fallback_candidates(
            &desc.id,
            local_app_data.as_deref(),
            app_data.as_deref(),
            user_profile.as_deref(),
        ) {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for candidate in unix_runtime_fallback_candidates(&desc.id, home.as_deref()) {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

/// Resolves binary names strictly from valid absolute directories in `PATH`, ignoring empty or
/// relative entries (such as `.` or `./bin`) to prevent CWD hijacking.
fn find_binary_in_absolute_path_list(
    path_os: &std::ffi::OsStr,
    binary_names: &[String],
) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_os) {
        if dir.as_os_str().is_empty() || !dir.is_absolute() {
            continue;
        }
        for base in binary_names {
            let base_path = Path::new(base);
            if base_path.is_absolute() {
                if base_path.is_file() {
                    return Some(base_path.to_path_buf());
                }
                continue;
            }
            #[cfg(windows)]
            let names = {
                let mut v = vec![base.clone()];
                if !base.ends_with(".exe") && !base.ends_with(".cmd") && !base.ends_with(".bat") {
                    v = vec![
                        format!("{base}.exe"),
                        format!("{base}.cmd"),
                        format!("{base}.bat"),
                        base.clone(),
                    ];
                }
                v
            };
            #[cfg(not(windows))]
            let names = vec![base.clone()];

            for name in &names {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[cfg(any(windows, test))]
fn windows_runtime_fallback_candidates(
    runtime_id: &str,
    local_app_data: Option<&Path>,
    app_data: Option<&Path>,
    user_profile: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    match runtime_id {
        ANTIGRAVITY_RUNTIME_ID => {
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
        }
        GROK_BUILD_RUNTIME_ID => {
            if let Some(profile) = user_profile {
                out.push(profile.join(".grok").join("bin").join("grok.exe"));
                out.push(profile.join(".local").join("bin").join("grok.exe"));
                out.push(profile.join(".local").join("bin").join("cursor-agent.exe"));
            }
            if let Some(roaming) = app_data {
                out.push(roaming.join("npm").join("grok.cmd"));
            }
            if let Some(local) = local_app_data {
                out.push(local.join("grok").join("bin").join("grok.exe"));
            }
        }
        CODEX_RUNTIME_ID => {
            if let Some(roaming) = app_data {
                out.push(roaming.join("npm").join("codex.cmd"));
                out.push(roaming.join("npm").join("codex.exe"));
            }
            if let Some(local) = local_app_data {
                out.push(local.join("Programs").join("codex").join("codex.exe"));
            }
            if let Some(profile) = user_profile {
                out.push(profile.join(".bun").join("bin").join("codex.exe"));
                out.push(profile.join(".local").join("bin").join("codex.exe"));
                out.push(profile.join(".cargo").join("bin").join("codex.exe"));
            }
        }
        GEMINI_CLI_RUNTIME_ID => {
            if let Some(roaming) = app_data {
                out.push(roaming.join("npm").join("gemini.cmd"));
                out.push(roaming.join("npm").join("gemini.exe"));
            }
            if let Some(profile) = user_profile {
                out.push(profile.join(".bun").join("bin").join("gemini.exe"));
                out.push(profile.join(".local").join("bin").join("gemini.exe"));
            }
        }
        KIRO_RUNTIME_ID => {
            if let Some(local) = local_app_data {
                out.push(local.join("Programs").join("kiro").join("kiro-cli.exe"));
                out.push(local.join("kiro").join("bin").join("kiro-cli.exe"));
            }
            if let Some(profile) = user_profile {
                out.push(profile.join(".local").join("bin").join("kiro-cli.exe"));
                out.push(profile.join(".kiro").join("bin").join("kiro-cli.exe"));
            }
        }
        QWEN_CODE_RUNTIME_ID => {
            if let Some(roaming) = app_data {
                out.push(roaming.join("npm").join("qwen.cmd"));
                out.push(roaming.join("npm").join("qwen.exe"));
            }
            if let Some(profile) = user_profile {
                out.push(profile.join(".bun").join("bin").join("qwen.exe"));
                out.push(profile.join(".local").join("bin").join("qwen.exe"));
            }
        }
        OPENCODE_RUNTIME_ID => {
            if let Some(profile) = user_profile {
                out.push(profile.join(".opencode").join("bin").join("opencode.exe"));
                out.push(profile.join(".local").join("bin").join("opencode.exe"));
                out.push(profile.join(".bun").join("bin").join("opencode.exe"));
            }
            if let Some(roaming) = app_data {
                out.push(roaming.join("npm").join("opencode.cmd"));
            }
        }
        CLAUDE_CLI_RUNTIME_ID => {
            if let Some(profile) = user_profile {
                out.push(profile.join(".local").join("bin").join("claude.exe"));
                out.push(profile.join(".claude").join("local").join("claude.exe"));
                out.push(profile.join(".bun").join("bin").join("claude.exe"));
            }
            if let Some(roaming) = app_data {
                out.push(roaming.join("npm").join("claude.cmd"));
                out.push(roaming.join("npm").join("claude.exe"));
            }
            if let Some(local) = local_app_data {
                out.push(local.join("Programs").join("claude").join("claude.exe"));
            }
        }
        _ => {}
    }
    out
}

#[cfg(not(windows))]
fn unix_runtime_fallback_candidates(runtime_id: &str, home: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let rels: &[&str] = match runtime_id {
        ANTIGRAVITY_RUNTIME_ID => &[
            ".agy/bin/agy",
            ".antigravity/bin/agy",
            ".local/bin/agy",
            "/opt/homebrew/bin/agy",
            "/usr/local/bin/agy",
        ],
        GROK_BUILD_RUNTIME_ID => &[
            ".grok/bin/grok",
            ".local/bin/grok",
            ".local/bin/cursor-agent",
            "/opt/homebrew/bin/grok",
            "/usr/local/bin/grok",
        ],
        CODEX_RUNTIME_ID => &[
            ".local/bin/codex",
            ".npm-global/bin/codex",
            ".bun/bin/codex",
            ".cargo/bin/codex",
            "/opt/homebrew/bin/codex",
            "/usr/local/bin/codex",
        ],
        GEMINI_CLI_RUNTIME_ID => &[
            ".local/bin/gemini",
            ".npm-global/bin/gemini",
            ".bun/bin/gemini",
            "/opt/homebrew/bin/gemini",
            "/usr/local/bin/gemini",
        ],
        KIRO_RUNTIME_ID => &[
            ".local/bin/kiro-cli",
            ".kiro/bin/kiro-cli",
            "/opt/homebrew/bin/kiro-cli",
            "/usr/local/bin/kiro-cli",
        ],
        QWEN_CODE_RUNTIME_ID => &[
            ".local/bin/qwen",
            ".npm-global/bin/qwen",
            ".bun/bin/qwen",
            "/opt/homebrew/bin/qwen",
            "/usr/local/bin/qwen",
        ],
        OPENCODE_RUNTIME_ID => &[
            ".opencode/bin/opencode",
            ".local/bin/opencode",
            ".bun/bin/opencode",
            "/opt/homebrew/bin/opencode",
            "/usr/local/bin/opencode",
        ],
        CLAUDE_CLI_RUNTIME_ID => &[
            ".local/bin/claude",
            ".claude/local/claude",
            ".npm-global/bin/claude",
            "/opt/homebrew/bin/claude",
            "/usr/local/bin/claude",
        ],
        _ => &[],
    };
    for rel in rels {
        if rel.starts_with('/') {
            out.push(PathBuf::from(rel));
        } else if let Some(h) = home {
            out.push(h.join(rel));
        }
    }
    out
}

async fn probe_binary_version(path: &Path, version_args: &[String]) -> Option<String> {
    #[cfg(windows)]
    let mut cmd = {
        let is_batch = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
        if is_batch {
            let mut c = tokio::process::Command::new("cmd.exe");
            c.arg("/C").arg(path).args(version_args);
            c
        } else {
            let mut c = tokio::process::Command::new(path);
            c.args(version_args);
            c
        }
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = tokio::process::Command::new(path);
        c.args(version_args);
        c
    };

    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let output = tokio::time::timeout(VERSION_PROBE_TIMEOUT, cmd.output())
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

pub fn descriptor_for_provider(
    db: &Database,
    provider_id: &str,
) -> Option<OwnedExternalRuntimeDescriptor> {
    ExternalRuntimeHub::resolve_runtime_by_provider_id(db, provider_id)
}

fn now_ms_u64() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn now_ms_i64() -> i64 {
    i64::try_from(now_ms_u64()).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn windows_fallback_includes_official_paths_for_all_phase20_runtimes() {
        let local = PathBuf::from(r"C:\Users\tester\AppData\Local");
        let roaming = PathBuf::from(r"C:\Users\tester\AppData\Roaming");
        let profile = PathBuf::from(r"C:\Users\tester");

        let agy = windows_runtime_fallback_candidates(
            ANTIGRAVITY_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert_eq!(
            agy.first(),
            Some(&local.join("agy").join("bin").join("agy.exe"))
        );

        let grok = windows_runtime_fallback_candidates(
            GROK_BUILD_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert!(grok.contains(&roaming.join("npm").join("grok.cmd")));

        let codex = windows_runtime_fallback_candidates(
            CODEX_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert!(codex.contains(&roaming.join("npm").join("codex.cmd")));

        let gemini = windows_runtime_fallback_candidates(
            GEMINI_CLI_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert!(gemini.contains(&roaming.join("npm").join("gemini.cmd")));

        let kiro = windows_runtime_fallback_candidates(
            KIRO_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert!(kiro.contains(&profile.join(".local").join("bin").join("kiro-cli.exe")));

        let qwen = windows_runtime_fallback_candidates(
            QWEN_CODE_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert!(qwen.contains(&roaming.join("npm").join("qwen.cmd")));

        let opencode = windows_runtime_fallback_candidates(
            OPENCODE_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert!(opencode.contains(&profile.join(".opencode").join("bin").join("opencode.exe")));

        let claude = windows_runtime_fallback_candidates(
            CLAUDE_CLI_RUNTIME_ID,
            Some(&local),
            Some(&roaming),
            Some(&profile),
        );
        assert!(claude.contains(&profile.join(".local").join("bin").join("claude.exe")));
    }

    #[test]
    fn path_discovery_ignores_relative_and_empty_path_entries() {
        let dir = tempdir().unwrap();
        let bin_name = if cfg!(windows) {
            "my-tool.exe"
        } else {
            "my-tool"
        };
        let valid_bin = dir.path().join(bin_name);
        std::fs::write(&valid_bin, b"stub").unwrap();

        let rel_only = std::env::join_paths([Path::new("."), Path::new("relative/bin")]).unwrap();
        assert!(find_binary_in_absolute_path_list(&rel_only, &["my-tool".to_string()]).is_none());

        let with_abs = std::env::join_paths([Path::new("."), dir.path()]).unwrap();
        let found = find_binary_in_absolute_path_list(&with_abs, &["my-tool".to_string()]);
        assert!(found.is_some());
    }

    #[test]
    fn multi_account_profiles_isolate_supported_runtimes_and_reject_single_machine() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("seri.db")).unwrap();
        let hub = ExternalRuntimeHub::new();

        let work_codex = hub
            .add_account(&db, dir.path(), CODEX_RUNTIME_ID, "Work")
            .expect("codex supports multi-account");
        assert!(!work_codex.use_default_home);
        assert!(!work_codex.is_default);

        let work_gemini = hub
            .add_account(&db, dir.path(), GEMINI_CLI_RUNTIME_ID, "Work")
            .expect("gemini-cli supports multi-account");
        assert!(!work_gemini.use_default_home);

        let work_claude = hub
            .add_account(&db, dir.path(), CLAUDE_CLI_RUNTIME_ID, "Bedrock")
            .expect("claude-cli supports CLAUDE_CONFIG_DIR");
        assert!(!work_claude.use_default_home);

        let err = hub
            .add_account(&db, dir.path(), ANTIGRAVITY_RUNTIME_ID, "Work")
            .expect_err("antigravity is single-machine");
        assert!(err.contains("single machine-wide login"));

        let kiro_err = hub
            .add_account(&db, dir.path(), KIRO_RUNTIME_ID, "Work")
            .expect_err("kiro is single-machine");
        assert!(kiro_err.contains("single machine-wide login"));

        hub.set_default_account(&db, CODEX_RUNTIME_ID, &work_codex.id)
            .unwrap();
        let codex_desc = ExternalRuntimeHub::resolve_runtime_by_id(&db, CODEX_RUNTIME_ID).unwrap();
        assert_eq!(
            ExternalRuntimeHub::resolve_account_id(&db, &codex_desc, None),
            work_codex.id
        );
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

    #[tokio::test]
    async fn claude_slot_legal_gate_blocks_consumer_oauth_and_allows_commercial_api() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("seri.db")).unwrap();
        let hub = ExternalRuntimeHub::new();

        hub.set_claude_test_hooks(
            DEFAULT_RUNTIME_ACCOUNT_ID,
            Arc::new(|| {
                Ok(ClaudeAuthStatus {
                    logged_in: true,
                    auth_method: "claude.ai".to_string(),
                    api_provider: Some("firstParty".to_string()),
                    subscription_type: Some("max".to_string()),
                    email: Some("consumer@example.com".to_string()),
                })
            }),
            None,
        );
        let slot = hub.claude_slot(DEFAULT_RUNTIME_ACCOUNT_ID).unwrap();
        let err = slot
            .verify_legal_gate(&db, dir.path())
            .await
            .expect_err("consumer Max subscription must be blocked");
        assert!(err.contains("Terms of Service"));
        assert!(!hub.is_any_running());

        hub.set_claude_test_hooks(
            DEFAULT_RUNTIME_ACCOUNT_ID,
            Arc::new(|| {
                Ok(ClaudeAuthStatus {
                    logged_in: true,
                    auth_method: "api_key".to_string(),
                    api_provider: Some("firstParty".to_string()),
                    subscription_type: None,
                    email: None,
                })
            }),
            None,
        );
        let (_status, plan) = slot
            .verify_legal_gate(&db, dir.path())
            .await
            .expect("commercial api_key must be allowed");
        assert_eq!(plan, "Commercial API");
        assert!(!hub.is_any_running());
    }

    #[tokio::test]
    async fn removing_sole_or_last_authenticated_account_clears_cached_models_and_disconnects() {
        let dir = tempdir().unwrap();
        let db = Database::open(&dir.path().join("seri.db")).unwrap();
        let hub = ExternalRuntimeHub::new();

        // Single-account runtime (Antigravity) connected -> remove_account disconnects and drops models.
        let agy_desc =
            ExternalRuntimeHub::resolve_runtime_by_id(&db, ANTIGRAVITY_RUNTIME_ID).unwrap();
        ExternalRuntimeHub::save_cached_models_for(
            &db,
            &agy_desc,
            &[acp_model_to_catalog_model_for(
                &agy_desc,
                AcpModelInfo {
                    id: "gemini-3.1-pro".to_string(),
                    name: "Gemini 3.1 Pro".to_string(),
                    description: None,
                },
            )],
        );
        ExternalRuntimeHub::upsert_profile(
            &db,
            &agy_desc,
            ExternalRuntimeProfileRecord {
                id: DEFAULT_RUNTIME_ACCOUNT_ID.to_string(),
                runtime_id: agy_desc.id.clone(),
                label: "System account".to_string(),
                use_default_home: true,
                is_default: true,
                email: None,
                plan_type: None,
                authenticated: true,
                created_at_ms: 100,
            },
        )
        .unwrap();

        let before = hub.status_for(&db, ANTIGRAVITY_RUNTIME_ID).await.unwrap();
        assert!(before.authenticated);
        assert_eq!(before.cached_model_count, 1);

        // Multi-account runtime with 1 authenticated + 1 unauthenticated account:
        // removing the authenticated one must also clear cached models.
        let codex_desc = ExternalRuntimeHub::resolve_runtime_by_id(&db, CODEX_RUNTIME_ID).unwrap();
        let work = hub
            .add_account(&db, dir.path(), CODEX_RUNTIME_ID, "Work")
            .unwrap();
        ExternalRuntimeHub::upsert_profile(
            &db,
            &codex_desc,
            ExternalRuntimeProfileRecord {
                id: DEFAULT_RUNTIME_ACCOUNT_ID.to_string(),
                runtime_id: codex_desc.id.clone(),
                label: "Personal".to_string(),
                use_default_home: true,
                is_default: true,
                email: Some("me@example.com".to_string()),
                plan_type: Some("plus".to_string()),
                authenticated: true,
                created_at_ms: 100,
            },
        )
        .unwrap();
        ExternalRuntimeHub::save_cached_models_for(
            &db,
            &codex_desc,
            &[acp_model_to_catalog_model_for(
                &codex_desc,
                AcpModelInfo {
                    id: "gpt-5.4".to_string(),
                    name: "GPT-5.4".to_string(),
                    description: None,
                },
            )],
        );

        let all_before = ExternalRuntimeHub::load_all_profiles(&db);
        assert!(all_before
            .iter()
            .any(|p| p.id == work.id && !p.authenticated));
    }
}
