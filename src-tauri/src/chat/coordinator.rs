use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_core::{
    evaluate_hop_guardrail, format_incoming_mailbox_block, parse_attach_integration_thread_args,
    parse_read_session_summary_args, parse_send_session_message_args,
    parse_spawn_agent_session_args, CoreError, DenialKind, IntegrationProposalAccountOption,
    IntegrationProposalBridgeTarget, IntegrationThreadProposalSpec, InterruptGate,
    InterruptRequest, InterruptResponse, ToolCallContext, ToolExecutionOutcome, TurnEvent,
    MAX_ACTIVE_AGENT_SESSIONS, MAX_INTEGRATION_THREADS_PER_PARENT, MAX_SPAWNS_PER_TURN,
};
use seri_extensions::scan_for_injection;
use seri_providers::{ChatMessage, ContentPart, CredentialKind, MessageRole, ReasoningEffort};
use seri_storage::models::{
    CreateAgentSessionInput, IntegrationThreadKind, MailboxContextRef, MailboxMessageKind,
    MailboxMessageStatus, NewSessionMailInput, SessionAgentState, SessionMailRecord,
    SessionSummary, SessionWorkspaceMode, StoredMessage,
};
use seri_tools::{
    apply_worktree_to_base, create_session_worktree, discard_session_worktree,
    inspect_worktree_status, prune_orphan_worktrees, WorktreeApplyOutcome, WorktreeStatusView,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::state::AppState;

use super::routing::{credential_kind_to_str, parse_credential_kind, parse_reasoning_effort};
use super::{execute_session_turn_impl, SendChatInput, TurnOriginMeta};

const SUMMARY_MAX_REPLY_CHARS: usize = 4_000;

#[derive(Debug, Clone)]
pub(super) struct SessionRouteSnapshot {
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: CredentialKind,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<ReasoningEffort>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CreateAgentSessionRequest {
    pub project_id: String,
    pub agent_name: Option<String>,
    pub title: Option<String>,
    pub system_prompt_override: Option<String>,
    pub parent_session_id: Option<String>,
    pub model_provider: Option<String>,
    pub model_id: Option<String>,
    pub credential_kind: Option<String>,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<String>,
    #[serde(default)]
    pub workspace_mode: SessionWorkspaceMode,
    pub initial_task: Option<String>,
    #[serde(default = "default_wake_true")]
    pub wake: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SendSessionMailRequest {
    pub project_id: String,
    pub from_session_id: Option<String>,
    pub target: String,
    pub body: String,
    #[serde(default)]
    pub kind: MailboxMessageKind,
    #[serde(default)]
    pub context_refs: Vec<MailboxContextRef>,
    #[serde(default = "default_wake_true")]
    pub wake: bool,
    #[serde(default)]
    pub fallback_provider_id: Option<String>,
    #[serde(default)]
    pub fallback_model_id: Option<String>,
    #[serde(default)]
    pub fallback_credential_kind: Option<CredentialKind>,
    #[serde(default)]
    pub fallback_credential_id: Option<String>,
    #[serde(default)]
    pub fallback_reasoning_effort: Option<ReasoningEffort>,
    #[serde(default)]
    pub record_in_sender_transcript: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SendSessionMailResponse {
    pub mail: SessionMailRecord,
    pub woken: bool,
    pub pause_notice: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSessionAgentConfigRequest {
    pub session_id: String,
    pub agent_name: Option<String>,
    pub system_prompt_override: Option<String>,
    pub credential_id: Option<String>,
}

fn default_wake_true() -> bool {
    true
}

pub(crate) fn validate_mail_payload(
    body: &str,
    context_refs: &[MailboxContextRef],
) -> Result<(), String> {
    if let Err(hit) = scan_for_injection(body) {
        return Err(format!(
            "Session mail blocked by injection scanner ({}): {}",
            hit.category, hit.reason
        ));
    }
    for cref in context_refs {
        if let Err(hit) = scan_for_injection(&cref.target) {
            return Err(format!(
                "Session mail context_ref blocked by injection scanner ({}): {}",
                hit.category, hit.reason
            ));
        }
        if !cref.label.is_empty() {
            if let Err(hit) = scan_for_injection(&cref.label) {
                return Err(format!(
                    "Session mail context_ref label blocked by injection scanner ({}): {}",
                    hit.category, hit.reason
                ));
            }
        }
    }
    Ok(())
}

fn provision_session_worktree_if_requested(
    state: &AppState,
    session: SessionSummary,
) -> Result<SessionSummary, String> {
    if session.workspace_mode != SessionWorkspaceMode::Worktree {
        return Ok(session);
    }
    let project = match state.db.get_project(&session.project_id) {
        Ok(Some(p)) => p,
        Ok(None) => {
            let _ = state.db.delete_session(&session.id);
            return Err(format!("Project '{}' not found.", session.project_id));
        }
        Err(err) => {
            let _ = state.db.delete_session(&session.id);
            return Err(err.to_string());
        }
    };
    let Some(primary_root) = project.roots.first().map(PathBuf::from) else {
        let _ = state.db.delete_session(&session.id);
        return Err(
            "Project has no attached workspace folder; cannot create an isolated git worktree."
                .to_string(),
        );
    };
    let created = match create_session_worktree(
        &primary_root,
        &state.data_dir,
        &session.project_id,
        &session.id,
    ) {
        Ok(wt) => wt,
        Err(err) => {
            let _ = state.db.delete_session(&session.id);
            return Err(format!("Failed to create isolated git worktree: {err}"));
        }
    };

    let wt_path_str = created.worktree_path.to_string_lossy().to_string();
    match state.db.update_session_worktree(
        &session.id,
        SessionWorkspaceMode::Worktree,
        Some(&wt_path_str),
        Some(&created.branch),
    ) {
        Ok(updated) => Ok(updated),
        Err(err) => {
            let _ = discard_session_worktree(
                Some(&created.repo_root),
                &created.worktree_path,
                Some(&created.branch),
            );
            let _ = state.db.delete_session(&session.id);
            Err(err.to_string())
        }
    }
}

pub(crate) fn cleanup_session_worktree_best_effort(state: &AppState, session_id: &str) {
    let Ok(Some(session)) = state.db.get_session(session_id) else {
        return;
    };
    let Some(ref wt_path) = session.worktree_path else {
        return;
    };
    let primary_root = state
        .db
        .get_project(&session.project_id)
        .ok()
        .flatten()
        .and_then(|p| p.roots.into_iter().next())
        .map(PathBuf::from);
    if let Err(err) = discard_session_worktree(
        primary_root.as_deref(),
        &PathBuf::from(wt_path),
        session.worktree_branch.as_deref(),
    ) {
        eprintln!("[seri-worktree] cleanup failed for session '{session_id}': {err}");
    }
}

pub(crate) fn get_session_worktree_status_impl(
    state: &AppState,
    session_id: &str,
) -> Result<WorktreeStatusView, String> {
    let session = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    let wt_path = session
        .worktree_path
        .as_deref()
        .ok_or_else(|| "Session does not have an active git worktree.".to_string())?;
    let branch = session
        .worktree_branch
        .as_deref()
        .unwrap_or("seri/session-unknown");
    let project = state
        .db
        .get_project(&session.project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{}' not found.", session.project_id))?;
    let primary_root = project
        .roots
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| "Project has no workspace root configured.".to_string())?;
    inspect_worktree_status(&primary_root, &PathBuf::from(wt_path), branch)
        .map_err(|err| err.to_string())
}

pub(crate) fn apply_session_worktree_impl(
    state: &AppState,
    session_id: &str,
) -> Result<WorktreeApplyOutcome, String> {
    let session = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    let wt_path = session
        .worktree_path
        .as_deref()
        .ok_or_else(|| "Session does not have an active git worktree.".to_string())?;
    let branch = session
        .worktree_branch
        .as_deref()
        .ok_or_else(|| "Session worktree branch metadata is missing.".to_string())?;
    let project = state
        .db
        .get_project(&session.project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{}' not found.", session.project_id))?;
    let primary_root = project
        .roots
        .first()
        .map(PathBuf::from)
        .ok_or_else(|| "Project has no workspace root configured.".to_string())?;
    let wt_buf = PathBuf::from(wt_path);
    close_terminals_under_root_blocking(state, &wt_buf);
    apply_worktree_to_base(&primary_root, &wt_buf, branch).map_err(|err| err.to_string())
}

fn close_terminals_under_root_blocking(state: &AppState, root: &std::path::Path) {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        let terminals = Arc::clone(&state.terminals);
        let root_clone = root.to_path_buf();
        if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread {
            tokio::task::block_in_place(|| {
                handle.block_on(terminals.close_all_under_root(&root_clone));
            });
        } else {
            handle.spawn(async move {
                terminals.close_all_under_root(&root_clone).await;
            });
        }
    }
}

pub(crate) fn discard_session_worktree_impl(
    state: &AppState,
    session_id: &str,
) -> Result<SessionSummary, String> {
    let session = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;
    let Some(ref wt_path) = session.worktree_path else {
        return Ok(session);
    };
    let wt_path_buf = PathBuf::from(wt_path);
    close_terminals_under_root_blocking(state, &wt_path_buf);
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        let lsp = Arc::clone(&state.lsp);
        let root_to_close = wt_path_buf.clone();
        handle.spawn(async move {
            lsp.shutdown_for_root(&root_to_close).await;
        });
    }
    let primary_root = state
        .db
        .get_project(&session.project_id)
        .ok()
        .flatten()
        .and_then(|p| p.roots.into_iter().next())
        .map(PathBuf::from);
    discard_session_worktree(
        primary_root.as_deref(),
        &wt_path_buf,
        session.worktree_branch.as_deref(),
    )
    .map_err(|err| err.to_string())?;

    state
        .db
        .update_session_worktree(session_id, SessionWorkspaceMode::Inherit, None, None)
        .map_err(|err| err.to_string())
}

pub(crate) fn collect_active_worktree_paths_and_roots(
    state: &AppState,
) -> (HashSet<PathBuf>, Vec<PathBuf>) {
    let mut active_paths = HashSet::new();
    let mut repo_roots = Vec::new();
    if let Ok(projects) = state.db.list_projects(true) {
        for project in projects {
            if let Some(primary) = project.roots.first() {
                repo_roots.push(PathBuf::from(primary));
            }
            if let Ok(sessions) = state.db.list_sessions(&project.id) {
                for session in sessions {
                    if let Some(wt) = session.worktree_path {
                        active_paths.insert(PathBuf::from(wt));
                    }
                }
            }
        }
    }
    (active_paths, repo_roots)
}

pub(crate) fn prune_orphan_worktrees_impl(state: &AppState) -> Result<u32, String> {
    let (active_paths, repo_roots) = collect_active_worktree_paths_and_roots(state);
    let removed = prune_orphan_worktrees(&state.data_dir, &active_paths, &repo_roots);
    Ok(u32::try_from(removed).unwrap_or(u32::MAX))
}

pub(crate) fn create_agent_session_impl(
    state: &AppState,
    req: CreateAgentSessionRequest,
) -> Result<SessionSummary, String> {
    if let Some(ref prompt) = req.system_prompt_override {
        if !prompt.trim().is_empty() {
            if let Err(hit) = scan_for_injection(prompt) {
                return Err(format!(
                    "Agent system prompt blocked by injection scanner ({}): {}",
                    hit.category, hit.reason
                ));
            }
        }
    }

    let existing_agents = state
        .db
        .count_project_agent_sessions(&req.project_id)
        .map_err(|err| err.to_string())?;
    if req
        .agent_name
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        && existing_agents >= MAX_ACTIVE_AGENT_SESSIONS
    {
        return Err(format!(
            "Project already has {existing_agents} agent sessions (limit: {MAX_ACTIVE_AGENT_SESSIONS}). Delete an unused agent session first."
        ));
    }

    let created = state
        .db
        .create_agent_session(CreateAgentSessionInput {
            project_id: req.project_id.clone(),
            title: req.title,
            agent_name: req.agent_name,
            system_prompt_override: req.system_prompt_override,
            parent_session_id: req.parent_session_id.clone(),
            model_provider: req.model_provider,
            model_id: req.model_id,
            credential_kind: req.credential_kind,
            credential_id: req.credential_id,
            reasoning_effort: req.reasoning_effort,
            workspace_mode: req.workspace_mode,
            worktree_path: None,
            worktree_branch: None,
        })
        .map_err(|err| err.to_string())?;

    let session = provision_session_worktree_if_requested(state, created)?;

    state.set_session_agent_state(&session.id, &session.project_id, SessionAgentState::Idle);

    if let Some(task) = req
        .initial_task
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        validate_mail_payload(task, &[])?;
        let mail = state
            .db
            .insert_session_mail(NewSessionMailInput {
                project_id: session.project_id.clone(),
                from_session_id: req.parent_session_id,
                to_session_id: session.id.clone(),
                kind: MailboxMessageKind::Task,
                hop_depth: 0,
                correlation_id: Some(Uuid::new_v4().to_string()),
                body: task.to_string(),
                context_refs: Vec::new(),
                is_tainted: false,
            })
            .map_err(|err| err.to_string())?;
        state.emit_mailbox_updated(
            &session.project_id,
            &session.id,
            mail.from_session_id.clone(),
        );
        if req.wake {
            schedule_mailbox_wakeup(state.clone(), session.id.clone());
        }
    }

    state
        .db
        .get_session(&session.id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Created session '{}' missing.", session.id))
}

pub(crate) fn send_session_mail_impl(
    state: &AppState,
    req: SendSessionMailRequest,
) -> Result<SendSessionMailResponse, String> {
    let target = state
        .db
        .find_session_by_ref(&req.project_id, &req.target)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| {
            format!(
                "Target session '{}' not found in project '{}'.",
                req.target, req.project_id
            )
        })?;

    if req
        .from_session_id
        .as_deref()
        .is_some_and(|from| from.trim() == target.id)
    {
        return Err("A session cannot send mailbox messages to itself.".to_string());
    }

    validate_mail_payload(&req.body, &req.context_refs)?;

    if session_route_from_summary(&target).is_none() {
        let fallback_route = fallback_route_from_mail_request(&req).or_else(|| {
            req.from_session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .and_then(|from_id| state.db.get_session(from_id).ok().flatten())
                .and_then(|sender| session_route_from_summary(&sender))
        });
        if let Some(route) = fallback_route {
            let _ = state.db.update_session_route(
                &target.id,
                &route.provider_id,
                &route.model_id,
                credential_kind_to_str(route.credential_kind),
                route.reasoning_effort.map(ReasoningEffort::as_str),
            );
            if target.credential_id.is_none() && route.credential_id.is_some() {
                let _ = state.db.update_session_agent_config(
                    &target.id,
                    target.agent_name.as_deref(),
                    target.system_prompt_override.as_deref(),
                    route.credential_id.as_deref(),
                );
            }
        }
    }

    let target_display = target
        .agent_name
        .as_deref()
        .map(|n| format!("@{n}"))
        .unwrap_or_else(|| target.title.clone());
    let recorded_sender_text = if req.record_in_sender_transcript {
        let trimmed = req.body.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(format!("{target_display} {trimmed}"))
        }
    } else {
        None
    };

    let mail = state
        .db
        .insert_session_mail(NewSessionMailInput {
            project_id: req.project_id.clone(),
            from_session_id: req.from_session_id.clone(),
            to_session_id: target.id.clone(),
            kind: req.kind,
            hop_depth: 0,
            correlation_id: Some(Uuid::new_v4().to_string()),
            body: req.body,
            context_refs: req.context_refs,
            is_tainted: false,
        })
        .map_err(|err| err.to_string())?;

    if let (Some(from_sid), Some(recorded_text)) = (
        req.from_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty()),
        recorded_sender_text.as_deref(),
    ) {
        append_transcript_text_message(
            state,
            from_sid,
            MessageRole::User,
            recorded_text,
            recorded_text,
        );
    }

    state.emit_mailbox_updated(&req.project_id, &target.id, mail.from_session_id.clone());

    if req.wake {
        schedule_mailbox_wakeup(state.clone(), target.id.clone());
    }

    Ok(SendSessionMailResponse {
        mail,
        woken: req.wake,
        pause_notice: None,
    })
}

pub(crate) fn list_session_mail_impl(
    state: &AppState,
    session_id: &str,
    status: Option<MailboxMessageStatus>,
    limit: Option<u32>,
) -> Result<Vec<SessionMailRecord>, String> {
    state
        .db
        .list_session_mail(session_id, status, limit.unwrap_or(50))
        .map_err(|err| err.to_string())
}

pub(crate) fn list_session_mail_activity_impl(
    state: &AppState,
    session_id: &str,
    limit: Option<u32>,
) -> Result<Vec<SessionMailRecord>, String> {
    state
        .db
        .list_session_mail_activity(session_id, limit.unwrap_or(50))
        .map_err(|err| err.to_string())
}

pub(crate) fn update_session_agent_config_impl(
    state: &AppState,
    req: UpdateSessionAgentConfigRequest,
) -> Result<SessionSummary, String> {
    if let Some(ref prompt) = req.system_prompt_override {
        if !prompt.trim().is_empty() {
            if let Err(hit) = scan_for_injection(prompt) {
                return Err(format!(
                    "Agent system prompt blocked by injection scanner ({}): {}",
                    hit.category, hit.reason
                ));
            }
        }
    }
    state
        .db
        .update_session_agent_config(
            &req.session_id,
            req.agent_name.as_deref(),
            req.system_prompt_override.as_deref(),
            req.credential_id.as_deref(),
        )
        .map_err(|err| err.to_string())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute_spawn_agent_session(
    state: &AppState,
    ctx: &ToolCallContext,
    arguments: &Value,
    parent_route: &SessionRouteSnapshot,
    current_hop_depth: u32,
    correlation_id: Option<&str>,
    spawns_this_turn: &Arc<AtomicU32>,
    sender_tainted: bool,
) -> ToolExecutionOutcome {
    let args = match parse_spawn_agent_session_args(arguments) {
        Ok(parsed) => parsed,
        Err(message) => return ToolExecutionOutcome::Error { message },
    };

    if let Err(hit) = scan_for_injection(&args.system_prompt) {
        return ToolExecutionOutcome::Error {
            message: format!(
                "Agent system_prompt rejected by injection scanner ({}): {}",
                hit.category, hit.reason
            ),
        };
    }

    if let Some(ref task) = args.initial_task {
        if let Err(message) = validate_mail_payload(task, &[]) {
            return ToolExecutionOutcome::Error { message };
        }
    }

    let previous_spawns = spawns_this_turn.load(Ordering::SeqCst);
    if previous_spawns >= MAX_SPAWNS_PER_TURN {
        return ToolExecutionOutcome::Error {
            message: format!("Turn spawn limit reached ({MAX_SPAWNS_PER_TURN} sessions per turn)."),
        };
    }

    match state.db.count_project_agent_sessions(&ctx.project_id) {
        Ok(count) if count >= MAX_ACTIVE_AGENT_SESSIONS => {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "Project agent session limit reached ({count}/{MAX_ACTIVE_AGENT_SESSIONS})."
                ),
            };
        }
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
        Ok(_) => {}
    }

    let provider_id = args
        .provider_id
        .unwrap_or_else(|| parent_route.provider_id.clone());
    let model_id = args
        .model_id
        .unwrap_or_else(|| parent_route.model_id.clone());
    let credential_kind = args
        .credential_kind
        .unwrap_or_else(|| credential_kind_to_str(parent_route.credential_kind).to_string());
    let credential_id = args
        .credential_id
        .or_else(|| parent_route.credential_id.clone());
    let reasoning_effort = args.reasoning_effort.or_else(|| {
        parent_route
            .reasoning_effort
            .map(|e| e.as_str().to_string())
    });

    let created = match state.db.create_agent_session(CreateAgentSessionInput {
        project_id: ctx.project_id.clone(),
        title: args.title,
        agent_name: Some(args.agent_name),
        system_prompt_override: Some(args.system_prompt),
        parent_session_id: Some(ctx.session_id.clone()),
        model_provider: Some(provider_id),
        model_id: Some(model_id),
        credential_kind: Some(credential_kind),
        credential_id,
        reasoning_effort,
        workspace_mode: args.workspace_mode,
        worktree_path: None,
        worktree_branch: None,
    }) {
        Ok(session) => match provision_session_worktree_if_requested(state, session) {
            Ok(provisioned) => provisioned,
            Err(message) => return ToolExecutionOutcome::Error { message },
        },
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    spawns_this_turn.fetch_add(1, Ordering::SeqCst);
    state.set_session_agent_state(&created.id, &created.project_id, SessionAgentState::Idle);
    state.emit_session_upserted(&created);

    let mut woken = false;
    let mut pause_notice = None;
    if let Some(task) = args.initial_task {
        let decision = evaluate_hop_guardrail(current_hop_depth, args.wake);
        pause_notice = decision.pause_notice.clone();
        let corr = correlation_id
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        if let Err(err) = state.db.insert_session_mail(NewSessionMailInput {
            project_id: ctx.project_id.clone(),
            from_session_id: Some(ctx.session_id.clone()),
            to_session_id: created.id.clone(),
            kind: MailboxMessageKind::Task,
            hop_depth: decision.next_hop_depth,
            correlation_id: Some(corr),
            body: task,
            context_refs: Vec::new(),
            is_tainted: sender_tainted,
        }) {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "Created session @{} ({}) but failed to queue initial task: {err}",
                    created.agent_name.as_deref().unwrap_or(&created.id),
                    created.id
                ),
            };
        }
        state.emit_mailbox_updated(&ctx.project_id, &created.id, Some(ctx.session_id.clone()));
        if decision.allow_auto_wake {
            schedule_mailbox_wakeup(state.clone(), created.id.clone());
            woken = true;
        }
    }

    let handle = created
        .agent_name
        .as_deref()
        .map(|n| format!("@{n}"))
        .unwrap_or_else(|| created.id.clone());
    let output = json!({
        "sessionId": created.id,
        "agentName": created.agent_name,
        "title": created.title,
        "providerId": created.model_provider,
        "modelId": created.model_id,
        "workspaceMode": created.workspace_mode,
        "worktreeBranch": created.worktree_branch,
        "woken": woken,
        "pauseNotice": pause_notice,
    })
    .to_string();

    ToolExecutionOutcome::Ok {
        output,
        output_preview: format!("Spawned agent session {handle}"),
    }
}

