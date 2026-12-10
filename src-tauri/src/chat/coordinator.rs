use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_core::{
    evaluate_hop_guardrail, format_incoming_mailbox_block, parse_read_session_summary_args,
    parse_send_session_message_args, parse_spawn_agent_session_args, ConversationArchive,
    ToolCallContext, ToolExecutionOutcome, MAX_ACTIVE_AGENT_SESSIONS, MAX_SPAWNS_PER_TURN,
};
use seri_extensions::scan_for_injection;
use seri_providers::{ContentPart, CredentialKind, MessageRole, ReasoningEffort};
use seri_storage::models::{
    CreateAgentSessionInput, MailboxContextRef, MailboxMessageKind, MailboxMessageStatus,
    NewSessionMailInput, SessionAgentState, SessionMailRecord, SessionSummary,
    SessionWorkspaceMode,
};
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

fn validate_mail_payload(body: &str, context_refs: &[MailboxContextRef]) -> Result<(), String> {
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

pub(crate) fn create_agent_session_impl(
    state: &AppState,
    req: CreateAgentSessionRequest,
) -> Result<SessionSummary, String> {
    if req.workspace_mode == SessionWorkspaceMode::Worktree {
        return Err(
            "Git worktree isolation is not enabled in this build yet; use workspace_mode='inherit'."
                .to_string(),
        );
    }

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

    let session = state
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
        })
        .map_err(|err| err.to_string())?;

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

pub(super) fn execute_spawn_agent_session(
    state: &AppState,
    ctx: &ToolCallContext,
    arguments: &Value,
    parent_route: &SessionRouteSnapshot,
    current_hop_depth: u32,
    correlation_id: Option<&str>,
    spawns_this_turn: &Arc<AtomicU32>,
) -> ToolExecutionOutcome {
    let args = match parse_spawn_agent_session_args(arguments) {
        Ok(parsed) => parsed,
        Err(message) => return ToolExecutionOutcome::Error { message },
    };

    if args.workspace_mode == SessionWorkspaceMode::Worktree {
        return ToolExecutionOutcome::Error {
            message: "Git worktree isolation is not enabled in this build yet; use workspace_mode='inherit'.".to_string(),
        };
    }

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
        Ok(session) => session,
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    spawns_this_turn.fetch_add(1, Ordering::SeqCst);
    state.set_session_agent_state(&created.id, &created.project_id, SessionAgentState::Idle);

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

    let decision = evaluate_hop_guardrail(current_hop_depth, args.wake);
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
                "agentName": s.agent_name,
                "title": s.title,
                "modelProvider": s.model_provider,
                "modelId": s.model_id,
                "agentState": s.agent_state,
                "unreadMailCount": s.unread_mail_count,
                "workspaceMode": s.workspace_mode,
                "worktreeBranch": s.worktree_branch,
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

    let archive = match ConversationArchive::load_from_db(&state.db, &target.id) {
        Ok(a) => a,
        Err(err) => {
            return ToolExecutionOutcome::Error {
                message: err.to_string(),
            };
        }
    };

    let latest_reply = archive
        .messages
        .iter()
        .rev()
        .filter(|m| m.role == MessageRole::Assistant)
        .find_map(|m| {
            let text = m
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
                Some(truncate_chars(&text, SUMMARY_MAX_REPLY_CHARS))
            }
        });

    let recap = archive
        .compact
        .recap_json
        .as_ref()
        .map(|val| truncate_chars(&val.to_string(), SUMMARY_MAX_REPLY_CHARS));

    let label = target
        .agent_name
        .as_deref()
        .map(|n| format!("@{n}"))
        .unwrap_or_else(|| target.title.clone());

    let output = json!({
        "sessionId": target.id,
        "agentName": target.agent_name,
        "title": target.title,
        "agentState": target.agent_state,
        "unreadMailCount": target.unread_mail_count,
        "messageCount": archive.messages.len(),
        "worktreeBranch": target.worktree_branch,
        "recap": recap,
        "latestAssistantReply": latest_reply,
    })
    .to_string();

    ToolExecutionOutcome::Ok {
        output,
        output_preview: format!("Read summary of {label}"),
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
        state.finish_mailbox_worker(&session_id);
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

        state.emit_mailbox_updated(&session.project_id, &session_id, None);

        let route = resolve_background_session_route(&state, &session);
        let Some(route) = route else {
            let ids: Vec<String> = claimed.iter().map(|m| m.id.clone()).collect();
            let _ = state
                .db
                .mark_mail_status(&ids, MailboxMessageStatus::Dropped);
            state.set_session_agent_state(
                &session_id,
                &session.project_id,
                SessionAgentState::Error,
            );
            continue;
        };

        let permit = match state.coordinator.acquire_turn_permit().await {
            Ok(p) => p,
            Err(_) => {
                let ids: Vec<String> = claimed.iter().map(|m| m.id.clone()).collect();
                let _ = state
                    .db
                    .mark_mail_status(&ids, MailboxMessageStatus::Dropped);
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

        let result = execute_session_turn_impl(
            &state,
            send_input,
            TurnOriginMeta {
                hop_depth: max_hop,
                correlation_id,
                is_background_mailbox: true,
            },
            |_event| {},
        )
        .await;

        drop(permit);

        match result {
            Ok(_) => {
                let _ = state
                    .db
                    .mark_mail_status(&claimed_ids, MailboxMessageStatus::Processed);
            }
            Err(err) => {
                eprintln!("[seri-mailbox] background turn failed for '{session_id}': {err}");
                let _ = state
                    .db
                    .mark_mail_status(&claimed_ids, MailboxMessageStatus::Dropped);
                state.set_session_agent_state(
                    &session_id,
                    &session.project_id,
                    SessionAgentState::Error,
                );
            }
        }
    }
}

fn resolve_background_session_route(
    state: &AppState,
    session: &SessionSummary,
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

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}
