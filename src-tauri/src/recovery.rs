use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use seri_providers::{CredentialKind, SpeedMode};
use seri_storage::models::{ActiveTurnRecord, ActiveTurnStatus, PersistentRunRecord};
use specta_typescript::Number;
use tauri::AppHandle;

use crate::chat::{
    execute_session_turn_impl, parse_credential_kind, parse_reasoning_effort, SendChatInput,
    TurnOriginMeta,
};
use crate::desktop::get_desktop_preferences_impl;
use crate::persistent::resume_persistent_run_impl;
use crate::state::AppState;

pub const RECOVERY_UPDATED_EVENT: &str = "seri:recovery-updated";
pub const WAKE_LOCK_CHANGED_EVENT: &str = "seri:wake-lock-changed";
pub const RECOVERY_CONTINUATION_PREFIX: &str = "[Resumed after restart]";
pub const RECOVERY_CONTINUATION_PROMPT: &str = "[Resumed after restart] Seri or your machine restarted while this task was in progress. Check the current workspace or browser state first, avoid repeating completed steps, and finish the task.";
pub const PERSISTENT_RECOVERY_STEER_NOTE: &str = "App or machine restarted while this run was active. Inspect current workspace state and continue from the last completed cycle without repeating completed work.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RecoveryTaskKind {
    ChatTurn,
    PersistentRun,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum RecoveryTaskStatus {
    Resuming,
    NeedsConfirmation,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryTaskView {
    pub id: String,
    pub kind: RecoveryTaskKind,
    pub session_id: String,
    pub project_id: String,
    pub session_title: String,
    pub summary: String,
    pub status: RecoveryTaskStatus,
    pub last_tool_name: Option<String>,
    pub reason: Option<String>,
    #[specta(type = Number)]
    pub interrupted_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStateSnapshot {
    pub tasks: Vec<RecoveryTaskView>,
    pub wake_lock_active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WakeLockChangedPayload {
    pub active: bool,
    pub active_count: u32,
}

#[derive(Clone, Default)]
pub struct RecoveryManager {
    tasks: Arc<Mutex<HashMap<String, RecoveryTaskView>>>,
}

impl RecoveryManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self, wake_lock_active: bool) -> RecoveryStateSnapshot {
        let mut tasks: Vec<RecoveryTaskView> = self
            .tasks
            .lock()
            .map(|guard| guard.values().cloned().collect())
            .unwrap_or_default();
        tasks.sort_by(|a, b| {
            b.interrupted_at_ms
                .cmp(&a.interrupted_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        RecoveryStateSnapshot {
            tasks,
            wake_lock_active,
        }
    }

    pub fn upsert_task(&self, state: &AppState, task: RecoveryTaskView) {
        if let Ok(mut guard) = self.tasks.lock() {
            guard.insert(task.id.clone(), task);
        }
        self.emit_snapshot(state);
    }

    pub fn remove_task(&self, state: &AppState, task_id: &str) {
        let removed = self
            .tasks
            .lock()
            .ok()
            .and_then(|mut guard| guard.remove(task_id))
            .is_some();
        if removed {
            self.emit_snapshot(state);
        }
    }

    pub fn mark_failed(&self, state: &AppState, task_id: &str, err: String) {
        let updated = self
            .tasks
            .lock()
            .ok()
            .and_then(|mut guard| {
                let entry = guard.get_mut(task_id)?;
                entry.status = RecoveryTaskStatus::Failed;
                entry.reason = Some(err);
                Some(())
            })
            .is_some();
        if updated {
            self.emit_snapshot(state);
        }
    }

    pub fn get_task(&self, task_id: &str) -> Option<RecoveryTaskView> {
        self.tasks
            .lock()
            .ok()
            .and_then(|guard| guard.get(task_id).cloned())
    }

    fn emit_snapshot(&self, state: &AppState) {
        let snapshot = self.snapshot(state.wake_lock.is_active());
        state.emit_ui_event(RECOVERY_UPDATED_EVENT, &snapshot);
    }
}

pub fn chat_turn_task_id(session_id: &str) -> String {
    format!("turn:{session_id}")
}

pub fn persistent_run_task_id(run_id: &str) -> String {
    format!("persistent:{run_id}")
}

pub fn is_mutating_tool_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("mcp:") || trimmed.starts_with("mcp_") {
        return true;
    }
    matches!(
        trimmed,
        "shell"
            | "bg_start"
            | "write_file"
            | "edit_file"
            | "browser_click"
            | "browser_click_point"
            | "browser_type"
            | "browser_press_key"
            | "browser_select"
            | "spawn_agent_session"
            | "send_session_message"
    )
}

pub fn humanize_tool_label(tool_name: Option<&str>) -> &'static str {
    match tool_name.map(str::trim) {
        Some("shell") => "a terminal command",
        Some("bg_start") => "a background command",
        Some("write_file") => "a file write",
        Some("edit_file") => "a file edit",
        Some(
            "browser_click"
            | "browser_click_point"
            | "browser_type"
            | "browser_press_key"
            | "browser_select",
        ) => "a browser action",
        Some(name) if name.starts_with("mcp:") || name.starts_with("mcp_") => "an external tool",
        Some(_) => "an active action",
        None => "an active step",
    }
}

pub fn parse_speed_mode(raw: Option<&str>) -> Option<SpeedMode> {
    match raw.map(str::trim) {
        Some("fast") => Some(SpeedMode::Fast),
        Some("standard") => Some(SpeedMode::Standard),
        _ => None,
    }
}

pub fn speed_mode_to_str(mode: SpeedMode) -> &'static str {
    match mode {
        SpeedMode::Standard => "standard",
        SpeedMode::Fast => "fast",
    }
}

fn build_chat_recovery_view(
    state: &AppState,
    record: &ActiveTurnRecord,
    status: RecoveryTaskStatus,
    reason: Option<String>,
) -> RecoveryTaskView {
    let session_title = state
        .db
        .get_session(&record.session_id)
        .ok()
        .flatten()
        .map(|s| s.title)
        .unwrap_or_else(|| "Conversation".to_string());
    RecoveryTaskView {
        id: chat_turn_task_id(&record.session_id),
        kind: RecoveryTaskKind::ChatTurn,
        session_id: record.session_id.clone(),
        project_id: record.project_id.clone(),
        session_title,
        summary: record.prompt_summary.clone(),
        status,
        last_tool_name: record.last_tool_name.clone(),
        reason,
        interrupted_at_ms: record.updated_at_ms,
    }
}

fn build_persistent_recovery_view(
    state: &AppState,
    record: &PersistentRunRecord,
    status: RecoveryTaskStatus,
    reason: Option<String>,
) -> RecoveryTaskView {
    let session_title = state
        .db
        .get_session(&record.session_id)
        .ok()
        .flatten()
        .map(|s| s.title)
        .unwrap_or_else(|| "Persistent task".to_string());
    let summary = {
        let ledger_goal = record.working_ledger.goal.trim();
        if ledger_goal.is_empty() {
            record.goal.clone()
        } else {
            ledger_goal.to_string()
        }
    };
    RecoveryTaskView {
        id: persistent_run_task_id(&record.id),
        kind: RecoveryTaskKind::PersistentRun,
        session_id: record.session_id.clone(),
        project_id: record.project_id.clone(),
        session_title,
        summary,
        status,
        last_tool_name: None,
        reason,
        interrupted_at_ms: record.started_at_ms,
    }
}

fn spawn_chat_turn_recovery(state: AppState, record: ActiveTurnRecord) {
    let task_id = chat_turn_task_id(&record.session_id);
    let credential_kind =
        parse_credential_kind(&record.credential_kind).unwrap_or(CredentialKind::ApiKey);
    let reasoning_effort = record
        .reasoning_effort
        .as_deref()
        .and_then(parse_reasoning_effort);
    let speed_mode = parse_speed_mode(record.speed_mode.as_deref());

    let input = SendChatInput {
        session_id: record.session_id.clone(),
        text: RECOVERY_CONTINUATION_PROMPT.to_string(),
        attachment_shas: Vec::new(),
        provider_id: record.provider_id.clone(),
        model_id: record.model_id.clone(),
        credential_kind,
        credential_id: record.credential_id.clone(),
        reasoning_effort,
        max_duration_secs: record.max_duration_secs,
        plan_mode: record.plan_mode,
        context_window: record.context_window,
        speed_mode,
    };

    tokio::spawn(async move {
        let state_emit = state.clone();
        let session_emit = record.session_id.clone();
        let project_emit = record.project_id.clone();
        let result = execute_session_turn_impl(
            &state,
            input,
            TurnOriginMeta {
                hop_depth: 0,
                correlation_id: None,
                is_background_mailbox: true,
                is_recovery_continuation: true,
                ..Default::default()
            },
            move |event| {
                state_emit.emit_background_turn_event(&session_emit, &project_emit, event);
            },
        )
        .await;

        match result {
            Ok(_) => {
                state.recovery.remove_task(&state, &task_id);
            }
            Err(err) => {
                if !state.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    state.recovery.mark_failed(&state, &task_id, err);
                }
            }
        }
    });
}