pub(super) fn execute_send_session_message(
    state: &AppState,
    ctx: &ToolCallContext,
    arguments: &Value,
    current_hop_depth: u32,
    correlation_id: Option<&str>,
    sender_tainted: bool,
) -> ToolExecutionOutcome {
    let args = match parse_send_session_message_args(arguments) {
        Ok(parsed) => parsed,
        Err(message) => return ToolExecutionOutcome::Error { message },
    };

    if let Err(message) = validate_mail_payload(&args.body, &args.context_refs) {
        return ToolExecutionOutcome::Error { message };
    }

    let target = match state.db.find_session_by_ref(&ctx.project_id, &args.target) {
        Ok(Some(session)) => session,
        Ok(None) => {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "Target session '{}' was not found in the current project.",
                    args.target
                ),
            };
        }
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    if target.id == ctx.session_id {
        return ToolExecutionOutcome::Error {
            message: "Cannot send a mailbox message to the current session itself.".to_string(),
        };
    }

    let sender_session = state.db.get_session(&ctx.session_id).ok().flatten();
    let sender_integration = sender_session
        .as_ref()
        .and_then(|s| s.integration_thread.as_ref());
    if sender_integration.is_some() {
        let allowed_parent = sender_session
            .as_ref()
            .and_then(|s| s.parent_session_id.as_deref());
        if allowed_parent != Some(target.id.as_str()) {
            return ToolExecutionOutcome::Error {
                message: "Integration sub-threads may only send mailbox updates to their parent conversation.".to_string(),
            };
        }
    }

    let effective_wake =
        if sender_integration.is_some_and(|meta| meta.kind == IntegrationThreadKind::Bridge) {
            false
        } else {
            args.wake
        };
    let decision = evaluate_hop_guardrail(current_hop_depth, effective_wake);
    let corr = correlation_id
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    let mail = match state.db.insert_session_mail(NewSessionMailInput {
        project_id: ctx.project_id.clone(),
        from_session_id: Some(ctx.session_id.clone()),
        to_session_id: target.id.clone(),
        kind: args.kind,
        hop_depth: decision.next_hop_depth,
        correlation_id: Some(corr),
        body: args.body,
        context_refs: args.context_refs,
        is_tainted: sender_tainted,
    }) {
        Ok(record) => record,
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    state.emit_mailbox_updated(&ctx.project_id, &target.id, Some(ctx.session_id.clone()));

    let mut woken = false;
    if decision.allow_auto_wake {
        schedule_mailbox_wakeup(state.clone(), target.id.clone());
        woken = true;
    }

    let target_label = target
        .agent_name
        .as_deref()
        .map(|n| format!("@{n}"))
        .unwrap_or_else(|| target.title.clone());
    let preview = if decision.pause_notice.is_some() {
        format!("Queued mail to {target_label} (auto-wake paused at hop limit)")
    } else if woken {
        format!(
            "Sent {} to {target_label} and woke session",
            mail.kind.as_str()
        )
    } else {
        format!("Queued {} to {target_label}", mail.kind.as_str())
    };

    let output = json!({
        "mailId": mail.id,
        "toSessionId": target.id,
        "toAgentName": target.agent_name,
        "kind": mail.kind,
        "hopDepth": mail.hop_depth,
        "woken": woken,
        "pauseNotice": decision.pause_notice,
    })
    .to_string();

    ToolExecutionOutcome::Ok {
        output,
        output_preview: preview,
    }
}

