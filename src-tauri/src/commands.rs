use std::collections::{BTreeMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use seri_core::{InterruptResponse, QueuedMessage, SendEarlyResult, TrajectoryConfig, TurnEvent};
use seri_extensions::{
    ArchivistConfig, HooksTrustStatusView, McpToolDescriptor, PluginSummary, PolicyEvolvePreview,
    PolicyEvolveProgress, PolicyEvolveReport, ReviewProposalView,
};
use seri_providers::{
    apply_codex_catalog_overlay, apply_discoveries_to_catalog, apply_grok_catalog_overlay,
    enrich_catalog_models, fetch_codex_catalog_models_for_slot, fetch_grok_catalog_models_for_slot,
    refresh_models_dev_catalog, start_grok_device_flow as start_grok_device_flow_oidc,
    CatalogModel, CatalogService, CodexOAuthConfig, DeviceFlowChallenge, GrokOAuthConfig,
    KeyValidationResult, LocalEndpointDiscovery, LocalHealthStatus, ModelTier, ProviderKind,
    SubscriptionStatus, CODEX_PROVIDER_ID, GROK_PROVIDER_ID,
};
use seri_storage::models::{
    CheckpointRecord, CreateLocalEndpointInput, CreateProjectInput, CreateScheduleInput,
    CreateSessionInput, CredentialAccountRecord, LocalEndpointRecord, LocalModelOverrideRecord,
    LocalPreset, MailboxMessageStatus, MessageSearchHit, PlanRecord, PlanStatus, Project,
    RestoreOutcome, RestorePlan, ScheduleRecord, ScheduleRunRecord, ScheduleRunStatus,
    SessionMailRecord, SessionSummary, TrajectoryStats, UpdateLocalEndpointInput,
    UpdateProjectInput, UpdateScheduleInput, UpsertLocalModelOverrideInput,
};
use seri_storage::secrets::SecretKey;
use seri_terminal::{ShellProfile, TerminalMeta, TerminalSize, TerminalStreamEvent};
use seri_tools::{
    BackgroundProcessLogsView, BackgroundProcessSummary, BrowserConfig, BrowserRuntimeStatus,
    LspConfig, LspStatusOverview, PermissionMode, PermissionPolicy, TerminalToolConfig,
    WorktreeApplyOutcome, WorktreeStatusView,
};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::acp::{AcpLoginOutcome, AcpRuntimeManager, AcpRuntimeStatus};
use crate::automation::{
    approve_hooks_dir_impl, cancel_schedule_run_impl, create_schedule_impl, delete_schedule_impl,
    list_project_hooks_impl, list_schedule_runs_impl, list_schedules_impl, pause_schedule_impl,
    promote_automation_session_impl, resume_schedule_impl, revoke_hooks_dir_impl,
    run_schedule_now_impl, run_schedule_preview_impl, update_schedule_impl,
};
use crate::automation_catalog::{
    draft_automation_from_prompt_async, list_automation_capabilities_impl,
    AutomationCapabilitiesCatalog, AutomationDraft, AutomationPreviewResult,
};
use crate::chat::{
    apply_session_worktree_impl, attach_session_image_impl, cancel_turn_impl,
    cleanup_session_worktree_best_effort, compact_session_impl, create_agent_session_impl,
    discard_session_worktree_impl, enqueue_chat_message_impl, export_session_markdown_impl,
    fork_session_impl, generate_session_title_impl, get_session_worktree_status_impl,
    list_checkpoints_impl, list_queued_messages_impl, list_session_mail_activity_impl,
    list_session_mail_impl, load_session_transcript_impl, pop_next_queued_message_impl,
    preview_restore_checkpoint_with_store, prune_orphan_worktrees_impl, remove_queued_message_impl,
    resolve_interrupt_impl, restore_checkpoint_with_store, send_chat_message_impl,
    send_queued_message_early_impl, send_session_mail_impl, undo_last_checkpoint_with_store,
    undo_to_message_with_store, update_queued_message_impl, update_session_agent_config_impl,
    update_session_title_impl, AttachedImageView, CompactionOutcomeView, CreateAgentSessionRequest,
    EnqueueChatMessageInput, GenerateSessionTitleInput, SendChatInput, SendSessionMailRequest,
    SendSessionMailResponse, SessionTranscriptView, UndoToMessageOutcome,
    UpdateSessionAgentConfigRequest,
};
use crate::credentials::{
    add_api_key_account_impl, complete_grok_device_flow_account_impl,
    connect_codex_pkce_account_with, delete_credential_account_impl,
    import_codex_cli_auth_account_impl, list_credential_accounts_impl, list_provider_statuses_impl,
    list_subscriptions_overview_impl, rename_credential_account_impl,
    resolve_subscription_account_with, set_default_credential_account_impl,
    test_api_key_account_impl, AddApiKeyAccountResult, CredentialAccountsOverview,
    SubscriptionAccountView,
};
use crate::desktop::{
    check_for_updates_impl, finish_startup_impl, get_desktop_preferences_impl,
    install_available_update_impl, normalize_desktop_preferences, notify_automation_event,
    notify_if_unfocused, relaunch_app_impl, sync_autostart, sync_quick_launcher_shortcut,
    sync_system_tray, update_desktop_preferences_impl, DesktopPreferences, UpdateCheckResult,
    UpdateInstallResult,
};
use crate::diagnostics::{
    clear_trajectories_impl, export_trajectories_jsonl_impl, get_trajectory_config_impl,
    get_trajectory_stats_impl, run_diagnostics_impl, run_secret_scrub_impl, run_storage_gc_impl,
    set_trajectory_config_impl, DiagnosticsReport, SecretScrubReport, StorageGcReport,
};
use crate::extensions::{
    approve_mcp_stdio_server_impl, approve_review_proposal_impl, consolidate_memory_impl,
    decide_plan_impl, delete_user_mcp_server_impl, get_archivist_config_impl,
    get_memory_contents_impl, get_policy_overview_impl, install_plugin_from_folder_impl,
    install_plugin_from_github_impl, list_active_skills_impl, list_mcp_servers_impl,
    list_memory_auto_writes_impl, list_pending_reviews_impl, list_plugins_impl,
    list_session_plans_impl, preview_policy_evolve_impl, refresh_mcp_server_tools_impl,
    reject_review_proposal_impl, rollback_policy_version_impl, run_policy_evolve_impl,
    save_memory_content_impl, save_policy_content_impl, save_user_mcp_server_impl,
    search_mcp_registry_impl, set_plugin_enabled_impl, set_user_mcp_server_enabled_impl,
    undo_memory_auto_write_impl, uninstall_plugin_impl, update_archivist_config_impl,
    McpRegistryServerEntry, McpServerStatusView, MemoryAutoWriteRecord, MemoryConsolidateOutcome,
    MemoryContentsView, PolicyOverviewView, RunPolicyEvolveInput, SaveUserMcpServerInput,
    SkillSummaryView,
};
use crate::permissions::{
    delete_project_policy_override, delete_session_permission_mode, get_permission_policy_impl,
    get_session_permission_mode_impl, reset_project_permission_policy_impl,
    set_session_permission_mode_impl, update_permission_policy_impl,
};
use crate::recovery::{
    dismiss_recovery_task_impl, get_recovery_state_impl, resume_recovery_task_impl,
    RecoveryStateSnapshot,
};
use crate::settings::{
    get_subagent_role_routes_impl, get_web_search_config_impl, save_subagent_role_routes_impl,
    save_web_search_config_impl, SaveSubagentRoleRoutesInput, SaveWebSearchConfigInput,
    SubagentRoleRoutesView, WebSearchConfigView,
};
use crate::state::{
    AppState, BrowserStateChangedPayload, BROWSER_CONFIG_SETTING_KEY,
    BROWSER_SCREENCAST_FRAME_EVENT, BROWSER_STATE_CHANGED_EVENT, LSP_CONFIG_SETTING_KEY,
};

const GROK_OAUTH_CONFIG_SETTING_KEY: &str = "oauth.xai.config";
const CODEX_OAUTH_CONFIG_SETTING_KEY: &str = "oauth.openai.config";
pub(crate) const GROK_SUB_CATALOG_CACHE_KEY: &str = "catalog.xai.subscription_models";
pub(crate) const CODEX_SUB_CATALOG_CACHE_KEY: &str = "catalog.openai.subscription_models";
pub(crate) const LOCAL_CATALOG_CACHE_KEY: &str = "catalog.local.models";
pub(crate) const CATALOG_UPDATED_EVENT: &str = "seri:catalog-updated";
const MODEL_VISIBILITY_SETTING_KEY: &str = "catalog.model_visibility";
const SUBSCRIPTION_CATALOG_FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub platform: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatusView {
    pub id: String,
    pub display_name: String,
    pub kind: ProviderKind,
    pub default_base_url: String,
    pub configured: bool,
    pub masked_key: Option<String>,
    pub supports_subscription: bool,
    pub shadowed_by_subscription: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionsOverview {
    pub grok: SubscriptionStatus,
    pub codex: SubscriptionStatus,
    pub grok_config: GrokOAuthConfig,
    pub codex_config: CodexOAuthConfig,
}

async fn run_blocking<T, F>(state: &State<'_, AppState>, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(AppState) -> Result<T, String> + Send + 'static,
{
    let app_state = state.inner().clone();
    tokio::task::spawn_blocking(move || f(app_state))
        .await
        .map_err(|err| format!("Background task failed: {err}"))?
}

#[tauri::command]
#[specta::specta]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "Seri".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
    }
}

#[tauri::command]
#[specta::specta]
pub async fn list_projects(
    state: State<'_, AppState>,
    include_archived: bool,
) -> Result<Vec<Project>, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .list_projects(include_archived)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn create_project(
    state: State<'_, AppState>,
    input: CreateProjectInput,
) -> Result<Project, String> {
    run_blocking(&state, move |state| {
        let project = state
            .db
            .create_project(input)
            .map_err(|err| err.to_string())?;
        if let Ok(Some(dev_id)) = state.db.get_sync_device_id() {
            let _ = state
                .db
                .set_device_project_roots(&project.id, &dev_id, &project.roots);
        }
        Ok(project)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_project(
    state: State<'_, AppState>,
    id: String,
    input: UpdateProjectInput,
) -> Result<Project, String> {
    run_blocking(&state, move |state| {
        let roots_changed = input.roots.is_some();
        let project = state
            .db
            .update_project(&id, input)
            .map_err(|err| err.to_string())?;
        if roots_changed {
            if let Ok(Some(dev_id)) = state.db.get_sync_device_id() {
                let _ = state
                    .db
                    .set_device_project_roots(&project.id, &dev_id, &project.roots);
            }
        }
        Ok(project)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_project(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.terminals.close_for_project(&id).await;
    let deleted_sessions = run_blocking(&state, move |state| {
        if let Ok(project_sessions) = state.db.list_sessions(&id) {
            for session in project_sessions {
                cleanup_session_worktree_best_effort(&state, &session.id);
            }
        }
        let deleted = state
            .db
            .delete_project(&id)
            .map_err(|err| err.to_string())?;
        let _ = delete_project_policy_override(&state.db, &id);
        Ok(deleted)
    })
    .await?;

    for session_id in &deleted_sessions {
        state.turns.cancel_session(session_id);
        state.interrupts.cancel_session(session_id).await;
        state.set_compaction_hold(session_id, None);
    }

    if !deleted_sessions.is_empty() {
        run_blocking(&state, move |state| {
            for session_id in deleted_sessions {
                state
                    .artifacts
                    .delete_session_artifacts(&session_id)
                    .map_err(|err| err.to_string())?;
            }
            Ok(())
        })
        .await?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn list_sessions(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<SessionSummary>, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .list_sessions(&project_id)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn create_session(
    state: State<'_, AppState>,
    input: CreateSessionInput,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .create_session(input)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn create_agent_session(
    state: State<'_, AppState>,
    input: CreateAgentSessionRequest,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        create_agent_session_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn send_session_mail(
    state: State<'_, AppState>,
    input: SendSessionMailRequest,
) -> Result<SendSessionMailResponse, String> {
    run_blocking(&state, move |state| send_session_mail_impl(&state, input)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_session_mail(
    state: State<'_, AppState>,
    session_id: String,
    status: Option<MailboxMessageStatus>,
    limit: Option<u32>,
) -> Result<Vec<SessionMailRecord>, String> {
    run_blocking(&state, move |state| {
        list_session_mail_impl(&state, &session_id, status, limit)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_session_mail_activity(
    state: State<'_, AppState>,
    session_id: String,
    limit: Option<u32>,
) -> Result<Vec<SessionMailRecord>, String> {
    run_blocking(&state, move |state| {
        list_session_mail_activity_impl(&state, &session_id, limit)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_session_agent_config(
    state: State<'_, AppState>,
    input: UpdateSessionAgentConfigRequest,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        update_session_agent_config_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_session_worktree_status(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<WorktreeStatusView, String> {
    run_blocking(&state, move |state| {
        get_session_worktree_status_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn apply_session_worktree(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<WorktreeApplyOutcome, String> {
    run_blocking(&state, move |state| {
        apply_session_worktree_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn discard_session_worktree(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        discard_session_worktree_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn prune_orphan_worktrees(state: State<'_, AppState>) -> Result<u32, String> {
    run_blocking(&state, move |state| prune_orphan_worktrees_impl(&state)).await
}

pub(crate) async fn delete_session_impl(state: &AppState, id: &str) -> Result<(), String> {
    let target_id = id.trim().to_string();
    let child_ids = {
        let app_state = state.clone();
        let tid = target_id.clone();
        tokio::task::spawn_blocking(move || {
            app_state
                .db
                .list_all_child_integration_thread_ids(&tid)
                .map_err(|err| err.to_string())
        })
        .await
        .map_err(|err| format!("Background task failed: {err}"))??
    };

    let mut sessions_to_delete = child_ids;
    sessions_to_delete.push(target_id);

    for sid in &sessions_to_delete {
        state.turns.cancel_session(sid);
        state.message_queue.clear_session(sid);
        state.interrupts.cancel_session(sid).await;
        state.set_compaction_hold(sid, None);
        state.stop_browser_screencast_task(sid).await;
        state.browser.close_session(sid).await;
        state.terminals.close_for_session(sid).await;
    }

    let app_state = state.clone();
    tokio::task::spawn_blocking(move || {
        for sid in &sessions_to_delete {
            cleanup_session_worktree_best_effort(&app_state, sid);
            delete_session_permission_mode(&app_state.db, sid);
            let _ = app_state.db.delete_schedules_for_target_session(sid);
            if app_state
                .db
                .delete_session(sid)
                .map_err(|err| err.to_string())?
            {
                app_state
                    .artifacts
                    .delete_session_artifacts(sid)
                    .map_err(|err| err.to_string())?;
            }
        }
        Ok(())
    })
    .await
    .map_err(|err| format!("Background task failed: {err}"))?
}

#[tauri::command]
#[specta::specta]
pub async fn delete_session(state: State<'_, AppState>, id: String) -> Result<(), String> {
    delete_session_impl(&state, &id).await
}

#[tauri::command]
#[specta::specta]
pub async fn load_session_transcript(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionTranscriptView, String> {
    run_blocking(&state, move |state| {
        load_session_transcript_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn send_chat_message(
    app: AppHandle,
    state: State<'_, AppState>,
    input: SendChatInput,
    on_event: Channel<TurnEvent>,
) -> Result<SessionTranscriptView, String> {
    let app_for_events = app.clone();
    let result = send_chat_message_impl(&state, input, move |event| {
        if matches!(event, TurnEvent::InterruptRequested { .. }) {
            let app_state = app_for_events.state::<AppState>();
            notify_if_unfocused(
                &app_for_events,
                &app_state,
                "Seri needs your approval",
                "An agent action is awaiting your decision.",
            );
        }
        let _ = on_event.send(event);
    })
    .await;

    if let Ok(ref transcript) = result {
        notify_if_unfocused(
            &app,
            &state,
            "Seri finished",
            &format!("Completed response in \"{}\".", transcript.session.title),
        );
    }

    result
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_turn(state: State<'_, AppState>, session_id: String) -> Result<bool, String> {
    Ok(cancel_turn_impl(&state, &session_id).await)
}

#[tauri::command]
#[specta::specta]
pub async fn list_queued_messages(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<QueuedMessage>, String> {
    Ok(list_queued_messages_impl(&state, &session_id))
}

#[tauri::command]
#[specta::specta]
pub async fn enqueue_chat_message(
    state: State<'_, AppState>,
    input: EnqueueChatMessageInput,
) -> Result<QueuedMessage, String> {
    run_blocking(&state, move |state| {
        enqueue_chat_message_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_queued_message(
    state: State<'_, AppState>,
    session_id: String,
    message_id: String,
    text: String,
) -> Result<QueuedMessage, String> {
    run_blocking(&state, move |state| {
        update_queued_message_impl(&state, &session_id, &message_id, &text)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_queued_message(
    state: State<'_, AppState>,
    session_id: String,
    message_id: String,
) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        remove_queued_message_impl(&state, &session_id, &message_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn pop_next_queued_message(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<QueuedMessage>, String> {
    run_blocking(&state, move |state| {
        Ok(pop_next_queued_message_impl(&state, &session_id))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn send_queued_message_early(
    state: State<'_, AppState>,
    session_id: String,
    message_id: String,
) -> Result<SendEarlyResult, String> {
    send_queued_message_early_impl(&state, &session_id, &message_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn compact_session(
    state: State<'_, AppState>,
    session_id: String,
    instructions: Option<String>,
) -> Result<CompactionOutcomeView, String> {
    compact_session_impl(&state, &session_id, instructions).await
}

#[tauri::command]
#[specta::specta]
pub async fn fork_session(
    state: State<'_, AppState>,
    session_id: String,
    up_to_seq: u32,
    new_title: Option<String>,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        fork_session_impl(&state, &session_id, up_to_seq, new_title)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_session_title(
    state: State<'_, AppState>,
    session_id: String,
    title: String,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        update_session_title_impl(&state, &session_id, title)
    })
    .await
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionRouteInput {
    pub session_id: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model_id: Option<String>,
    #[serde(default)]
    pub credential_kind: Option<seri_providers::CredentialKind>,
    #[serde(default)]
    pub credential_id: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<seri_providers::ReasoningEffort>,
    #[serde(default)]
    pub inherit_from_parent: bool,
}

#[tauri::command]
#[specta::specta]
pub async fn update_session_route(
    state: State<'_, AppState>,
    input: UpdateSessionRouteInput,
) -> Result<seri_storage::models::UpdateSessionRouteResult, String> {
    run_blocking(&state, move |state| {
        let credential_kind = input
            .credential_kind
            .map(crate::chat::credential_kind_to_str);
        let reasoning_effort = input
            .reasoning_effort
            .map(crate::chat::routing::reasoning_effort_to_str);
        state
            .db
            .set_session_route_and_cascade(
                &input.session_id,
                input.provider_id.as_deref(),
                input.model_id.as_deref(),
                credential_kind,
                input.credential_id.as_deref(),
                reasoning_effort,
                input.inherit_from_parent,
            )
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_session_metadata(
    state: State<'_, AppState>,
    session_id: String,
    input: seri_storage::models::UpdateSessionMetadataInput,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .update_session_metadata(&session_id, input)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn mark_session_read(
    state: State<'_, AppState>,
    session_id: String,
    include_children: bool,
) -> Result<seri_storage::models::MarkReadOutcome, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .mark_session_read(&session_id, include_children)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn mark_project_read(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<seri_storage::models::MarkReadOutcome, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .mark_project_read(&project_id)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn mark_all_sessions_read(
    state: State<'_, AppState>,
) -> Result<seri_storage::models::MarkReadOutcome, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .mark_all_sessions_read()
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn reorder_sessions(
    state: State<'_, AppState>,
    project_id: String,
    ordered_session_ids: Vec<String>,
) -> Result<Vec<SessionSummary>, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .reorder_sessions(&project_id, &ordered_session_ids)
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn generate_session_title(
    state: State<'_, AppState>,
    input: GenerateSessionTitleInput,
) -> Result<SessionSummary, String> {
    generate_session_title_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn attach_session_image(
    state: State<'_, AppState>,
    session_id: String,
    bytes_base64: String,
) -> Result<AttachedImageView, String> {
    run_blocking(&state, move |state| {
        attach_session_image_impl(&state, &session_id, bytes_base64)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn export_session_markdown(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<String, String> {
    run_blocking(&state, move |state| {
        export_session_markdown_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn search_messages(
    state: State<'_, AppState>,
    project_id: Option<String>,
    query: String,
    limit: Option<u32>,
) -> Result<Vec<MessageSearchHit>, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .search_messages(project_id.as_deref(), &query, limit.unwrap_or(0))
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_provider_statuses(
    state: State<'_, AppState>,
) -> Result<Vec<ProviderStatusView>, String> {
    run_blocking(&state, move |state| list_provider_statuses_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_subscriptions_overview(
    state: State<'_, AppState>,
) -> Result<SubscriptionsOverview, String> {
    run_blocking(&state, move |state| {
        list_subscriptions_overview_impl(&state)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_grok_oauth_config(
    state: State<'_, AppState>,
    config: GrokOAuthConfig,
) -> Result<GrokOAuthConfig, String> {
    run_blocking(&state, move |state| {
        update_grok_oauth_config_impl(&state, config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_codex_oauth_config(
    state: State<'_, AppState>,
    config: CodexOAuthConfig,
) -> Result<CodexOAuthConfig, String> {
    run_blocking(&state, move |state| {
        update_codex_oauth_config_impl(&state, config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn start_grok_device_flow(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<DeviceFlowChallenge, String> {
    let config = load_grok_oauth_config(&state)?;
    let cancel = state.begin_oauth_connect(GROK_PROVIDER_ID);
    let result = start_grok_device_flow_oidc(state.oauth.http_client(), &config, &cancel).await;
    state.finish_oauth_connect(GROK_PROVIDER_ID, &cancel);

    let (challenge, endpoints) = result.map_err(|err| err.to_string())?;
    state.store_grok_endpoints(challenge.device_code.clone(), endpoints);
    try_open_browser_url(&app, &challenge.verification_uri_complete);
    Ok(challenge)
}

#[tauri::command]
#[specta::specta]
pub fn cancel_subscription_connect(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<(), String> {
    state.cancel_oauth_connect(provider_id.trim());
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn list_credential_accounts(
    state: State<'_, AppState>,
) -> Result<CredentialAccountsOverview, String> {
    run_blocking(&state, move |state| list_credential_accounts_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn add_api_key_account(
    state: State<'_, AppState>,
    provider_id: String,
    label: Option<String>,
    api_key: String,
    skip_validation: bool,
) -> Result<AddApiKeyAccountResult, String> {
    add_api_key_account_impl(
        &state,
        &provider_id,
        label.as_deref(),
        &api_key,
        skip_validation,
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn test_api_key_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<KeyValidationResult, String> {
    test_api_key_account_impl(&state, &account_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn rename_credential_account(
    state: State<'_, AppState>,
    account_id: String,
    label: String,
) -> Result<CredentialAccountRecord, String> {
    run_blocking(&state, move |state| {
        rename_credential_account_impl(&state, &account_id, &label)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn set_default_credential_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<CredentialAccountsOverview, String> {
    run_blocking(&state, move |state| {
        set_default_credential_account_impl(&state, &account_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_credential_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<CredentialAccountsOverview, String> {
    run_blocking(&state, move |state| {
        let res = delete_credential_account_impl(&state, &account_id);
        if res.is_ok() {
            state.catalog_cache.invalidate();
        }
        res
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn complete_grok_device_flow_account(
    state: State<'_, AppState>,
    device_code: String,
    interval_secs: u32,
    expires_in_secs: u32,
    label: Option<String>,
    existing_account_id: Option<String>,
) -> Result<SubscriptionAccountView, String> {
    let res = complete_grok_device_flow_account_impl(
        &state,
        &device_code,
        interval_secs,
        expires_in_secs,
        label.as_deref(),
        existing_account_id.as_deref(),
    )
    .await;
    if res.is_ok() {
        state.catalog_cache.invalidate();
    }
    res
}

#[tauri::command]
#[specta::specta]
pub async fn connect_codex_subscription_account(
    app: AppHandle,
    state: State<'_, AppState>,
    label: Option<String>,
    existing_account_id: Option<String>,
) -> Result<SubscriptionAccountView, String> {
    let res = connect_codex_pkce_account_with(
        &state,
        label.as_deref(),
        existing_account_id.as_deref(),
        |url| try_open_browser_url(&app, url),
    )
    .await;
    if res.is_ok() {
        state.catalog_cache.invalidate();
    }
    res
}

#[tauri::command]
#[specta::specta]
pub async fn import_external_codex_auth_account(
    state: State<'_, AppState>,
    label: Option<String>,
) -> Result<SubscriptionAccountView, String> {
    run_blocking(&state, move |state| {
        let res = import_codex_cli_auth_account_impl(&state, label.as_deref(), None);
        if res.is_ok() {
            state.catalog_cache.invalidate();
        }
        res
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_local_endpoints(
    state: State<'_, AppState>,
) -> Result<Vec<LocalEndpointRecord>, String> {
    run_blocking(&state, move |state| {
        state
            .db
            .list_local_endpoints()
            .map_err(|err| err.to_string())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn create_local_endpoint(
    state: State<'_, AppState>,
    input: CreateLocalEndpointInput,
) -> Result<LocalEndpointRecord, String> {
    run_blocking(&state, move |state| {
        let rec = state
            .db
            .create_local_endpoint(input)
            .map_err(|err| err.to_string())?;
        state.catalog_cache.invalidate();
        Ok(rec)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_local_endpoint(
    state: State<'_, AppState>,
    id: String,
    input: UpdateLocalEndpointInput,
) -> Result<LocalEndpointRecord, String> {
    run_blocking(&state, move |state| {
        let rec = state
            .db
            .update_local_endpoint(&id, input)
            .map_err(|err| err.to_string())?;
        state.catalog_cache.invalidate();
        Ok(rec)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_local_endpoint(state: State<'_, AppState>, id: String) -> Result<(), String> {
    run_blocking(&state, move |state| delete_local_endpoint_impl(&state, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn discover_local_endpoints(
    state: State<'_, AppState>,
) -> Result<Vec<LocalEndpointDiscovery>, String> {
    let discoveries = state
        .local_runtime
        .discover_all(&state.db, Some(state.secrets.as_ref()))
        .await
        .map_err(|err| err.to_string())?;
    let local_models = local_models_from_discoveries(&discoveries);
    save_cached_local_models(&state.db, &local_models);
    state.catalog_cache.invalidate();
    Ok(discoveries)
}

#[tauri::command]
#[specta::specta]
pub async fn upsert_local_model_override(
    state: State<'_, AppState>,
    input: UpsertLocalModelOverrideInput,
) -> Result<LocalModelOverrideRecord, String> {
    run_blocking(&state, move |state| {
        let rec = state
            .db
            .upsert_local_model_override(input)
            .map_err(|err| err.to_string())?;
        state.catalog_cache.invalidate();
        Ok(rec)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_local_model_override(
    state: State<'_, AppState>,
    endpoint_id: String,
    model_id: String,
) -> Result<(), String> {
    run_blocking(&state, move |state| {
        state
            .db
            .delete_local_model_override(&endpoint_id, &model_id)
            .map_err(|err| err.to_string())?;
        state.catalog_cache.invalidate();
        Ok(())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_catalog_models(
    state: State<'_, AppState>,
    refresh_remote: bool,
) -> Result<Vec<CatalogModel>, String> {
    list_catalog_models_impl(&state, refresh_remote).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_model_visibility(
    state: State<'_, AppState>,
) -> Result<BTreeMap<String, bool>, String> {
    run_blocking(&state, move |state| get_model_visibility_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_model_visibility(
    state: State<'_, AppState>,
    updates: BTreeMap<String, bool>,
) -> Result<BTreeMap<String, bool>, String> {
    run_blocking(&state, move |state| {
        update_model_visibility_impl(&state, updates)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_permission_policy(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<PermissionPolicy, String> {
    run_blocking(&state, move |state| {
        get_permission_policy_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn update_permission_policy(
    state: State<'_, AppState>,
    project_id: Option<String>,
    policy: PermissionPolicy,
) -> Result<PermissionPolicy, String> {
    run_blocking(&state, move |state| {
        update_permission_policy_impl(&state, project_id.as_deref(), policy)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn reset_project_permission_policy(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<PermissionPolicy, String> {
    run_blocking(&state, move |state| {
        reset_project_permission_policy_impl(&state, &project_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_session_permission_mode(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<PermissionMode>, String> {
    run_blocking(&state, move |state| {
        get_session_permission_mode_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn set_session_permission_mode(
    state: State<'_, AppState>,
    session_id: String,
    mode: Option<PermissionMode>,
) -> Result<Option<PermissionMode>, String> {
    run_blocking(&state, move |state| {
        set_session_permission_mode_impl(&state, &session_id, mode)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn resolve_interrupt(
    state: State<'_, AppState>,
    session_id: String,
    interrupt_id: String,
    response: InterruptResponse,
) -> Result<(), String> {
    resolve_interrupt_impl(&state, &session_id, &interrupt_id, response).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_checkpoints(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<CheckpointRecord>, String> {
    run_blocking(&state, move |state| {
        list_checkpoints_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn preview_restore_checkpoint(
    state: State<'_, AppState>,
    session_id: String,
    checkpoint_id: String,
) -> Result<RestorePlan, String> {
    let checkpoints = std::sync::Arc::clone(&state.checkpoints);
    tokio::task::spawn_blocking(move || {
        preview_restore_checkpoint_with_store(&checkpoints, &session_id, &checkpoint_id)
    })
    .await
    .map_err(|err| format!("Failed to preview checkpoint restore: {err}"))?
}

#[tauri::command]
#[specta::specta]
pub async fn restore_checkpoint(
    state: State<'_, AppState>,
    session_id: String,
    checkpoint_id: String,
) -> Result<RestoreOutcome, String> {
    if state.terminals.has_running_agent_command(&session_id) {
        return Err(
            "Cannot restore checkpoint while an agent terminal command is running in this session; stop or cancel it first."
                .to_string(),
        );
    }
    let db = state.db.clone();
    let checkpoints = std::sync::Arc::clone(&state.checkpoints);
    let eol_cache = std::sync::Arc::clone(&state.eol_cache);
    let trajectories = state.trajectories.clone();
    tokio::task::spawn_blocking(move || {
        restore_checkpoint_with_store(
            &db,
            &checkpoints,
            &eol_cache,
            &trajectories,
            &session_id,
            &checkpoint_id,
        )
    })
    .await
    .map_err(|err| format!("Failed to restore checkpoint: {err}"))?
}

#[tauri::command]
#[specta::specta]
pub async fn undo_last_checkpoint(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<RestoreOutcome, String> {
    if state.terminals.has_running_agent_command(&session_id) {
        return Err(
            "Cannot undo checkpoint while an agent terminal command is running in this session; stop or cancel it first."
                .to_string(),
        );
    }
    let db = state.db.clone();
    let checkpoints = std::sync::Arc::clone(&state.checkpoints);
    let eol_cache = std::sync::Arc::clone(&state.eol_cache);
    let trajectories = state.trajectories.clone();
    tokio::task::spawn_blocking(move || {
        undo_last_checkpoint_with_store(&db, &checkpoints, &eol_cache, &trajectories, &session_id)
    })
    .await
    .map_err(|err| format!("Failed to undo last checkpoint: {err}"))?
}

#[tauri::command]
#[specta::specta]
pub async fn undo_to_message(
    state: State<'_, AppState>,
    session_id: String,
    message_seq: u32,
) -> Result<UndoToMessageOutcome, String> {
    let trimmed = session_id.trim().to_string();
    if state.terminals.has_running_agent_command(&trimmed) {
        return Err(
            "Cannot undo while an agent terminal command is running in this session; stop or cancel it first."
                .to_string(),
        );
    }
    let Some(_guard) = state
        .turns
        .acquire(&trimmed, CancellationToken::new())
        .await
    else {
        return Err("Cannot undo while a turn is running in this session.".to_string());
    };
    let sid = trimmed.clone();
    let app_state = state.inner().clone();
    let (transcript, restored_prompt, file_restore) = tokio::task::spawn_blocking(move || {
        let (restored_prompt, file_restore) = undo_to_message_with_store(
            &app_state.db,
            &app_state.checkpoints,
            &app_state.eol_cache,
            &app_state.trajectories,
            &sid,
            message_seq,
        )?;
        let transcript = load_session_transcript_impl(&app_state, &sid)?;
        Ok::<_, String>((transcript, restored_prompt, file_restore))
    })
    .await
    .map_err(|err| format!("Failed to undo to message: {err}"))??;

    Ok(UndoToMessageOutcome {
        transcript,
        restored_prompt,
        file_restore,
    })
}

const BLOCKED_OS_OPEN_EXTENSIONS: &[&str] = &[
    "exe", "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msi",
    "msp", "msix", "appx", "com", "scr", "pif", "cpl", "hta", "lnk", "url", "scf", "jar", "py",
    "pyw", "reg", "msc", "chm", "iso", "vhd", "vhdx", "sh", "bash", "zsh", "command", "app",
    "desktop", "appimage", "workflow", "scpt", "pkg", "dmg",
];

const ALLOWED_DATA_DIR_OS_OPEN_SUBDIRS: &[&str] = &["memories", "artifacts", "exports"];
const IMAGE_PREVIEW_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];
const MAX_FILE_PREVIEW_BYTES: usize = 1_048_576;
const MAX_IMAGE_PREVIEW_BYTES: usize = 20 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceFilePreview {
    pub path: String,
    pub relative_path: String,
    pub root_name: Option<String>,
    pub file_name: String,
    pub language: String,
    pub content: String,
    pub line_count: u32,
    pub size_bytes: u32,
    pub truncated: bool,
    pub is_binary: bool,
    #[serde(default)]
    pub image_mime: Option<String>,
    #[serde(default)]
    pub image_data_url: Option<String>,
}

fn strip_windows_verbatim_prefix(path: &std::path::Path) -> String {
    let s = path.to_string_lossy().to_string();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

fn is_image_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| IMAGE_PREVIEW_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn read_verified_image_bytes(
    canonical: &std::path::Path,
) -> Result<(&'static str, Vec<u8>), String> {
    if !is_image_extension(canonical) {
        return Err("File is not a supported image format.".to_string());
    }
    let meta = std::fs::metadata(canonical)
        .map_err(|err| format!("Failed reading image metadata: {err}"))?;
    if meta.len() > MAX_IMAGE_PREVIEW_BYTES as u64 {
        return Err(format!(
            "Image exceeds maximum preview size of {} MB.",
            MAX_IMAGE_PREVIEW_BYTES / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(canonical).map_err(|err| {
        format!(
            "Failed reading image '{}': {err}",
            strip_windows_verbatim_prefix(canonical)
        )
    })?;
    let mime = seri_storage::artifacts::sniff_image_mime(&bytes).ok_or_else(|| {
        format!(
            "'{}' is not a valid PNG, JPEG, GIF, or WebP image.",
            strip_windows_verbatim_prefix(canonical)
        )
    })?;
    Ok((mime, bytes))
}

fn normalize_local_path_input(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Ok(parsed) = Url::parse(trimmed) {
        if parsed.scheme().eq_ignore_ascii_case("file") {
            if let Ok(pb) = parsed.to_file_path() {
                return pb.to_string_lossy().to_string();
            }
        }
    }
    trimmed.to_string()
}

fn push_unique_root(roots: &mut Vec<std::path::PathBuf>, candidate: std::path::PathBuf) {
    let canon = std::fs::canonicalize(&candidate).unwrap_or(candidate);
    if !roots.iter().any(|existing| existing == &canon) {
        roots.push(canon);
    }
}

fn collect_user_media_roots(extra_roots: &[std::path::PathBuf]) -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    for extra in extra_roots {
        push_unique_root(&mut roots, extra.clone());
    }
    push_unique_root(&mut roots, std::env::temp_dir());
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(std::path::PathBuf::from);
    if let Some(home_dir) = home {
        for sub in ["Pictures", "Downloads", "Desktop", "Documents", "OneDrive"] {
            let p = home_dir.join(sub);
            if p.exists() {
                push_unique_root(&mut roots, p);
            }
        }
    }
    roots
}

fn app_user_media_roots(app: &AppHandle) -> Vec<std::path::PathBuf> {
    let resolver = app.path();
    let mut out = Vec::new();
    for dir in [
        resolver.picture_dir(),
        resolver.download_dir(),
        resolver.desktop_dir(),
        resolver.document_dir(),
        resolver.temp_dir(),
    ]
    .into_iter()
    .flatten()
    {
        out.push(dir);
    }
    out
}

fn collect_authorized_file_roots(
    state: &AppState,
    preferred_project_id: Option<&str>,
) -> (Vec<std::path::PathBuf>, Vec<std::path::PathBuf>) {
    let mut preferred: Vec<std::path::PathBuf> = Vec::new();
    let mut all_allowed: Vec<std::path::PathBuf> = Vec::new();

    let base_data_dir =
        std::fs::canonicalize(&state.data_dir).unwrap_or_else(|_| state.data_dir.clone());
    for subdir in ALLOWED_DATA_DIR_OS_OPEN_SUBDIRS {
        let sub = base_data_dir.join(subdir);
        let canon = std::fs::canonicalize(&sub).unwrap_or(sub);
        all_allowed.push(canon);
    }

    if let Ok(projects) = state.db.list_projects(true) {
        for project in projects {
            let is_preferred = preferred_project_id.is_some_and(|pid| pid == project.id);
            for root in project.roots {
                let pb = std::path::PathBuf::from(&root);
                let canon = std::fs::canonicalize(&pb).unwrap_or(pb);
                if is_preferred {
                    preferred.push(canon.clone());
                }
                all_allowed.push(canon);
            }
        }
    }

    (preferred, all_allowed)
}

fn collect_authorized_image_roots(
    state: &AppState,
    preferred_project_id: Option<&str>,
    extra_roots: &[std::path::PathBuf],
) -> Vec<std::path::PathBuf> {
    let (_, mut roots) = collect_authorized_file_roots(state, preferred_project_id);
    for media_root in collect_user_media_roots(extra_roots) {
        push_unique_root(&mut roots, media_root);
    }
    roots
}

fn detect_preview_language(path: &std::path::Path) -> String {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if file_name == "dockerfile" || file_name.starts_with("dockerfile.") {
        return "sh".to_string();
    }
    if file_name == "cargo.lock" || file_name == "cargo.toml" {
        return "toml".to_string();
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("rs") => "rust",
        Some("ts" | "mts" | "cts") => "ts",
        Some("tsx") => "tsx",
        Some("js" | "mjs" | "cjs") => "js",
        Some("jsx") => "jsx",
        Some("py" | "pyi") => "python",
        Some("json" | "jsonc") => "json",
        Some("toml") => "toml",
        Some("yaml" | "yml") => "yaml",
        Some("md" | "mdx") => "md",
        Some("css" | "scss" | "less") => "css",
        Some("html" | "htm" | "xml" | "svg") => "html",
        Some("sql") => "sql",
        Some("sh" | "bash" | "zsh") => "bash",
        Some("ps1" | "psm1") => "powershell",
        Some("go") => "go",
        Some("java") => "java",
        Some("c" | "h") => "c",
        Some("cpp" | "cc" | "cxx" | "hpp") => "cpp",
        Some("png" | "jpg" | "jpeg" | "webp" | "gif") => "image",
        _ => "text",
    }
    .to_string()
}

#[cfg(test)]
pub(crate) fn read_workspace_file_preview_impl(
    state: &AppState,
    project_id: Option<&str>,
    raw_path: &str,
) -> Result<WorkspaceFilePreview, String> {
    read_workspace_file_preview_with_roots(state, project_id, raw_path, &[])
}

fn read_workspace_file_preview_with_roots(
    state: &AppState,
    project_id: Option<&str>,
    raw_path: &str,
    extra_image_roots: &[std::path::PathBuf],
) -> Result<WorkspaceFilePreview, String> {
    let normalized_raw = normalize_local_path_input(raw_path);
    let trimmed = normalized_raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("File path cannot be empty.".to_string());
    }

    let (preferred_roots, all_allowed) = collect_authorized_file_roots(state, project_id);

    let normalized_input = trimmed.trim_start_matches("./").trim_start_matches(".\\");
    let raw_pb = std::path::PathBuf::from(normalized_input);

    let canonical = if raw_pb.is_absolute() {
        std::fs::canonicalize(&raw_pb)
            .map_err(|err| format!("Cannot open file '{}': {err}", raw_pb.display()))?
    } else {
        let mut resolved = None;
        for root in preferred_roots.iter().chain(all_allowed.iter()) {
            let candidate = root.join(&raw_pb);
            if let Ok(canon) = std::fs::canonicalize(&candidate) {
                resolved = Some(canon);
                break;
            }
        }
        resolved
            .ok_or_else(|| format!("File '{trimmed}' was not found in the active workspace."))?
    };

    let clean_abs = strip_windows_verbatim_prefix(&canonical);

    if !canonical.exists() {
        return Err(format!("File '{clean_abs}' does not exist."));
    }
    if canonical.is_dir() {
        return Err(format!("'{clean_abs}' is a directory, not a file."));
    }

    let inside_workspace = seri_tools::safety::is_inside_roots(&canonical, &all_allowed);
    let image_roots = if !inside_workspace && is_image_extension(&canonical) {
        Some(collect_authorized_image_roots(
            state,
            project_id,
            extra_image_roots,
        ))
    } else {
        None
    };

    let allowed_as_media_image = image_roots
        .as_ref()
        .is_some_and(|roots| seri_tools::safety::is_inside_roots(&canonical, roots));

    if !inside_workspace && !allowed_as_media_image {
        return Err(format!(
            "Refusing to read '{clean_abs}' outside authorized project workspaces."
        ));
    }

    let file_name = canonical
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(trimmed)
        .to_string();

    let mut matched_root: Option<&std::path::PathBuf> = None;
    for root in preferred_roots.iter().chain(all_allowed.iter()) {
        if canonical.starts_with(root) {
            matched_root = Some(root);
            break;
        }
    }
    let root_name = matched_root
        .and_then(|r| r.file_name())
        .and_then(|n| n.to_str())
        .map(str::to_string);
    let relative_path = matched_root
        .and_then(|r| canonical.strip_prefix(r).ok())
        .map(|rel| rel.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| clean_abs.replace('\\', "/"));

    if is_image_extension(&canonical) {
        match read_verified_image_bytes(&canonical) {
            Ok((mime, bytes)) => {
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                return Ok(WorkspaceFilePreview {
                    path: clean_abs,
                    relative_path,
                    root_name,
                    file_name,
                    language: "image".to_string(),
                    content: String::new(),
                    line_count: 0,
                    size_bytes: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
                    truncated: false,
                    is_binary: true,
                    image_mime: Some(mime.to_string()),
                    image_data_url: Some(format!("data:{mime};base64,{b64}")),
                });
            }
            Err(err) if !inside_workspace => {
                // Reject spoofed non-image files outside authorized project workspaces.
                return Err(err);
            }
            Err(_) => {
                // Inside an authorized project workspace, fall back to standard preview handling.
            }
        }
    }

    let meta = std::fs::metadata(&canonical)
        .map_err(|err| format!("Failed reading file metadata: {err}"))?;
    let total_size = meta.len();

    use std::io::Read as _;
    let mut file = std::fs::File::open(&canonical)
        .map_err(|err| format!("Failed opening file '{clean_abs}': {err}"))?;
    let mut buf = Vec::with_capacity(
        usize::try_from(total_size)
            .unwrap_or(MAX_FILE_PREVIEW_BYTES)
            .min(MAX_FILE_PREVIEW_BYTES + 1),
    );
    file.by_ref()
        .take((MAX_FILE_PREVIEW_BYTES + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|err| format!("Failed reading file '{clean_abs}': {err}"))?;

    let truncated = buf.len() > MAX_FILE_PREVIEW_BYTES;
    if truncated {
        buf.truncate(MAX_FILE_PREVIEW_BYTES);
    }

    let probe_len = buf.len().min(8_192);
    let is_binary = buf[..probe_len].contains(&0);

    let (content, line_count) = if is_binary {
        (String::new(), 0)
    } else {
        let raw_text = String::from_utf8_lossy(&buf);
        let normalized = raw_text.replace("\r\n", "\n").replace('\r', "\n");
        let count = if normalized.is_empty() {
            0
        } else {
            u32::try_from(normalized.split('\n').count()).unwrap_or(u32::MAX)
        };
        (normalized, count)
    };

    let language = detect_preview_language(&canonical);

    Ok(WorkspaceFilePreview {
        path: clean_abs,
        relative_path,
        root_name,
        file_name,
        language,
        content,
        line_count,
        size_bytes: u32::try_from(total_size).unwrap_or(u32::MAX),
        truncated,
        is_binary,
        image_mime: None,
        image_data_url: None,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn read_workspace_file_preview(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: Option<String>,
    path: String,
) -> Result<WorkspaceFilePreview, String> {
    let extra_roots = app_user_media_roots(&app);
    run_blocking(&state, move |state| {
        read_workspace_file_preview_with_roots(&state, project_id.as_deref(), &path, &extra_roots)
    })
    .await
}

#[cfg(test)]
pub(crate) fn validate_open_path_in_os(
    state: &AppState,
    path: &str,
) -> Result<std::path::PathBuf, String> {
    validate_open_path_in_os_with_roots(state, path, &[])
}

fn validate_open_path_in_os_with_roots(
    state: &AppState,
    path: &str,
    extra_image_roots: &[std::path::PathBuf],
) -> Result<std::path::PathBuf, String> {
    let normalized = normalize_local_path_input(path);
    let trimmed = normalized.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Path cannot be empty.".to_string());
    }
    let candidate = std::path::PathBuf::from(trimmed);
    let canonical = std::fs::canonicalize(&candidate)
        .map_err(|err| format!("Cannot open path '{}': {err}", candidate.display()))?;
    let clean_abs = strip_windows_verbatim_prefix(&canonical);
    if !canonical.exists() {
        return Err(format!("Path '{clean_abs}' does not exist."));
    }

    if let Some(ext) = canonical
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
    {
        if BLOCKED_OS_OPEN_EXTENSIONS.contains(&ext.as_str()) {
            return Err(format!(
                "Refusing to open executable file type '.{ext}' via OS opener."
            ));
        }
    }

    let (_, allowed_roots) = collect_authorized_file_roots(state, None);
    if seri_tools::safety::is_inside_roots(&canonical, &allowed_roots) {
        return Ok(canonical);
    }

    if is_image_extension(&canonical) {
        let image_roots = collect_authorized_image_roots(state, None, extra_image_roots);
        if seri_tools::safety::is_inside_roots(&canonical, &image_roots)
            && read_verified_image_bytes(&canonical).is_ok()
        {
            return Ok(canonical);
        }
    }

    Err(format!(
        "Refusing to open path '{clean_abs}' outside authorized project workspaces or Seri data directory."
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn open_path_in_os(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<(), String> {
    let extra_roots = app_user_media_roots(&app);
    let canonical = run_blocking(&state, move |state| {
        validate_open_path_in_os_with_roots(&state, &path, &extra_roots)
    })
    .await?;
    let disabled = std::env::var("SERI_DISABLE_BROWSER_OPEN")
        .map(|v| {
            let t = v.trim();
            t == "1" || t.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false);
    if disabled {
        return Ok(());
    }
    let clean = strip_windows_verbatim_prefix(&canonical);
    app.opener()
        .open_path(&clean, None::<&str>)
        .map_err(|err| format!("Failed to open path in OS: {err}"))
}

fn mime_default_extension(mime: &str) -> &'static str {
    match mime.to_ascii_lowercase().as_str() {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "bin",
    }
}

pub(crate) fn resolve_downloadable_file_bytes(
    state: &AppState,
    project_id: Option<&str>,
    source: &str,
    suggested_name: Option<&str>,
    extra_image_roots: &[std::path::PathBuf],
) -> Result<(String, Vec<u8>), String> {
    let trimmed = source.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("Source path cannot be empty.".to_string());
    }

    if let Some((session_id, sha256)) = crate::state::parse_artifact_uri(trimmed) {
        let (mime, bytes) = state
            .artifacts
            .read_artifact(&state.db, session_id, sha256)
            .map_err(|err| format!("Artifact not found: {err}"))?;
        let ext = mime_default_extension(&mime);
        let fallback_name = format!("seri-image-{}.{ext}", &sha256[..8.min(sha256.len())]);
        let name = suggested_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or(fallback_name);
        return Ok((name, bytes));
    }

    let normalized = normalize_local_path_input(trimmed);
    let raw_pb = std::path::PathBuf::from(normalized.trim());
    let (preferred_roots, all_allowed) = collect_authorized_file_roots(state, project_id);

    let canonical = if raw_pb.is_absolute() {
        std::fs::canonicalize(&raw_pb)
            .map_err(|err| format!("Cannot read file '{}': {err}", raw_pb.display()))?
    } else {
        let mut resolved = None;
        for root in preferred_roots.iter().chain(all_allowed.iter()) {
            let candidate = root.join(&raw_pb);
            if let Ok(canon) = std::fs::canonicalize(&candidate) {
                resolved = Some(canon);
                break;
            }
        }
        resolved.ok_or_else(|| format!("File '{trimmed}' was not found."))?
    };

    let clean_abs = strip_windows_verbatim_prefix(&canonical);
    let inside_workspace = seri_tools::safety::is_inside_roots(&canonical, &all_allowed);
    let bytes = if inside_workspace {
        std::fs::read(&canonical)
            .map_err(|err| format!("Failed reading file '{clean_abs}': {err}"))?
    } else if is_image_extension(&canonical) {
        let image_roots = collect_authorized_image_roots(state, project_id, extra_image_roots);
        if !seri_tools::safety::is_inside_roots(&canonical, &image_roots) {
            return Err(format!(
                "Refusing to export '{clean_abs}' outside authorized project workspaces."
            ));
        }
        let (_, img_bytes) = read_verified_image_bytes(&canonical)?;
        img_bytes
    } else {
        return Err(format!(
            "Refusing to export '{clean_abs}' outside authorized project workspaces."
        ));
    };

    let default_name = suggested_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| {
            canonical
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| "download".to_string());

    Ok((default_name, bytes))
}

#[tauri::command]
#[specta::specta]
pub async fn save_local_file_as(
    app: AppHandle,
    state: State<'_, AppState>,
    project_id: Option<String>,
    source: String,
    suggested_name: Option<String>,
) -> Result<Option<String>, String> {
    let extra_roots = app_user_media_roots(&app);
    let (default_name, bytes) = run_blocking(&state, move |state| {
        resolve_downloadable_file_bytes(
            &state,
            project_id.as_deref(),
            &source,
            suggested_name.as_deref(),
            &extra_roots,
        )
    })
    .await?;

    let app_for_dialog = app.clone();
    let chosen = tokio::task::spawn_blocking(move || {
        let mut dialog = app_for_dialog.dialog().file().set_file_name(&default_name);
        if let Some(ext) = std::path::Path::new(&default_name)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| !e.is_empty())
        {
            dialog = dialog.add_filter(ext.to_ascii_uppercase(), &[ext]);
        }
        dialog.blocking_save_file()
    })
    .await
    .map_err(|err| format!("Save dialog failed: {err}"))?;

    let Some(file_path) = chosen else {
        return Ok(None);
    };
    let dest = match file_path {
        FilePath::Path(pb) => pb,
        FilePath::Url(url) => url
            .to_file_path()
            .map_err(|_| "Unsupported destination URI from save dialog.".to_string())?,
    };

    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || seri_storage::fs::atomic_write(&dest_clone, &bytes))
        .await
        .map_err(|err| format!("Failed saving file: {err}"))?
        .map_err(|err| format!("Failed writing file: {err}"))?;

    Ok(Some(strip_windows_verbatim_prefix(&dest)))
}

#[tauri::command]
#[specta::specta]
pub async fn list_session_plans(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<PlanRecord>, String> {
    run_blocking(&state, move |state| {
        list_session_plans_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn decide_plan(
    state: State<'_, AppState>,
    plan_id: String,
    status: PlanStatus,
    feedback: Option<String>,
) -> Result<PlanRecord, String> {
    run_blocking(&state, move |state| {
        decide_plan_impl(&state, &plan_id, status, feedback)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_pending_reviews(
    state: State<'_, AppState>,
) -> Result<Vec<ReviewProposalView>, String> {
    run_blocking(&state, move |state| list_pending_reviews_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn approve_review_proposal(
    state: State<'_, AppState>,
    id: String,
    edited_content: Option<String>,
    expected_base_sha256: Option<String>,
) -> Result<(), String> {
    approve_review_proposal_impl(&state, &id, edited_content, expected_base_sha256).await
}

#[tauri::command]
#[specta::specta]
pub async fn reject_review_proposal(state: State<'_, AppState>, id: String) -> Result<(), String> {
    run_blocking(&state, move |state| {
        reject_review_proposal_impl(&state, &id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_memory_contents(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<MemoryContentsView, String> {
    run_blocking(&state, move |state| {
        get_memory_contents_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_memory_content(
    state: State<'_, AppState>,
    scope: String,
    project_id: Option<String>,
    content: String,
) -> Result<(), String> {
    run_blocking(&state, move |state| {
        save_memory_content_impl(&state, &scope, project_id.as_deref(), &content)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_archivist_config(state: State<'_, AppState>) -> Result<ArchivistConfig, String> {
    run_blocking(&state, move |state| get_archivist_config_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_archivist_config(
    state: State<'_, AppState>,
    config: ArchivistConfig,
) -> Result<ArchivistConfig, String> {
    run_blocking(&state, move |state| {
        update_archivist_config_impl(&state, config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_memory_auto_writes(
    state: State<'_, AppState>,
) -> Result<Vec<MemoryAutoWriteRecord>, String> {
    run_blocking(&state, move |state| list_memory_auto_writes_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn undo_memory_auto_write(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<MemoryAutoWriteRecord>, String> {
    run_blocking(&state, move |state| {
        undo_memory_auto_write_impl(&state, &id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn consolidate_memory(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<MemoryConsolidateOutcome, String> {
    consolidate_memory_impl(&state, project_id.as_deref()).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_policy_overview(
    state: State<'_, AppState>,
    tier: ModelTier,
) -> Result<PolicyOverviewView, String> {
    state.trajectories.flush().await;
    run_blocking(&state, move |state| get_policy_overview_impl(&state, tier)).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_policy_content(
    state: State<'_, AppState>,
    tier: ModelTier,
    content: String,
    note: Option<String>,
) -> Result<PolicyOverviewView, String> {
    run_blocking(&state, move |state| {
        save_policy_content_impl(&state, tier, &content, note.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn rollback_policy_version(
    state: State<'_, AppState>,
    tier: ModelTier,
    version: u32,
) -> Result<PolicyOverviewView, String> {
    run_blocking(&state, move |state| {
        rollback_policy_version_impl(&state, tier, version)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn preview_policy_evolve(
    state: State<'_, AppState>,
    input: RunPolicyEvolveInput,
) -> Result<PolicyEvolvePreview, String> {
    preview_policy_evolve_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn run_policy_evolve(
    state: State<'_, AppState>,
    input: RunPolicyEvolveInput,
    on_event: Channel<PolicyEvolveProgress>,
) -> Result<PolicyEvolveReport, String> {
    run_policy_evolve_impl(&state, input, move |progress| {
        let _ = on_event.send(progress);
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_active_skills(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<SkillSummaryView>, String> {
    run_blocking(&state, move |state| {
        list_active_skills_impl(&state, &project_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_plugins(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<Vec<PluginSummary>, String> {
    run_blocking(&state, move |state| {
        list_plugins_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn install_plugin_from_folder(
    state: State<'_, AppState>,
    source_dir: String,
) -> Result<PluginSummary, String> {
    run_blocking(&state, move |state| {
        install_plugin_from_folder_impl(&state, &source_dir)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn install_plugin_from_github(
    state: State<'_, AppState>,
    source: String,
) -> Result<PluginSummary, String> {
    install_plugin_from_github_impl(&state, &source).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_plugin_enabled(
    state: State<'_, AppState>,
    plugin_id: String,
    scope_key: String,
    enabled: bool,
) -> Result<PluginSummary, String> {
    run_blocking(&state, move |state| {
        set_plugin_enabled_impl(&state, &plugin_id, &scope_key, enabled)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn uninstall_plugin(state: State<'_, AppState>, plugin_id: String) -> Result<(), String> {
    run_blocking(&state, move |state| {
        uninstall_plugin_impl(&state, &plugin_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_mcp_servers(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<McpServerStatusView>, String> {
    run_blocking(&state, move |state| {
        list_mcp_servers_impl(&state, &project_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_session_mcp_app_views(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<crate::mcp_apps::McpAppViewSummary>, String> {
    run_blocking(&state, move |state| {
        crate::mcp_apps::list_session_mcp_app_views_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn open_mcp_app_link(app: AppHandle, url: String) -> Result<String, String> {
    crate::mcp_apps::open_mcp_app_link_impl(&app, &url)
}

#[tauri::command]
#[specta::specta]
pub async fn call_mcp_app_tool(
    state: State<'_, AppState>,
    view_id: String,
    tool_name: String,
    arguments_json: String,
) -> Result<crate::mcp_apps::McpAppToolCallResponse, String> {
    let arguments: serde_json::Value = if arguments_json.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(&arguments_json)
            .map_err(|err| format!("Invalid MCP App tool arguments JSON: {err}"))?
    };
    crate::mcp_apps::call_mcp_app_tool_impl(&state, &view_id, &tool_name, arguments).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_mcp_app_model_context(
    state: State<'_, AppState>,
    view_id: String,
    content_text: String,
) -> Result<(), String> {
    run_blocking(&state, move |state| {
        crate::mcp_apps::update_mcp_app_model_context_impl(&state, &view_id, &content_text)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn sanitize_mcp_app_message(
    state: State<'_, AppState>,
    view_id: String,
    text: String,
) -> Result<String, String> {
    run_blocking(&state, move |state| {
        crate::mcp_apps::sanitize_mcp_app_message_impl(&state, &view_id, &text)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn approve_mcp_stdio_server(
    state: State<'_, AppState>,
    project_id: String,
    server_name: String,
) -> Result<(), String> {
    run_blocking(&state, move |state| {
        approve_mcp_stdio_server_impl(&state, &project_id, &server_name)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn refresh_mcp_server_tools(
    state: State<'_, AppState>,
    project_id: String,
    server_name: String,
) -> Result<Vec<McpToolDescriptor>, String> {
    refresh_mcp_server_tools_impl(&state, &project_id, &server_name).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_user_mcp_server(
    state: State<'_, AppState>,
    input: SaveUserMcpServerInput,
) -> Result<McpServerStatusView, String> {
    run_blocking(&state, move |state| {
        save_user_mcp_server_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn set_user_mcp_server_enabled(
    state: State<'_, AppState>,
    project_id: String,
    server_name: String,
    enabled: bool,
) -> Result<Vec<McpServerStatusView>, String> {
    run_blocking(&state, move |state| {
        set_user_mcp_server_enabled_impl(&state, &project_id, &server_name, enabled)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_user_mcp_server(
    state: State<'_, AppState>,
    project_id: String,
    server_name: String,
) -> Result<Vec<McpServerStatusView>, String> {
    run_blocking(&state, move |state| {
        delete_user_mcp_server_impl(&state, &project_id, &server_name)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn search_mcp_registry(
    state: State<'_, AppState>,
    query: String,
    limit: Option<u32>,
) -> Result<Vec<McpRegistryServerEntry>, String> {
    search_mcp_registry_impl(&state, &query, limit).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_schedules(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<Vec<ScheduleRecord>, String> {
    run_blocking(&state, move |state| {
        list_schedules_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn create_schedule(
    state: State<'_, AppState>,
    input: CreateScheduleInput,
) -> Result<ScheduleRecord, String> {
    run_blocking(&state, move |state| create_schedule_impl(&state, input)).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_schedule(
    state: State<'_, AppState>,
    id: String,
    input: UpdateScheduleInput,
) -> Result<ScheduleRecord, String> {
    run_blocking(&state, move |state| {
        update_schedule_impl(&state, &id, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_schedule(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    run_blocking(&state, move |state| delete_schedule_impl(&state, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn pause_schedule(
    state: State<'_, AppState>,
    id: String,
    reason: Option<String>,
) -> Result<ScheduleRecord, String> {
    run_blocking(&state, move |state| {
        pause_schedule_impl(&state, &id, reason.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn resume_schedule(
    state: State<'_, AppState>,
    id: String,
) -> Result<ScheduleRecord, String> {
    run_blocking(&state, move |state| resume_schedule_impl(&state, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn run_schedule_now(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<ScheduleRunRecord, String> {
    let run = run_schedule_now_impl(&state, &id).await?;
    let (title, body) = match run.status {
        ScheduleRunStatus::Ok => (
            "Scheduled automation completed",
            run.summary
                .as_deref()
                .unwrap_or("Scheduled run completed successfully."),
        ),
        _ => (
            "Scheduled automation failed",
            run.error
                .as_deref()
                .unwrap_or("Scheduled run did not complete."),
        ),
    };
    let failed = !matches!(
        run.status,
        ScheduleRunStatus::Ok | ScheduleRunStatus::Skipped
    );
    notify_automation_event(&app, &state, title, body, failed);
    Ok(run)
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_schedule_run(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    run_blocking(&state, move |state| cancel_schedule_run_impl(&state, &id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn promote_automation_session(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionSummary, String> {
    run_blocking(&state, move |state| {
        promote_automation_session_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_automation_capabilities(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<AutomationCapabilitiesCatalog, String> {
    run_blocking(&state, move |state| {
        list_automation_capabilities_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn draft_automation_from_prompt(
    state: State<'_, AppState>,
    natural_language: String,
    active_project_id: Option<String>,
) -> Result<AutomationDraft, String> {
    draft_automation_from_prompt_async(&state, &natural_language, active_project_id.as_deref())
        .await
}

#[tauri::command]
#[specta::specta]
pub async fn run_schedule_preview(
    state: State<'_, AppState>,
    id: String,
) -> Result<AutomationPreviewResult, String> {
    run_schedule_preview_impl(&state, &id).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_schedule_runs(
    state: State<'_, AppState>,
    schedule_id: String,
    limit: Option<u32>,
) -> Result<Vec<ScheduleRunRecord>, String> {
    run_blocking(&state, move |state| {
        list_schedule_runs_impl(&state, &schedule_id, limit)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_project_hooks(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<HooksTrustStatusView>, String> {
    run_blocking(&state, move |state| {
        list_project_hooks_impl(&state, &project_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn approve_hooks_dir(
    state: State<'_, AppState>,
    project_id: String,
    dir_path: String,
) -> Result<HooksTrustStatusView, String> {
    run_blocking(&state, move |state| {
        approve_hooks_dir_impl(&state, &project_id, &dir_path)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn revoke_hooks_dir(
    state: State<'_, AppState>,
    project_id: String,
    dir_path: String,
) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        revoke_hooks_dir_impl(&state, &project_id, &dir_path)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn run_diagnostics(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<DiagnosticsReport, String> {
    run_diagnostics_impl(&state, project_id.as_deref()).await
}

#[tauri::command]
#[specta::specta]
pub async fn run_storage_gc(state: State<'_, AppState>) -> Result<StorageGcReport, String> {
    state.trajectories.flush().await;
    run_blocking(&state, move |state| run_storage_gc_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn run_secret_scrub(state: State<'_, AppState>) -> Result<SecretScrubReport, String> {
    run_blocking(&state, move |state| run_secret_scrub_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_trajectory_config(state: State<'_, AppState>) -> Result<TrajectoryConfig, String> {
    run_blocking(&state, move |state| Ok(get_trajectory_config_impl(&state))).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_trajectory_config(
    state: State<'_, AppState>,
    config: TrajectoryConfig,
) -> Result<TrajectoryConfig, String> {
    run_blocking(&state, move |state| {
        set_trajectory_config_impl(&state, config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_trajectory_stats(state: State<'_, AppState>) -> Result<TrajectoryStats, String> {
    run_blocking(&state, move |state| get_trajectory_stats_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn export_trajectories_jsonl(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<String, String> {
    run_blocking(&state, move |state| {
        export_trajectories_jsonl_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn clear_trajectories(state: State<'_, AppState>) -> Result<u32, String> {
    run_blocking(&state, move |state| clear_trajectories_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_desktop_preferences(
    state: State<'_, AppState>,
) -> Result<DesktopPreferences, String> {
    run_blocking(&state, move |state| get_desktop_preferences_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub fn update_desktop_preferences(
    app: AppHandle,
    state: State<'_, AppState>,
    preferences: DesktopPreferences,
) -> Result<DesktopPreferences, String> {
    let normalized = normalize_desktop_preferences(preferences)?;
    sync_quick_launcher_shortcut(&app, normalized.quick_launcher_shortcut.as_deref())?;
    let saved = update_desktop_preferences_impl(&state, normalized)?;
    sync_system_tray(&app, saved.tray_enabled);
    sync_autostart(&app, saved.autostart_enabled);
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub async fn check_for_updates(app: AppHandle) -> Result<UpdateCheckResult, String> {
    Ok(check_for_updates_impl(&app).await)
}

#[tauri::command]
#[specta::specta]
pub async fn install_available_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<UpdateInstallResult, String> {
    install_available_update_impl(&app, &state).await
}

#[tauri::command]
#[specta::specta]
pub fn get_recovery_state(state: State<'_, AppState>) -> Result<RecoveryStateSnapshot, String> {
    Ok(get_recovery_state_impl(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn resume_recovery_task(
    app: AppHandle,
    state: State<'_, AppState>,
    task_id: String,
) -> Result<RecoveryStateSnapshot, String> {
    resume_recovery_task_impl(&state, Some(app), &task_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn dismiss_recovery_task(
    state: State<'_, AppState>,
    task_id: String,
) -> Result<RecoveryStateSnapshot, String> {
    run_blocking(&state, move |state| {
        dismiss_recovery_task_impl(&state, &task_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub fn list_background_processes(
    state: State<'_, AppState>,
) -> Result<Vec<BackgroundProcessSummary>, String> {
    Ok(crate::terminal::list_projected_bg_processes(
        &state.terminals,
    ))
}

#[tauri::command]
#[specta::specta]
pub fn get_background_process_logs(
    state: State<'_, AppState>,
    process_id: String,
    tail_lines: Option<u32>,
) -> Result<BackgroundProcessLogsView, String> {
    crate::terminal::get_projected_bg_logs(&state.terminals, &process_id, tail_lines)
}

#[tauri::command]
#[specta::specta]
pub async fn stop_background_process(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<Vec<BackgroundProcessSummary>, String> {
    state
        .terminals
        .close_terminal(&process_id)
        .await
        .map_err(|err| err.to_string())?;
    Ok(crate::terminal::list_projected_bg_processes(
        &state.terminals,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn dismiss_background_process(
    state: State<'_, AppState>,
    process_id: String,
) -> Result<Vec<BackgroundProcessSummary>, String> {
    let _ = state.terminals.close_terminal(&process_id).await;
    Ok(crate::terminal::list_projected_bg_processes(
        &state.terminals,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn terminal_list_shells(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<Vec<ShellProfile>, String> {
    let do_refresh = refresh.unwrap_or(false);
    run_blocking(&state, move |state| {
        Ok(crate::terminal::list_shells_impl(&state, do_refresh))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub fn terminal_list(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<Vec<TerminalMeta>, String> {
    Ok(state.terminals.list(project_id.as_deref()))
}

#[tauri::command]
#[specta::specta]
pub async fn terminal_create(
    state: State<'_, AppState>,
    input: crate::terminal::TerminalCreateInput,
) -> Result<TerminalMeta, String> {
    run_blocking(&state, move |state| {
        crate::terminal::create_user_terminal_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub fn terminal_attach(
    state: State<'_, AppState>,
    terminal_id: String,
    cols: u16,
    rows: u16,
    on_event: Channel<TerminalStreamEvent>,
) -> Result<TerminalMeta, String> {
    crate::terminal::attach_terminal_impl(&state, &terminal_id, cols, rows, on_event)
}

#[tauri::command]
#[specta::specta]
pub fn terminal_detach(state: State<'_, AppState>, terminal_id: String) -> Result<(), String> {
    state
        .terminals
        .detach_stream(&terminal_id)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn terminal_write_user(
    state: State<'_, AppState>,
    terminal_id: String,
    data: String,
    expected_epoch: Option<u32>,
) -> Result<(), String> {
    state
        .terminals
        .dispatch_user_input(&terminal_id, expected_epoch.map(u64::from), data.as_bytes())
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn terminal_resize(
    state: State<'_, AppState>,
    terminal_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    state
        .terminals
        .resize(&terminal_id, TerminalSize { cols, rows })
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn terminal_ack(
    state: State<'_, AppState>,
    terminal_id: String,
    seq: u32,
    acked_bytes: u32,
) -> Result<(), String> {
    state
        .terminals
        .ack_stream(&terminal_id, u64::from(seq), acked_bytes)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn terminal_take_control(
    state: State<'_, AppState>,
    terminal_id: String,
) -> Result<TerminalMeta, String> {
    state
        .terminals
        .take_control(&terminal_id)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn terminal_hand_back(
    state: State<'_, AppState>,
    terminal_id: String,
    session_id: String,
) -> Result<TerminalMeta, String> {
    state
        .terminals
        .hand_back_to_agent(&terminal_id, &session_id)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn terminal_set_share(
    state: State<'_, AppState>,
    terminal_id: String,
    allow_agent_observe: bool,
) -> Result<TerminalMeta, String> {
    state
        .terminals
        .set_user_share_with_agent(&terminal_id, allow_agent_observe)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn terminal_signal(
    state: State<'_, AppState>,
    terminal_id: String,
    action: String,
) -> Result<(), String> {
    let sig = crate::terminal::parse_terminal_signal(&action)?;
    state
        .terminals
        .send_signal(&terminal_id, sig)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn terminal_close(state: State<'_, AppState>, terminal_id: String) -> Result<(), String> {
    state
        .terminals
        .close_terminal(&terminal_id)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn get_terminal_config(state: State<'_, AppState>) -> Result<TerminalToolConfig, String> {
    Ok(crate::terminal::load_terminal_config(&state.db))
}

#[tauri::command]
#[specta::specta]
pub fn update_terminal_config(
    state: State<'_, AppState>,
    config: TerminalToolConfig,
) -> Result<TerminalToolConfig, String> {
    crate::terminal::save_terminal_config(&state.db, &config)
}

#[tauri::command]
#[specta::specta]
pub async fn relaunch_app(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    relaunch_app_impl(&app, &state).await
}

#[tauri::command]
#[specta::specta]
pub fn finish_startup(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    finish_startup_impl(&app, &state);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn get_web_search_config(
    state: State<'_, AppState>,
) -> Result<WebSearchConfigView, String> {
    run_blocking(&state, move |state| get_web_search_config_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_web_search_config(
    state: State<'_, AppState>,
    input: SaveWebSearchConfigInput,
) -> Result<WebSearchConfigView, String> {
    run_blocking(&state, move |state| {
        save_web_search_config_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_subagent_role_routes(
    state: State<'_, AppState>,
) -> Result<SubagentRoleRoutesView, String> {
    run_blocking(&state, move |state| get_subagent_role_routes_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_subagent_role_routes(
    state: State<'_, AppState>,
    input: SaveSubagentRoleRoutesInput,
) -> Result<SubagentRoleRoutesView, String> {
    run_blocking(&state, move |state| {
        save_subagent_role_routes_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_acp_runtime_status(
    state: State<'_, AppState>,
) -> Result<AcpRuntimeStatus, String> {
    Ok(state.acp.status(&state.db).await)
}

#[tauri::command]
#[specta::specta]
pub async fn refresh_acp_models(state: State<'_, AppState>) -> Result<Vec<CatalogModel>, String> {
    state.acp.refresh_models(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn start_acp_login(state: State<'_, AppState>) -> Result<AcpLoginOutcome, String> {
    state.acp.start_login(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn set_acp_binary_path(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<AcpRuntimeStatus, String> {
    state
        .acp
        .set_custom_binary_path(&state.db, path.as_deref())
        .await
}

pub(crate) async fn update_lsp_config_impl(
    state: &AppState,
    config: LspConfig,
) -> Result<LspStatusOverview, String> {
    let mut normalized_overrides = BTreeMap::new();
    for (lang, raw_path) in config.binary_overrides {
        let trimmed = raw_path.trim();
        if !trimmed.is_empty() {
            if trimmed.chars().any(char::is_control) {
                return Err(format!(
                    "Invalid LSP binary path for {}: control characters are not allowed.",
                    lang.display_name()
                ));
            }
            normalized_overrides.insert(lang, trimmed.to_string());
        }
    }
    let normalized = LspConfig {
        enabled: config.enabled,
        auto_diagnostics: config.auto_diagnostics,
        binary_overrides: normalized_overrides,
    };
    let value = serde_json::to_value(&normalized).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(LSP_CONFIG_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;
    state.lsp.set_config(normalized).await;
    Ok(state.lsp.status().await)
}

#[tauri::command]
#[specta::specta]
pub async fn get_lsp_status(state: State<'_, AppState>) -> Result<LspStatusOverview, String> {
    Ok(state.lsp.status().await)
}

#[tauri::command]
#[specta::specta]
pub async fn update_lsp_config(
    state: State<'_, AppState>,
    config: LspConfig,
) -> Result<LspStatusOverview, String> {
    update_lsp_config_impl(&state, config).await
}

pub(crate) async fn update_browser_config_impl(
    state: &AppState,
    config: BrowserConfig,
) -> Result<BrowserRuntimeStatus, String> {
    let custom_binary_path = match config.custom_binary_path {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().any(char::is_control) {
                return Err(
                    "Invalid browser binary path: control characters are not allowed.".to_string(),
                );
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    };
    let normalized = BrowserConfig {
        enabled: config.enabled,
        headless: config.headless,
        allow_localhost: config.allow_localhost,
        profile_mode: config.profile_mode,
        custom_binary_path,
    };
    let value = serde_json::to_value(&normalized).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(BROWSER_CONFIG_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;
    state.browser.set_config(normalized).await;
    Ok(state.browser.status().await)
}

#[tauri::command]
#[specta::specta]
pub async fn get_browser_runtime_status(
    state: State<'_, AppState>,
) -> Result<BrowserRuntimeStatus, String> {
    Ok(state.browser.status().await)
}

#[tauri::command]
#[specta::specta]
pub async fn update_browser_config(
    state: State<'_, AppState>,
    config: BrowserConfig,
) -> Result<BrowserRuntimeStatus, String> {
    update_browser_config_impl(&state, config).await
}

pub(crate) async fn clear_browser_profile_data_impl(
    state: &AppState,
) -> Result<BrowserRuntimeStatus, String> {
    let active_ids: Vec<String> = state
        .browser
        .status()
        .await
        .active_sessions
        .into_iter()
        .map(|s| s.session_id)
        .collect();
    for sid in &active_ids {
        state.stop_browser_screencast_task(sid).await;
    }
    state
        .browser
        .clear_persistent_profile_data()
        .await
        .map_err(|err| err.to_string())?;
    for sid in active_ids {
        state.emit_ui_event(
            BROWSER_STATE_CHANGED_EVENT,
            &BrowserStateChangedPayload {
                session_id: sid,
                active: false,
                current_url: None,
            },
        );
    }
    Ok(state.browser.status().await)
}

#[tauri::command]
#[specta::specta]
pub async fn clear_browser_profile_data(
    state: State<'_, AppState>,
) -> Result<BrowserRuntimeStatus, String> {
    clear_browser_profile_data_impl(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn close_session_browser(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<BrowserRuntimeStatus, String> {
    let trimmed = session_id.trim();
    if !trimmed.is_empty() {
        state.stop_browser_screencast_task(trimmed).await;
        let closed = state.browser.close_session(trimmed).await;
        if closed {
            state.emit_ui_event(
                BROWSER_STATE_CHANGED_EVENT,
                &BrowserStateChangedPayload {
                    session_id: trimmed.to_string(),
                    active: false,
                    current_url: None,
                },
            );
        }
    }
    Ok(state.browser.status().await)
}

#[tauri::command]
#[specta::specta]
pub async fn start_browser_screencast(
    state: State<'_, AppState>,
    session_id: String,
    max_width: Option<u32>,
    max_height: Option<u32>,
) -> Result<seri_tools::BrowserViewportState, String> {
    let trimmed = session_id.trim().to_string();
    if trimmed.is_empty() {
        return Err("Session ID is required to start browser screencast.".to_string());
    }
    state.stop_browser_screencast_task(&trimmed).await;

    let (viewport, mut rx, initial_frame) = state
        .browser
        .start_screencast(&trimmed, max_width, max_height, Some(86))
        .await
        .map_err(|err| err.to_string())?;

    if let Some(frame) = initial_frame {
        state.emit_ui_event(BROWSER_SCREENCAST_FRAME_EVENT, &frame);
    }

    let forward_state = state.inner().clone();
    let forward_sid = trimmed.clone();
    let handle = tokio::spawn(async move {
        let min_interval = std::time::Duration::from_millis(16);
        let mut last_emit = std::time::Instant::now()
            .checked_sub(min_interval)
            .unwrap_or_else(std::time::Instant::now);
        while let Some(mut raw_frame) = rx.recv().await {
            while let Ok(newer) = rx.try_recv() {
                raw_frame = newer;
            }
            let elapsed = last_emit.elapsed();
            if elapsed < min_interval {
                tokio::time::sleep(min_interval - elapsed).await;
                while let Ok(newer) = rx.try_recv() {
                    raw_frame = newer;
                }
            }
            let frame = forward_state
                .browser
                .decorate_screencast_frame(&forward_sid, raw_frame)
                .await;
            forward_state.emit_ui_event(BROWSER_SCREENCAST_FRAME_EVENT, &frame);
            last_emit = std::time::Instant::now();
        }
    });

    {
        let mut map = state.browser_screencast_tasks.lock().await;
        map.insert(trimmed, handle);
    }

    Ok(viewport)
}

#[tauri::command]
#[specta::specta]
pub async fn stop_browser_screencast(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), String> {
    let trimmed = session_id.trim();
    if !trimmed.is_empty() {
        state.stop_browser_screencast_task(trimmed).await;
        state.browser.stop_screencast(trimmed).await;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn browser_navigate_url(
    state: State<'_, AppState>,
    session_id: String,
    url: String,
) -> Result<seri_tools::BrowserViewportState, String> {
    let trimmed_sid = session_id.trim();
    if trimmed_sid.is_empty() {
        return Err("Session ID is required.".to_string());
    }
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return Err("URL is required.".to_string());
    }
    let cancel = CancellationToken::new();
    let (viewport, frame) = state
        .browser
        .navigate_user_url(trimmed_sid, trimmed_url, &cancel)
        .await
        .map_err(|err| err.to_string())?;
    if let Some(f) = frame {
        state.emit_ui_event(BROWSER_SCREENCAST_FRAME_EVENT, &f);
    }
    Ok(viewport)
}

#[tauri::command]
#[specta::specta]
pub async fn browser_navigate_history(
    state: State<'_, AppState>,
    session_id: String,
    direction: seri_tools::BrowserNavDirection,
) -> Result<seri_tools::BrowserViewportState, String> {
    let trimmed_sid = session_id.trim();
    if trimmed_sid.is_empty() {
        return Err("Session ID is required.".to_string());
    }
    let (viewport, frame) = state
        .browser
        .navigate_history(trimmed_sid, direction)
        .await
        .map_err(|err| err.to_string())?;
    if let Some(f) = frame {
        state.emit_ui_event(BROWSER_SCREENCAST_FRAME_EVENT, &f);
    }
    Ok(viewport)
}

#[tauri::command]
#[specta::specta]
pub async fn browser_dispatch_input(
    state: State<'_, AppState>,
    session_id: String,
    event: seri_tools::BrowserInputEvent,
) -> Result<(), String> {
    let trimmed_sid = session_id.trim();
    if trimmed_sid.is_empty() {
        return Err("Session ID is required.".to_string());
    }
    state
        .browser
        .dispatch_input(trimmed_sid, &event)
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn browser_resize_viewport(
    state: State<'_, AppState>,
    session_id: String,
    width: u32,
    height: u32,
) -> Result<seri_tools::BrowserViewportState, String> {
    let trimmed_sid = session_id.trim();
    if trimmed_sid.is_empty() {
        return Err("Session ID is required.".to_string());
    }
    let (viewport, frame) = state
        .browser
        .resize_viewport(trimmed_sid, width, height, Some(86))
        .await
        .map_err(|err| err.to_string())?;
    if let Some(f) = frame {
        state.emit_ui_event(BROWSER_SCREENCAST_FRAME_EVENT, &f);
    }
    Ok(viewport)
}

#[tauri::command]
#[specta::specta]
pub async fn compile_reflex_from_session(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<seri_core::CompiledReflexDraft, String> {
    run_blocking(&state, move |state| {
        crate::reflex::compile_reflex_from_session_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_reflexes(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<Vec<seri_storage::models::ReflexRecord>, String> {
    run_blocking(&state, move |state| {
        crate::reflex::list_reflexes_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_reflex(
    state: State<'_, AppState>,
    input: seri_storage::models::SaveReflexInput,
) -> Result<seri_storage::models::ReflexRecord, String> {
    run_blocking(&state, move |state| {
        crate::reflex::save_reflex_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_reflex(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        crate::reflex::delete_reflex_impl(&state, &id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn run_reflex(
    state: State<'_, AppState>,
    input: crate::reflex::RunReflexInput,
) -> Result<seri_storage::models::ReflexRunRecord, String> {
    crate::reflex::run_reflex_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_reflex_run(state: State<'_, AppState>, run_id: String) -> Result<bool, String> {
    Ok(crate::reflex::cancel_reflex_run_impl(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub async fn list_reflex_runs(
    state: State<'_, AppState>,
    reflex_id: String,
    limit: Option<u32>,
) -> Result<Vec<seri_storage::models::ReflexRunRecord>, String> {
    run_blocking(&state, move |state| {
        crate::reflex::list_reflex_runs_impl(&state, &reflex_id, limit)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_reflex_suggestions(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<seri_core::ReflexSuggestion>, String> {
    run_blocking(&state, move |state| {
        crate::reflex::list_reflex_suggestions_impl(&state, &project_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn dismiss_reflex_suggestion(
    state: State<'_, AppState>,
    project_id: String,
    signature: String,
) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        crate::reflex::dismiss_reflex_suggestion_impl(&state, &project_id, &signature)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn apply_reflex_overlay(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<seri_storage::models::ReflexRunRecord, String> {
    run_blocking(&state, move |state| {
        crate::reflex::apply_reflex_overlay_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn discard_reflex_overlay(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<seri_storage::models::ReflexRunRecord, String> {
    run_blocking(&state, move |state| {
        crate::reflex::discard_reflex_overlay_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_execution_modes() -> Result<Vec<seri_core::ExecutionModeSpec>, String> {
    Ok(crate::arena::list_execution_modes_impl())
}

#[tauri::command]
#[specta::specta]
pub async fn get_arena_defaults(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<crate::arena::ArenaDefaultsConfig, String> {
    run_blocking(&state, move |state| {
        crate::arena::get_arena_defaults_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_arena_defaults(
    state: State<'_, AppState>,
    project_id: Option<String>,
    config: crate::arena::ArenaDefaultsConfig,
) -> Result<crate::arena::ArenaDefaultsConfig, String> {
    run_blocking(&state, move |state| {
        crate::arena::save_arena_defaults_impl(&state, project_id.as_deref(), config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn run_arena(
    state: State<'_, AppState>,
    input: crate::arena::RunArenaInput,
) -> Result<crate::arena::ArenaRunView, String> {
    crate::arena::run_arena_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_arena_run(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<Option<crate::arena::ArenaRunView>, String> {
    run_blocking(&state, move |state| {
        Ok(crate::arena::get_arena_run_impl(&state, &run_id))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_arena_run(state: State<'_, AppState>, run_id: String) -> Result<bool, String> {
    Ok(crate::arena::cancel_arena_run_impl(&state, &run_id))
}

#[tauri::command]
#[specta::specta]
pub async fn discard_arena_run(state: State<'_, AppState>, run_id: String) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        Ok(crate::arena::discard_arena_run_impl(&state, &run_id))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn apply_arena_lane(
    state: State<'_, AppState>,
    run_id: String,
    lane_id: String,
) -> Result<crate::arena::ApplyArenaOutcome, String> {
    run_blocking(&state, move |state| {
        crate::arena::apply_arena_lane_impl(&state, &run_id, &lane_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn graft_arena_lanes(
    state: State<'_, AppState>,
    input: crate::arena::GraftArenaInput,
) -> Result<crate::arena::ArenaRunView, String> {
    crate::arena::graft_arena_lanes_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn apply_arena_graft(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<crate::arena::ApplyArenaOutcome, String> {
    run_blocking(&state, move |state| {
        crate::arena::apply_arena_graft_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_persistent_defaults(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<crate::persistent::PersistentDefaultsConfig, String> {
    run_blocking(&state, move |state| {
        crate::persistent::get_persistent_defaults_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_persistent_defaults(
    state: State<'_, AppState>,
    project_id: Option<String>,
    config: crate::persistent::PersistentDefaultsConfig,
) -> Result<crate::persistent::PersistentDefaultsConfig, String> {
    run_blocking(&state, move |state| {
        crate::persistent::save_persistent_defaults_impl(&state, project_id.as_deref(), config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn start_persistent_run(
    app: AppHandle,
    state: State<'_, AppState>,
    input: crate::persistent::StartPersistentRunInput,
) -> Result<crate::persistent::PersistentRunView, String> {
    crate::persistent::start_persistent_run_impl(&state, Some(app), input).await
}

#[tauri::command]
#[specta::specta]
pub async fn resume_persistent_run(
    app: AppHandle,
    state: State<'_, AppState>,
    run_id: String,
    steer_note: Option<String>,
) -> Result<crate::persistent::PersistentRunView, String> {
    crate::persistent::resume_persistent_run_impl(&state, Some(app), &run_id, steer_note).await
}

#[tauri::command]
#[specta::specta]
pub async fn pause_persistent_run(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<crate::persistent::PersistentRunView, String> {
    run_blocking(&state, move |state| {
        crate::persistent::pause_persistent_run_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn steer_persistent_run(
    state: State<'_, AppState>,
    run_id: String,
    message: String,
) -> Result<crate::persistent::PersistentRunView, String> {
    run_blocking(&state, move |state| {
        crate::persistent::steer_persistent_run_impl(&state, &run_id, &message)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_persistent_run(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<crate::persistent::PersistentRunView, String> {
    run_blocking(&state, move |state| {
        crate::persistent::cancel_persistent_run_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn apply_persistent_run(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<crate::persistent::ApplyPersistentOutcome, String> {
    run_blocking(&state, move |state| {
        crate::persistent::apply_persistent_run_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn discard_persistent_run(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        crate::persistent::discard_persistent_run_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_persistent_run_by_session(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<crate::persistent::PersistentRunView>, String> {
    run_blocking(&state, move |state| {
        crate::persistent::get_persistent_run_by_session_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_swarm_defaults(
    state: State<'_, AppState>,
    project_id: Option<String>,
) -> Result<crate::swarm::SwarmDefaultsConfig, String> {
    run_blocking(&state, move |state| {
        crate::swarm::get_swarm_defaults_impl(&state, project_id.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_swarm_defaults(
    state: State<'_, AppState>,
    project_id: Option<String>,
    config: crate::swarm::SwarmDefaultsConfig,
) -> Result<crate::swarm::SwarmDefaultsConfig, String> {
    run_blocking(&state, move |state| {
        crate::swarm::save_swarm_defaults_impl(&state, project_id.as_deref(), config)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn run_swarm(
    app: AppHandle,
    state: State<'_, AppState>,
    input: crate::swarm::RunSwarmInput,
) -> Result<crate::swarm::SwarmRunView, String> {
    crate::swarm::run_swarm_impl(&state, Some(app), input).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_swarm_run(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<crate::swarm::SwarmRunView, String> {
    run_blocking(&state, move |state| {
        crate::swarm::cancel_swarm_run_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_swarm_worker(
    state: State<'_, AppState>,
    run_id: String,
    worker_id: String,
) -> Result<crate::swarm::SwarmRunView, String> {
    run_blocking(&state, move |state| {
        crate::swarm::cancel_swarm_worker_impl(&state, &run_id, &worker_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn send_swarm_message(
    state: State<'_, AppState>,
    run_id: String,
    target_handle: String,
    body: String,
) -> Result<crate::swarm::SwarmRunView, String> {
    run_blocking(&state, move |state| {
        crate::swarm::send_swarm_message_impl(&state, &run_id, &target_handle, &body)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn apply_swarm_run(
    state: State<'_, AppState>,
    run_id: String,
) -> Result<crate::swarm::ApplySwarmOutcome, String> {
    run_blocking(&state, move |state| {
        crate::swarm::apply_swarm_run_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn discard_swarm_run(state: State<'_, AppState>, run_id: String) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        crate::swarm::discard_swarm_run_impl(&state, &run_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_swarm_run_by_session(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<crate::swarm::SwarmRunView>, String> {
    run_blocking(&state, move |state| {
        crate::swarm::get_swarm_run_by_session_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_voice_config(
    state: State<'_, AppState>,
) -> Result<seri_voice::VoiceConfigView, String> {
    crate::voice::get_voice_config_impl(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn save_voice_config(
    state: State<'_, AppState>,
    input: seri_voice::SaveVoiceConfigInput,
) -> Result<seri_voice::VoiceConfigView, String> {
    crate::voice::save_voice_config_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_audio_input_devices(
    state: State<'_, AppState>,
) -> Result<Vec<seri_voice::AudioInputDeviceView>, String> {
    run_blocking(&state, move |state| {
        crate::voice::list_audio_input_devices_impl(&state)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_voice_session_state(
    state: State<'_, AppState>,
) -> Result<seri_voice::VoiceSessionState, String> {
    Ok(crate::voice::get_voice_session_state_impl(&state).await)
}

#[tauri::command]
#[specta::specta]
pub async fn start_voice_recording(
    state: State<'_, AppState>,
) -> Result<seri_voice::VoiceSessionState, String> {
    crate::voice::start_voice_recording_impl(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn stop_voice_recording(
    state: State<'_, AppState>,
) -> Result<seri_voice::VoiceTranscriptionResult, String> {
    crate::voice::stop_voice_recording_impl(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_voice_recording(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(crate::voice::cancel_voice_recording_impl(&state).await)
}

#[tauri::command]
#[specta::specta]
pub async fn download_voice_model(
    state: State<'_, AppState>,
    model: seri_voice::LocalWhisperModelId,
) -> Result<seri_voice::VoiceConfigView, String> {
    crate::voice::download_voice_model_impl(&state, model).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_voice_download(
    state: State<'_, AppState>,
    model: Option<seri_voice::LocalWhisperModelId>,
) -> Result<bool, String> {
    Ok(crate::voice::cancel_voice_download_impl(&state, model))
}

#[tauri::command]
#[specta::specta]
pub async fn delete_voice_model(
    state: State<'_, AppState>,
    model: seri_voice::LocalWhisperModelId,
) -> Result<seri_voice::VoiceConfigView, String> {
    crate::voice::delete_voice_model_impl(&state, model).await
}

#[tauri::command]
#[specta::specta]
pub async fn unload_voice_model(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(crate::voice::unload_voice_model_impl(&state).await)
}

#[tauri::command]
#[specta::specta]
pub async fn list_connectors_overview(
    state: State<'_, AppState>,
) -> Result<seri_connectors::ConnectorOverview, String> {
    run_blocking(&state, |state| {
        crate::connectors::list_connectors_overview_impl(&state)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn start_connector_oauth(
    app: AppHandle,
    state: State<'_, AppState>,
    input: crate::connectors::StartConnectorOAuthInput,
) -> Result<seri_connectors::ConnectorAccountView, String> {
    let app_handle = app.clone();
    crate::connectors::start_connector_oauth_impl(&state, input, move |url| {
        try_open_browser_url(&app_handle, url);
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn connect_connector_secret(
    state: State<'_, AppState>,
    input: crate::connectors::ConnectConnectorSecretInput,
) -> Result<seri_connectors::ConnectorAccountView, String> {
    crate::connectors::connect_connector_secret_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn import_connector_local(
    state: State<'_, AppState>,
    input: crate::connectors::ImportConnectorLocalInput,
) -> Result<seri_connectors::ConnectorAccountView, String> {
    crate::connectors::import_connector_local_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_connector_auth(
    state: State<'_, AppState>,
    connector_id: String,
) -> Result<bool, String> {
    Ok(crate::connectors::cancel_connector_auth_impl(
        &state,
        &connector_id,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn test_connector_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<seri_connectors::ConnectorHealthResult, String> {
    crate::connectors::test_connector_account_impl(&state, &account_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_connector_account(
    state: State<'_, AppState>,
    input: crate::connectors::UpdateConnectorAccountCmdInput,
) -> Result<seri_connectors::ConnectorAccountView, String> {
    let updated = run_blocking(&state, move |state| {
        crate::connectors::update_connector_account_impl(&state, input)
    })
    .await?;
    state.reconcile_connectors().await;
    Ok(updated)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_connector_account(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<bool, String> {
    crate::connectors::delete_connector_account_impl(&state, &account_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn upsert_connector_binding(
    state: State<'_, AppState>,
    input: seri_storage::models::UpsertConnectorBindingInput,
) -> Result<seri_storage::models::ConnectorBindingRecord, String> {
    let saved = run_blocking(&state, move |state| {
        crate::connectors::upsert_connector_binding_impl(&state, input)
    })
    .await?;
    state.reconcile_connectors().await;
    Ok(saved)
}

#[tauri::command]
#[specta::specta]
pub async fn delete_connector_binding(
    state: State<'_, AppState>,
    binding_id: String,
) -> Result<bool, String> {
    let deleted = run_blocking(&state, move |state| {
        crate::connectors::delete_connector_binding_impl(&state, &binding_id)
    })
    .await?;
    state.reconcile_connectors().await;
    Ok(deleted)
}

#[tauri::command]
#[specta::specta]
pub async fn list_connector_tools(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<Vec<seri_connectors::ConnectorToolView>, String> {
    crate::connectors::list_connector_tools_impl(&state, &account_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn start_connector_pairing(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<seri_connectors::PairingChallengeView, String> {
    crate::connectors::start_connector_pairing_impl(&state, &account_id).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_pending_pairings(
    state: State<'_, AppState>,
) -> Result<Vec<seri_connectors::PendingPairingCandidate>, String> {
    Ok(crate::connectors::list_pending_pairings_impl(&state))
}

#[tauri::command]
#[specta::specta]
pub async fn confirm_connector_pairing(
    state: State<'_, AppState>,
    account_id: String,
    sender_id: String,
    project_id: Option<String>,
) -> Result<seri_storage::models::ConnectorBindingRecord, String> {
    crate::connectors::confirm_connector_pairing_impl(
        &state,
        &account_id,
        &sender_id,
        project_id.as_deref(),
    )
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn attach_integration_thread(
    state: State<'_, AppState>,
    input: crate::connectors::AttachIntegrationThreadInput,
) -> Result<seri_storage::models::SessionSummary, String> {
    crate::connectors::attach_integration_thread_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_integration_thread(
    state: State<'_, AppState>,
    input: crate::connectors::UpdateIntegrationThreadCmdInput,
) -> Result<seri_storage::models::SessionSummary, String> {
    run_blocking(&state, move |state| {
        crate::connectors::update_integration_thread_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn mark_integration_thread_read(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<seri_storage::models::SessionSummary, String> {
    run_blocking(&state, move |state| {
        crate::connectors::mark_integration_thread_read_impl(&state, &session_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn list_tree_blueprints(
    state: State<'_, AppState>,
) -> Result<Vec<seri_storage::models::TreeBlueprint>, String> {
    run_blocking(&state, move |state| {
        crate::connectors::list_tree_blueprints_impl(&state)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_tree_blueprint_from_session(
    state: State<'_, AppState>,
    input: crate::connectors::SaveTreeBlueprintInput,
) -> Result<seri_storage::models::TreeBlueprint, String> {
    run_blocking(&state, move |state| {
        crate::connectors::save_tree_blueprint_from_session_impl(&state, input)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn instantiate_tree_blueprint(
    state: State<'_, AppState>,
    input: crate::connectors::InstantiateTreeBlueprintInput,
) -> Result<seri_storage::models::InstantiateTreeBlueprintResult, String> {
    crate::connectors::instantiate_tree_blueprint_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn delete_tree_blueprint(
    state: State<'_, AppState>,
    blueprint_id: String,
) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        crate::connectors::delete_tree_blueprint_impl(&state, &blueprint_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_remote_host_status(
    state: State<'_, AppState>,
) -> Result<seri_remote::RemoteHostStatus, String> {
    run_blocking(&state, |state| {
        Ok(crate::remote::get_remote_host_status_impl(&state))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn set_remote_host_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<seri_remote::RemoteHostStatus, String> {
    crate::remote::set_remote_host_enabled_impl(&state, enabled).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_remote_host_config(
    state: State<'_, AppState>,
    input: seri_remote::UpdateRemoteConfigInput,
) -> Result<seri_remote::RemoteHostStatus, String> {
    crate::remote::update_remote_host_config_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn start_remote_pairing(
    state: State<'_, AppState>,
) -> Result<seri_remote::RemotePairingChallenge, String> {
    crate::remote::start_remote_pairing_impl(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_remote_pairing(state: State<'_, AppState>) -> Result<(), String> {
    crate::remote::cancel_remote_pairing_impl(&state);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn confirm_remote_pairing(
    state: State<'_, AppState>,
    request_id: String,
    device_name: Option<String>,
) -> Result<seri_storage::models::PairedDeviceRecord, String> {
    run_blocking(&state, move |state| {
        crate::remote::confirm_remote_pairing_impl(&state, &request_id, device_name.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn reject_remote_pairing(
    state: State<'_, AppState>,
    request_id: String,
) -> Result<bool, String> {
    Ok(crate::remote::reject_remote_pairing_impl(
        &state,
        &request_id,
    ))
}

#[tauri::command]
#[specta::specta]
pub async fn rename_paired_device(
    state: State<'_, AppState>,
    device_id: String,
    name: String,
) -> Result<seri_storage::models::PairedDeviceRecord, String> {
    run_blocking(&state, move |state| {
        crate::remote::rename_paired_device_impl(&state, &device_id, &name)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn revoke_paired_device(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        crate::remote::revoke_paired_device_impl(&state, &device_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_sync_status(
    state: State<'_, AppState>,
) -> Result<seri_sync::SyncStatusView, String> {
    run_blocking(&state, |state| crate::sync::get_sync_status_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn initialize_sync_vault(
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> Result<seri_sync::InitSyncVaultResult, String> {
    run_blocking(&state, move |state| {
        crate::sync::initialize_sync_vault_impl(&state, device_name.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn join_sync_vault(
    state: State<'_, AppState>,
    vault_id: String,
    recovery_code: String,
    device_name: Option<String>,
) -> Result<seri_sync::SyncStatusView, String> {
    run_blocking(&state, move |state| {
        crate::sync::join_sync_vault_impl(&state, &vault_id, &recovery_code, device_name.as_deref())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn get_sync_recovery_code(state: State<'_, AppState>) -> Result<String, String> {
    run_blocking(&state, |state| {
        crate::sync::get_sync_recovery_code_impl(&state)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn bind_project_local_roots(
    state: State<'_, AppState>,
    project_id: String,
    roots: Vec<String>,
) -> Result<Project, String> {
    run_blocking(&state, move |state| {
        crate::sync::bind_project_local_roots_impl(&state, &project_id, roots)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn claim_schedule_ownership(
    state: State<'_, AppState>,
    schedule_id: String,
) -> Result<bool, String> {
    run_blocking(&state, move |state| {
        crate::sync::claim_schedule_ownership_impl(&state, &schedule_id)
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn claim_connector_ownership(
    state: State<'_, AppState>,
    account_id: String,
) -> Result<bool, String> {
    let claimed = run_blocking(&state, move |state| {
        crate::sync::claim_connector_ownership_impl(&state, &account_id)
    })
    .await?;
    if claimed {
        state.reconcile_connectors().await;
    }
    Ok(claimed)
}

#[tauri::command]
#[specta::specta]
pub async fn probe_sync_folder(folder_path: String) -> Result<seri_sync::SyncFolderProbe, String> {
    tokio::task::spawn_blocking(move || crate::sync::probe_sync_folder_impl(&folder_path))
        .await
        .map_err(|err| err.to_string())?
}

#[tauri::command]
#[specta::specta]
pub async fn configure_sync_folder(
    state: State<'_, AppState>,
    input: crate::sync::ConfigureSyncFolderInput,
) -> Result<crate::sync::ConfigureSyncResult, String> {
    crate::sync::configure_sync_folder_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn configure_sync_s3(
    state: State<'_, AppState>,
    input: crate::sync::ConfigureSyncS3Input,
) -> Result<crate::sync::ConfigureSyncResult, String> {
    crate::sync::configure_sync_s3_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn configure_sync_webdav(
    state: State<'_, AppState>,
    input: crate::sync::ConfigureSyncWebDavInput,
) -> Result<crate::sync::ConfigureSyncResult, String> {
    crate::sync::configure_sync_webdav_impl(&state, input).await
}

#[tauri::command]
#[specta::specta]
pub async fn configure_sync_google_drive(
    app: AppHandle,
    state: State<'_, AppState>,
    input: crate::sync::ConfigureSyncGoogleDriveInput,
) -> Result<crate::sync::ConfigureSyncResult, String> {
    let app_handle = app.clone();
    crate::sync::configure_sync_google_drive_impl(&state, input, move |url| {
        try_open_browser_url(&app_handle, url);
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_sync_google_drive_auth(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.sync_runtime.cancel_oauth())
}

#[tauri::command]
#[specta::specta]
pub async fn disable_sync(state: State<'_, AppState>) -> Result<seri_sync::SyncStatusView, String> {
    run_blocking(&state, |state| crate::sync::disable_sync_impl(&state)).await
}

#[tauri::command]
#[specta::specta]
pub async fn run_sync_now(state: State<'_, AppState>) -> Result<seri_sync::SyncRunReport, String> {
    crate::sync::run_sync_now_impl(&state).await
}

#[tauri::command]
#[specta::specta]
pub async fn start_computer_pairing(
    state: State<'_, AppState>,
) -> Result<seri_sync::ComputerPairingInvite, String> {
    crate::sync::start_computer_pairing_impl(&state, true).await
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_computer_pairing(state: State<'_, AppState>) -> Result<(), String> {
    crate::sync::cancel_computer_pairing_impl(&state).await;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn pair_with_computer(
    state: State<'_, AppState>,
    invite_code: String,
) -> Result<crate::sync::ConfigureSyncResult, String> {
    crate::sync::pair_with_computer_impl(&state, &invite_code, true).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_trusted_p2p_peers(
    state: State<'_, AppState>,
) -> Result<Vec<seri_sync::TrustedPeerRecord>, String> {
    run_blocking(&state, |state| {
        Ok(crate::sync::list_trusted_p2p_peers_impl(&state))
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_trusted_p2p_peer(
    state: State<'_, AppState>,
    node_id: String,
) -> Result<bool, String> {
    crate::sync::remove_trusted_p2p_peer_impl(&state, &node_id).await
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn try_open_browser_url(app: &AppHandle, url: &str) {
    let disabled = std::env::var("SERI_DISABLE_BROWSER_OPEN")
        .map(|v| {
            let trimmed = v.trim();
            trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false);
    if disabled {
        return;
    }
    let _ = app.opener().open_url(url, None::<&str>);
}

fn validate_http_url(label: &str, raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} cannot be empty."));
    }
    let parsed = Url::parse(trimmed).map_err(|err| format!("Invalid {label}: {err}"))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(format!("{label} must be an http(s) URL with a host."));
    }
    Ok(trimmed.trim_end_matches('/').to_string())
}

fn validate_non_empty(label: &str, raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} cannot be empty."));
    }
    Ok(trimmed.to_string())
}

pub(crate) fn load_grok_oauth_config_from_db(
    db: &seri_storage::Database,
) -> Result<GrokOAuthConfig, String> {
    let Some(value) = db
        .get_setting(GROK_OAUTH_CONFIG_SETTING_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(GrokOAuthConfig::default());
    };
    let mut config: GrokOAuthConfig = serde_json::from_value(value).unwrap_or_default();
    config.client_version =
        seri_providers::oauth::grok::ensure_min_grok_client_version(&config.client_version);
    Ok(config)
}

pub(crate) fn load_codex_oauth_config_from_db(
    db: &seri_storage::Database,
) -> Result<CodexOAuthConfig, String> {
    let Some(value) = db
        .get_setting(CODEX_OAUTH_CONFIG_SETTING_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(CodexOAuthConfig::default());
    };
    Ok(serde_json::from_value(value).unwrap_or_default())
}

pub(crate) fn load_grok_oauth_config(state: &AppState) -> Result<GrokOAuthConfig, String> {
    load_grok_oauth_config_from_db(&state.db)
}

pub(crate) fn load_codex_oauth_config(state: &AppState) -> Result<CodexOAuthConfig, String> {
    load_codex_oauth_config_from_db(&state.db)
}

pub(crate) fn update_grok_oauth_config_impl(
    state: &AppState,
    config: GrokOAuthConfig,
) -> Result<GrokOAuthConfig, String> {
    let normalized = GrokOAuthConfig {
        issuer: validate_http_url("Grok issuer URL", &config.issuer)?,
        client_id: validate_non_empty("Grok client ID", &config.client_id)?,
        proxy_base_url: validate_http_url("Grok proxy base URL", &config.proxy_base_url)?,
        client_version: validate_non_empty("Grok client version", &config.client_version)?,
    };
    let value = serde_json::to_value(&normalized).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(GROK_OAUTH_CONFIG_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;
    Ok(normalized)
}

pub(crate) fn update_codex_oauth_config_impl(
    state: &AppState,
    config: CodexOAuthConfig,
) -> Result<CodexOAuthConfig, String> {
    let normalized = CodexOAuthConfig {
        issuer: validate_http_url("ChatGPT issuer URL", &config.issuer)?,
        client_id: validate_non_empty("ChatGPT client ID", &config.client_id)?,
        backend_base_url: validate_http_url("ChatGPT backend base URL", &config.backend_base_url)?,
        client_version: validate_non_empty("ChatGPT client version", &config.client_version)?,
    };
    let value = serde_json::to_value(&normalized).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(CODEX_OAUTH_CONFIG_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;
    Ok(normalized)
}

pub(crate) fn delete_local_endpoint_impl(state: &AppState, id: &str) -> Result<(), String> {
    let id = id.trim();
    state
        .db
        .delete_local_endpoint(id)
        .map_err(|err| err.to_string())?;
    if let Ok(key) = SecretKey::provider_api_key(id) {
        let _ = state.secrets.delete(&key);
    }
    state.catalog_cache.invalidate();
    Ok(())
}

pub(crate) fn get_model_visibility_impl(
    state: &AppState,
) -> Result<BTreeMap<String, bool>, String> {
    let Some(value) = state
        .db
        .get_setting(MODEL_VISIBILITY_SETTING_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(BTreeMap::new());
    };
    let parsed: BTreeMap<String, bool> = serde_json::from_value(value).unwrap_or_default();
    Ok(parsed)
}

pub(crate) fn update_model_visibility_impl(
    state: &AppState,
    updates: BTreeMap<String, bool>,
) -> Result<BTreeMap<String, bool>, String> {
    let mut current = get_model_visibility_impl(state)?;
    for (key, enabled) in updates {
        let trimmed = key.trim();
        if trimmed.is_empty() {
            continue;
        }
        current.insert(trimmed.to_string(), enabled);
    }
    let value = serde_json::to_value(&current).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(MODEL_VISIBILITY_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;
    Ok(current)
}

pub(crate) fn ollama_endpoint_ids(db: &seri_storage::Database) -> HashSet<String> {
    db.list_local_endpoints()
        .unwrap_or_default()
        .into_iter()
        .filter(|ep| ep.preset == LocalPreset::Ollama)
        .map(|ep| ep.id)
        .collect()
}

pub(crate) fn load_catalog_with_cached_overlays(
    db: &seri_storage::Database,
) -> Option<CatalogService> {
    let mut catalog = CatalogService::load_from_db(db).ok()?;
    if let Some(models) = load_cached_subscription_models(db, GROK_SUB_CATALOG_CACHE_KEY) {
        apply_grok_catalog_overlay(&mut catalog, models);
    }
    if let Some(models) = load_cached_subscription_models(db, CODEX_SUB_CATALOG_CACHE_KEY) {
        apply_codex_catalog_overlay(&mut catalog, models);
    }
    let local_models = load_cached_local_models(db);
    if !local_models.is_empty() {
        catalog.apply_local_models(local_models);
    }
    Some(catalog)
}

fn load_cached_subscription_models(
    db: &seri_storage::Database,
    setting_key: &str,
) -> Option<Vec<CatalogModel>> {
    let value = db.get_setting(setting_key).ok().flatten()?;
    let models: Vec<CatalogModel> = serde_json::from_value(value).ok()?;
    (!models.is_empty()).then_some(models)
}

fn save_cached_subscription_models(
    db: &seri_storage::Database,
    setting_key: &str,
    models: &[CatalogModel],
) {
    if models.is_empty() {
        return;
    }
    if let Ok(value) = serde_json::to_value(models) {
        let _ = db.set_setting(setting_key, &value);
    }
}

fn enabled_local_endpoint_ids(db: &seri_storage::Database) -> HashSet<String> {
    db.list_local_endpoints()
        .unwrap_or_default()
        .into_iter()
        .filter(|ep| ep.enabled)
        .map(|ep| ep.id)
        .collect()
}

fn local_models_from_discoveries(discoveries: &[LocalEndpointDiscovery]) -> Vec<CatalogModel> {
    discoveries
        .iter()
        .filter(|d| d.endpoint.enabled && d.status == LocalHealthStatus::Online)
        .flat_map(|d| d.models.iter().cloned())
        .collect()
}

fn load_cached_local_models(db: &seri_storage::Database) -> Vec<CatalogModel> {
    let enabled_ids = enabled_local_endpoint_ids(db);
    if enabled_ids.is_empty() {
        return Vec::new();
    }
    let Some(value) = db.get_setting(LOCAL_CATALOG_CACHE_KEY).ok().flatten() else {
        return Vec::new();
    };
    let models: Vec<CatalogModel> = serde_json::from_value(value).unwrap_or_default();
    models
        .into_iter()
        .filter(|m| enabled_ids.contains(&m.provider_id))
        .collect()
}

fn save_cached_local_models(db: &seri_storage::Database, models: &[CatalogModel]) {
    if let Ok(value) = serde_json::to_value(models) {
        let _ = db.set_setting(LOCAL_CATALOG_CACHE_KEY, &value);
    }
}

fn finalize_catalog_models(state: &AppState, catalog: CatalogService) -> Vec<CatalogModel> {
    let mut models = catalog.models();
    let ollama_ids = ollama_endpoint_ids(&state.db);
    enrich_catalog_models(&mut models, &ollama_ids);
    let acp_models = AcpRuntimeManager::load_cached_models(&state.db);
    models.extend(acp_models);
    models
}

async fn refresh_local_catalog_background(state: AppState, prev_local_models: Vec<CatalogModel>) {
    let Ok(discoveries) = state
        .local_runtime
        .discover_all(&state.db, Some(state.secrets.as_ref()))
        .await
    else {
        return;
    };

    let enabled_ids = enabled_local_endpoint_ids(&state.db);
    let fresh_local_models: Vec<CatalogModel> = local_models_from_discoveries(&discoveries)
        .into_iter()
        .filter(|m| enabled_ids.contains(&m.provider_id))
        .collect();

    if fresh_local_models == prev_local_models {
        return;
    }

    save_cached_local_models(&state.db, &fresh_local_models);

    let Ok(mut catalog) = CatalogService::load_from_db(&state.db) else {
        state.catalog_cache.invalidate();
        return;
    };
    if resolve_subscription_account_with(&state.db, &state.oauth, GROK_PROVIDER_ID, None).is_ok() {
        if let Some(models) = load_cached_subscription_models(&state.db, GROK_SUB_CATALOG_CACHE_KEY)
        {
            apply_grok_catalog_overlay(&mut catalog, models);
        }
    }
    if resolve_subscription_account_with(&state.db, &state.oauth, CODEX_PROVIDER_ID, None).is_ok() {
        if let Some(models) =
            load_cached_subscription_models(&state.db, CODEX_SUB_CATALOG_CACHE_KEY)
        {
            apply_codex_catalog_overlay(&mut catalog, models);
        }
    }
    if !fresh_local_models.is_empty() {
        catalog.apply_local_models(fresh_local_models);
    }

    let models = finalize_catalog_models(&state, catalog);
    let gen_after = state.db.catalog_generation();
    let cached = state.catalog_cache.set_for_generation(gen_after, models);
    state.emit_ui_event(CATALOG_UPDATED_EVENT, cached.as_ref());
}

pub(crate) async fn list_catalog_models_impl(
    state: &AppState,
    refresh_remote: bool,
) -> Result<Vec<CatalogModel>, String> {
    let gen_before = state.db.catalog_generation();
    if !refresh_remote {
        if let Some(cached) = state.catalog_cache.get_for_generation(gen_before) {
            return Ok((*cached).clone());
        }
    }

    let grok_acc =
        resolve_subscription_account_with(&state.db, &state.oauth, GROK_PROVIDER_ID, None).ok();
    let codex_acc =
        resolve_subscription_account_with(&state.db, &state.oauth, CODEX_PROVIDER_ID, None).ok();

    let cached_grok = grok_acc
        .as_ref()
        .and_then(|_| load_cached_subscription_models(&state.db, GROK_SUB_CATALOG_CACHE_KEY));
    let cached_codex = codex_acc
        .as_ref()
        .and_then(|_| load_cached_subscription_models(&state.db, CODEX_SUB_CATALOG_CACHE_KEY));

    let grok_secret_id = grok_acc
        .as_ref()
        .filter(|_| refresh_remote || cached_grok.is_none())
        .map(|acc| acc.secret_id.clone());
    let codex_secret_id = codex_acc
        .as_ref()
        .filter(|_| refresh_remote || cached_codex.is_none())
        .map(|acc| acc.secret_id.clone());

    let grok_cfg = grok_secret_id
        .as_ref()
        .and_then(|_| load_grok_oauth_config(state).ok());
    let codex_cfg = codex_secret_id
        .as_ref()
        .and_then(|_| load_codex_oauth_config(state).ok());

    let base_catalog_fut = async {
        if refresh_remote {
            match refresh_models_dev_catalog(
                state.provider_client.http_client(),
                &state.db,
                None,
                now_ms(),
            )
            .await
            {
                Ok((refreshed, _)) => Ok(refreshed),
                Err(_) => CatalogService::load_from_db(&state.db).map_err(|err| err.to_string()),
            }
        } else {
            CatalogService::load_from_db(&state.db).map_err(|err| err.to_string())
        }
    };

    let grok_live_fut = async {
        let (Some(secret_id), Some(cfg)) = (grok_secret_id.as_deref(), grok_cfg.as_ref()) else {
            return None;
        };
        tokio::time::timeout(
            SUBSCRIPTION_CATALOG_FETCH_TIMEOUT,
            fetch_grok_catalog_models_for_slot(
                &state.oauth,
                secret_id,
                cfg,
                CancellationToken::new(),
            ),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .filter(|models| !models.is_empty())
    };

    let codex_live_fut = async {
        let (Some(secret_id), Some(cfg)) = (codex_secret_id.as_deref(), codex_cfg.as_ref()) else {
            return None;
        };
        tokio::time::timeout(
            SUBSCRIPTION_CATALOG_FETCH_TIMEOUT,
            fetch_codex_catalog_models_for_slot(
                &state.oauth,
                secret_id,
                cfg,
                CancellationToken::new(),
            ),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .map(|fetched| fetched.models)
        .filter(|models| !models.is_empty())
    };

    let local_live_fut = async {
        if refresh_remote {
            Some(
                state
                    .local_runtime
                    .discover_all(&state.db, Some(state.secrets.as_ref()))
                    .await,
            )
        } else {
            None
        }
    };

    let (base_catalog_res, live_grok, live_codex, live_local_opt) = tokio::join!(
        base_catalog_fut,
        grok_live_fut,
        codex_live_fut,
        local_live_fut
    );

    let mut catalog = base_catalog_res?;

    if grok_acc.is_some() {
        if let Some(models) = live_grok {
            save_cached_subscription_models(&state.db, GROK_SUB_CATALOG_CACHE_KEY, &models);
            apply_grok_catalog_overlay(&mut catalog, models);
        } else if let Some(models) = cached_grok {
            apply_grok_catalog_overlay(&mut catalog, models);
        }
    }

    if codex_acc.is_some() {
        if let Some(models) = live_codex {
            save_cached_subscription_models(&state.db, CODEX_SUB_CATALOG_CACHE_KEY, &models);
            apply_codex_catalog_overlay(&mut catalog, models);
        } else if let Some(models) = cached_codex {
            apply_codex_catalog_overlay(&mut catalog, models);
        }
    }

    let mut spawn_local_swr_prev: Option<Vec<CatalogModel>> = None;
    if let Some(discoveries_res) = live_local_opt {
        let discoveries = discoveries_res.map_err(|err| err.to_string())?;
        let fresh_local_models = local_models_from_discoveries(&discoveries);
        save_cached_local_models(&state.db, &fresh_local_models);
        apply_discoveries_to_catalog(&mut catalog, &discoveries);
    } else {
        let cached_local = load_cached_local_models(&state.db);
        if !cached_local.is_empty() {
            catalog.apply_local_models(cached_local.clone());
        }
        if !enabled_local_endpoint_ids(&state.db).is_empty() {
            spawn_local_swr_prev = Some(cached_local);
        }
    }

    let models = finalize_catalog_models(state, catalog);
    let gen_after = state.db.catalog_generation();
    let cached = state.catalog_cache.set_for_generation(gen_after, models);

    if let Some(prev_local_models) = spawn_local_swr_prev {
        let state_bg = state.clone();
        tokio::spawn(async move {
            refresh_local_catalog_background(state_bg, prev_local_models).await;
        });
    }

    Ok((*cached).clone())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_providers::OAuthGrant;
    use seri_storage::models::LocalPreset;
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[tokio::test]
    async fn provider_api_key_lifecycle_masks_shadows_and_deletes() {
        let (_dir, state) = test_state();

        let initial = list_provider_statuses_impl(&state).unwrap();
        assert_eq!(initial.len(), 7);
        assert!(initial
            .iter()
            .all(|p| !p.configured && p.masked_key.is_none()));

        let saved = add_api_key_account_impl(&state, "xai", None, "xai-secret-key-12345678", true)
            .await
            .unwrap();
        assert!(saved.validation.ok);
        assert!(!saved.validation.checked);
        let account_id = saved.account.expect("created api key account").id;

        state
            .oauth
            .save_grant(
                GROK_PROVIDER_ID,
                &OAuthGrant {
                    access_token: "tok".to_string(),
                    refresh_token: Some("rt".to_string()),
                    obtained_at_ms: 1_000,
                    expires_at_ms: None,
                    scope: None,
                    account_id: Some("acct_xai_1".to_string()),
                    plan_type: None,
                },
            )
            .unwrap();

        let after = list_provider_statuses_impl(&state).unwrap();
        let xai = after.iter().find(|p| p.id == "xai").unwrap();
        assert!(xai.configured);
        assert_eq!(xai.masked_key.as_deref(), Some("xai-...5678"));
        assert!(xai.shadowed_by_subscription);

        delete_credential_account_impl(&state, &account_id).unwrap();
        let after_delete = list_provider_statuses_impl(&state).unwrap();
        let xai_after = after_delete.iter().find(|p| p.id == "xai").unwrap();
        assert!(!xai_after.configured);
        assert!(xai_after.masked_key.is_none());
    }

    #[test]
    fn oauth_config_roundtrip_and_disconnect_work() {
        let (_dir, state) = test_state();

        let overview = list_subscriptions_overview_impl(&state).unwrap();
        assert!(!overview.grok.connected);
        assert!(!overview.codex.connected);
        assert!(overview.grok.borrowed_client_warning.is_some());
        assert!(overview.codex.borrowed_client_warning.is_some());

        let updated_grok = update_grok_oauth_config_impl(
            &state,
            GrokOAuthConfig {
                issuer: "https://auth.example.test/".to_string(),
                client_id: "custom-client".to_string(),
                proxy_base_url: "https://proxy.example.test/v1/".to_string(),
                client_version: "2.0.0".to_string(),
            },
        )
        .unwrap();
        assert_eq!(updated_grok.issuer, "https://auth.example.test");
        assert_eq!(updated_grok.proxy_base_url, "https://proxy.example.test/v1");

        let updated_codex = update_codex_oauth_config_impl(
            &state,
            CodexOAuthConfig {
                issuer: "https://codex-auth.example.test".to_string(),
                client_id: "codex-client".to_string(),
                backend_base_url: "https://backend.example.test/codex".to_string(),
                client_version: "0.200.0".to_string(),
            },
        )
        .unwrap();
        assert_eq!(updated_codex.client_id, "codex-client");

        let reloaded = list_subscriptions_overview_impl(&state).unwrap();
        assert_eq!(reloaded.grok_config, updated_grok);
        assert_eq!(reloaded.codex_config, updated_codex);

        let err = update_grok_oauth_config_impl(
            &state,
            GrokOAuthConfig {
                issuer: "ftp://invalid".to_string(),
                ..GrokOAuthConfig::default()
            },
        )
        .unwrap_err();
        assert!(err.contains("http(s)"));
    }

    #[tokio::test]
    async fn local_endpoint_delete_cleans_associated_secret_and_catalog_loads_offline() {
        let (_dir, state) = test_state();

        let ep = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Custom Local".to_string(),
                preset: LocalPreset::Custom,
                base_url: "http://127.0.0.1:8000/v1".to_string(),
            })
            .unwrap();

        let res = add_api_key_account_impl(&state, &ep.id, None, "local-secret-12345", true)
            .await
            .unwrap();
        assert!(res.validation.ok);

        let key = SecretKey::provider_api_key(&ep.id).unwrap();
        assert!(state.secrets.has(&key).unwrap());

        delete_local_endpoint_impl(&state, &ep.id).unwrap();
        assert!(!state.secrets.has(&key).unwrap());

        let models = list_catalog_models_impl(&state, false).await.unwrap();
        assert!(!models.is_empty());
    }

    #[tokio::test]
    async fn subscription_catalog_models_persist_across_non_remote_loads_and_drop_on_disconnect() {
        let (_dir, state) = test_state();

        let grok_grant = OAuthGrant {
            access_token: "grok-tok-persist".to_string(),
            refresh_token: Some("grok-rt".to_string()),
            obtained_at_ms: now_ms(),
            expires_at_ms: Some(now_ms() + 3_600_000),
            scope: None,
            account_id: Some("acct_grok".to_string()),
            plan_type: Some("supergrok".to_string()),
        };
        state
            .oauth
            .save_grant_for_slot(GROK_PROVIDER_ID, &grok_grant)
            .unwrap();

        let cached_grok = vec![CatalogModel {
            provider_id: GROK_PROVIDER_ID.to_string(),
            model_id: "grok-4.7".to_string(),
            display_name: "Grok 4.7".to_string(),
            credential_kind: seri_providers::CredentialKind::Subscription,
            context_window: 500_000,
            max_output_tokens: 32_768,
            supports_tool_calling: true,
            supports_vision: true,
            reasoning: seri_providers::ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: seri_providers::ModelTier::default(),
        }];
        save_cached_subscription_models(&state.db, GROK_SUB_CATALOG_CACHE_KEY, &cached_grok);

        // Non-remote load (e.g., returning from Settings or restarting) must preserve sub models.
        let models = list_catalog_models_impl(&state, false).await.unwrap();
        let grok = models
            .iter()
            .find(|m| {
                m.provider_id == GROK_PROVIDER_ID
                    && m.model_id == "grok-4.7"
                    && m.credential_kind == seri_providers::CredentialKind::Subscription
            })
            .expect("expected cached Grok subscription model on non-remote load");
        assert_eq!(grok.context_tiers.len(), 2);
        assert_eq!(grok.context_tiers[0].tokens, 256_000);
        assert_eq!(grok.context_tiers[1].tokens, 500_000);
        assert!(grok.speed_tiers.is_empty());

        // Disconnecting the subscription removes subscription models cleanly.
        let overview = list_credential_accounts_impl(&state).unwrap();
        let grok_acc = overview
            .subscriptions
            .iter()
            .find(|acc| acc.provider_id == GROK_PROVIDER_ID)
            .expect("adopted grok subscription account");
        delete_credential_account_impl(&state, &grok_acc.id).unwrap();
        let after_disconnect = list_catalog_models_impl(&state, false).await.unwrap();
        assert!(
            !after_disconnect
                .iter()
                .any(|m| m.provider_id == GROK_PROVIDER_ID
                    && m.credential_kind == seri_providers::CredentialKind::Subscription),
            "expected disconnected Grok subscription models to disappear"
        );
    }

    #[test]
    fn model_visibility_persists_and_merges_updates_in_sqlite() {
        let (_dir, state) = test_state();

        assert!(get_model_visibility_impl(&state).unwrap().is_empty());

        let first = update_model_visibility_impl(
            &state,
            BTreeMap::from([
                ("apiKey::openrouter::openai/gpt-5.6-luna".to_string(), true),
                ("  ".to_string(), true),
            ]),
        )
        .unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(
            first.get("apiKey::openrouter::openai/gpt-5.6-luna"),
            Some(&true)
        );

        let second = update_model_visibility_impl(
            &state,
            BTreeMap::from([
                ("subscription::xai::grok-4.7".to_string(), false),
                ("apiKey::openrouter::openai/gpt-5.6-luna".to_string(), false),
            ]),
        )
        .unwrap();
        assert_eq!(second.len(), 2);
        assert_eq!(
            second.get("apiKey::openrouter::openai/gpt-5.6-luna"),
            Some(&false)
        );
        assert_eq!(second.get("subscription::xai::grok-4.7"), Some(&false));

        let reloaded = get_model_visibility_impl(&state).unwrap();
        assert_eq!(reloaded, second);
    }

    #[tokio::test]
    async fn catalog_memory_cache_serves_warm_lookups_sub_millisecond_and_invalidates() {
        let (_dir, state) = test_state();
        let gen0 = state.db.catalog_generation();
        assert!(state.catalog_cache.get_for_generation(gen0).is_none());

        let cold = list_catalog_models_impl(&state, false).await.unwrap();
        assert!(!cold.is_empty());
        let gen1 = state.db.catalog_generation();
        assert!(state.catalog_cache.get_for_generation(gen1).is_some());

        let started = std::time::Instant::now();
        let warm_arc = state
            .catalog_cache
            .get_for_generation(gen1)
            .expect("warm catalog snapshot");
        let found = warm_arc
            .iter()
            .find(|m| m.provider_id == "anthropic" && m.model_id.contains("sonnet"));
        let elapsed = started.elapsed();
        assert!(found.is_some());
        assert!(
            elapsed < std::time::Duration::from_millis(5),
            "warm Arc catalog lookup took {elapsed:?}, expected sub-millisecond"
        );

        state.catalog_cache.invalidate();
        assert!(state.catalog_cache.get_for_generation(gen1).is_none());

        let reloaded = list_catalog_models_impl(&state, false).await.unwrap();
        assert_eq!(reloaded.len(), cold.len());
    }

    #[test]
    fn validate_open_path_in_os_blocks_expanded_extensions_and_narrows_data_dir() {
        let (dir, state) = test_state();
        let project_dir = tempdir().unwrap();
        state
            .db
            .create_project(seri_storage::models::CreateProjectInput {
                name: "OpenPathTest".to_string(),
                roots: vec![project_dir.path().to_string_lossy().to_string()],
            })
            .unwrap();

        // All newly blocked launcher/script/disk-image extensions (plus mixed case) must be refused.
        for ext in [
            "url", "URL", "scf", "msix", "appx", "jar", "py", "PY", "pyw", "reg", "msc", "chm",
            "iso", "vhd", "vhdx", "desktop", "appimage", "AppImage", "workflow", "scpt", "pkg",
            "dmg", "DMG",
        ] {
            let candidate = project_dir.path().join(format!("payload.{ext}"));
            std::fs::write(&candidate, "test").unwrap();
            let err = validate_open_path_in_os(&state, &candidate.to_string_lossy())
                .expect_err(&format!("expected extension '.{ext}' to be blocked"));
            assert!(
                err.contains("executable file type"),
                "unexpected error for '.{ext}': {err}"
            );
        }

        // Direct files in data_dir (seri.db, config.json) must be refused.
        let db_path = dir.path().join("seri.db");
        assert!(db_path.exists());
        assert!(validate_open_path_in_os(&state, &db_path.to_string_lossy())
            .unwrap_err()
            .contains("outside authorized"));

        let cfg_path = dir.path().join("config.json");
        std::fs::write(&cfg_path, "{}").unwrap();
        assert!(
            validate_open_path_in_os(&state, &cfg_path.to_string_lossy())
                .unwrap_err()
                .contains("outside authorized")
        );

        // Safe viewer files inside memories/, artifacts/, and exports/ must be allowed.
        for subdir in ["memories", "artifacts", "exports"] {
            let sub = dir.path().join(subdir);
            std::fs::create_dir_all(&sub).unwrap();
            let safe_file = sub.join("report.txt");
            std::fs::write(&safe_file, "ok").unwrap();
            assert!(
                validate_open_path_in_os(&state, &safe_file.to_string_lossy()).is_ok(),
                "expected data_dir/{subdir}/report.txt to be allowed"
            );
        }
    }

    #[test]
    fn read_workspace_file_preview_resolves_relative_and_absolute_paths_and_enforces_boundary() {
        let (dir, state) = test_state();
        let project_dir = tempdir().unwrap();
        let project = state
            .db
            .create_project(seri_storage::models::CreateProjectInput {
                name: "CodePreviewTest".to_string(),
                roots: vec![project_dir.path().to_string_lossy().to_string()],
            })
            .unwrap();

        let nested = project_dir.path().join("src").join("prompt.rs");
        std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::fs::write(&nested, "pub fn hi() {\r\n    println!(\"ok\");\r\n}\r\n").unwrap();

        let rel_preview =
            read_workspace_file_preview_impl(&state, Some(&project.id), "src/prompt.rs").unwrap();
        assert_eq!(rel_preview.file_name, "prompt.rs");
        assert_eq!(rel_preview.relative_path, "src/prompt.rs");
        assert_eq!(rel_preview.language, "rust");
        assert_eq!(rel_preview.line_count, 4);
        assert!(!rel_preview.truncated);
        assert!(!rel_preview.is_binary);
        assert!(!rel_preview.content.contains('\r'));

        let abs_preview =
            read_workspace_file_preview_impl(&state, Some(&project.id), &nested.to_string_lossy())
                .unwrap();
        assert_eq!(abs_preview.relative_path, "src/prompt.rs");

        // Binary files are detected cleanly without corrupting UI state.
        let bin_file = project_dir.path().join("asset.bin");
        std::fs::write(&bin_file, [0u8, 1, 2, 3, 0, 255]).unwrap();
        let bin_preview =
            read_workspace_file_preview_impl(&state, Some(&project.id), "asset.bin").unwrap();
        assert!(bin_preview.is_binary);
        assert!(bin_preview.content.is_empty());

        // Outside workspace (e.g. seri.db) is strictly rejected.
        let db_path = dir.path().join("seri.db");
        let err =
            read_workspace_file_preview_impl(&state, Some(&project.id), &db_path.to_string_lossy())
                .unwrap_err();
        assert!(err.contains("outside authorized"), "unexpected err: {err}");
    }

    #[tokio::test]
    async fn catalog_cold_start_swr_returns_immediately_and_refreshes_local_in_background() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let (_dir, state) = test_state();

        // Bind a deliberately slow local mock OpenAI-compatible server (300ms delay)
        // so any blocking live probe during cold start would visibly blow past our budget.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server_task = tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut req_buf = [0u8; 1024];
                let _ = socket.read(&mut req_buf).await;
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                let body = r#"{"data":[{"id":"qwen2.5-local-swr","context_length":65536}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let ep = state
            .db
            .create_local_endpoint(CreateLocalEndpointInput {
                name: "Slow Local SWR".to_string(),
                preset: LocalPreset::LmStudio,
                base_url: format!("http://{addr}/v1"),
            })
            .unwrap();

        // Seed a persisted local model so we also verify cold start serves cached local models immediately.
        let stale_local = vec![CatalogModel {
            provider_id: ep.id.clone(),
            model_id: "cached-stale-local".to_string(),
            display_name: "cached-stale-local".to_string(),
            credential_kind: seri_providers::CredentialKind::Local,
            context_window: 32_768,
            max_output_tokens: 8_192,
            supports_tool_calling: true,
            supports_vision: false,
            reasoning: seri_providers::ReasoningSupport::None,
            pricing: None,
            context_tiers: Vec::new(),
            speed_tiers: Vec::new(),
            model_tier: seri_providers::ModelTier::default(),
        }];
        save_cached_local_models(&state.db, &stale_local);

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(String, serde_json::Value)>();
        state.set_ui_event_emitter(Arc::new(move |event_name, payload| {
            let _ = tx.send((event_name.to_string(), payload));
        }));

        // Cold start (`refresh_remote: false`) must return immediately without awaiting the 300ms HTTP probe.
        let started = std::time::Instant::now();
        let cold_models = list_catalog_models_impl(&state, false).await.unwrap();
        let elapsed = started.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(200),
            "cold-start SWR blocked for {elapsed:?}; expected immediate return before 300ms probe"
        );
        assert!(
            cold_models
                .iter()
                .any(|m| m.provider_id == ep.id && m.model_id == "cached-stale-local"),
            "expected persisted cached local model on immediate cold-start SWR return"
        );
        assert!(
            !cold_models
                .iter()
                .any(|m| m.provider_id == ep.id && m.model_id == "qwen2.5-local-swr"),
            "cold-start SWR should not have awaited live discovery"
        );

        // Background task completes the probe, persists updated local models, updates cache, and emits event.
        let (event_name, payload) =
            tokio::time::timeout(std::time::Duration::from_secs(3), rx.recv())
                .await
                .expect("expected seri:catalog-updated event from background SWR task")
                .expect("event channel closed unexpectedly");
        assert_eq!(event_name, CATALOG_UPDATED_EVENT);
        let emitted_models: Vec<CatalogModel> = serde_json::from_value(payload).unwrap();
        assert!(
            emitted_models
                .iter()
                .any(|m| m.provider_id == ep.id && m.model_id == "qwen2.5-local-swr"),
            "expected freshly discovered local model in seri:catalog-updated payload"
        );

        // Subsequent non-remote call serves the refreshed warm cache immediately.
        let warm_models = list_catalog_models_impl(&state, false).await.unwrap();
        assert!(
            warm_models
                .iter()
                .any(|m| m.provider_id == ep.id && m.model_id == "qwen2.5-local-swr"),
            "expected warm catalog cache to reflect background local refresh"
        );
        assert!(
            !warm_models
                .iter()
                .any(|m| m.provider_id == ep.id && m.model_id == "cached-stale-local"),
            "expected stale local model to be replaced after background refresh"
        );

        let _ = server_task.await;
    }
}