/// Scans persisted `persistent_runs` and `active_turns` left over from a crash,
/// update restart, or machine reboot, and either resumes them automatically or
/// queues them for one-click confirmation when safety-gated.
pub async fn run_startup_recovery(state: AppState, app: Option<AppHandle>) {
    let auto_resume = get_desktop_preferences_impl(&state)
        .map(|prefs| prefs.auto_resume_interrupted_tasks)
        .unwrap_or(true);

    let (interrupted_persistent, interrupted_turns) = {
        let db = state.db.clone();
        tokio::task::spawn_blocking(move || {
            let persistent = db.list_interrupted_persistent_runs().unwrap_or_default();
            if !persistent.is_empty() {
                let _ = db.mark_interrupted_persistent_runs_paused();
            }
            let turns = db.list_active_turns().unwrap_or_default();
            (persistent, turns)
        })
        .await
        .unwrap_or_default()
    };

    for run in interrupted_persistent {
        if state
            .db
            .get_session(&run.session_id)
            .ok()
            .flatten()
            .is_none()
        {
            continue;
        }
        let task_id = persistent_run_task_id(&run.id);
        if auto_resume {
            let view = build_persistent_recovery_view(
                &state,
                &run,
                RecoveryTaskStatus::Resuming,
                Some("Resuming automatically after restart".to_string()),
            );
            state.recovery.upsert_task(&state, view);
            if let Err(err) = resume_persistent_run_impl(
                &state,
                app.clone(),
                &run.id,
                Some(PERSISTENT_RECOVERY_STEER_NOTE.to_string()),
            )
            .await
            {
                state.recovery.mark_failed(&state, &task_id, err);
            }
        } else {
            let view = build_persistent_recovery_view(
                &state,
                &run,
                RecoveryTaskStatus::NeedsConfirmation,
                Some("Paused after restart".to_string()),
            );
            state.recovery.upsert_task(&state, view);
        }
    }

    for turn in interrupted_turns {
        if state
            .db
            .get_session(&turn.session_id)
            .ok()
            .flatten()
            .is_none()
        {
            let _ = state.db.clear_active_turn(&turn.session_id);
            continue;
        }

        let safe_to_auto_resume = auto_resume
            && !turn.last_tool_mutating
            && turn.status != ActiveTurnStatus::NeedsConfirmation;
        if safe_to_auto_resume {
            let _ = state
                .db
                .update_active_turn_status(&turn.session_id, ActiveTurnStatus::Resuming);
            let view = build_chat_recovery_view(
                &state,
                &turn,
                RecoveryTaskStatus::Resuming,
                Some("Resuming automatically after restart".to_string()),
            );
            state.recovery.upsert_task(&state, view);
            spawn_chat_turn_recovery(state.clone(), turn);
        } else {
            let _ = state
                .db
                .update_active_turn_status(&turn.session_id, ActiveTurnStatus::NeedsConfirmation);
            let reason = if turn.last_tool_mutating {
                format!(
                    "Interrupted during {}. Confirm to continue.",
                    humanize_tool_label(turn.last_tool_name.as_deref())
                )
            } else {
                "Paused after restart".to_string()
            };
            let view = build_chat_recovery_view(
                &state,
                &turn,
                RecoveryTaskStatus::NeedsConfirmation,
                Some(reason),
            );
            state.recovery.upsert_task(&state, view);
        }
    }
}