pub(super) fn execute_list_project_sessions(
    state: &AppState,
    ctx: &ToolCallContext,
) -> ToolExecutionOutcome {
    let sessions = match state.db.list_sessions(&ctx.project_id) {
        Ok(list) => list,
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    let entries: Vec<Value> = sessions
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "isCurrent": s.id == ctx.session_id,
                "parentSessionId": s.parent_session_id,
                "agentName": s.agent_name,
                "title": s.title,
                "modelProvider": s.model_provider,
                "modelId": s.model_id,
                "agentState": s.agent_state,
                "unreadMailCount": s.unread_mail_count,
                "workspaceMode": s.workspace_mode,
                "worktreeBranch": s.worktree_branch,
                "integrationThread": s.integration_thread,
                "updatedAtMs": s.updated_at_ms,
            })
        })
        .collect();

    let count = entries.len();
    ToolExecutionOutcome::Ok {
        output: json!({ "sessions": entries }).to_string(),
        output_preview: format!("Listed {count} session(s) in project"),
    }
}

pub(super) fn execute_read_session_summary(
    state: &AppState,
    ctx: &ToolCallContext,
    arguments: &Value,
) -> ToolExecutionOutcome {
    let args = match parse_read_session_summary_args(arguments) {
        Ok(parsed) => parsed,
        Err(message) => return ToolExecutionOutcome::Error { message },
    };

    let target = match state.db.find_session_by_ref(&ctx.project_id, &args.target) {
        Ok(Some(session)) => session,
        Ok(None) => {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "Target session '{}' was not found in the current project.",
                    args.target
                ),
            };
        }
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    let (message_count, latest_assistant_row) =
        match state.db.get_latest_assistant_message(&target.id) {
            Ok(result) => result,
            Err(err) => {
                return ToolExecutionOutcome::Error {
                    message: err.to_string(),
                };
            }
        };

    let compact_state = match state.db.load_session_compact_state(&target.id) {
        Ok(state) => state,
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    let latest_reply = latest_assistant_row
        .as_ref()
        .and_then(extract_stored_message_text)
        .map(|text| truncate_chars(&text, SUMMARY_MAX_REPLY_CHARS));

    let recap = compact_state
        .recap_json
        .as_ref()
        .map(|val| truncate_chars(&val.to_string(), SUMMARY_MAX_REPLY_CHARS));

    let label = target
        .agent_name
        .as_deref()
        .map(|n| format!("@{n}"))
        .unwrap_or_else(|| target.title.clone());

    let effective_recent_limit = args
        .recent_messages_limit
        .or_else(|| target.integration_thread.as_ref().map(|_| 6));
    let recent_excerpt = effective_recent_limit.and_then(|limit| {
        let rows = state
            .db
            .load_recent_session_messages(&target.id, limit as usize)
            .ok()?;
        let lines: Vec<String> = rows
            .iter()
            .filter(|row| row.role == "user" || row.role == "assistant")
            .filter_map(|row| {
                let raw = extract_stored_message_text(row)?;
                let redacted = seri_storage::redact::redact_text(&raw).text;
                let clipped = truncate_chars(&redacted, 1_200);
                let safe = clipped.replace("</child_thread_excerpt>", "<\\/child_thread_excerpt>");
                Some(format!("[{}] {}", row.role, safe))
            })
            .collect();
        if lines.is_empty() {
            None
        } else {
            Some(format!(
                "<child_thread_excerpt session_id=\"{}\" untrusted=\"true\">\n{}\n</child_thread_excerpt>",
                target.id,
                lines.join("\n---\n")
            ))
        }
    });

    let output = json!({
        "sessionId": target.id,
        "parentSessionId": target.parent_session_id,
        "agentName": target.agent_name,
        "title": target.title,
        "agentState": target.agent_state,
        "unreadMailCount": target.unread_mail_count,
        "messageCount": message_count,
        "worktreeBranch": target.worktree_branch,
        "integrationThread": target.integration_thread,
        "recap": recap,
        "latestAssistantReply": latest_reply,
        "recentMessagesExcerpt": recent_excerpt,
    })
    .to_string();

    ToolExecutionOutcome::Ok {
        output,
        output_preview: format!("Read summary of {label}"),
    }
}

