use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::Instant;

use serde::Serialize;
use seri_connectors::{ChatBridgeSupervisor, ConnectorRegistry};
use seri_core::{
    CompactionHold, InterruptGate, InterruptRequest, SessionCoordinator, SessionMessageQueue,
    SessionTurnRegistry, ToolSequenceTrace, TrajectoryRecorder, TurnEvent,
};
use seri_extensions::{
    HookVerificationCache, McpClient, MemoryStore, PluginManager, PolicyStore, ReviewInbox,
};
use seri_providers::{
    CatalogModel, GrokOidcEndpoints, LocalRuntimeService, OAuthSessionManager, ProviderClient,
};
use seri_remote::RemoteAccessManager;
use seri_storage::artifacts::ArtifactStore;
use seri_storage::db::Database;
use seri_storage::models::SessionAgentState;
use seri_storage::secrets::{MemorySecretStore, OsKeychainStore, SecretStore};
use seri_storage::StorageError;
use seri_sync::SyncEngine;
use seri_terminal::TerminalManager;
use seri_tools::{BrowserConfig, BrowserManager, CheckpointStore, EolCache, LspConfig, LspManager};
use seri_voice::VoiceManager;
use tauri::http::{header, Response, StatusCode};
use tauri::Manager;
use tokio_util::sync::CancellationToken;

use crate::acp::AcpRuntimeManager;
use crate::recovery::{RecoveryManager, WakeLockChangedPayload, WAKE_LOCK_CHANGED_EVENT};
use crate::terminal::{list_projected_bg_processes, TERMINALS_UPDATED_EVENT};
use crate::voice::{VOICE_DOWNLOAD_PROGRESS_EVENT, VOICE_SESSION_EVENT};
use crate::wakelock::WakeLockManager;

pub const SERI_DATA_DIR_ENV: &str = "SERI_DATA_DIR";
pub const SERI_TEST_MEMORY_SECRETS_ENV: &str = "SERI_TEST_MEMORY_SECRETS";
pub const LSP_CONFIG_SETTING_KEY: &str = "lsp.config";
pub const BROWSER_CONFIG_SETTING_KEY: &str = "browser.config";
pub const SESSION_STATE_CHANGED_EVENT: &str = "session-state-changed";
pub const MAILBOX_UPDATED_EVENT: &str = "mailbox-updated";
pub const SESSION_INTERRUPT_REQUESTED_EVENT: &str = "session-interrupt-requested";
pub const BROWSER_STATE_CHANGED_EVENT: &str = "browser-state-changed";
pub const BROWSER_SCREENCAST_FRAME_EVENT: &str = "browser-screencast-frame";
pub const BROWSER_ACTION_EVENT: &str = "browser-action-event";
pub const BACKGROUND_TURN_EVENT: &str = "background-turn-event";
pub const REFLEX_RUN_EVENT: &str = "reflex-run-event";
pub const MODE_PROGRESS_EVENT: &str = "mode-progress-event";
pub const MEMORY_UPDATED_EVENT: &str = "memory-updated";
pub const UPDATE_PROGRESS_EVENT: &str = "seri:update-progress";
pub const TRAY_CHECK_UPDATES_EVENT: &str = "seri:tray-check-updates";
pub const BG_PROCESSES_UPDATED_EVENT: &str = "seri:bg-processes-updated";
pub const SESSION_QUEUE_CHANGED_EVENT: &str = "seri:session-queue-changed";
pub const SCHEDULE_UPDATED_EVENT: &str = "seri:schedule-updated";
pub const SCHEDULE_RUN_UPDATED_EVENT: &str = "seri:schedule-run-updated";
pub const SESSION_UPSERTED_EVENT: &str = "seri:session-upserted";