pub fn get_recovery_state_impl(state: &AppState) -> RecoveryStateSnapshot {
    state.recovery.snapshot(state.wake_lock.is_active())
}

pub async fn resume_recovery_task_impl(
    state: &AppState,
    app: Option<AppHandle>,
    task_id: &str,
) -> Result<RecoveryStateSnapshot, String> {
    let trimmed = task_id.trim();
    if let Some(session_id) = trimmed.strip_prefix("turn:") {
        let record = state
            .db
            .get_active_turn(session_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "Interrupted task is no longer available.".to_string())?;
        let _ = state
            .db
            .update_active_turn_status(session_id, ActiveTurnStatus::Resuming);
        let view = build_chat_recovery_view(
            state,
            &record,
            RecoveryTaskStatus::Resuming,
            Some("Resuming task".to_string()),
        );
        state.recovery.upsert_task(state, view);
        spawn_chat_turn_recovery(state.clone(), record);
        return Ok(get_recovery_state_impl(state));
    }

    if let Some(run_id) = trimmed.strip_prefix("persistent:") {
        let run = state
            .db
            .get_persistent_run(run_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| "Interrupted persistent run is no longer available.".to_string())?;
        let view = build_persistent_recovery_view(
            state,
            &run,
            RecoveryTaskStatus::Resuming,
            Some("Resuming task".to_string()),
        );
        state.recovery.upsert_task(state, view);
        if let Err(err) = resume_persistent_run_impl(
            state,
            app,
            run_id,
            Some(PERSISTENT_RECOVERY_STEER_NOTE.to_string()),
        )
        .await
        {
            state.recovery.mark_failed(state, trimmed, err.clone());
            return Err(err);
        }
        return Ok(get_recovery_state_impl(state));
    }

    Err(format!("Unknown recovery task id '{trimmed}'."))
}