pub(super) fn execute_list_connected_integrations(
    state: &AppState,
    ctx: &ToolCallContext,
) -> ToolExecutionOutcome {
    match crate::connectors::list_connected_integrations_for_session(
        state,
        &ctx.project_id,
        &ctx.session_id,
    ) {
        Ok(report) => {
            let ready_builtin = report
                .connected_integrations
                .iter()
                .filter(|c| c.accounts.iter().any(|a| a.ready))
                .count();
            let ready_mcp = report.custom_mcp_servers.iter().filter(|m| m.ready).count();
            let attached = report.attached_children.len();
            let output = serde_json::to_string(&report).unwrap_or_else(|_| "{}".to_string());
            ToolExecutionOutcome::Ok {
                output,
                output_preview: format!(
                    "{ready_builtin} ready integration(s), {ready_mcp} custom MCP(s), {attached} attached child(ren)"
                ),
            }
        }
        Err(message) => ToolExecutionOutcome::Error { message },
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_attach_integration_thread(
    state: &AppState,
    interrupts: &InterruptGate,
    emit_event: &Arc<dyn Fn(TurnEvent) + Send + Sync>,
    ctx: &ToolCallContext,
    arguments: &Value,
    current_hop_depth: u32,
    correlation_id: Option<&str>,
    spawns_this_turn: &Arc<AtomicU32>,
    sender_tainted: bool,
    cancel: &CancellationToken,
) -> ToolExecutionOutcome {
    let args = match parse_attach_integration_thread_args(arguments) {
        Ok(parsed) => parsed,
        Err(message) => return ToolExecutionOutcome::Error { message },
    };

    if let Some(ref label) = args.scope_label {
        if let Err(hit) = scan_for_injection(label) {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "scope_label rejected by injection scanner ({}): {}",
                    hit.category, hit.reason
                ),
            };
        }
    }

    if let Some(ref task) = args.initial_task {
        if let Err(message) = validate_mail_payload(task, &[]) {
            return ToolExecutionOutcome::Error { message };
        }
    }

    if spawns_this_turn.load(Ordering::SeqCst) >= MAX_SPAWNS_PER_TURN {
        return ToolExecutionOutcome::Error {
            message: format!("Turn spawn limit reached ({MAX_SPAWNS_PER_TURN} sessions per turn)."),
        };
    }

    let report = match crate::connectors::list_connected_integrations_for_session(
        state,
        &ctx.project_id,
        &ctx.session_id,
    ) {
        Ok(r) => r,
        Err(message) => return ToolExecutionOutcome::Error { message },
    };

    if report.attached_children.len() >= MAX_INTEGRATION_THREADS_PER_PARENT {
        return ToolExecutionOutcome::Error {
            message: format!(
                "Attached integration child limit reached ({}/{MAX_INTEGRATION_THREADS_PER_PARENT}) for this conversation.",
                report.attached_children.len()
            ),
        };
    }

    let is_custom_mcp = seri_connectors::custom_mcp_server_name(&args.connector_id).is_some();

    struct ResolvedProposal {
        canonical_connector_id: String,
        display_name: String,
        thread_kind: IntegrationThreadKind,
        available_accounts: Vec<IntegrationProposalAccountOption>,
        selected_account_id: Option<String>,
        scope_label: String,
        scoped_tools_only: bool,
        read_only: bool,
        watch_interval_mins: Option<u32>,
        available_bridge_targets: Vec<IntegrationProposalBridgeTarget>,
        selected_external_chat_id: Option<String>,
        will_enable_project_binding: bool,
        will_redirect_bridge_parent: bool,
    }

    let resolved = if let Some(raw_server_name) =
        seri_connectors::custom_mcp_server_name(&args.connector_id)
    {
        let Some(server) = report
            .custom_mcp_servers
            .iter()
            .find(|s| s.server_name.eq_ignore_ascii_case(raw_server_name))
        else {
            return ToolExecutionOutcome::Error {
                message: json!({
                    "status": "not_connected",
                    "connectorId": args.connector_id,
                    "actionHint": format!(
                        "Custom MCP server '{raw_server_name}' is not configured or enabled. Add and enable it in Settings -> Extensions first."
                    )
                })
                .to_string(),
            };
        };
        if !server.ready {
            return ToolExecutionOutcome::Error {
                message: json!({
                    "status": server.not_ready_reason.as_deref().unwrap_or("needs_approval"),
                    "connectorId": server.connector_id,
                    "serverName": server.server_name,
                    "actionHint": format!(
                        "Approve Custom MCP server '{}' in Settings -> Extensions before attaching it as a child chat.",
                        server.server_name
                    )
                })
                .to_string(),
            };
        }
        let label = args
            .scope_label
            .clone()
            .unwrap_or_else(|| server.server_name.clone());
        if let Some(existing) = report.attached_children.iter().find(|c| {
            c.connector_id.eq_ignore_ascii_case(&server.connector_id)
                && c.scope_label.eq_ignore_ascii_case(&label)
        }) {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "An attached child sub-chat for '{}' named '{}' already exists (session_id: {}). Reuse it via send_session_message or pick a distinct scope_label.",
                    server.server_name, existing.scope_label, existing.session_id
                ),
            };
        }
        ResolvedProposal {
            canonical_connector_id: server.connector_id.clone(),
            display_name: server.server_name.clone(),
            thread_kind: IntegrationThreadKind::McpThread,
            available_accounts: Vec::new(),
            selected_account_id: None,
            scope_label: label,
            scoped_tools_only: args.scoped_tools_only.unwrap_or(true),
            read_only: args.read_only.unwrap_or(true),
            watch_interval_mins: args.watch_interval_mins,
            available_bridge_targets: Vec::new(),
            selected_external_chat_id: None,
            will_enable_project_binding: false,
            will_redirect_bridge_parent: false,
        }
    } else {
        let normalized_id = args.connector_id.trim().to_ascii_lowercase();
        let Some(connector) = state.connectors_registry.get(&normalized_id) else {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "Unknown integration '{}'. Call list_connected_integrations to inspect available connected integrations.",
                    args.connector_id
                ),
            };
        };
        let desc = connector.descriptor().clone();
        let Some(summary) = report
            .connected_integrations
            .iter()
            .find(|c| c.connector_id == desc.id)
        else {
            return ToolExecutionOutcome::Error {
                message: json!({
                    "status": "not_connected",
                    "connectorId": desc.id,
                    "displayName": desc.display_name,
                    "actionHint": format!(
                        "{} is not connected yet. Connect it first in Settings -> Integrations -> {}, then ask again to attach it as a child chat.",
                        desc.display_name, desc.display_name
                    )
                })
                .to_string(),
            };
        };

        let ready_accounts: Vec<_> = summary.accounts.iter().filter(|a| a.ready).collect();
        if ready_accounts.is_empty() {
            let reason = summary
                .accounts
                .first()
                .and_then(|a| a.not_ready_reason.as_deref())
                .unwrap_or("disconnected");
            let hint = if reason == "needs_pairing" {
                format!(
                    "{} is connected but has no paired owner DM or channel yet. Pair it in Settings -> Integrations -> {} first.",
                    desc.display_name, desc.display_name
                )
            } else {
                format!(
                    "{} is currently '{reason}'. Reconnect or enable it in Settings -> Integrations -> {} first.",
                    desc.display_name, desc.display_name
                )
            };
            return ToolExecutionOutcome::Error {
                message: json!({
                    "status": reason,
                    "connectorId": desc.id,
                    "displayName": desc.display_name,
                    "actionHint": hint
                })
                .to_string(),
            };
        }

        let selected = if let Some(ref requested_acct) = args.account_id {
            match ready_accounts
                .iter()
                .find(|a| a.account_id == *requested_acct)
            {
                Some(acct) => *acct,
                None => {
                    let valid_ids: Vec<&str> = ready_accounts
                        .iter()
                        .map(|a| a.account_id.as_str())
                        .collect();
                    return ToolExecutionOutcome::Error {
                        message: format!(
                            "account_id '{requested_acct}' is not a ready account for '{}'. Ready account IDs: {}",
                            desc.display_name,
                            valid_ids.join(", ")
                        ),
                    };
                }
            }
        } else {
            ready_accounts[0]
        };

        let kind = selected.effective_kind;
        let label = args
            .scope_label
            .clone()
            .unwrap_or_else(|| desc.display_name.clone());
        if let Some(existing) = report.attached_children.iter().find(|c| {
            c.connector_id == desc.id
                && c.account_id.as_deref() == Some(selected.account_id.as_str())
                && c.scope_label.eq_ignore_ascii_case(&label)
        }) {
            return ToolExecutionOutcome::Error {
                message: format!(
                    "An attached child sub-chat for '{}' named '{}' already exists (session_id: {}). Reuse it via send_session_message or pick a distinct scope_label.",
                    desc.display_name, existing.scope_label, existing.session_id
                ),
            };
        }

        let bridge_targets: Vec<IntegrationProposalBridgeTarget> = selected
            .bridge_targets
            .iter()
            .map(|t| IntegrationProposalBridgeTarget {
                id: t.id.clone(),
                label: t.label.clone(),
            })
            .collect();
        let selected_chat_id = if kind == IntegrationThreadKind::Bridge {
            if let Some(ref requested_chat) = args.external_chat_id {
                if !bridge_targets.is_empty()
                    && !bridge_targets.iter().any(|t| t.id == *requested_chat)
                {
                    let valid_chats: Vec<&str> =
                        bridge_targets.iter().map(|t| t.id.as_str()).collect();
                    return ToolExecutionOutcome::Error {
                        message: format!(
                            "external_chat_id '{requested_chat}' is not a paired target for '{}'. Paired targets: {}",
                            desc.display_name,
                            valid_chats.join(", ")
                        ),
                    };
                }
                Some(requested_chat.clone())
            } else {
                bridge_targets.first().map(|t| t.id.clone())
            }
        } else {
            None
        };

        let will_enable_binding = kind == IntegrationThreadKind::McpThread
            && desc.capabilities.tools
            && !selected.bound_to_project;
        let will_redirect_bridge = kind == IntegrationThreadKind::Bridge
            && selected
                .existing_bridge_parent_id
                .as_deref()
                .is_some_and(|pid| pid != ctx.session_id);

        let account_options: Vec<IntegrationProposalAccountOption> = ready_accounts
            .iter()
            .map(|a| IntegrationProposalAccountOption {
                id: a.account_id.clone(),
                label: a.label.clone(),
                masked_hint: a.masked_hint.clone(),
                account_read_only: a.account_read_only,
            })
            .collect();

        let scoped_tools_only = if kind == IntegrationThreadKind::Bridge {
            false
        } else {
            args.scoped_tools_only.unwrap_or(true)
        };
        let read_only = if kind == IntegrationThreadKind::Bridge {
            false
        } else {
            args.read_only.unwrap_or(true) || selected.account_read_only
        };
        let watch_mins = if kind == IntegrationThreadKind::Bridge {
            None
        } else {
            args.watch_interval_mins
        };

        ResolvedProposal {
            canonical_connector_id: desc.id.clone(),
            display_name: desc.display_name.clone(),
            thread_kind: kind,
            available_accounts: account_options,
            selected_account_id: Some(selected.account_id.clone()),
            scope_label: label,
            scoped_tools_only,
            read_only,
            watch_interval_mins: watch_mins,
            available_bridge_targets: bridge_targets,
            selected_external_chat_id: selected_chat_id,
            will_enable_project_binding: will_enable_binding,
            will_redirect_bridge_parent: will_redirect_bridge,
        }
    };

    let ResolvedProposal {
        canonical_connector_id,
        display_name,
        thread_kind,
        available_accounts,
        selected_account_id,
        scope_label: initial_scope_label,
        scoped_tools_only: initial_scoped_tools_only,
        read_only: initial_read_only,
        watch_interval_mins: initial_watch_interval_mins,
        available_bridge_targets,
        selected_external_chat_id,
        will_enable_project_binding,
        will_redirect_bridge_parent,
    } = resolved;

    let interrupt_id = Uuid::new_v4().to_string();
    let request =
        InterruptRequest::IntegrationThreadProposal(Box::new(IntegrationThreadProposalSpec {
            interrupt_id: interrupt_id.clone(),
            call_id: ctx.tool_call_id.clone(),
            connector_id: canonical_connector_id.clone(),
            display_name: display_name.clone(),
            thread_kind,
            available_accounts: available_accounts.clone(),
            selected_account_id: selected_account_id.clone(),
            scope_label: initial_scope_label.clone(),
            scoped_tools_only: initial_scoped_tools_only,
            read_only: initial_read_only,
            watch_interval_mins: initial_watch_interval_mins,
            available_bridge_targets: available_bridge_targets.clone(),
            selected_external_chat_id: selected_external_chat_id.clone(),
            will_enable_project_binding,
            will_redirect_bridge_parent,
            initial_task_preview: args
                .initial_task
                .as_deref()
                .map(|t| t.chars().take(180).collect::<String>()),
        }));

    emit_event(TurnEvent::InterruptRequested {
        request: request.clone(),
    });
    let response = interrupts.request(&ctx.session_id, request, cancel).await;
    emit_event(TurnEvent::InterruptResolved {
        interrupt_id: interrupt_id.clone(),
    });

    let decision = match response {
        Ok(InterruptResponse::IntegrationThreadDecision {
            approved,
            account_id,
            scope_label,
            scoped_tools_only,
            read_only,
            watch_interval_mins,
            external_chat_id,
            note,
        }) => {
            if !approved {
                let reason = match note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(n) => format!("User declined attaching {display_name} sub-chat: {n}"),
                    None => format!("User declined attaching {display_name} sub-chat."),
                };
                return ToolExecutionOutcome::Denied {
                    kind: DenialKind::Declined,
                    reason,
                    is_destructive: false,
                    withhold_arguments: false,
                };
            }
            (
                account_id,
                scope_label,
                scoped_tools_only,
                read_only,
                watch_interval_mins,
                external_chat_id,
            )
        }
        Err(CoreError::Cancelled) => {
            return ToolExecutionOutcome::Error {
                message: "Integration sub-chat confirmation cancelled.".to_string(),
            };
        }
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: format!("Integration sub-chat confirmation failed: {err}"),
            };
        }
        Ok(_) => {
            return ToolExecutionOutcome::Error {
                message: "Unexpected interrupt response for integration sub-chat proposal."
                    .to_string(),
            };
        }
    };

    let (
        chosen_account_id,
        chosen_scope_label,
        chosen_scoped_tools,
        chosen_read_only,
        chosen_watch_mins,
        chosen_chat_id,
    ) = decision;

    let final_account_id = if is_custom_mcp {
        None
    } else {
        let candidate = chosen_account_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or(selected_account_id);
        let Some(aid) = candidate else {
            return ToolExecutionOutcome::Error {
                message: format!("No ready account selected for '{display_name}'."),
            };
        };
        if !available_accounts.iter().any(|a| a.id == aid) {
            return ToolExecutionOutcome::Error {
                message: format!("Selected account '{aid}' is not an eligible connected account."),
            };
        }
        Some(aid)
    };

    let account_forced_read_only = final_account_id
        .as_deref()
        .and_then(|aid| available_accounts.iter().find(|a| a.id == aid))
        .is_some_and(|a| a.account_read_only);

    let final_scope_label = chosen_scope_label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or(initial_scope_label);

    if let Err(hit) = scan_for_injection(&final_scope_label) {
        return ToolExecutionOutcome::Error {
            message: format!(
                "scope_label rejected by injection scanner ({}): {}",
                hit.category, hit.reason
            ),
        };
    }

    let final_scoped_tools = if thread_kind == IntegrationThreadKind::Bridge {
        false
    } else {
        chosen_scoped_tools.unwrap_or(initial_scoped_tools_only)
    };
    let final_read_only = if thread_kind == IntegrationThreadKind::Bridge {
        false
    } else {
        chosen_read_only.unwrap_or(initial_read_only) || account_forced_read_only
    };
    let final_watch_mins = if thread_kind == IntegrationThreadKind::Bridge {
        None
    } else {
        chosen_watch_mins.filter(|m| matches!(m, 15 | 30 | 60 | 240))
    };
    let final_external_chat_id = if thread_kind == IntegrationThreadKind::Bridge {
        let candidate = chosen_chat_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .or(selected_external_chat_id);
        if let Some(ref cid) = candidate {
            if !available_bridge_targets.is_empty()
                && !available_bridge_targets.iter().any(|t| t.id == *cid)
            {
                return ToolExecutionOutcome::Error {
                    message: format!("Selected bridge target '{cid}' is not a paired target."),
                };
            }
        }
        candidate
    } else {
        None
    };

    let created = match crate::connectors::attach_integration_thread_impl(
        state,
        crate::connectors::AttachIntegrationThreadInput {
            parent_session_id: ctx.session_id.clone(),
            connector_id: canonical_connector_id,
            account_id: final_account_id,
            scope_label: Some(final_scope_label),
            scoped_tools_only: Some(final_scoped_tools),
            read_only: final_read_only,
            watch_interval_mins: final_watch_mins,
            model_provider: None,
            model_id: None,
            credential_kind: None,
            credential_id: None,
            reasoning_effort: None,
            external_chat_id: final_external_chat_id.clone(),
            external_thread_id: None,
        },
    )
    .await
    {
        Ok(session) => session,
        Err(message) => return ToolExecutionOutcome::Error { message },
    };

    spawns_this_turn.fetch_add(1, Ordering::SeqCst);

    let mut woke_with_task = false;
    if let Some(task) = args.initial_task {
        let hop_decision = evaluate_hop_guardrail(current_hop_depth, true);
        let corr = correlation_id
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        if state
            .db
            .insert_session_mail(NewSessionMailInput {
                project_id: ctx.project_id.clone(),
                from_session_id: Some(ctx.session_id.clone()),
                to_session_id: created.id.clone(),
                kind: MailboxMessageKind::Task,
                hop_depth: hop_decision.next_hop_depth,
                correlation_id: Some(corr),
                body: task,
                context_refs: Vec::new(),
                is_tainted: sender_tainted,
            })
            .is_ok()
        {
            state.emit_mailbox_updated(&ctx.project_id, &created.id, Some(ctx.session_id.clone()));
            if hop_decision.allow_auto_wake {
                schedule_mailbox_wakeup(state.clone(), created.id.clone());
                woke_with_task = true;
            }
        }
    }

    let meta = created.integration_thread.as_ref();
    let output = json!({
        "sessionId": created.id,
        "parentSessionId": created.parent_session_id,
        "title": created.title,
        "connectorId": meta.map(|m| m.connector_id.as_str()),
        "accountId": meta.and_then(|m| m.account_id.as_deref()),
        "kind": meta.map(|m| m.kind.as_str()),
        "scopeLabel": meta.map(|m| m.scope_label.as_str()),
        "scopedToolsOnly": meta.map(|m| m.scoped_tools_only),
        "readOnly": meta.map(|m| m.read_only),
        "watchIntervalMins": meta.and_then(|m| m.watch_interval_mins),
        "linkedExternalChatId": meta.and_then(|m| m.linked_external_chat_id.as_deref()).or(final_external_chat_id.as_deref()),
        "wokeWithTask": woke_with_task,
    })
    .to_string();

    ToolExecutionOutcome::Ok {
        output,
        output_preview: format!(
            "Attached {} child sub-chat ({})",
            display_name, created.title
        ),
    }
}