pub type UiEventEmitter = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;
pub type ReflexTraceCache = Arc<Mutex<HashMap<String, (i64, Vec<ToolSequenceTrace>)>>>;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStateChangedPayload {
    pub session_id: String,
    pub project_id: String,
    pub agent_state: SessionAgentState,
    pub unread_mail_count: u32,
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTurnEventPayload {
    pub session_id: String,
    pub project_id: String,
    pub event: TurnEvent,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MailboxUpdatedPayload {
    pub project_id: String,
    pub to_session_id: String,
    pub from_session_id: Option<String>,
    pub unread_mail_count: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInterruptPayload {
    pub session_id: String,
    pub project_id: String,
    pub request: InterruptRequest,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserStateChangedPayload {
    pub session_id: String,
    pub active: bool,
    pub current_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryUpdatedPayload {
    pub project_id: Option<String>,
    pub auto_saved_count: u32,
    pub staged_count: u32,
    pub curator_model: String,
    pub summary: Option<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ArchivistSessionState {
    pub cursor: usize,
    pub in_flight: bool,
}

pub struct StagedUpdate {
    pub update: tauri_plugin_updater::Update,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateTransition {
    RevealNow,
    WaitingForPeer,
    NoOp,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StartupGateState {
    pub ui_ready: bool,
    pub update_gate_done: bool,
    pub revealed: bool,
}

impl StartupGateState {
    pub fn mark_ui_ready(&mut self) -> bool {
        self.ui_ready = true;
        self.try_reveal()
    }

    pub fn mark_update_gate_done(&mut self) -> GateTransition {
        if self.update_gate_done {
            return GateTransition::NoOp;
        }
        self.update_gate_done = true;
        if self.try_reveal() {
            GateTransition::RevealNow
        } else if !self.revealed {
            GateTransition::WaitingForPeer
        } else {
            GateTransition::NoOp
        }
    }

    pub fn force_reveal_if_gate_done(&mut self) -> bool {
        if self.update_gate_done && !self.revealed {
            self.revealed = true;
            true
        } else {
            false
        }
    }

    pub fn force_reveal(&mut self) -> bool {
        self.ui_ready = true;
        self.update_gate_done = true;
        if !self.revealed {
            self.revealed = true;
            true
        } else {
            false
        }
    }

    fn try_reveal(&mut self) -> bool {
        if self.ui_ready && self.update_gate_done && !self.revealed {
            self.revealed = true;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Default)]
pub struct CatalogMemoryCache {
    entries: RwLock<Option<(u64, Arc<Vec<CatalogModel>>)>>,
}

impl CatalogMemoryCache {
    pub fn get_for_generation(&self, generation: u64) -> Option<Arc<Vec<CatalogModel>>> {
        self.entries.read().ok().and_then(|guard| {
            guard
                .as_ref()
                .filter(|(stored_gen, _)| *stored_gen == generation)
                .map(|(_, arc)| Arc::clone(arc))
        })
    }

    pub fn set_for_generation(
        &self,
        generation: u64,
        models: Vec<CatalogModel>,
    ) -> Arc<Vec<CatalogModel>> {
        let arc = Arc::new(models);
        if let Ok(mut guard) = self.entries.write() {
            *guard = Some((generation, Arc::clone(&arc)));
        }
        arc
    }

    pub fn invalidate(&self) {
        if let Ok(mut guard) = self.entries.write() {
            *guard = None;
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub db: Database,
    pub artifacts: ArtifactStore,
    pub secrets: Arc<dyn SecretStore>,
    pub data_dir: PathBuf,
    pub provider_client: ProviderClient,
    pub web_http_client: seri_tools::tools::web::WebHttpClient,
    pub oauth: OAuthSessionManager,
    pub local_runtime: LocalRuntimeService,
    pub turns: SessionTurnRegistry,
    pub message_queue: SessionMessageQueue,
    pub interrupts: Arc<InterruptGate>,
    pub checkpoints: Arc<CheckpointStore>,
    pub eol_cache: Arc<EolCache>,
    pub memories: MemoryStore,
    pub policies: PolicyStore,
    pub plugins: PluginManager,
    pub mcp: McpClient,
    pub connectors_registry: Arc<ConnectorRegistry>,
    pub connectors_supervisor: Option<Arc<ChatBridgeSupervisor>>,
    pub connectors_supervisor_weak: Weak<ChatBridgeSupervisor>,
    pub connector_auth_cancels: Arc<Mutex<HashMap<String, CancellationToken>>>,
    pub acp: AcpRuntimeManager,
    pub lsp: Arc<LspManager>,
    pub browser: Arc<BrowserManager>,
    pub browser_screencast_tasks:
        Arc<tokio::sync::Mutex<HashMap<String, tokio::task::JoinHandle<()>>>>,
    pub trajectories: TrajectoryRecorder,
    pub hook_cache: HookVerificationCache,
    pub reflex_trace_cache: ReflexTraceCache,
    pub catalog_cache: Arc<CatalogMemoryCache>,
    pub coordinator: Arc<SessionCoordinator>,
    pub active_mailbox_workers: Arc<Mutex<HashSet<String>>>,
    pub ui_events: Arc<RwLock<Option<UiEventEmitter>>>,
    pub compaction_holds: Arc<Mutex<HashMap<String, CompactionHold>>>,
    pub archivist_sessions: Arc<Mutex<HashMap<String, ArchivistSessionState>>>,
    pub oauth_cancels: Arc<Mutex<HashMap<String, CancellationToken>>>,
    pub schedule_cancels: Arc<Mutex<HashMap<String, CancellationToken>>>,
    pub reflex_cancels: Arc<Mutex<HashMap<String, CancellationToken>>>,
    pub reflex_overlays: Arc<Mutex<HashMap<String, crate::reflex::StoredReflexOverlay>>>,
    pub arena_cancels: Arc<Mutex<HashMap<String, CancellationToken>>>,
    pub arena_runs: Arc<Mutex<HashMap<String, crate::arena::StoredArenaRun>>>,
    pub persistent_cancels: Arc<Mutex<HashMap<String, crate::persistent::PersistentRunControl>>>,
    pub persistent_overlays:
        Arc<Mutex<HashMap<String, crate::persistent::StoredPersistentOverlay>>>,
    pub swarm_cancels: Arc<Mutex<HashMap<String, crate::swarm::SwarmRunControl>>>,
    pub swarm_runs: Arc<Mutex<HashMap<String, crate::swarm::StoredSwarmRun>>>,
    pub grok_pending_endpoints: Arc<Mutex<HashMap<String, GrokOidcEndpoints>>>,
    pub scheduler_cancel: CancellationToken,
    pub quitting: Arc<AtomicBool>,
    pub update_in_progress: Arc<AtomicBool>,
    pub staged_update: Arc<Mutex<Option<StagedUpdate>>>,
    pub startup_gate: Arc<Mutex<StartupGateState>>,
    pub last_background_update_check: Arc<Mutex<Option<Instant>>>,
    pub wake_lock: WakeLockManager,
    pub recovery: RecoveryManager,
    pub terminals: Arc<TerminalManager>,
    pub voice: Arc<VoiceManager>,
    pub remote: Arc<RemoteAccessManager>,
    pub preview_tunnels: Arc<seri_remote::PreviewTunnelManager>,
    pub os_watchers: Arc<seri_os::OsWatcherRuntime>,
    pub ssh_tunnels: Arc<crate::ssh_tunnel::SshTunnelManager>,
    pub sync: Arc<SyncEngine>,
    pub sync_runtime: Arc<crate::sync::SyncRuntime>,
    pub mcp_app_contexts: Arc<Mutex<HashMap<String, std::collections::BTreeMap<String, String>>>>,
}

impl AppState {
    pub fn init(data_dir: PathBuf) -> Result<Self, String> {
        let secrets: Arc<dyn SecretStore> = if use_memory_secrets_from_env() {
            Arc::new(MemorySecretStore::new())
        } else {
            Arc::new(OsKeychainStore::new())
        };
        Self::init_with_secrets(data_dir, secrets)
    }

    pub fn init_with_secrets(
        data_dir: PathBuf,
        secrets: Arc<dyn SecretStore>,
    ) -> Result<Self, String> {
        let db = Database::open(&data_dir.join("seri.db")).map_err(|err| err.to_string())?;
        let artifacts = ArtifactStore::new(data_dir.join("artifacts"));
        let checkpoints = Arc::new(CheckpointStore::new(
            db.clone(),
            data_dir.join("checkpoints").join("blobs"),
        ));
        let interrupts = Arc::new(InterruptGate::new());
        let eol_cache = Arc::new(EolCache::new());
        let provider_client = ProviderClient::new().map_err(|err| err.to_string())?;
        let web_http_client =
            seri_tools::tools::web::build_web_http_client().map_err(|err| err.to_string())?;
        let oauth =
            OAuthSessionManager::new(Arc::clone(&secrets), provider_client.http_client().clone());
        let local_runtime = LocalRuntimeService::new().map_err(|err| err.to_string())?;
        let memories = MemoryStore::from_memories_dir(data_dir.join("memories"));
        let policies = PolicyStore::from_policies_dir(data_dir.join("policies"));
        let plugins = PluginManager::new(data_dir.join("plugins"));
        let mcp = McpClient::with_oauth(&oauth).allow_http_loopback(true);
        let connectors_registry = Arc::new(ConnectorRegistry::with_builtins());
        let acp = AcpRuntimeManager::new();
        let lsp_config = db
            .get_setting(LSP_CONFIG_SETTING_KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_value::<LspConfig>(v).ok())
            .unwrap_or_default();
        let lsp = Arc::new(LspManager::new(lsp_config));
        let browser_config = db
            .get_setting(BROWSER_CONFIG_SETTING_KEY)
            .ok()
            .flatten()
            .and_then(|v| serde_json::from_value::<BrowserConfig>(v).ok())
            .unwrap_or_default();
        let ui_events: Arc<RwLock<Option<UiEventEmitter>>> = Arc::new(RwLock::new(None));
        let browser = Arc::new(BrowserManager::with_persistent_profile_dir(
            browser_config,
            data_dir.join("browser-profile"),
        ));
        {
            let action_emitter = Arc::clone(&ui_events);
            browser.set_on_action(Arc::new(move |evt| {
                let emitter = action_emitter
                    .read()
                    .ok()
                    .and_then(|guard| guard.as_ref().cloned());
                if let Some(emit) = emitter {
                    if let Ok(value) = serde_json::to_value(&evt) {
                        emit(BROWSER_ACTION_EVENT, value);
                    }
                }
            }));
            let url_emitter = Arc::clone(&ui_events);
            browser.set_on_url_changed(Arc::new(move |session_id, url| {
                let emitter = url_emitter
                    .read()
                    .ok()
                    .and_then(|guard| guard.as_ref().cloned());
                if let Some(emit) = emitter {
                    let payload = BrowserStateChangedPayload {
                        session_id: session_id.to_string(),
                        active: true,
                        current_url: Some(url.to_string()),
                    };
                    if let Ok(value) = serde_json::to_value(&payload) {
                        emit(BROWSER_STATE_CHANGED_EVENT, value);
                    }
                }
            }));
        }
        let trajectories = TrajectoryRecorder::new(db.clone());
        let voice = Arc::new(VoiceManager::new(data_dir.join("voice-models")));
        let remote_config = crate::remote::load_remote_host_config(&db);
        let remote = Arc::new(RemoteAccessManager::new(remote_config));
        let _ = db.ensure_sync_device_state(&crate::sync::default_device_name());
        let sync = Arc::new(SyncEngine::new(
            db.clone(),
            artifacts.clone(),
            memories.clone(),
            policies.clone(),
            data_dir.join("skills"),
            Arc::clone(&secrets),
        ));
        let sync_runtime = Arc::new(crate::sync::SyncRuntime::new());
        {
            let session_emitter = Arc::clone(&ui_events);
            voice.set_on_session_event(Arc::new(move |evt| {
                let emitter = session_emitter
                    .read()
                    .ok()
                    .and_then(|guard| guard.as_ref().cloned());
                if let Some(emit) = emitter {
                    if let Ok(value) = serde_json::to_value(&evt) {
                        emit(VOICE_SESSION_EVENT, value);
                    }
                }
            }));
            let download_emitter = Arc::clone(&ui_events);
            voice.set_on_download_progress(Arc::new(move |evt| {
                let emitter = download_emitter
                    .read()
                    .ok()
                    .and_then(|guard| guard.as_ref().cloned());
                if let Some(emit) = emitter {
                    if let Ok(value) = serde_json::to_value(&evt) {
                        emit(VOICE_DOWNLOAD_PROGRESS_EVENT, value);
                    }
                }
            }));
        }
        let terminal_runtime_dir = data_dir.join("runtime");
        let state = Self {
            db,
            artifacts,
            secrets,
            data_dir,
            provider_client,
            web_http_client,
            oauth,
            local_runtime,
            turns: SessionTurnRegistry::new(),
            message_queue: SessionMessageQueue::new(),
            interrupts,
            checkpoints,
            eol_cache,
            memories,
            policies,
            plugins,
            mcp,
            connectors_registry,
            connectors_supervisor: None,
            connectors_supervisor_weak: Weak::new(),
            connector_auth_cancels: Arc::new(Mutex::new(HashMap::new())),
            acp,
            lsp,
            browser,
            browser_screencast_tasks: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
            trajectories,
            hook_cache: HookVerificationCache::new(),
            reflex_trace_cache: Arc::new(Mutex::new(HashMap::new())),
            catalog_cache: Arc::new(CatalogMemoryCache::default()),
            coordinator: Arc::new(SessionCoordinator::default()),
            active_mailbox_workers: Arc::new(Mutex::new(HashSet::new())),
            ui_events,
            compaction_holds: Arc::new(Mutex::new(HashMap::new())),
            archivist_sessions: Arc::new(Mutex::new(HashMap::new())),
            oauth_cancels: Arc::new(Mutex::new(HashMap::new())),
            schedule_cancels: Arc::new(Mutex::new(HashMap::new())),
            reflex_cancels: Arc::new(Mutex::new(HashMap::new())),
            reflex_overlays: Arc::new(Mutex::new(HashMap::new())),
            arena_cancels: Arc::new(Mutex::new(HashMap::new())),
            arena_runs: Arc::new(Mutex::new(HashMap::new())),
            persistent_cancels: Arc::new(Mutex::new(HashMap::new())),
            persistent_overlays: Arc::new(Mutex::new(HashMap::new())),
            swarm_cancels: Arc::new(Mutex::new(HashMap::new())),
            swarm_runs: Arc::new(Mutex::new(HashMap::new())),
            grok_pending_endpoints: Arc::new(Mutex::new(HashMap::new())),
            scheduler_cancel: CancellationToken::new(),
            quitting: Arc::new(AtomicBool::new(false)),
            update_in_progress: Arc::new(AtomicBool::new(false)),
            staged_update: Arc::new(Mutex::new(None)),
            startup_gate: Arc::new(Mutex::new(StartupGateState::default())),
            last_background_update_check: Arc::new(Mutex::new(None)),
            wake_lock: WakeLockManager::new(),
            recovery: RecoveryManager::new(),
            terminals: Arc::new(TerminalManager::new(terminal_runtime_dir)),
            voice,
            remote,
            preview_tunnels: Arc::new(seri_remote::PreviewTunnelManager::new()),
            os_watchers: Arc::new(seri_os::OsWatcherRuntime::new()),
            ssh_tunnels: Arc::new(crate::ssh_tunnel::SshTunnelManager::new()),
            sync,
            sync_runtime,
            mcp_app_contexts: Arc::new(Mutex::new(HashMap::new())),
        };
        let wl_for_terms = state.wake_lock.clone();
        state
            .terminals
            .set_on_task_guard(Some(Arc::new(move || Box::new(wl_for_terms.acquire()))));

        let mut state = state;
        let allow_http_loopback = cfg!(debug_assertions)
            || std::env::var("SERI_ALLOW_LOOPBACK_CONNECTORS")
                .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
                .unwrap_or(false);
        let supervisor = Arc::new_cyclic(|weak_sup| {
            let mut bridge_state = state.clone();
            bridge_state.connectors_supervisor = None;
            bridge_state.connectors_supervisor_weak = weak_sup.clone();
            let turn_bridge = Arc::new(crate::connectors::AppTurnDispatchBridge::new(bridge_state));
            ChatBridgeSupervisor::new(
                Arc::clone(&state.connectors_registry),
                state.db.clone(),
                Arc::clone(&state.secrets),
                state.oauth.clone(),
                state.mcp.clone(),
                state.provider_client.http_client().clone(),
                turn_bridge,
                allow_http_loopback,
            )
        });
        state.connectors_supervisor_weak = Arc::downgrade(&supervisor);
        state.connectors_supervisor = Some(supervisor);
        Ok(state)
    }

    pub fn connectors_supervisor(&self) -> Option<Arc<ChatBridgeSupervisor>> {
        self.connectors_supervisor
            .clone()
            .or_else(|| self.connectors_supervisor_weak.upgrade())
    }

    pub async fn reconcile_connectors(&self) {
        if let Some(sup) = self.connectors_supervisor() {
            sup.reconcile().await;
        }
    }

    pub fn set_ui_event_emitter(&self, emitter: UiEventEmitter) {
        if let Ok(mut guard) = self.ui_events.write() {
            *guard = Some(emitter);
        }
        let ui_events = Arc::clone(&self.ui_events);
        self.wake_lock
            .set_on_change(Arc::new(move |active, active_count| {
                let emit = ui_events
                    .read()
                    .ok()
                    .and_then(|guard| guard.as_ref().cloned());
                if let Some(emit) = emit {
                    if let Ok(value) = serde_json::to_value(WakeLockChangedPayload {
                        active,
                        active_count,
                    }) {
                        emit(WAKE_LOCK_CHANGED_EVENT, value);
                    }
                }
            }));
        let ui_events_term = Arc::clone(&self.ui_events);
        self.terminals.set_on_change(Some(Arc::new(move |list| {
            let emit = ui_events_term
                .read()
                .ok()
                .and_then(|guard| guard.as_ref().cloned());
            if let Some(emit) = emit {
                if let Ok(value) = serde_json::to_value(&list) {
                    emit(TERMINALS_UPDATED_EVENT, value);
                }
                let bg_list: Vec<_> = list
                    .iter()
                    .filter(|m| m.kind == seri_terminal::TerminalKind::Task)
                    .map(seri_tools::terminal_meta_to_bg_summary)
                    .collect();
                if let Ok(bg_value) = serde_json::to_value(&bg_list) {
                    emit(BG_PROCESSES_UPDATED_EVENT, bg_value);
                }
            }
        })));
        let ui_events_queue = Arc::clone(&self.ui_events);
        self.message_queue.set_on_change(Arc::new(move |payload| {
            let emit = ui_events_queue
                .read()
                .ok()
                .and_then(|guard| guard.as_ref().cloned());
            if let Some(emit) = emit {
                if let Ok(value) = serde_json::to_value(payload) {
                    emit(SESSION_QUEUE_CHANGED_EVENT, value);
                }
            }
        }));
    }

    pub fn running_bg_task_descriptions(&self, session_id: &str) -> Vec<String> {
        let _ = list_projected_bg_processes;
        self.terminals
            .list_for_session(session_id)
            .into_iter()
            .filter(|t| t.activity.is_alive())
            .map(|t| format!("{}: {} ({:?})", t.id, t.label, t.activity))
            .collect()
    }

    pub fn emit_ui_event<T: Serialize>(&self, event_name: &str, payload: &T) {
        let emitter = self
            .ui_events
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().cloned());
        if let Some(emit) = emitter {
            if let Ok(value) = serde_json::to_value(payload) {
                emit(event_name, value);
            }
        }
    }

    pub fn emit_session_upserted(&self, session: &seri_storage::models::SessionSummary) {
        self.emit_ui_event(SESSION_UPSERTED_EVENT, session);
    }

    pub async fn stop_browser_screencast_task(&self, session_id: &str) {
        let existing = {
            let mut map = self.browser_screencast_tasks.lock().await;
            map.remove(session_id)
        };
        if let Some(handle) = existing {
            handle.abort();
        }
    }

    pub async fn stop_all_browser_screencast_tasks(&self) {
        let drained: Vec<_> = {
            let mut map = self.browser_screencast_tasks.lock().await;
            map.drain().map(|(_, handle)| handle).collect()
        };
        for handle in drained {
            handle.abort();
        }
    }

    pub fn set_session_agent_state(
        &self,
        session_id: &str,
        project_id: &str,
        agent_state: SessionAgentState,
    ) {
        let _ = self.db.update_session_agent_state(session_id, agent_state);
        if agent_state != SessionAgentState::Working {
            self.sync_runtime.notify_local_change();
        }
        let emitter = self
            .ui_events
            .read()
            .ok()
            .and_then(|guard| guard.as_ref().cloned());
        let Some(emit) = emitter else {
            return;
        };
        let (unread_mail_count, updated_at_ms) =
            match self.db.get_session(session_id).ok().flatten() {
                Some(session) => (session.unread_mail_count, session.updated_at_ms),
                None => (
                    0,
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_millis() as i64)
                        .unwrap_or(0),
                ),
            };
        let payload = SessionStateChangedPayload {
            session_id: session_id.to_string(),
            project_id: project_id.to_string(),
            agent_state,
            unread_mail_count,
            updated_at_ms,
        };
        if let Ok(value) = serde_json::to_value(&payload) {
            emit(SESSION_STATE_CHANGED_EVENT, value);
        }
    }

    pub fn emit_background_turn_event(&self, session_id: &str, project_id: &str, event: TurnEvent) {
        self.emit_ui_event(
            BACKGROUND_TURN_EVENT,
            &BackgroundTurnEventPayload {
                session_id: session_id.to_string(),
                project_id: project_id.to_string(),
                event,
            },
        );
    }

    pub fn emit_mailbox_updated(
        &self,
        project_id: &str,
        to_session_id: &str,
        from_session_id: Option<String>,
    ) {
        let unread_mail_count = self.db.count_unread_mail(to_session_id).unwrap_or(0);
        self.emit_ui_event(
            MAILBOX_UPDATED_EVENT,
            &MailboxUpdatedPayload {
                project_id: project_id.to_string(),
                to_session_id: to_session_id.to_string(),
                from_session_id,
                unread_mail_count,
            },
        );
    }

    pub fn try_start_mailbox_worker(&self, session_id: &str) -> bool {
        self.active_mailbox_workers
            .lock()
            .map(|mut set| set.insert(session_id.trim().to_string()))
            .unwrap_or(false)
    }

    pub fn finish_mailbox_worker(&self, session_id: &str) {
        if let Ok(mut set) = self.active_mailbox_workers.lock() {
            set.remove(session_id.trim());
        }
    }

    pub fn review_inbox(&self) -> ReviewInbox {
        ReviewInbox::new(self.db.clone())
    }

    pub fn archivist_cursor(&self, session_id: &str) -> usize {
        self.archivist_sessions
            .lock()
            .ok()
            .and_then(|map| map.get(session_id).map(|s| s.cursor))
            .unwrap_or(0)
    }

    pub fn get_compaction_hold(&self, session_id: &str) -> Option<CompactionHold> {
        self.compaction_holds
            .lock()
            .ok()
            .and_then(|map| map.get(session_id).copied())
    }

    pub fn set_compaction_hold(&self, session_id: &str, hold: Option<CompactionHold>) {
        if let Ok(mut map) = self.compaction_holds.lock() {
            match hold {
                Some(value) => {
                    map.insert(session_id.to_string(), value);
                }
                None => {
                    map.remove(session_id);
                }
            }
        }
    }

    pub fn begin_oauth_connect(&self, provider_id: &str) -> CancellationToken {
        let token = CancellationToken::new();
        if let Ok(mut map) = self.oauth_cancels.lock() {
            if let Some(prev) = map.insert(provider_id.to_string(), token.clone()) {
                prev.cancel();
            }
        }
        token
    }

    pub fn finish_oauth_connect(&self, provider_id: &str, token: &CancellationToken) {
        if token.is_cancelled() {
            return;
        }
        if let Ok(mut map) = self.oauth_cancels.lock() {
            map.remove(provider_id);
        }
    }

    pub fn cancel_oauth_connect(&self, provider_id: &str) {
        if let Ok(mut map) = self.oauth_cancels.lock() {
            if let Some(token) = map.remove(provider_id) {
                token.cancel();
            }
        }
    }

    pub fn store_grok_endpoints(&self, device_code: String, endpoints: GrokOidcEndpoints) {
        if let Ok(mut map) = self.grok_pending_endpoints.lock() {
            map.insert(device_code, endpoints);
        }
    }

    pub fn take_grok_endpoints(&self, device_code: &str) -> Option<GrokOidcEndpoints> {
        self.grok_pending_endpoints
            .lock()
            .ok()
            .and_then(|mut map| map.remove(device_code))
    }
}

fn use_memory_secrets_from_env() -> bool {
    let has_data_dir = std::env::var_os(SERI_DATA_DIR_ENV)
        .map(|raw| match raw.to_str() {
            Some(s) => !s.trim().is_empty(),
            None => !raw.is_empty(),
        })
        .unwrap_or(false);
    if !has_data_dir {
        return false;
    }
    std::env::var(SERI_TEST_MEMORY_SECRETS_ENV)
        .map(|v| {
            let trimmed = v.trim();
            trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false)
}

pub fn resolve_data_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    if let Some(raw) = std::env::var_os(SERI_DATA_DIR_ENV) {
        if let Some(trimmed) = raw.to_str().map(str::trim) {
            if !trimmed.is_empty() {
                return Ok(PathBuf::from(trimmed));
            }
        } else if !raw.is_empty() {
            return Ok(PathBuf::from(raw));
        }
    }

    app.path()
        .app_data_dir()
        .map_err(|err| format!("failed to resolve app data dir: {err}"))
}

pub fn artifact_url(session_id: &str, sha256: &str) -> String {
    #[cfg(target_os = "windows")]
    {
        format!("http://seri-artifact.localhost/{session_id}/{sha256}")
    }
    #[cfg(not(target_os = "windows"))]
    {
        format!("seri-artifact://localhost/{session_id}/{sha256}")
    }
}

pub fn parse_artifact_uri(uri: &str) -> Option<(&str, &str)> {
    let without_fragment = uri.split('#').next()?;
    let without_query = without_fragment.split('?').next()?;

    let remainder = without_query
        .strip_prefix("seri-artifact://")
        .map(|rest| rest.strip_prefix("localhost/").unwrap_or(rest))
        .or_else(|| without_query.strip_prefix("http://seri-artifact.localhost/"))
        .or_else(|| without_query.strip_prefix("https://seri-artifact.localhost/"))?;

    let mut parts = remainder.split('/');
    let session_id = parts.next()?;
    let sha256 = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    if !is_safe_uri_segment(session_id) || !is_safe_uri_segment(sha256) {
        return None;
    }

    Some((session_id, sha256))
}

fn is_safe_uri_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains('%')
        && !segment.contains('\\')
        && !segment.bytes().any(|b| b.is_ascii_whitespace())
}

fn is_active_artifact_mime(mime: &str) -> bool {
    let lower = mime.trim().to_ascii_lowercase();
    lower.contains("svg")
        || lower.contains("html")
        || lower.contains("javascript")
        || lower.contains("ecmascript")
        || lower.contains("xml")
}

pub fn handle_artifact_request(state: &AppState, uri: &str) -> Response<Vec<u8>> {
    let Some((session_id, sha256)) = parse_artifact_uri(uri) else {
        return text_response(StatusCode::BAD_REQUEST, "invalid artifact URI");
    };

    match state.artifacts.read_artifact(&state.db, session_id, sha256) {
        Ok((mime, bytes)) => {
            let mut builder = Response::builder()
                .status(StatusCode::OK)
                .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
                .header("content-security-policy", "sandbox")
                .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable");
            if is_active_artifact_mime(&mime) {
                builder = builder
                    .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                    .header(header::CONTENT_DISPOSITION, "attachment");
            } else {
                builder = builder.header(header::CONTENT_TYPE, mime);
            }
            builder.body(bytes).unwrap_or_else(|_| {
                text_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "failed to build artifact response",
                )
            })
        }
        Err(StorageError::InvalidArtifactPath(_)) => {
            text_response(StatusCode::BAD_REQUEST, "invalid artifact path")
        }
        Err(StorageError::NotFound(_)) => {
            text_response(StatusCode::NOT_FOUND, "artifact not found")
        }
        Err(_) => text_response(StatusCode::INTERNAL_SERVER_ERROR, "failed to read artifact"),
    }
}

pub fn artifact_error_response(status: StatusCode, body: &str) -> Response<Vec<u8>> {
    text_response(status, body)
}

fn text_response(status: StatusCode, body: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(body.as_bytes().to_vec())
        .expect("static text response builds")
}

#[cfg(test)]
mod tests {
    use super::*;
    use seri_storage::models::{CreateSessionInput, GENERAL_PROJECT_ID};
    use tempfile::tempdir;

    #[test]
    fn parse_artifact_uri_handles_unix_windows_and_rejects_malformed_uris() {
        let sha = "a".repeat(64);

        let unix = format!("seri-artifact://session-1/{sha}");
        assert_eq!(parse_artifact_uri(&unix), Some(("session-1", sha.as_str())));

        let win_custom = format!("seri-artifact://localhost/session-1/{sha}");
        assert_eq!(
            parse_artifact_uri(&win_custom),
            Some(("session-1", sha.as_str()))
        );

        let win_http = format!("http://seri-artifact.localhost/session-1/{sha}?v=1#top");
        assert_eq!(
            parse_artifact_uri(&win_http),
            Some(("session-1", sha.as_str()))
        );

        let win_https = format!("https://seri-artifact.localhost/session-1/{sha}");
        assert_eq!(
            parse_artifact_uri(&win_https),
            Some(("session-1", sha.as_str()))
        );

        let invalid_uris = [
            "http://example.com/session-1/abcd",
            "seri-artifact://only-one-segment",
            "seri-artifact://localhost/only-one-segment",
            "seri-artifact://session-1/sha/extra",
            "seri-artifact://../etc/passwd",
            "seri-artifact://localhost/../etc/passwd",
            "seri-artifact://session-1/%2e%2e",
            "seri-artifact://session-1/abc\\def",
            "seri-artifact:///",
            "",
        ];

        for invalid in invalid_uris {
            assert_eq!(
                parse_artifact_uri(invalid),
                None,
                "expected None for '{invalid}'"
            );
        }
    }

    #[test]
    fn handle_artifact_request_serves_200_400_and_404_appropriately() {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Protocol test".to_string()),
            })
            .unwrap();

        let payload = b"hello binary artifact";
        let record = state
            .artifacts
            .store_bytes(&state.db, &session.id, "image/png", payload)
            .unwrap();

        let unix_resp = handle_artifact_request(
            &state,
            &format!("seri-artifact://{}/{}", session.id, record.sha256),
        );
        assert_eq!(unix_resp.status(), StatusCode::OK);
        assert_eq!(
            unix_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "image/png"
        );
        assert_eq!(
            unix_resp
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        assert_eq!(
            unix_resp.headers().get("content-security-policy").unwrap(),
            "sandbox"
        );
        assert_eq!(unix_resp.body(), payload);

        let svg_record = state
            .artifacts
            .store_bytes(
                &state.db,
                &session.id,
                "image/svg+xml",
                b"<svg onload=alert(1)/>",
            )
            .unwrap();
        let svg_resp = handle_artifact_request(
            &state,
            &format!("seri-artifact://{}/{}", session.id, svg_record.sha256),
        );
        assert_eq!(svg_resp.status(), StatusCode::OK);
        assert_eq!(
            svg_resp.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/plain; charset=utf-8"
        );
        assert_eq!(
            svg_resp.headers().get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment"
        );
        assert_eq!(
            svg_resp.headers().get("content-security-policy").unwrap(),
            "sandbox"
        );

        let win_resp = handle_artifact_request(
            &state,
            &format!("seri-artifact://localhost/{}/{}", session.id, record.sha256),
        );
        assert_eq!(win_resp.status(), StatusCode::OK);
        assert_eq!(win_resp.body(), payload);

        let bad_resp = handle_artifact_request(&state, "seri-artifact://localhost/../etc/passwd");
        assert_eq!(bad_resp.status(), StatusCode::BAD_REQUEST);

        let bad_sha_resp =
            handle_artifact_request(&state, &format!("seri-artifact://{}/not-a-sha", session.id));
        assert_eq!(bad_sha_resp.status(), StatusCode::BAD_REQUEST);

        let missing_resp = handle_artifact_request(
            &state,
            &format!("seri-artifact://{}/{}", session.id, "0".repeat(64)),
        );
        assert_eq!(missing_resp.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn oauth_cancel_lifecycle_cancels_previous_and_preserves_newer_token() {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();

        let first = state.begin_oauth_connect("xai");
        let second = state.begin_oauth_connect("xai");
        assert!(first.is_cancelled());
        assert!(!second.is_cancelled());

        state.finish_oauth_connect("xai", &first);
        state.cancel_oauth_connect("xai");
        assert!(second.is_cancelled());
    }

    #[test]
    fn artifact_url_roundtrips_through_parse_artifact_uri() {
        let sha = "e".repeat(64);
        let url = artifact_url("session-42", &sha);
        assert_eq!(parse_artifact_uri(&url), Some(("session-42", sha.as_str())));
    }

    #[test]
    fn validate_open_path_in_os_enforces_workspace_boundary_and_blocks_executables() {
        let data_dir = tempdir().unwrap();
        let project_dir = tempdir().unwrap();
        let outside_dir = tempdir().unwrap();

        let state = AppState::init_with_secrets(
            data_dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        state
            .db
            .create_project(seri_storage::models::CreateProjectInput {
                name: "Allowed".to_string(),
                roots: vec![project_dir.path().to_string_lossy().to_string()],
            })
            .unwrap();

        let good = project_dir.path().join("readme.md");
        let bad_ext = project_dir.path().join("run.ps1");
        let outside = outside_dir.path().join("note.txt");
        std::fs::write(&good, "# hi").unwrap();
        std::fs::write(&bad_ext, "Write-Host hi").unwrap();
        std::fs::write(&outside, "secret").unwrap();

        assert!(crate::commands::validate_open_path_in_os(&state, &good.to_string_lossy()).is_ok());
        assert!(
            crate::commands::validate_open_path_in_os(&state, &bad_ext.to_string_lossy())
                .unwrap_err()
                .contains("executable")
        );
        assert!(
            crate::commands::validate_open_path_in_os(&state, &outside.to_string_lossy())
                .unwrap_err()
                .contains("outside authorized")
        );

        let png_bytes = [
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
        ];
        let outside_png = outside_dir.path().join("blurred.png");
        let fake_png = outside_dir.path().join("spoofed.png");
        std::fs::write(&outside_png, png_bytes).unwrap();
        std::fs::write(&fake_png, b"not actually a png secret").unwrap();

        assert!(
            crate::commands::validate_open_path_in_os(&state, &outside_png.to_string_lossy())
                .is_ok()
        );
        assert!(
            crate::commands::validate_open_path_in_os(&state, &fake_png.to_string_lossy()).is_err()
        );

        let preview = crate::commands::read_workspace_file_preview_impl(
            &state,
            None,
            &outside_png.to_string_lossy(),
        )
        .expect("verified PNG in temp media dir should preview");
        assert_eq!(preview.image_mime.as_deref(), Some("image/png"));
        assert!(preview
            .image_data_url
            .as_deref()
            .is_some_and(|u| u.starts_with("data:image/png;base64,")));

        assert!(crate::commands::read_workspace_file_preview_impl(
            &state,
            None,
            &fake_png.to_string_lossy()
        )
        .is_err());

        let (dl_name, dl_bytes) = crate::commands::resolve_downloadable_file_bytes(
            &state,
            None,
            &outside_png.to_string_lossy(),
            None,
            &[],
        )
        .expect("verified PNG should be exportable");
        assert_eq!(dl_name, "blurred.png");
        assert_eq!(dl_bytes, png_bytes);
    }
}