pub fn dismiss_recovery_task_impl(
    state: &AppState,
    task_id: &str,
) -> Result<RecoveryStateSnapshot, String> {
    let trimmed = task_id.trim();
    if let Some(session_id) = trimmed.strip_prefix("turn:") {
        state
            .db
            .clear_active_turn(session_id)
            .map_err(|err| err.to_string())?;
    }
    state.recovery.remove_task(state, trimmed);
    Ok(get_recovery_state_impl(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::{update_desktop_preferences_impl, DesktopPreferences};
    use seri_storage::models::{CreateSessionInput, UpsertActiveTurnInput, GENERAL_PROJECT_ID};
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::TempDir;

    fn test_state() -> (TempDir, AppState) {
        let dir = TempDir::new().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[test]
    fn mutating_tool_classification_separates_reads_from_mutations() {
        assert!(is_mutating_tool_name("shell"));
        assert!(is_mutating_tool_name("write_file"));
        assert!(is_mutating_tool_name("edit_file"));
        assert!(is_mutating_tool_name("browser_click"));
        assert!(is_mutating_tool_name("mcp:github:create_pr"));
        assert!(!is_mutating_tool_name("read_file"));
        assert!(!is_mutating_tool_name("grep"));
        assert!(!is_mutating_tool_name("browser_snapshot"));
        assert!(!is_mutating_tool_name("web_search"));
    }

    #[tokio::test]
    async fn startup_recovery_gates_mutating_interrupted_turns_for_confirmation() {
        let (_dir, state) = test_state();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Deploy service".to_string()),
            })
            .unwrap();
        state
            .db
            .upsert_active_turn(&UpsertActiveTurnInput {
                session_id: session.id.clone(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                provider_id: "openai".to_string(),
                model_id: "gpt-4o".to_string(),
                credential_kind: "api-key".to_string(),
                credential_id: None,
                reasoning_effort: None,
                speed_mode: None,
                plan_mode: false,
                context_window: None,
                max_duration_secs: None,
                prompt_summary: "Run deployment checks".to_string(),
                status: ActiveTurnStatus::InFlight,
            })
            .unwrap();
        state
            .db
            .record_active_turn_tool(&session.id, "shell", true)
            .unwrap();

        run_startup_recovery(state.clone(), None).await;

        let snap = get_recovery_state_impl(&state);
        assert_eq!(snap.tasks.len(), 1);
        let task = &snap.tasks[0];
        assert_eq!(task.id, chat_turn_task_id(&session.id));
        assert_eq!(task.status, RecoveryTaskStatus::NeedsConfirmation);
        assert!(
            task.reason
                .as_deref()
                .unwrap_or("")
                .contains("terminal command"),
            "expected humanized reason, got {:?}",
            task.reason
        );

        let after_dismiss = dismiss_recovery_task_impl(&state, &task.id).unwrap();
        assert!(after_dismiss.tasks.is_empty());
        assert!(state.db.get_active_turn(&session.id).unwrap().is_none());
    }

    #[tokio::test]
    async fn startup_recovery_respects_disabled_auto_resume_preference() {
        let (_dir, state) = test_state();
        update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                auto_resume_interrupted_tasks: false,
                ..DesktopPreferences::default()
            },
        )
        .unwrap();

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Read docs".to_string()),
            })
            .unwrap();
        state
            .db
            .upsert_active_turn(&UpsertActiveTurnInput {
                session_id: session.id.clone(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                provider_id: "openai".to_string(),
                model_id: "gpt-4o".to_string(),
                credential_kind: "api-key".to_string(),
                credential_id: None,
                reasoning_effort: None,
                speed_mode: None,
                plan_mode: false,
                context_window: None,
                max_duration_secs: None,
                prompt_summary: "Summarize docs".to_string(),
                status: ActiveTurnStatus::InFlight,
            })
            .unwrap();

        run_startup_recovery(state.clone(), None).await;

        let snap = get_recovery_state_impl(&state);
        assert_eq!(snap.tasks.len(), 1);
        assert_eq!(snap.tasks[0].status, RecoveryTaskStatus::NeedsConfirmation);
        assert_eq!(
            snap.tasks[0].reason.as_deref(),
            Some("Paused after restart")
        );
    }
}