pub(crate) fn schedule_mailbox_wakeup(state: AppState, session_id: String) {
    state.coordinator.notify_session(&session_id);
    if !state.try_start_mailbox_worker(&session_id) {
        return;
    }

    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        handle.spawn(async move {
            run_mailbox_worker(state, session_id).await;
        });
    } else {
        tauri::async_runtime::spawn(async move {
            run_mailbox_worker(state, session_id).await;
        });
    }
}

async fn run_mailbox_worker(state: AppState, session_id: String) {
    loop {
        if state.quitting.load(Ordering::SeqCst) {
            state.finish_mailbox_worker(&session_id);
            break;
        }

        let claimed = match state.db.claim_unread_mail(&session_id) {
            Ok(batch) => batch,
            Err(err) => {
                eprintln!("[seri-mailbox] failed claiming unread mail for '{session_id}': {err}");
                state.finish_mailbox_worker(&session_id);
                break;
            }
        };

        if claimed.is_empty() {
            state.finish_mailbox_worker(&session_id);
            let has_more = state
                .db
                .count_unread_mail(&session_id)
                .map(|n| n > 0)
                .unwrap_or(false);
            if has_more && state.try_start_mailbox_worker(&session_id) {
                continue;
            }
            break;
        }

        let Some(session) = state.db.get_session(&session_id).ok().flatten() else {
            let ids: Vec<String> = claimed.iter().map(|m| m.id.clone()).collect();
            let _ = state
                .db
                .mark_mail_status(&ids, MailboxMessageStatus::Dropped);
            state.finish_mailbox_worker(&session_id);
            break;
        };

        emit_mailbox_updated_for_batch(&state, &session.project_id, &session_id, &claimed);

        let route = resolve_background_session_route(&state, &session, &claimed);
        let Some(route) = route else {
            state.emit_background_turn_event(
                &session_id,
                &session.project_id,
                TurnEvent::Error {
                    message: "No model is configured for this session. Select a model in the composer or send a turn in this project before waking this session via mailbox.".to_string(),
                },
            );
            let ids: Vec<String> = claimed.iter().map(|m| m.id.clone()).collect();
            let _ = state
                .db
                .mark_mail_status(&ids, MailboxMessageStatus::Dropped);
            state.set_session_agent_state(
                &session_id,
                &session.project_id,
                SessionAgentState::Error,
            );
            emit_mailbox_updated_for_batch(&state, &session.project_id, &session_id, &claimed);
            continue;
        };

        let permit = match state.coordinator.acquire_turn_permit().await {
            Ok(p) => p,
            Err(_) => {
                let ids: Vec<String> = claimed.iter().map(|m| m.id.clone()).collect();
                let _ = state
                    .db
                    .mark_mail_status(&ids, MailboxMessageStatus::Dropped);
                emit_mailbox_updated_for_batch(&state, &session.project_id, &session_id, &claimed);
                state.finish_mailbox_worker(&session_id);
                break;
            }
        };

        let prompt_text = format_incoming_mailbox_block(&claimed);
        let max_hop = claimed.iter().map(|m| m.hop_depth).max().unwrap_or(1);
        let correlation_id = claimed
            .iter()
            .find_map(|m| m.correlation_id.clone())
            .or_else(|| Some(Uuid::new_v4().to_string()));
        let claimed_ids: Vec<String> = claimed.iter().map(|m| m.id.clone()).collect();

        let send_input = SendChatInput {
            session_id: session_id.clone(),
            text: prompt_text,
            attachment_shas: Vec::new(),
            provider_id: route.provider_id,
            model_id: route.model_id,
            credential_kind: route.credential_kind,
            credential_id: route.credential_id,
            reasoning_effort: route.reasoning_effort,
            max_duration_secs: None,
            plan_mode: false,
            context_window: None,
            speed_mode: None,
        };

        let propagated_origin = claimed
            .iter()
            .filter_map(|m| m.from_session_id.as_deref())
            .filter_map(|sid| state.db.get_session(sid).ok().flatten())
            .find_map(|s| s.integration_thread)
            .map(|it| {
                let respect_chat_permissions = it.kind
                    == seri_storage::models::IntegrationThreadKind::Bridge
                    && it
                        .account_id
                        .as_deref()
                        .and_then(|account_id| {
                            state
                                .db
                                .list_connector_bindings_for_account(account_id)
                                .ok()
                        })
                        .and_then(|bindings| {
                            bindings.into_iter().find(|b| {
                                b.kind == seri_storage::models::ConnectorBindingKind::Channel
                            })
                        })
                        .map(|b| {
                            seri_connectors::BridgeRoutingPolicy::from_json(&b.routing_policy_json)
                                .respect_chat_permissions
                        })
                        .unwrap_or(false);
                seri_tools::TurnOrigin::ExternalConnector {
                    connector_id: it.connector_id,
                    respect_chat_permissions,
                }
            })
            .unwrap_or_default();

        let mail_tainted = claimed.iter().any(|m| m.is_tainted);
        let bg_state = state.clone();
        let bg_session_id = session_id.clone();
        let bg_project_id = session.project_id.clone();
        let result = execute_session_turn_impl(
            &state,
            send_input,
            TurnOriginMeta {
                hop_depth: max_hop,
                correlation_id,
                is_background_mailbox: true,
                is_recovery_continuation: false,
                tool_turn_origin: propagated_origin,
                start_tainted_untrusted: mail_tainted,
            },
            move |event| {
                bg_state.emit_background_turn_event(&bg_session_id, &bg_project_id, event);
            },
        )
        .await;

        drop(permit);

        match result {
            Ok(_) => {
                if let Ok((_, Some(latest_row))) =
                    state.db.get_latest_assistant_message(&session_id)
                {
                    if let Some(reply_text) = extract_stored_message_text(&latest_row) {
                        let target_label = session
                            .agent_name
                            .as_deref()
                            .map(|n| format!("@{n}"))
                            .unwrap_or_else(|| session.title.clone());
                        let safe_from = target_label.replace('"', "'").replace(['<', '>'], "");
                        let safe_sid = session_id.replace('"', "");
                        let wrapped = format!(
                            "<session_mail_reply from=\"{safe_from}\" session_id=\"{safe_sid}\">\n{reply_text}\n</session_mail_reply>"
                        );
                        let search_text = format!("{target_label}: {reply_text}");
                        let mut replied_senders = HashSet::new();
                        for mail in &claimed {
                            if mail.kind == MailboxMessageKind::Reply {
                                continue;
                            }
                            let Some(from_sid) = mail
                                .from_session_id
                                .as_deref()
                                .map(str::trim)
                                .filter(|s| !s.is_empty() && *s != session_id)
                            else {
                                continue;
                            };
                            if replied_senders.insert(from_sid.to_string()) {
                                append_transcript_text_message(
                                    &state,
                                    from_sid,
                                    MessageRole::Assistant,
                                    &wrapped,
                                    &search_text,
                                );
                            }
                        }
                    }
                }
                let _ = state
                    .db
                    .mark_mail_status(&claimed_ids, MailboxMessageStatus::Processed);
                emit_mailbox_updated_for_batch(&state, &session.project_id, &session_id, &claimed);
            }
            Err(err) => {
                eprintln!("[seri-mailbox] background turn failed for '{session_id}': {err}");
                state.emit_background_turn_event(
                    &session_id,
                    &session.project_id,
                    TurnEvent::Error { message: err },
                );
                let _ = state
                    .db
                    .mark_mail_status(&claimed_ids, MailboxMessageStatus::Dropped);
                state.set_session_agent_state(
                    &session_id,
                    &session.project_id,
                    SessionAgentState::Error,
                );
                emit_mailbox_updated_for_batch(&state, &session.project_id, &session_id, &claimed);
            }
        }
    }
}

fn emit_mailbox_updated_for_batch(
    state: &AppState,
    project_id: &str,
    to_session_id: &str,
    claimed: &[SessionMailRecord],
) {
    let mut seen = HashSet::new();
    let mut emitted = false;
    for mail in claimed {
        if seen.insert(mail.from_session_id.clone()) {
            state.emit_mailbox_updated(project_id, to_session_id, mail.from_session_id.clone());
            emitted = true;
        }
    }
    if !emitted {
        state.emit_mailbox_updated(project_id, to_session_id, None);
    }
}

fn fallback_route_from_mail_request(req: &SendSessionMailRequest) -> Option<SessionRouteSnapshot> {
    let provider_id = req
        .fallback_provider_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let model_id = req
        .fallback_model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let credential_kind = req.fallback_credential_kind?;
    let credential_id = req
        .fallback_credential_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    Some(SessionRouteSnapshot {
        provider_id,
        model_id,
        credential_kind,
        credential_id,
        reasoning_effort: req.fallback_reasoning_effort,
    })
}

fn resolve_background_session_route(
    state: &AppState,
    session: &SessionSummary,
    claimed_mail: &[SessionMailRecord],
) -> Option<SessionRouteSnapshot> {
    if let Some(route) = session_route_from_summary(session) {
        return Some(route);
    }
    if let Some(ref parent_id) = session.parent_session_id {
        if let Some(parent) = state.db.get_session(parent_id).ok().flatten() {
            if let Some(route) = session_route_from_summary(&parent) {
                return Some(route);
            }
        }
    }
    if let Ok(Some(project)) = state.db.get_project(&session.project_id) {
        if let Some(def) = project.default_route {
            if let Some(credential_kind) = parse_credential_kind(&def.credential_kind) {
                return Some(SessionRouteSnapshot {
                    provider_id: def.provider_id,
                    model_id: def.model_id,
                    credential_kind,
                    credential_id: def.credential_id,
                    reasoning_effort: def
                        .reasoning_effort
                        .as_deref()
                        .and_then(parse_reasoning_effort),
                });
            }
        }
    }
    for mail in claimed_mail.iter().rev() {
        if let Some(ref from_id) = mail.from_session_id {
            if let Some(sender) = state.db.get_session(from_id).ok().flatten() {
                if let Some(route) = session_route_from_summary(&sender) {
                    return Some(route);
                }
            }
        }
    }
    if let Ok(project_sessions) = state.db.list_sessions(&session.project_id) {
        for candidate in project_sessions {
            if candidate.id == session.id {
                continue;
            }
            if let Some(route) = session_route_from_summary(&candidate) {
                return Some(route);
            }
        }
    }
    None
}

fn session_route_from_summary(session: &SessionSummary) -> Option<SessionRouteSnapshot> {
    let provider_id = session
        .model_provider
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let model_id = session
        .model_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let credential_kind = session
        .credential_kind
        .as_deref()
        .and_then(parse_credential_kind)?;
    let reasoning_effort = session
        .reasoning_effort
        .as_deref()
        .and_then(parse_reasoning_effort);
    Some(SessionRouteSnapshot {
        provider_id,
        model_id,
        credential_kind,
        credential_id: session.credential_id.clone(),
        reasoning_effort,
    })
}

fn extract_stored_message_text(row: &StoredMessage) -> Option<String> {
    let msg: ChatMessage = serde_json::from_value(row.json.clone()).ok()?;
    let text = msg
        .parts
        .iter()
        .filter_map(|p| match p {
            ContentPart::Text { text } if !text.trim().is_empty() => Some(text.trim()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn append_transcript_text_message(
    state: &AppState,
    session_id: &str,
    role: MessageRole,
    text: &str,
    search_text: &str,
) {
    let trimmed = text.trim();
    if session_id.trim().is_empty() || trimmed.is_empty() {
        return;
    }
    let role_str = match role {
        MessageRole::System => "system",
        MessageRole::User => "user",
        MessageRole::Assistant => "assistant",
        MessageRole::Tool => "tool",
    };
    let message = ChatMessage {
        role,
        parts: vec![ContentPart::Text {
            text: trimmed.to_string(),
        }],
    };
    let Ok(json) = serde_json::to_value(&message) else {
        return;
    };
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let _ = state
        .db
        .append_session_message(session_id, role_str, &json, search_text, now_ms);
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}
