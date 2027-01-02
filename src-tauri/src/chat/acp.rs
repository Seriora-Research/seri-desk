use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use seri_core::{
    format_mid_turn_steering_envelope, is_external_runtime_provider, todo_list_from_messages,
    AcpError, AcpPermissionOption, AcpPermissionOutcome, AcpPermissionRequest, AcpPromptBlock,
    AcpSessionNewParams, AcpSessionUpdate, ClaudeInboundEvent, ClaudePermissionDecision,
    ClaudePermissionRequest, ClaudeSpawnOptions, CodexApprovalDecision, CodexApprovalKind,
    CodexApprovalPolicy, CodexApprovalRequest, CodexInputBlock, CodexSandboxMode,
    CodexThreadStartParams, CodexTurnStartParams, ConversationArchive, DeltaCoalescerHandle,
    DoneReason, ExternalRuntimeProtocol, InterruptRequest, InterruptResponse,
    MidTurnContextSnapshot, OwnedExternalRuntimeDescriptor, PermissionDecisionKind,
    SessionTurnGuard, TodoItem, TodoStatus, ToolCallContext, ToolExecutor, TrajectoryTurnMeta,
    TurnEvent, TurnSteeringRegistration, DEFAULT_ACP_REQUEST_TIMEOUT,
    DEFAULT_CODEX_REQUEST_TIMEOUT,
};
use seri_providers::{
    classify_model_tier, ChatMessage, ContentPart, CostReport, CostStatus, CredentialKind,
    MessageRole, TokenUsage,
};
use seri_storage::models::{
    Project, SessionAgentState, SessionRuntimeKind, SessionSummary, SessionWorkspaceMode,
};
use seri_storage::redact::redact_text;
use seri_tools::{is_shell_tool, PermissionMode};
use uuid::Uuid;

use crate::acp::{
    format_acp_error, format_codex_error, AcpSessionEvent, CodexSessionEvent, ExternalRuntimeHub,
};
use crate::acp_mcp_bridge::{
    compute_tools_fingerprint, tool_definitions_to_codex_dynamic_tools,
    tool_outcome_to_bridge_reply, AcpMcpBridge, ActiveBridgeTurn, RecordedToolEvents,
};
use crate::permissions::resolve_effective_policy_for_session;
use crate::state::{AppState, SessionInterruptPayload, SESSION_INTERRUPT_REQUESTED_EVENT};

use super::coordinator::SessionRouteSnapshot;
use super::router::ExternalPlatformToolRouter;
use super::routing::credential_kind_to_str;
use super::{
    build_transcript_view_from_archive, build_user_message_parts, derive_session_title,
    SendChatInput, SessionStateGuard, SessionTranscriptView, TurnOriginMeta, DEFAULT_SESSION_TITLE,
};

const ACP_PROMPT_DEFAULT_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const ACP_TOOL_PREVIEW_MAX_CHARS: usize = 2_000;
const THREAD_REFRESH_RECAP_MAX_MESSAGES: usize = 8;
const THREAD_REFRESH_RECAP_MAX_CHARS_PER_MSG: usize = 600;

fn build_prior_conversation_recap(messages: &[ChatMessage]) -> Option<String> {
    if messages.len() <= 1 {
        return None;
    }
    let prior = &messages[..messages.len() - 1];
    let mut entries = Vec::new();
    for msg in prior.iter().rev() {
        let role = match msg.role {
            MessageRole::User => "User",
            MessageRole::Assistant => "Assistant",
            _ => continue,
        };
        let combined: String = msg
            .parts
            .iter()
            .filter_map(|p| match p {
                ContentPart::Text { text } if !text.trim().is_empty() => Some(text.trim()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        if combined.is_empty() {
            continue;
        }
        let truncated: String = combined
            .chars()
            .take(THREAD_REFRESH_RECAP_MAX_CHARS_PER_MSG)
            .collect();
        entries.push(format!("{role}: {truncated}"));
        if entries.len() >= THREAD_REFRESH_RECAP_MAX_MESSAGES {
            break;
        }
    }
    if entries.is_empty() {
        return None;
    }
    entries.reverse();
    Some(entries.join("\n"))
}

pub(super) fn is_acp_provider(provider_id: &str) -> bool {
    is_external_runtime_provider(provider_id)
}

fn is_shell_acp_permission(request: &AcpPermissionRequest) -> bool {
    let kind = request
        .kind
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        kind.as_str(),
        "execute"
            | "shell"
            | "terminal"
            | "bash"
            | "sh"
            | "powershell"
            | "pwsh"
            | "cmd"
            | "command"
            | "run_command"
    ) || is_shell_tool(&kind)
    {
        return true;
    }
    let title = request.title.trim().to_ascii_lowercase();
    if is_shell_tool(&title)
        || matches!(
            title.as_str(),
            "execute" | "terminal" | "run_command" | "run_terminal_command"
        )
    {
        return true;
    }
    request
        .raw_input
        .as_ref()
        .and_then(serde_json::Value::as_object)
        .is_some_and(|obj| {
            obj.get("CommandLine")
                .or_else(|| obj.get("command"))
                .or_else(|| obj.get("cmd"))
                .and_then(serde_json::Value::as_str)
                .is_some()
        })
}

fn is_readonly_acp_permission(request: &AcpPermissionRequest) -> bool {
    let kind = request
        .kind
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if matches!(
        kind.as_str(),
        "read" | "search" | "fetch" | "list" | "view" | "grep" | "glob" | "inspect" | "think"
    ) {
        return true;
    }
    let title = request.title.trim().to_ascii_lowercase();
    matches!(
        title.as_str(),
        "read_file" | "grep" | "glob" | "view_file" | "list_dir" | "find_by_name" | "grep_search"
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_acp_turn_impl<F>(
    state: &AppState,
    turn_guard: SessionTurnGuard,
    steering_reg: TurnSteeringRegistration,
    session: SessionSummary,
    project: Project,
    input: SendChatInput,
    origin: TurnOriginMeta,
    on_event: DeltaCoalescerHandle<F>,
) -> Result<SessionTranscriptView, String>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    let descriptor =
        ExternalRuntimeHub::resolve_runtime_by_provider_id(&state.db, &input.provider_id)
            .ok_or_else(|| {
                format!(
                    "Unsupported external runtime provider '{}'.",
                    input.provider_id
                )
            })?;
    let account_id = ExternalRuntimeHub::resolve_account_id(
        &state.db,
        &descriptor,
        input.credential_id.as_deref(),
    );

    let has_connected_account = {
        #[cfg(test)]
        let test_bypass = state
            .acp
            .has_test_connector(&descriptor.id, Some(&account_id));
        #[cfg(not(test))]
        let test_bypass = false;

        if test_bypass {
            true
        } else {
            let profiles = ExternalRuntimeHub::list_profiles_for(&state.db, &descriptor);
            let target_authenticated = profiles
                .iter()
                .find(|p| p.id == account_id)
                .is_some_and(|p| p.authenticated);
            let has_cached_models =
                !ExternalRuntimeHub::load_cached_models_for(&state.db, &descriptor).is_empty();
            target_authenticated || has_cached_models
        }
    };
    if !has_connected_account {
        let msg = format!(
            "No connected {} account. Connect an account in Settings -> Models & Accounts -> Subscriptions to start chatting. Seri will never fall back to a paid API key.",
            descriptor.display_name
        );
        on_event.push(TurnEvent::Error {
            message: msg.clone(),
        });
        drop(steering_reg);
        drop(turn_guard);
        return Err(msg);
    }

    match descriptor.protocol {
        ExternalRuntimeProtocol::AcpStdio => {
            execute_acp_stdio_turn_impl(
                state,
                &descriptor,
                account_id,
                turn_guard,
                steering_reg,
                session,
                project,
                input,
                origin,
                on_event,
            )
            .await
        }
        ExternalRuntimeProtocol::CodexAppServer => {
            execute_codex_app_server_turn_impl(
                state,
                &descriptor,
                account_id,
                turn_guard,
                steering_reg,
                session,
                project,
                input,
                origin,
                on_event,
            )
            .await
        }
        ExternalRuntimeProtocol::ClaudeStreamJson => {
            execute_claude_cli_turn_impl(
                state,
                &descriptor,
                account_id,
                turn_guard,
                steering_reg,
                session,
                project,
                input,
                origin,
                on_event,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_acp_stdio_turn_impl<F>(
    state: &AppState,
    descriptor: &OwnedExternalRuntimeDescriptor,
    account_id: String,
    turn_guard: SessionTurnGuard,
    steering_reg: TurnSteeringRegistration,
    session: SessionSummary,
    project: Project,
    input: SendChatInput,
    origin: TurnOriginMeta,
    on_event: DeltaCoalescerHandle<F>,
) -> Result<SessionTranscriptView, String>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    let session_id = session.id.clone();
    let cancel = turn_guard.cancel_token();
    let mut state_guard = SessionStateGuard::enter(state, &session_id, &session.project_id);

    let trimmed_text = input.text.trim().to_string();
    let user_parts =
        build_user_message_parts(state, &session_id, &trimmed_text, &input.attachment_shas)?;

    let mut archive =
        ConversationArchive::load_from_db(&state.db, &session_id).map_err(|err| err.to_string())?;
    let should_auto_title = session.agent_name.is_none()
        && session.title == DEFAULT_SESSION_TITLE
        && archive.messages.is_empty();

    archive.push(ChatMessage {
        role: MessageRole::User,
        parts: user_parts,
    });

    let requested_model_id = input.model_id.trim().to_string();
    state
        .db
        .update_session_route_with_credential(
            &session_id,
            &descriptor.provider_id,
            &requested_model_id,
            credential_kind_to_str(seri_providers::CredentialKind::Subscription),
            Some(&account_id),
            input.reasoning_effort.map(|e| e.as_str()),
        )
        .map_err(|err| err.to_string())?;

    if should_auto_title {
        if let Some(auto_title) = derive_session_title(&trimmed_text) {
            let _ = state.db.update_session_title(&session_id, &auto_title);
        }
    }

    let cwd_path = resolve_acp_cwd(state, &session, &project)?;
    let cwd_str = cwd_path.to_string_lossy().to_string();
    let workspace_roots: Vec<PathBuf> = if project.roots.is_empty() {
        vec![cwd_path.clone()]
    } else {
        project.roots.iter().map(PathBuf::from).collect()
    };

    let effective_policy =
        resolve_effective_policy_for_session(&state.db, &session.project_id, &session.id)?;

    let emit_for_platform = on_event.clone();
    let router_emit: Arc<dyn Fn(TurnEvent) + Send + Sync> = Arc::new(move |ev| {
        emit_for_platform.push(ev);
    });
    let parent_route = SessionRouteSnapshot {
        provider_id: descriptor.provider_id.to_string(),
        model_id: requested_model_id.clone(),
        credential_kind: CredentialKind::Subscription,
        credential_id: Some(account_id.clone()),
        reasoning_effort: input.reasoning_effort,
    };
    let platform_router = Arc::new(
        ExternalPlatformToolRouter::build_for_session(
            state,
            &session,
            &project,
            &workspace_roots,
            effective_policy.clone(),
            input.plan_mode,
            parent_route,
            &origin,
            router_emit,
            &cancel,
        )
        .await?,
    );
    let platform_defs = platform_router.definitions();
    let tools_fingerprint = compute_tools_fingerprint(
        &platform_defs,
        &format!("acp:{}:{}", effective_policy.mode.as_str(), input.plan_mode),
    );

    let slot = state.acp.acp_slot(&state.db, &descriptor.id, &account_id)?;
    let client = slot.ensure_connected(&state.db, &state.data_dir).await?;
    let can_bridge_mcp = slot.supports_http_mcp() && !platform_defs.is_empty();

    let same_binding = session.acp_agent_id.as_deref() == Some(descriptor.id.as_str())
        && session.credential_id.as_deref().unwrap_or(&account_id) == account_id;
    let (acp_session_id, active_bridge, freshly_created_session) =
        match session.acp_session_id.as_deref() {
            Some(existing)
                if same_binding
                    && !existing.trim().is_empty()
                    && slot.session_matches_fingerprint(existing, &tools_fingerprint) =>
            {
                (
                    existing.to_string(),
                    slot.get_session_bridge(existing),
                    false,
                )
            }
            maybe_old => {
                if let Some(old_id) = maybe_old.filter(|s| !s.trim().is_empty()) {
                    slot.remove_session_binding(old_id);
                }
                let bridge = if can_bridge_mcp {
                    match AcpMcpBridge::start(platform_defs.clone()).await {
                        Ok(b) => Some(b),
                        Err(err) => {
                            eprintln!("[seri-acp] failed to start loopback MCP bridge: {err}");
                            None
                        }
                    }
                } else {
                    None
                };
                let mcp_servers = bridge
                    .as_ref()
                    .map(|b| vec![b.acp_mcp_server_entry()])
                    .unwrap_or_default();
                let created = client
                    .session_new(
                        AcpSessionNewParams {
                            cwd: cwd_str,
                            mcp_servers,
                        },
                        DEFAULT_ACP_REQUEST_TIMEOUT,
                    )
                    .await
                    .map_err(|err| {
                        if let Some(b) = bridge.as_ref() {
                            b.shutdown();
                        }
                        let msg = format_acp_error(
                            &descriptor.display_name,
                            "session/new",
                            &err,
                            &client.stderr_tail(),
                        );
                        slot.set_last_error(Some(msg.clone()));
                        msg
                    })?;
                slot.mark_session_with_fingerprint(&created.session_id, tools_fingerprint);
                slot.set_session_bridge(&created.session_id, bridge.clone());
                state
                    .db
                    .update_session_acp_binding(
                        &session_id,
                        SessionRuntimeKind::Acp,
                        Some(&descriptor.id),
                        Some(&created.session_id),
                    )
                    .map_err(|err| err.to_string())?;
                (created.session_id, bridge, true)
            }
        };

    if session.runtime_kind != SessionRuntimeKind::Acp
        || session.acp_agent_id.as_deref() != Some(descriptor.id.as_str())
    {
        let _ = state.db.update_session_acp_binding(
            &session_id,
            SessionRuntimeKind::Acp,
            Some(&descriptor.id),
            Some(&acp_session_id),
        );
    }

    // Best-effort model + mode sync on the ACP session.
    if !requested_model_id.is_empty()
        && client
            .session_set_config_option(
                &acp_session_id,
                "model",
                &requested_model_id,
                DEFAULT_ACP_REQUEST_TIMEOUT,
            )
            .await
            .is_err()
    {
        let _ = client
            .session_set_model(
                &acp_session_id,
                &requested_model_id,
                DEFAULT_ACP_REQUEST_TIMEOUT,
            )
            .await;
    }

    let desired_mode = if input.plan_mode {
        "plan"
    } else {
        match effective_policy.mode {
            PermissionMode::Auto => "accept-edits",
            _ => "default",
        }
    };
    let _ = client
        .session_set_mode(&acp_session_id, desired_mode, DEFAULT_ACP_REQUEST_TIMEOUT)
        .await;

    let bg_state_acp = state.clone();
    let steering_handle = steering_reg
        .handle()
        .with_mode_label("ACP Agent Session")
        .with_active_bg_provider(Arc::new(move |sid| {
            bg_state_acp.running_bg_task_descriptions(sid)
        }));

    let initial_acp_prompt_text = if freshly_created_session && active_bridge.is_some() {
        let prior_recap = build_prior_conversation_recap(&archive.messages);
        let instructions = platform_router.developer_instructions(prior_recap.as_deref());
        format!("<seri_context>\n{instructions}\n</seri_context>\n\n{trimmed_text}")
    } else {
        trimmed_text.clone()
    };
    let mut current_prompt_blocks = build_acp_prompt_blocks(
        state,
        &session_id,
        &initial_acp_prompt_text,
        &input.attachment_shas,
    )?;

    state.trajectories.ensure_background_writer();
    let acp_model_tier = classify_model_tier(
        &descriptor.provider_id,
        &requested_model_id,
        CredentialKind::Subscription,
    );
    let trajectory_meta = TrajectoryTurnMeta {
        session_id: session_id.clone(),
        project_id: session.project_id.clone(),
        provider_id: descriptor.provider_id.clone(),
        model_id: requested_model_id.clone(),
        model_tier: acp_model_tier,
        credential_kind: CredentialKind::Subscription,
        mode: Some("acp".to_string()),
    };
    state.trajectories.record_turn_start(
        &trajectory_meta,
        input.plan_mode,
        input.reasoning_effort.map(|e| e.as_str()),
        "standard",
    );

    let started_at = Instant::now();
    let timeout = input
        .max_duration_secs
        .map(|secs| Duration::from_secs(u64::from(secs)))
        .unwrap_or(ACP_PROMPT_DEFAULT_TIMEOUT);
    let is_bg = origin.is_background_mailbox;
    let is_readonly_mode = effective_policy.mode == PermissionMode::ReadOnly;
    let cost = CostReport {
        amount_usd: None,
        status: CostStatus::Included,
        source: descriptor.provider_id.to_string(),
    };
    let mut total_input_tokens: u64 = 0;
    let mut total_output_tokens: u64 = 0;

    let final_outcome = loop {
        let (_registration, mut rx) = slot.register_turn_listener(&acp_session_id);
        let step_cancel = cancel.child_token();
        let _bridge_turn_guard = if let Some(ref bridge) = active_bridge {
            Some(
                bridge
                    .attach_turn(ActiveBridgeTurn {
                        executor: Arc::clone(&platform_router) as Arc<dyn ToolExecutor>,
                        project_id: session.project_id.clone(),
                        session_id: session_id.clone(),
                        workspace_roots: workspace_roots.clone(),
                        cancel: step_cancel.clone(),
                    })
                    .await,
            )
        } else {
            None
        };
        let early_steer_triggered = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let watcher_cancel = step_cancel.clone();
        let watcher_main_cancel = cancel.clone();
        let watcher_steering = steering_handle.clone();
        let watcher_triggered = Arc::clone(&early_steer_triggered);
        let watcher_state = state.clone();
        let watcher_sid = session_id.clone();
        let steer_watcher = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    () = watcher_cancel.cancelled() => break,
                    () = watcher_steering.notified() => {
                        if watcher_main_cancel.is_cancelled() {
                            break;
                        }
                        if watcher_state.interrupts.pending_request(&watcher_sid).await.is_some() {
                            continue;
                        }
                        watcher_triggered.store(true, std::sync::atomic::Ordering::SeqCst);
                        watcher_cancel.cancel();
                        break;
                    }
                }
            }
        });

        let state_for_pump = state.clone();
        let session_id_for_pump = session_id.clone();
        let project_id_for_pump = session.project_id.clone();
        let cancel_for_pump = step_cancel.clone();
        let emit_for_pump = on_event.clone();
        let trajectory_for_pump = state.trajectories.clone();
        let trajectory_meta_for_pump = trajectory_meta.clone();
        let descriptor_for_pump = descriptor.clone();

        let pump_handle = tokio::spawn(async move {
            let mut assistant_text = String::new();
            let mut tool_calls: Vec<(String, String, String)> = Vec::new();
            let mut tool_names: HashMap<String, String> = HashMap::new();
            let mut finished_tools: HashSet<String> = HashSet::new();
            let mut tool_results: Vec<(String, String, bool)> = Vec::new();

            while let Some(ev) = rx.recv().await {
                match ev {
                    AcpSessionEvent::SessionUpdate(update) => match update {
                        AcpSessionUpdate::AgentMessageChunk { text } => {
                            if !text.is_empty() {
                                assistant_text.push_str(&text);
                                emit_for_pump.push(TurnEvent::TextDelta { text });
                            }
                        }
                        AcpSessionUpdate::AgentThoughtChunk { text } => {
                            if !text.is_empty() {
                                emit_for_pump.push(TurnEvent::ReasoningDelta { text });
                            }
                        }
                        AcpSessionUpdate::ToolCall {
                            tool_call_id,
                            title,
                            raw_input,
                            ..
                        } => {
                            let call_id = if tool_call_id.is_empty() {
                                format!("acp-call-{}", Uuid::new_v4())
                            } else {
                                tool_call_id
                            };
                            let raw_args_json = raw_input
                                .and_then(|v| serde_json::to_string(&v).ok())
                                .unwrap_or_else(|| "{}".to_string());
                            let args_json = redact_text(&raw_args_json).text;
                            if !tool_names.contains_key(&call_id) {
                                tool_names.insert(call_id.clone(), title.clone());
                                tool_calls.push((
                                    call_id.clone(),
                                    title.clone(),
                                    args_json.clone(),
                                ));
                                let ev = TurnEvent::ToolCall {
                                    call_id,
                                    name: title,
                                    arguments_json: args_json,
                                };
                                trajectory_for_pump
                                    .record_turn_event(&trajectory_meta_for_pump, &ev);
                                emit_for_pump.push(ev);
                            }
                        }
                        AcpSessionUpdate::ToolCallUpdate {
                            tool_call_id,
                            title,
                            status,
                            content,
                            raw_output,
                            is_error,
                        } => {
                            let is_terminal = matches!(
                                status.as_deref(),
                                Some("completed" | "failed" | "error" | "rejected")
                            );
                            if is_terminal && finished_tools.insert(tool_call_id.clone()) {
                                let name = title
                                    .or_else(|| tool_names.get(&tool_call_id).cloned())
                                    .unwrap_or_else(|| "ACP tool".to_string());
                                let raw_preview = content
                                    .or_else(|| {
                                        raw_output.and_then(|v| serde_json::to_string(&v).ok())
                                    })
                                    .unwrap_or_else(|| {
                                        status.clone().unwrap_or_else(|| "completed".to_string())
                                    });
                                let redacted_preview = redact_text(&raw_preview).text;
                                let preview: String = redacted_preview
                                    .chars()
                                    .take(ACP_TOOL_PREVIEW_MAX_CHARS)
                                    .collect();
                                tool_results.push((
                                    tool_call_id.clone(),
                                    preview.clone(),
                                    is_error,
                                ));
                                let ev = TurnEvent::ToolResult {
                                    call_id: tool_call_id,
                                    name,
                                    output_preview: preview,
                                    is_error,
                                };
                                trajectory_for_pump
                                    .record_turn_event(&trajectory_meta_for_pump, &ev);
                                emit_for_pump.push(ev);
                            }
                        }
                        AcpSessionUpdate::Plan { entries } => {
                            let items: Vec<TodoItem> = entries
                                .into_iter()
                                .enumerate()
                                .map(|(idx, entry)| TodoItem {
                                    id: format!("acp-plan-{}", idx + 1),
                                    content: entry.content,
                                    status: match entry.status.as_str() {
                                        "completed" | "done" => TodoStatus::Done,
                                        "in_progress" | "in-progress" => TodoStatus::InProgress,
                                        _ => TodoStatus::Pending,
                                    },
                                })
                                .collect();
                            emit_for_pump.push(TurnEvent::TodoUpdated { items });
                        }
                        AcpSessionUpdate::CurrentModeUpdate { .. }
                        | AcpSessionUpdate::ConfigOptionsUpdate { .. }
                        | AcpSessionUpdate::Other { .. } => {}
                    },
                    AcpSessionEvent::PermissionRequest { request, responder } => {
                        let is_shell = is_shell_acp_permission(&request);
                        if is_readonly_mode && !is_readonly_acp_permission(&request) {
                            let reject = map_decision_to_acp_outcome(
                                PermissionDecisionKind::Deny,
                                &request.options,
                                is_shell,
                            );
                            emit_for_pump.push(TurnEvent::Warning {
                                message: format!(
                                    "Auto-rejected non-read ACP permission '{}' in ReadOnly mode.",
                                    request.title
                                ),
                            });
                            let _ = responder.respond(reject);
                            continue;
                        }
                        let interrupt_id = Uuid::new_v4().to_string();
                        let interrupt_req = build_interrupt_from_acp_permission(
                            &descriptor_for_pump,
                            &interrupt_id,
                            &request,
                        );
                        state_for_pump.set_session_agent_state(
                            &session_id_for_pump,
                            &project_id_for_pump,
                            SessionAgentState::WaitingHuman,
                        );
                        emit_for_pump.push(TurnEvent::InterruptRequested {
                            request: interrupt_req.clone(),
                        });
                        if is_bg {
                            state_for_pump.emit_ui_event(
                                SESSION_INTERRUPT_REQUESTED_EVENT,
                                &SessionInterruptPayload {
                                    session_id: session_id_for_pump.clone(),
                                    project_id: project_id_for_pump.clone(),
                                    request: interrupt_req.clone(),
                                },
                            );
                        }

                        let outcome = match state_for_pump
                            .interrupts
                            .request(&session_id_for_pump, interrupt_req, &cancel_for_pump)
                            .await
                        {
                            Ok(InterruptResponse::PermissionDecision { decision, .. }) => {
                                map_decision_to_acp_outcome(decision, &request.options, is_shell)
                            }
                            _ => AcpPermissionOutcome::Cancelled,
                        };

                        state_for_pump.set_session_agent_state(
                            &session_id_for_pump,
                            &project_id_for_pump,
                            SessionAgentState::Working,
                        );
                        emit_for_pump.push(TurnEvent::InterruptResolved { interrupt_id });
                        let _ = responder.respond(outcome);
                    }
                    AcpSessionEvent::TransportClosed { stderr_tail, .. } => {
                        let msg = if stderr_tail.is_empty() {
                            format!(
                                "{} ACP runtime disconnected unexpectedly.",
                                descriptor_for_pump.display_name
                            )
                        } else {
                            format!(
                                "{} ACP runtime disconnected: {stderr_tail}",
                                descriptor_for_pump.display_name
                            )
                        };
                        let ev = TurnEvent::Error { message: msg };
                        trajectory_for_pump.record_turn_event(&trajectory_meta_for_pump, &ev);
                        emit_for_pump.push(ev);
                        break;
                    }
                }
            }

            (assistant_text, tool_calls, tool_results)
        });

        let prompt_outcome = client
            .session_prompt(
                &acp_session_id,
                current_prompt_blocks,
                step_cancel.clone(),
                timeout,
            )
            .await;

        step_cancel.cancel();
        let _ = steer_watcher.await;
        drop(_bridge_turn_guard);
        drop(_registration);
        let (assistant_text, tool_calls, tool_results) = pump_handle
            .await
            .map_err(|err| format!("ACP stream task failed: {err}"))?;

        if let Ok(ref res) = prompt_outcome {
            total_input_tokens = total_input_tokens.saturating_add(res.input_tokens);
            total_output_tokens = total_output_tokens.saturating_add(res.output_tokens);
        }

        persist_acp_turn_messages(
            &mut archive,
            &state.db,
            &session_id,
            &assistant_text,
            &tool_calls,
            &tool_results,
        )?;

        let steered = early_steer_triggered.load(std::sync::atomic::Ordering::SeqCst)
            || steering_handle.has_pending();
        if !cancel.is_cancelled() && steered {
            let drained = steering_handle.drain_pending();
            if !drained.is_empty() {
                let todos = todo_list_from_messages(&archive.messages);
                let running_bg = steering_handle.running_background_tasks();
                let snapshot = MidTurnContextSnapshot {
                    original_task: Some(&trimmed_text),
                    todos: &todos,
                    running_bg_tasks: &running_bg,
                    deferred_tools: &[],
                    mode_label: Some(
                        "ACP Agent Session (paused cleanly mid-turn to inject early user message)",
                    ),
                };
                let mut combined_envelopes = Vec::with_capacity(drained.len());
                let mut combined_shas = Vec::new();
                for msg in drained {
                    let envelope = format_mid_turn_steering_envelope(&msg.text, &snapshot);
                    combined_envelopes.push(envelope);
                    let mut parts = Vec::with_capacity(msg.attachments.len() + 1);
                    if !msg.text.is_empty() {
                        parts.push(ContentPart::Text {
                            text: msg.text.clone(),
                        });
                    }
                    for att in &msg.attachments {
                        combined_shas.push(att.sha256.clone());
                        parts.push(ContentPart::Artifact {
                            sha256: att.sha256.clone(),
                            mime: att.mime.clone(),
                            bytes: u64::from(att.bytes),
                        });
                    }
                    archive.push(ChatMessage {
                        role: MessageRole::User,
                        parts,
                    });
                    on_event.push(TurnEvent::UserMessageInjected {
                        id: msg.id,
                        text: msg.text,
                        attachments: msg.attachments,
                    });
                }
                let _ = archive.persist_to_db(&state.db, &session_id, &HashSet::new());
                archive.mark_persisted();

                let next_prompt = combined_envelopes.join("\n\n");
                current_prompt_blocks =
                    build_acp_prompt_blocks(state, &session_id, &next_prompt, &combined_shas)?;
                continue;
            }
        }

        break prompt_outcome;
    };

    drop(steering_reg);
    let latency_ms = u32::try_from(started_at.elapsed().as_millis()).unwrap_or(u32::MAX);

    match final_outcome {
        Ok(res) => {
            let reason = match res.stop_reason.as_str() {
                "cancelled" => DoneReason::Aborted,
                "max_turn_requests" | "max_tokens" => DoneReason::MaxIterations,
                "refusal" => DoneReason::ModelRefusal,
                _ => DoneReason::NoToolCall,
            };
            let usage = TokenUsage {
                input_tokens: total_input_tokens,
                output_tokens: total_output_tokens,
                ..Default::default()
            };
            let usage_ev = TurnEvent::Usage {
                usage,
                cost: cost.clone(),
                served_provider: descriptor.provider_id.to_string(),
                latency_ms,
            };
            let done_ev = TurnEvent::Done {
                reason,
                total_usage: usage,
                total_cost: cost,
            };
            state
                .trajectories
                .record_turn_event(&trajectory_meta, &usage_ev);
            state
                .trajectories
                .record_turn_event(&trajectory_meta, &done_ev);
            state.trajectories.flush().await;
            on_event.push(usage_ev);
            on_event.push(done_ev);
            state_guard.set_final(SessionAgentState::Idle);
            drop(state_guard);
            drop(turn_guard);
            if !input.plan_mode && !cancel.is_cancelled() && reason == DoneReason::NoToolCall {
                let roots: Vec<PathBuf> = project.roots.iter().map(PathBuf::from).collect();
                super::maybe_spawn_archivist_for_session_completion(
                    state,
                    &session_id,
                    &session.project_id,
                    &roots,
                    archive.messages.clone(),
                    true,
                );
            }
            build_transcript_view_from_archive(state, &session_id, archive)
        }
        Err(AcpError::Cancelled) => {
            let done_ev = TurnEvent::Done {
                reason: DoneReason::Aborted,
                total_usage: TokenUsage::default(),
                total_cost: cost,
            };
            state
                .trajectories
                .record_turn_event(&trajectory_meta, &done_ev);
            state.trajectories.flush().await;
            on_event.push(done_ev);
            state_guard.set_final(SessionAgentState::Idle);
            drop(state_guard);
            drop(turn_guard);
            build_transcript_view_from_archive(state, &session_id, archive)
        }
        Err(err) => {
            let msg = format_acp_error(
                &descriptor.display_name,
                "session/prompt",
                &err,
                &client.stderr_tail(),
            );
            slot.set_last_error(Some(msg.clone()));
            let err_ev = TurnEvent::Error {
                message: msg.clone(),
            };
            state
                .trajectories
                .record_turn_event(&trajectory_meta, &err_ev);
            state.trajectories.flush().await;
            on_event.push(err_ev);
            state_guard.set_final(SessionAgentState::Error);
            drop(state_guard);
            drop(turn_guard);
            Err(msg)
        }
    }
}

fn resolve_acp_cwd(
    state: &AppState,
    session: &SessionSummary,
    project: &Project,
) -> Result<PathBuf, String> {
    match session.workspace_mode {
        SessionWorkspaceMode::Worktree => {
            let wt_raw = session.worktree_path.as_deref().ok_or_else(|| {
                "Session is configured for worktree isolation, but its worktree path is missing."
                    .to_string()
            })?;
            let wt_path = PathBuf::from(wt_raw);
            if !wt_path.exists() {
                return Err(format!(
                    "Session worktree '{}' no longer exists on disk. Discard or recreate the session worktree.",
                    wt_path.display()
                ));
            }
            Ok(wt_path)
        }
        SessionWorkspaceMode::Inherit => Ok(project
            .roots
            .first()
            .map(PathBuf::from)
            .unwrap_or_else(|| state.data_dir.clone())),
    }
}

fn build_acp_prompt_blocks(
    state: &AppState,
    session_id: &str,
    text: &str,
    attachment_shas: &[String],
) -> Result<Vec<AcpPromptBlock>, String> {
    let mut blocks = Vec::new();
    if !text.is_empty() {
        blocks.push(AcpPromptBlock::Text {
            text: text.to_string(),
        });
    }
    for sha in attachment_shas {
        if let Ok((mime, bytes)) = state.artifacts.read_artifact(&state.db, session_id, sha) {
            blocks.push(AcpPromptBlock::Image {
                data: BASE64_STANDARD.encode(&bytes),
                mime_type: mime,
            });
        }
    }
    if blocks.is_empty() {
        blocks.push(AcpPromptBlock::Text {
            text: String::new(),
        });
    }
    Ok(blocks)
}

fn build_interrupt_from_acp_permission(
    descriptor: &OwnedExternalRuntimeDescriptor,
    interrupt_id: &str,
    req: &AcpPermissionRequest,
) -> InterruptRequest {
    let allow_project_grant = !is_shell_acp_permission(req)
        && req
            .options
            .iter()
            .any(|opt| matches!(opt.kind.as_deref(), Some("allow_always" | "allowAlways")));
    let raw_detail = req
        .raw_input
        .as_ref()
        .and_then(|v| serde_json::to_string_pretty(v).ok())
        .unwrap_or_else(|| req.title.clone());
    let detail = redact_text(&raw_detail).text;
    InterruptRequest::PermissionApproval {
        interrupt_id: interrupt_id.to_string(),
        call_id: req
            .tool_call_id
            .clone()
            .unwrap_or_else(|| format!("acp-perm-{interrupt_id}")),
        tool_name: req.title.clone(),
        category: req
            .kind
            .clone()
            .unwrap_or_else(|| descriptor.provider_id.to_string()),
        summary: format!(
            "{} requested permission: {}",
            descriptor.display_name, req.title
        ),
        detail,
        allow_project_grant,
        suggested_shell_prefix: None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_codex_app_server_turn_impl<F>(
    state: &AppState,
    descriptor: &OwnedExternalRuntimeDescriptor,
    account_id: String,
    turn_guard: SessionTurnGuard,
    steering_reg: TurnSteeringRegistration,
    session: SessionSummary,
    project: Project,
    input: SendChatInput,
    origin: TurnOriginMeta,
    on_event: DeltaCoalescerHandle<F>,
) -> Result<SessionTranscriptView, String>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    let session_id = session.id.clone();
    let cancel = turn_guard.cancel_token();
    let mut state_guard = SessionStateGuard::enter(state, &session_id, &session.project_id);

    let trimmed_text = input.text.trim().to_string();
    let user_parts =
        build_user_message_parts(state, &session_id, &trimmed_text, &input.attachment_shas)?;

    let mut archive =
        ConversationArchive::load_from_db(&state.db, &session_id).map_err(|err| err.to_string())?;
    let should_auto_title = session.agent_name.is_none()
        && session.title == DEFAULT_SESSION_TITLE
        && archive.messages.is_empty();

    archive.push(ChatMessage {
        role: MessageRole::User,
        parts: user_parts,
    });

    let requested_model_id = input.model_id.trim().to_string();
    state
        .db
        .update_session_route_with_credential(
            &session_id,
            &descriptor.provider_id,
            &requested_model_id,
            credential_kind_to_str(seri_providers::CredentialKind::Subscription),
            Some(&account_id),
            input.reasoning_effort.map(|e| e.as_str()),
        )
        .map_err(|err| err.to_string())?;

    if should_auto_title {
        if let Some(auto_title) = derive_session_title(&trimmed_text) {
            let _ = state.db.update_session_title(&session_id, &auto_title);
        }
    }

    let cwd_path = resolve_acp_cwd(state, &session, &project)?;
    let cwd_str = cwd_path.to_string_lossy().to_string();
    let workspace_roots: Vec<PathBuf> = if project.roots.is_empty() {
        vec![cwd_path.clone()]
    } else {
        project.roots.iter().map(PathBuf::from).collect()
    };
    let effective_policy =
        resolve_effective_policy_for_session(&state.db, &session.project_id, &session.id)?;

    let is_readonly_mode = effective_policy.mode == PermissionMode::ReadOnly || input.plan_mode;
    let approval_policy = if is_readonly_mode {
        CodexApprovalPolicy::OnRequest
    } else if matches!(
        effective_policy.mode,
        PermissionMode::Auto | PermissionMode::Turbo
    ) {
        CodexApprovalPolicy::Never
    } else {
        CodexApprovalPolicy::OnRequest
    };
    let sandbox = if is_readonly_mode {
        CodexSandboxMode::ReadOnly
    } else {
        CodexSandboxMode::WorkspaceWrite
    };

    let emit_for_platform = on_event.clone();
    let router_emit: Arc<dyn Fn(TurnEvent) + Send + Sync> = Arc::new(move |ev| {
        emit_for_platform.push(ev);
    });
    let parent_route = SessionRouteSnapshot {
        provider_id: descriptor.provider_id.to_string(),
        model_id: requested_model_id.clone(),
        credential_kind: CredentialKind::Subscription,
        credential_id: Some(account_id.clone()),
        reasoning_effort: input.reasoning_effort,
    };
    let platform_router = Arc::new(
        ExternalPlatformToolRouter::build_for_session(
            state,
            &session,
            &project,
            &workspace_roots,
            effective_policy.clone(),
            input.plan_mode,
            parent_route,
            &origin,
            router_emit,
            &cancel,
        )
        .await?,
    );
    let platform_defs = platform_router.definitions();
    let dynamic_tools = tool_definitions_to_codex_dynamic_tools(&platform_defs);
    let tools_fingerprint = compute_tools_fingerprint(
        &platform_defs,
        &format!(
            "codex:{}:{}",
            effective_policy.mode.as_str(),
            input.plan_mode
        ),
    );

    let slot = state.acp.codex_slot(&account_id)?;
    let client = slot.ensure_connected(&state.db, &state.data_dir).await?;

    let same_binding = session.acp_agent_id.as_deref() == Some(descriptor.id.as_str())
        && session.credential_id.as_deref().unwrap_or(&account_id) == account_id;
    let thread_id = match session.acp_session_id.as_deref() {
        Some(existing)
            if same_binding
                && !existing.trim().is_empty()
                && slot.thread_matches_fingerprint(existing, &tools_fingerprint) =>
        {
            existing.to_string()
        }
        _ => {
            let prior_recap = build_prior_conversation_recap(&archive.messages);
            let developer_instructions = (!dynamic_tools.is_empty())
                .then(|| platform_router.developer_instructions(prior_recap.as_deref()));
            let started = client
                .thread_start(
                    CodexThreadStartParams {
                        cwd: cwd_str.clone(),
                        model: (!requested_model_id.is_empty()).then(|| requested_model_id.clone()),
                        approval_policy,
                        sandbox,
                        ephemeral: false,
                        developer_instructions,
                        dynamic_tools: dynamic_tools.clone(),
                    },
                    DEFAULT_CODEX_REQUEST_TIMEOUT,
                )
                .await
                .map_err(|err| {
                    let msg = format_codex_error("thread/start", &err, &client.stderr_tail());
                    slot.set_last_error(Some(msg.clone()));
                    msg
                })?;
            slot.mark_thread_with_fingerprint(&started.thread_id, tools_fingerprint);
            state
                .db
                .update_session_acp_binding(
                    &session_id,
                    SessionRuntimeKind::Acp,
                    Some(&descriptor.id),
                    Some(&started.thread_id),
                )
                .map_err(|err| err.to_string())?;
            started.thread_id
        }
    };

    if session.runtime_kind != SessionRuntimeKind::Acp
        || session.acp_agent_id.as_deref() != Some(descriptor.id.as_str())
    {
        let _ = state.db.update_session_acp_binding(
            &session_id,
            SessionRuntimeKind::Acp,
            Some(&descriptor.id),
            Some(&thread_id),
        );
    }

    let bg_state = state.clone();
    let steering_handle = steering_reg
        .handle()
        .with_mode_label("Codex App-Server Session")
        .with_active_bg_provider(Arc::new(move |sid| {
            bg_state.running_bg_task_descriptions(sid)
        }));

    let mut current_input_blocks =
        build_codex_input_blocks(state, &session_id, &trimmed_text, &input.attachment_shas);

    state.trajectories.ensure_background_writer();
    let model_tier = classify_model_tier(
        &descriptor.provider_id,
        &requested_model_id,
        CredentialKind::Subscription,
    );
    let trajectory_meta = TrajectoryTurnMeta {
        session_id: session_id.clone(),
        project_id: session.project_id.clone(),
        provider_id: descriptor.provider_id.clone(),
        model_id: requested_model_id.clone(),
        model_tier,
        credential_kind: CredentialKind::Subscription,
        mode: Some("codex-app-server".to_string()),
    };
    state.trajectories.record_turn_start(
        &trajectory_meta,
        input.plan_mode,
        input.reasoning_effort.map(|e| e.as_str()),
        "standard",
    );

    let started_at = Instant::now();
    let timeout = input
        .max_duration_secs
        .map(|secs| Duration::from_secs(u64::from(secs)))
        .unwrap_or(ACP_PROMPT_DEFAULT_TIMEOUT);
    let is_bg = origin.is_background_mailbox;
    let cost = CostReport {
        amount_usd: None,
        status: CostStatus::Included,
        source: descriptor.provider_id.to_string(),
    };
    let mut total_input_tokens: u64 = 0;
    let mut total_output_tokens: u64 = 0;
    let effort_str = input.reasoning_effort.map(|e| match e {
        seri_providers::ReasoningEffort::Off => "none".to_string(),
        seri_providers::ReasoningEffort::Low => "low".to_string(),
        seri_providers::ReasoningEffort::Medium => "medium".to_string(),
        seri_providers::ReasoningEffort::High => "high".to_string(),
        seri_providers::ReasoningEffort::Max => "xhigh".to_string(),
    });

    let final_outcome: Result<String, String> = loop {
        let (_registration, mut rx) = slot.register_turn_listener(&thread_id);
        let step_cancel = cancel.child_token();
        let early_steer_triggered = Arc::new(std::sync::atomic::AtomicBool::new(false));

        let started_turn = match client
            .turn_start(
                CodexTurnStartParams {
                    thread_id: thread_id.clone(),
                    input: current_input_blocks.clone(),
                    model: (!requested_model_id.is_empty()).then(|| requested_model_id.clone()),
                    effort: effort_str.clone(),
                    cwd: Some(cwd_str.clone()),
                    approval_policy: Some(approval_policy),
                    sandbox: Some(sandbox),
                },
                DEFAULT_CODEX_REQUEST_TIMEOUT,
            )
            .await
        {
            Ok(h) => h,
            Err(err) => {
                let msg = format_codex_error("turn/start", &err, &client.stderr_tail());
                slot.set_last_error(Some(msg.clone()));
                break Err(msg);
            }
        };

        let active_turn_id = started_turn.turn_id.clone();

        let watcher_cancel = step_cancel.clone();
        let watcher_main_cancel = cancel.clone();
        let watcher_steering = steering_handle.clone();
        let watcher_triggered = Arc::clone(&early_steer_triggered);
        let watcher_state = state.clone();
        let watcher_sid = session_id.clone();
        let steer_watcher = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    () = watcher_cancel.cancelled() => break,
                    () = watcher_steering.notified() => {
                        if watcher_main_cancel.is_cancelled() {
                            break;
                        }
                        if watcher_state.interrupts.pending_request(&watcher_sid).await.is_some() {
                            continue;
                        }
                        watcher_triggered.store(true, std::sync::atomic::Ordering::SeqCst);
                        watcher_cancel.cancel();
                        break;
                    }
                }
            }
        });

        let mut assistant_text = String::new();
        let mut tool_calls: Vec<(String, String, String)> = Vec::new();
        let mut tool_names: HashMap<String, String> = HashMap::new();
        let mut finished_tools: HashSet<String> = HashSet::new();
        let mut tool_results: Vec<(String, String, bool)> = Vec::new();
        let dynamic_records = Arc::new(StdMutex::new(RecordedToolEvents::default()));
        let mut dynamic_tool_tasks = tokio::task::JoinSet::new();
        let mut turn_status = "completed".to_string();
        let mut turn_error: Option<String> = None;
        let deadline = tokio::time::sleep(timeout);
        tokio::pin!(deadline);

        loop {
            tokio::select! {
                biased;
                () = step_cancel.cancelled() => {
                    let _ = client
                        .turn_interrupt(&thread_id, &active_turn_id, Duration::from_secs(5))
                        .await;
                    turn_status = "interrupted".to_string();
                    break;
                }
                () = &mut deadline => {
                    let _ = client
                        .turn_interrupt(&thread_id, &active_turn_id, Duration::from_secs(5))
                        .await;
                    turn_error = Some(format!(
                        "Codex App-Server turn timed out after {}s.",
                        timeout.as_secs()
                    ));
                    break;
                }
                maybe_ev = rx.recv() => {
                    let Some(ev) = maybe_ev else {
                        turn_error = Some("Codex App-Server event stream ended unexpectedly.".to_string());
                        break;
                    };
                    match ev {
                        CodexSessionEvent::AgentMessageDelta { text, .. } => {
                            if !text.is_empty() {
                                assistant_text.push_str(&text);
                                on_event.push(TurnEvent::TextDelta { text });
                            }
                        }
                        CodexSessionEvent::ReasoningDelta { text, .. } => {
                            if !text.is_empty() {
                                on_event.push(TurnEvent::ReasoningDelta { text });
                            }
                        }
                        CodexSessionEvent::ItemStarted {
                            item_id,
                            title,
                            arguments_json,
                            ..
                        } => {
                            let call_id = if item_id.is_empty() {
                                format!("codex-call-{}", Uuid::new_v4())
                            } else {
                                item_id
                            };
                            let redacted = redact_text(&arguments_json).text;
                            if !tool_names.contains_key(&call_id) {
                                tool_names.insert(call_id.clone(), title.clone());
                                tool_calls.push((call_id.clone(), title.clone(), redacted.clone()));
                                let ev = TurnEvent::ToolCall {
                                    call_id,
                                    name: title,
                                    arguments_json: redacted,
                                };
                                state.trajectories.record_turn_event(&trajectory_meta, &ev);
                                on_event.push(ev);
                            }
                        }
                        CodexSessionEvent::ItemCompleted {
                            item_id,
                            item_type,
                            output_preview,
                            is_error,
                            ..
                        } => {
                            if finished_tools.insert(item_id.clone()) {
                                let name = tool_names
                                    .get(&item_id)
                                    .cloned()
                                    .unwrap_or_else(|| item_type.clone());
                                let redacted = redact_text(&output_preview).text;
                                let preview: String =
                                    redacted.chars().take(ACP_TOOL_PREVIEW_MAX_CHARS).collect();
                                tool_results.push((item_id.clone(), preview.clone(), is_error));
                                let ev = TurnEvent::ToolResult {
                                    call_id: item_id,
                                    name,
                                    output_preview: preview,
                                    is_error,
                                };
                                state.trajectories.record_turn_event(&trajectory_meta, &ev);
                                on_event.push(ev);
                            }
                        }
                        CodexSessionEvent::PlanUpdated { entries } => {
                            let items: Vec<TodoItem> = entries
                                .into_iter()
                                .enumerate()
                                .map(|(idx, entry)| TodoItem {
                                    id: format!("codex-plan-{}", idx + 1),
                                    content: entry.step,
                                    status: match entry.status.as_str() {
                                        "completed" | "done" => TodoStatus::Done,
                                        "inProgress" | "in_progress" | "in-progress" => {
                                            TodoStatus::InProgress
                                        }
                                        _ => TodoStatus::Pending,
                                    },
                                })
                                .collect();
                            on_event.push(TurnEvent::TodoUpdated { items });
                        }
                        CodexSessionEvent::ApprovalRequest { request, responder } => {
                            if is_readonly_mode {
                                on_event.push(TurnEvent::Warning {
                                    message: format!(
                                        "Auto-declined Codex action '{}' in ReadOnly/Plan mode.",
                                        request.title
                                    ),
                                });
                                let _ = responder.respond(CodexApprovalDecision::Decline);
                                continue;
                            }
                            let interrupt_id = Uuid::new_v4().to_string();
                            let interrupt_req =
                                build_interrupt_from_codex_approval(&interrupt_id, &request);
                            state.set_session_agent_state(
                                &session_id,
                                &session.project_id,
                                SessionAgentState::WaitingHuman,
                            );
                            on_event.push(TurnEvent::InterruptRequested {
                                request: interrupt_req.clone(),
                            });
                            if is_bg {
                                state.emit_ui_event(
                                    SESSION_INTERRUPT_REQUESTED_EVENT,
                                    &SessionInterruptPayload {
                                        session_id: session_id.clone(),
                                        project_id: session.project_id.clone(),
                                        request: interrupt_req.clone(),
                                    },
                                );
                            }
                            let is_shell = request.kind == CodexApprovalKind::CommandExecution;
                            let decision = match state
                                .interrupts
                                .request(&session_id, interrupt_req, &step_cancel)
                                .await
                            {
                                Ok(InterruptResponse::PermissionDecision { decision, .. }) => {
                                    match decision {
                                        PermissionDecisionKind::AllowOnce => {
                                            CodexApprovalDecision::Accept
                                        }
                                        PermissionDecisionKind::AllowProject
                                        | PermissionDecisionKind::AllowPrefix => {
                                            // Security invariant: never grant permanent always-allow to generic shell execution.
                                            if is_shell {
                                                CodexApprovalDecision::Accept
                                            } else {
                                                CodexApprovalDecision::AcceptForSession
                                            }
                                        }
                                        PermissionDecisionKind::Deny => {
                                            CodexApprovalDecision::Decline
                                        }
                                    }
                                }
                                _ => CodexApprovalDecision::Cancel,
                            };
                            state.set_session_agent_state(
                                &session_id,
                                &session.project_id,
                                SessionAgentState::Working,
                            );
                            on_event.push(TurnEvent::InterruptResolved { interrupt_id });
                            let _ = responder.respond(decision);
                        }
                        CodexSessionEvent::DynamicToolCall { request, responder } => {
                            let call_id = request.call_id.clone();
                            let tool_name = request.tool.clone();
                            let raw_args = serde_json::to_string(&request.arguments)
                                .unwrap_or_else(|_| "{}".to_string());
                            let redacted_args = redact_text(&raw_args).text;
                            let start_ev = TurnEvent::ToolCall {
                                call_id: call_id.clone(),
                                name: tool_name.clone(),
                                arguments_json: redacted_args.clone(),
                            };
                            state.trajectories.record_turn_event(&trajectory_meta, &start_ev);
                            on_event.push(start_ev);
                            if let Ok(mut guard) = dynamic_records.lock() {
                                guard
                                    .calls
                                    .push((call_id.clone(), tool_name.clone(), redacted_args));
                            }

                            let router = Arc::clone(&platform_router);
                            let task_project_id = session.project_id.clone();
                            let task_session_id = session_id.clone();
                            let task_roots = workspace_roots.clone();
                            let task_cancel = step_cancel.clone();
                            let task_emit = on_event.clone();
                            let task_traj = state.trajectories.clone();
                            let task_traj_meta = trajectory_meta.clone();
                            let task_records = Arc::clone(&dynamic_records);
                            dynamic_tool_tasks.spawn(async move {
                                let ctx = ToolCallContext {
                                    project_id: task_project_id,
                                    session_id: task_session_id,
                                    tool_call_id: call_id.clone(),
                                    workspace_roots: task_roots,
                                };
                                let outcome = router
                                    .execute(&tool_name, &request.arguments, ctx, task_cancel)
                                    .await;
                                let reply = tool_outcome_to_bridge_reply(outcome);
                                let redacted_preview = redact_text(&reply.preview).text;
                                let preview: String = redacted_preview
                                    .chars()
                                    .take(ACP_TOOL_PREVIEW_MAX_CHARS)
                                    .collect();
                                let res_ev = TurnEvent::ToolResult {
                                    call_id: call_id.clone(),
                                    name: tool_name,
                                    output_preview: preview.clone(),
                                    is_error: reply.is_error,
                                };
                                task_traj.record_turn_event(&task_traj_meta, &res_ev);
                                task_emit.push(res_ev);
                                if let Ok(mut guard) = task_records.lock() {
                                    guard.results.push((call_id, preview, reply.is_error));
                                }
                                let _ = responder.respond(reply.success, reply.text);
                            });
                        }
                        CodexSessionEvent::TurnCompleted {
                            turn_id: completed_turn_id,
                            status,
                            error_message,
                            input_tokens,
                            output_tokens,
                        } => {
                            if completed_turn_id.is_empty() || completed_turn_id == active_turn_id {
                                total_input_tokens =
                                    total_input_tokens.saturating_add(input_tokens);
                                total_output_tokens =
                                    total_output_tokens.saturating_add(output_tokens);
                                turn_status = status;
                                if let Some(msg) = error_message {
                                    turn_error = Some(msg);
                                }
                                break;
                            }
                        }
                        CodexSessionEvent::TransportClosed { stderr_tail, .. } => {
                            let msg = if stderr_tail.is_empty() {
                                "Codex App-Server disconnected unexpectedly.".to_string()
                            } else {
                                format!("Codex App-Server disconnected: {stderr_tail}")
                            };
                            turn_error = Some(msg);
                            break;
                        }
                    }
                }
            }
        }

        step_cancel.cancel();
        dynamic_tool_tasks.abort_all();
        while dynamic_tool_tasks.join_next().await.is_some() {}
        let _ = steer_watcher.await;
        drop(_registration);

        if let Ok(mut guard) = dynamic_records.lock() {
            tool_calls.append(&mut guard.calls);
            tool_results.append(&mut guard.results);
        }

        persist_acp_turn_messages(
            &mut archive,
            &state.db,
            &session_id,
            &assistant_text,
            &tool_calls,
            &tool_results,
        )?;

        if let Some(err_msg) = turn_error {
            break Err(err_msg);
        }

        let steered = early_steer_triggered.load(std::sync::atomic::Ordering::SeqCst)
            || steering_handle.has_pending();
        if !cancel.is_cancelled() && steered {
            let drained = steering_handle.drain_pending();
            if !drained.is_empty() {
                let todos = todo_list_from_messages(&archive.messages);
                let running_bg = steering_handle.running_background_tasks();
                let snapshot = MidTurnContextSnapshot {
                    original_task: Some(&trimmed_text),
                    todos: &todos,
                    running_bg_tasks: &running_bg,
                    deferred_tools: &[],
                    mode_label: Some(
                        "Codex App-Server Session (paused cleanly mid-turn to inject early user message)",
                    ),
                };
                let mut combined_envelopes = Vec::with_capacity(drained.len());
                let mut combined_shas = Vec::new();
                for msg in drained {
                    combined_envelopes
                        .push(format_mid_turn_steering_envelope(&msg.text, &snapshot));
                    let mut parts = Vec::with_capacity(msg.attachments.len() + 1);
                    if !msg.text.is_empty() {
                        parts.push(ContentPart::Text {
                            text: msg.text.clone(),
                        });
                    }
                    for att in &msg.attachments {
                        combined_shas.push(att.sha256.clone());
                        parts.push(ContentPart::Artifact {
                            sha256: att.sha256.clone(),
                            mime: att.mime.clone(),
                            bytes: u64::from(att.bytes),
                        });
                    }
                    archive.push(ChatMessage {
                        role: MessageRole::User,
                        parts,
                    });
                    on_event.push(TurnEvent::UserMessageInjected {
                        id: msg.id,
                        text: msg.text,
                        attachments: msg.attachments,
                    });
                }
                let _ = archive.persist_to_db(&state.db, &session_id, &HashSet::new());
                archive.mark_persisted();

                let next_prompt = combined_envelopes.join("\n\n");
                current_input_blocks =
                    build_codex_input_blocks(state, &session_id, &next_prompt, &combined_shas);
                continue;
            }
        }

        break Ok(turn_status);
    };

    drop(steering_reg);
    let latency_ms = u32::try_from(started_at.elapsed().as_millis()).unwrap_or(u32::MAX);

    match final_outcome {
        Ok(status) => {
            let reason = match status.as_str() {
                "interrupted" | "cancelled" => DoneReason::Aborted,
                _ => DoneReason::NoToolCall,
            };
            let usage = TokenUsage {
                input_tokens: total_input_tokens,
                output_tokens: total_output_tokens,
                ..Default::default()
            };
            let usage_ev = TurnEvent::Usage {
                usage,
                cost: cost.clone(),
                served_provider: descriptor.provider_id.to_string(),
                latency_ms,
            };
            let done_ev = TurnEvent::Done {
                reason,
                total_usage: usage,
                total_cost: cost,
            };
            state
                .trajectories
                .record_turn_event(&trajectory_meta, &usage_ev);
            state
                .trajectories
                .record_turn_event(&trajectory_meta, &done_ev);
            state.trajectories.flush().await;
            on_event.push(usage_ev);
            on_event.push(done_ev);
            state_guard.set_final(SessionAgentState::Idle);
            drop(state_guard);
            drop(turn_guard);
            if !input.plan_mode && !cancel.is_cancelled() && reason == DoneReason::NoToolCall {
                let roots: Vec<PathBuf> = project.roots.iter().map(PathBuf::from).collect();
                super::maybe_spawn_archivist_for_session_completion(
                    state,
                    &session_id,
                    &session.project_id,
                    &roots,
                    archive.messages.clone(),
                    true,
                );
            }
            build_transcript_view_from_archive(state, &session_id, archive)
        }
        Err(msg) => {
            slot.set_last_error(Some(msg.clone()));
            let err_ev = TurnEvent::Error {
                message: msg.clone(),
            };
            state
                .trajectories
                .record_turn_event(&trajectory_meta, &err_ev);
            state.trajectories.flush().await;
            on_event.push(err_ev);
            state_guard.set_final(SessionAgentState::Error);
            drop(state_guard);
            drop(turn_guard);
            Err(msg)
        }
    }
}

fn build_codex_input_blocks(
    state: &AppState,
    session_id: &str,
    text: &str,
    attachment_shas: &[String],
) -> Vec<CodexInputBlock> {
    let mut blocks = Vec::new();
    if !text.is_empty() {
        blocks.push(CodexInputBlock::Text {
            text: text.to_string(),
        });
    }
    for sha in attachment_shas {
        if let Ok((mime, bytes)) = state.artifacts.read_artifact(&state.db, session_id, sha) {
            let ext = match mime.as_str() {
                "image/png" => "png",
                "image/jpeg" => "jpg",
                "image/webp" => "webp",
                "image/gif" => "gif",
                _ => "bin",
            };
            let stage_dir = state.data_dir.join("codex-attachments").join(session_id);
            if std::fs::create_dir_all(&stage_dir).is_ok() {
                let target = stage_dir.join(format!("{sha}.{ext}"));
                if std::fs::write(&target, &bytes).is_ok() {
                    blocks.push(CodexInputBlock::LocalImage {
                        path: target.to_string_lossy().to_string(),
                    });
                }
            }
        }
    }
    if blocks.is_empty() {
        blocks.push(CodexInputBlock::Text {
            text: String::new(),
        });
    }
    blocks
}

fn build_interrupt_from_codex_approval(
    interrupt_id: &str,
    req: &CodexApprovalRequest,
) -> InterruptRequest {
    let is_shell = req.kind == CodexApprovalKind::CommandExecution;
    let raw_detail = req
        .command
        .clone()
        .or_else(|| req.reason.clone())
        .or_else(|| serde_json::to_string_pretty(&req.raw_params).ok())
        .unwrap_or_else(|| req.title.clone());
    let detail = redact_text(&raw_detail).text;
    InterruptRequest::PermissionApproval {
        interrupt_id: interrupt_id.to_string(),
        call_id: if req.item_id.is_empty() {
            format!("codex-perm-{interrupt_id}")
        } else {
            req.item_id.clone()
        },
        tool_name: req.title.clone(),
        category: if is_shell {
            "shell".to_string()
        } else {
            "file_write".to_string()
        },
        summary: format!("ChatGPT (Codex) requested permission: {}", req.title),
        detail,
        allow_project_grant: !is_shell,
        suggested_shell_prefix: None,
    }
}

fn is_shell_claude_tool(tool_name: &str) -> bool {
    let lower = tool_name.trim().to_ascii_lowercase();
    is_shell_tool(&lower)
        || matches!(
            lower.as_str(),
            "bash" | "sh" | "zsh" | "shell" | "terminal" | "execute" | "run_command"
        )
}

fn is_readonly_claude_tool(tool_name: &str) -> bool {
    let lower = tool_name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "read" | "glob" | "grep" | "ls" | "webfetch" | "websearch" | "read_file" | "list_dir"
    )
}

fn build_interrupt_from_claude_permission(
    interrupt_id: &str,
    req: &ClaudePermissionRequest,
) -> InterruptRequest {
    let is_shell = is_shell_claude_tool(&req.tool_name);
    let raw_detail = serde_json::to_string_pretty(&req.input)
        .ok()
        .unwrap_or_else(|| req.tool_name.clone());
    let detail = redact_text(&raw_detail).text;
    InterruptRequest::PermissionApproval {
        interrupt_id: interrupt_id.to_string(),
        call_id: format!("claude-perm-{}", req.request_id),
        tool_name: req.tool_name.clone(),
        category: if is_shell {
            "shell".to_string()
        } else {
            "claude-cli".to_string()
        },
        summary: req
            .description
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Claude Code CLI requested permission: {}", req.tool_name)),
        detail,
        allow_project_grant: !is_shell,
        suggested_shell_prefix: None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_claude_cli_turn_impl<F>(
    state: &AppState,
    descriptor: &OwnedExternalRuntimeDescriptor,
    account_id: String,
    turn_guard: SessionTurnGuard,
    steering_reg: TurnSteeringRegistration,
    session: SessionSummary,
    project: Project,
    input: SendChatInput,
    origin: TurnOriginMeta,
    on_event: DeltaCoalescerHandle<F>,
) -> Result<SessionTranscriptView, String>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    let session_id = session.id.clone();
    let cancel = turn_guard.cancel_token();
    let mut state_guard = SessionStateGuard::enter(state, &session_id, &session.project_id);

    // Enforce Anthropic ToS Legal Gate fail-closed before touching session history or spawning.
    let slot = state.acp.claude_slot(&account_id)?;
    let _ = slot.verify_legal_gate(&state.db, &state.data_dir).await?;
    let _active_guard = slot.enter_turn();

    let trimmed_text = input.text.trim().to_string();
    let user_parts =
        build_user_message_parts(state, &session_id, &trimmed_text, &input.attachment_shas)?;

    let mut archive =
        ConversationArchive::load_from_db(&state.db, &session_id).map_err(|err| err.to_string())?;
    let should_auto_title = session.agent_name.is_none()
        && session.title == DEFAULT_SESSION_TITLE
        && archive.messages.is_empty();

    archive.push(ChatMessage {
        role: MessageRole::User,
        parts: user_parts,
    });

    let requested_model_id = input.model_id.trim().to_string();
    state
        .db
        .update_session_route_with_credential(
            &session_id,
            &descriptor.provider_id,
            &requested_model_id,
            credential_kind_to_str(seri_providers::CredentialKind::Subscription),
            Some(&account_id),
            input.reasoning_effort.map(|e| e.as_str()),
        )
        .map_err(|err| err.to_string())?;

    if should_auto_title {
        if let Some(auto_title) = derive_session_title(&trimmed_text) {
            let _ = state.db.update_session_title(&session_id, &auto_title);
        }
    }

    let cwd_path = resolve_acp_cwd(state, &session, &project)?;
    let effective_policy =
        resolve_effective_policy_for_session(&state.db, &session.project_id, &session_id)?;
    let is_readonly_mode = effective_policy.mode == PermissionMode::ReadOnly;

    let same_binding = session.acp_agent_id.as_deref() == Some(descriptor.id.as_str())
        && session.credential_id.as_deref().unwrap_or(&account_id) == account_id;
    let resume_session_id = if same_binding {
        session
            .acp_session_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
    } else {
        None
    };

    let options = ClaudeSpawnOptions {
        model: (!requested_model_id.is_empty()).then(|| requested_model_id.clone()),
        resume_session_id,
        plan_mode: input.plan_mode,
        read_only_no_tools: false,
    };
    let (client, mut events) =
        slot.spawn_turn_client(&state.db, &state.data_dir, &cwd_path, &options)?;

    let mut images = Vec::new();
    for sha in &input.attachment_shas {
        if let Ok((mime, bytes)) = state.artifacts.read_artifact(&state.db, &session_id, sha) {
            images.push((mime, BASE64_STANDARD.encode(&bytes)));
        }
    }

    state.trajectories.ensure_background_writer();
    let model_tier = classify_model_tier(
        &descriptor.provider_id,
        &requested_model_id,
        CredentialKind::Subscription,
    );
    let trajectory_meta = TrajectoryTurnMeta {
        session_id: session_id.clone(),
        project_id: session.project_id.clone(),
        provider_id: descriptor.provider_id.clone(),
        model_id: requested_model_id.clone(),
        model_tier,
        credential_kind: CredentialKind::Subscription,
        mode: Some("claude-cli".to_string()),
    };
    state.trajectories.record_turn_start(
        &trajectory_meta,
        input.plan_mode,
        input.reasoning_effort.map(|e| e.as_str()),
        "standard",
    );

    if let Err(err) = client.send_user_message(&trimmed_text, &images) {
        client.shutdown();
        let msg = format!("Failed to send prompt to Claude Code CLI: {err}");
        slot.set_last_error(Some(msg.clone()));
        on_event.push(TurnEvent::Error {
            message: msg.clone(),
        });
        state_guard.set_final(SessionAgentState::Error);
        drop(steering_reg);
        drop(state_guard);
        drop(turn_guard);
        return Err(msg);
    }

    let started_at = Instant::now();
    let timeout = input
        .max_duration_secs
        .map(|secs| Duration::from_secs(u64::from(secs)))
        .unwrap_or(ACP_PROMPT_DEFAULT_TIMEOUT);
    let is_bg = origin.is_background_mailbox;

    let mut assistant_text = String::new();
    let mut tool_calls: Vec<(String, String, String)> = Vec::new();
    let mut tool_names: HashMap<String, String> = HashMap::new();
    let mut tool_results: Vec<(String, String, bool)> = Vec::new();
    let mut claude_session_id: Option<String> = None;
    let mut total_input_tokens: u64 = 0;
    let mut total_output_tokens: u64 = 0;
    let mut estimated_cost_usd: Option<f64> = None;
    let mut turn_error: Option<String> = None;
    let mut aborted = false;

    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                let _ = client.send_interrupt();
                aborted = true;
                break;
            }
            () = &mut deadline => {
                let _ = client.send_interrupt();
                turn_error = Some(format!(
                    "Claude Code CLI turn timed out after {}s.",
                    timeout.as_secs()
                ));
                break;
            }
            maybe_ev = events.recv() => {
                let Some(ev) = maybe_ev else {
                    break;
                };
                match ev {
                    ClaudeInboundEvent::SystemInit(init) => {
                        if let Some(sid) = init.session_id {
                            claude_session_id = Some(sid);
                        }
                    }
                    ClaudeInboundEvent::TextDelta { text } => {
                        assistant_text.push_str(&text);
                        on_event.push(TurnEvent::TextDelta { text });
                    }
                    ClaudeInboundEvent::ReasoningDelta { text } => {
                        on_event.push(TurnEvent::ReasoningDelta { text });
                    }
                    ClaudeInboundEvent::ToolUse { call_id, name, input } => {
                        let cid = if call_id.is_empty() {
                            format!("claude-call-{}", Uuid::new_v4())
                        } else {
                            call_id
                        };
                        let raw_args = serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_string());
                        let args_json = redact_text(&raw_args).text;
                        if !tool_names.contains_key(&cid) {
                            tool_names.insert(cid.clone(), name.clone());
                            tool_calls.push((cid.clone(), name.clone(), args_json.clone()));
                            let ev = TurnEvent::ToolCall {
                                call_id: cid,
                                name,
                                arguments_json: args_json,
                            };
                            state.trajectories.record_turn_event(&trajectory_meta, &ev);
                            on_event.push(ev);
                        }
                    }
                    ClaudeInboundEvent::ToolResult { call_id, content, is_error } => {
                        let name = tool_names
                            .get(&call_id)
                            .cloned()
                            .unwrap_or_else(|| "Claude tool".to_string());
                        let redacted = redact_text(&content).text;
                        let preview: String = redacted.chars().take(ACP_TOOL_PREVIEW_MAX_CHARS).collect();
                        tool_results.push((call_id.clone(), preview.clone(), is_error));
                        let ev = TurnEvent::ToolResult {
                            call_id,
                            name,
                            output_preview: preview,
                            is_error,
                        };
                        state.trajectories.record_turn_event(&trajectory_meta, &ev);
                        on_event.push(ev);
                    }
                    ClaudeInboundEvent::PermissionRequest { request, responder } => {
                        if is_readonly_mode && !is_readonly_claude_tool(&request.tool_name) {
                            on_event.push(TurnEvent::Warning {
                                message: format!(
                                    "Auto-denied non-read Claude CLI permission '{}' in ReadOnly mode.",
                                    request.tool_name
                                ),
                            });
                            let _ = responder.respond(ClaudePermissionDecision::Deny {
                                message: "ReadOnly mode prohibits mutating tools.".to_string(),
                            });
                            continue;
                        }
                        let interrupt_id = Uuid::new_v4().to_string();
                        let interrupt_req = build_interrupt_from_claude_permission(&interrupt_id, &request);
                        state.set_session_agent_state(
                            &session_id,
                            &session.project_id,
                            SessionAgentState::WaitingHuman,
                        );
                        on_event.push(TurnEvent::InterruptRequested {
                            request: interrupt_req.clone(),
                        });
                        if is_bg {
                            state.emit_ui_event(
                                SESSION_INTERRUPT_REQUESTED_EVENT,
                                &SessionInterruptPayload {
                                    session_id: session_id.clone(),
                                    project_id: session.project_id.clone(),
                                    request: interrupt_req.clone(),
                                },
                            );
                        }

                        let decision = match state
                            .interrupts
                            .request(&session_id, interrupt_req, &cancel)
                            .await
                        {
                            Ok(InterruptResponse::PermissionDecision {
                                decision:
                                    PermissionDecisionKind::AllowOnce
                                    | PermissionDecisionKind::AllowProject
                                    | PermissionDecisionKind::AllowPrefix,
                                ..
                            }) => ClaudePermissionDecision::Allow {
                                updated_input: None,
                            },
                            _ => ClaudePermissionDecision::Deny {
                                message: "Denied by user in Seri Desktop.".to_string(),
                            },
                        };

                        state.set_session_agent_state(
                            &session_id,
                            &session.project_id,
                            SessionAgentState::Working,
                        );
                        on_event.push(TurnEvent::InterruptResolved { interrupt_id });
                        let _ = responder.respond(decision);
                    }
                    ClaudeInboundEvent::TurnResult(res) => {
                        if let Some(sid) = res.session_id {
                            claude_session_id = Some(sid);
                        }
                        total_input_tokens = res.input_tokens;
                        total_output_tokens = res.output_tokens;
                        estimated_cost_usd = res.total_cost_usd;
                        if assistant_text.trim().is_empty() && !res.result_text.trim().is_empty() {
                            assistant_text = res.result_text.clone();
                            on_event.push(TurnEvent::TextDelta {
                                text: res.result_text.clone(),
                            });
                        }
                        if res.is_error {
                            turn_error = Some(if res.result_text.trim().is_empty() {
                                "Claude Code CLI reported an error.".to_string()
                            } else {
                                res.result_text
                            });
                        }
                        break;
                    }
                    ClaudeInboundEvent::TransportClosed { stderr_tail, .. } => {
                        if assistant_text.trim().is_empty() && turn_error.is_none() {
                            turn_error = Some(if stderr_tail.is_empty() {
                                "Claude Code CLI disconnected unexpectedly.".to_string()
                            } else {
                                format!("Claude Code CLI disconnected: {stderr_tail}")
                            });
                        }
                        break;
                    }
                }
            }
        }
    }

    client.shutdown();
    drop(steering_reg);

    if let Some(ref sid) = claude_session_id {
        let _ = state.db.update_session_acp_binding(
            &session_id,
            SessionRuntimeKind::Acp,
            Some(&descriptor.id),
            Some(sid),
        );
    }

    persist_acp_turn_messages(
        &mut archive,
        &state.db,
        &session_id,
        &assistant_text,
        &tool_calls,
        &tool_results,
    )?;

    let latency_ms = u32::try_from(started_at.elapsed().as_millis()).unwrap_or(u32::MAX);
    let cost = CostReport {
        amount_usd: estimated_cost_usd,
        status: if estimated_cost_usd.is_some() {
            CostStatus::Estimated
        } else {
            CostStatus::Included
        },
        source: descriptor.provider_id.clone(),
    };

    if let Some(err) = turn_error {
        slot.set_last_error(Some(err.clone()));
        let err_ev = TurnEvent::Error {
            message: err.clone(),
        };
        state
            .trajectories
            .record_turn_event(&trajectory_meta, &err_ev);
        state.trajectories.flush().await;
        on_event.push(err_ev);
        state_guard.set_final(SessionAgentState::Error);
        drop(state_guard);
        drop(turn_guard);
        return Err(err);
    }

    let reason = if aborted {
        DoneReason::Aborted
    } else {
        DoneReason::NoToolCall
    };
    let usage = TokenUsage {
        input_tokens: total_input_tokens,
        output_tokens: total_output_tokens,
        ..Default::default()
    };
    let usage_ev = TurnEvent::Usage {
        usage,
        cost: cost.clone(),
        served_provider: descriptor.provider_id.clone(),
        latency_ms,
    };
    let done_ev = TurnEvent::Done {
        reason,
        total_usage: usage,
        total_cost: cost,
    };
    state
        .trajectories
        .record_turn_event(&trajectory_meta, &usage_ev);
    state
        .trajectories
        .record_turn_event(&trajectory_meta, &done_ev);
    state.trajectories.flush().await;
    on_event.push(usage_ev);
    on_event.push(done_ev);
    state_guard.set_final(SessionAgentState::Idle);
    drop(state_guard);
    drop(turn_guard);
    build_transcript_view_from_archive(state, &session_id, archive)
}

fn is_always_allow_option(opt: &AcpPermissionOption) -> bool {
    opt.kind
        .as_deref()
        .is_some_and(|k| matches!(k, "allow_always" | "allowAlways"))
        || opt.option_id.to_ascii_lowercase().contains("always")
}

pub(super) fn map_decision_to_acp_outcome(
    decision: PermissionDecisionKind,
    options: &[AcpPermissionOption],
    is_shell: bool,
) -> AcpPermissionOutcome {
    let find_by_kinds = |kinds: &[&str], forbid_always: bool| -> Option<String> {
        options
            .iter()
            .find(|opt| {
                (!forbid_always || !is_always_allow_option(opt))
                    && opt.kind.as_deref().is_some_and(|k| kinds.contains(&k))
            })
            .map(|opt| opt.option_id.clone())
    };

    match decision {
        PermissionDecisionKind::AllowOnce => {
            if let Some(id) = find_by_kinds(&["allow_once", "allowOnce", "allow"], is_shell) {
                AcpPermissionOutcome::Selected { option_id: id }
            } else if let Some(first_allow) = options.iter().find(|opt| {
                (!is_shell || !is_always_allow_option(opt))
                    && opt.option_id.to_ascii_lowercase().contains("allow")
            }) {
                AcpPermissionOutcome::Selected {
                    option_id: first_allow.option_id.clone(),
                }
            } else {
                AcpPermissionOutcome::Cancelled
            }
        }
        PermissionDecisionKind::AllowProject | PermissionDecisionKind::AllowPrefix => {
            let preferred: &[&str] = if is_shell {
                &["allow_once", "allowOnce", "allow"]
            } else {
                &["allow_always", "allowAlways", "allow_once", "allowOnce"]
            };
            if let Some(id) = find_by_kinds(preferred, is_shell) {
                AcpPermissionOutcome::Selected { option_id: id }
            } else if let Some(first_allow) = options.iter().find(|opt| {
                (!is_shell || !is_always_allow_option(opt))
                    && opt.option_id.to_ascii_lowercase().contains("allow")
            }) {
                AcpPermissionOutcome::Selected {
                    option_id: first_allow.option_id.clone(),
                }
            } else {
                AcpPermissionOutcome::Cancelled
            }
        }
        PermissionDecisionKind::Deny => {
            if let Some(id) = find_by_kinds(
                &["reject_once", "rejectOnce", "reject_always", "reject"],
                false,
            ) {
                AcpPermissionOutcome::Selected { option_id: id }
            } else if let Some(first_reject) = options.iter().find(|opt| {
                let lower = opt.option_id.to_ascii_lowercase();
                lower.contains("reject") || lower.contains("deny")
            }) {
                AcpPermissionOutcome::Selected {
                    option_id: first_reject.option_id.clone(),
                }
            } else {
                AcpPermissionOutcome::Cancelled
            }
        }
    }
}

fn persist_acp_turn_messages(
    archive: &mut ConversationArchive,
    db: &seri_storage::db::Database,
    session_id: &str,
    assistant_text: &str,
    tool_calls: &[(String, String, String)],
    tool_results: &[(String, String, bool)],
) -> Result<(), String> {
    if !tool_calls.is_empty() {
        let mut parts = Vec::with_capacity(tool_calls.len());
        for (id, name, arguments_json) in tool_calls {
            let arguments = serde_json::from_str::<serde_json::Value>(arguments_json)
                .unwrap_or_else(|_| serde_json::json!({}));
            parts.push(ContentPart::ToolCall {
                id: id.clone(),
                name: name.clone(),
                arguments,
            });
        }
        archive.push(ChatMessage {
            role: MessageRole::Assistant,
            parts,
        });
    }

    for (call_id, output, is_error) in tool_results {
        archive.push(ChatMessage {
            role: MessageRole::Tool,
            parts: vec![ContentPart::ToolResult {
                tool_call_id: call_id.clone(),
                content: output.clone(),
                is_error: *is_error,
            }],
        });
    }

    let trimmed_assistant = assistant_text.trim();
    if !trimmed_assistant.is_empty() {
        archive.push(ChatMessage {
            role: MessageRole::Assistant,
            parts: vec![ContentPart::Text {
                text: assistant_text.to_string(),
            }],
        });
    }

    archive
        .persist_to_db(db, session_id, &HashSet::new())
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex as StdMutex};

    use serde_json::{json, Value};
    use seri_core::{AcpClient, InterruptRequest, InterruptResponse, StderrRingBuffer};
    use seri_providers::CredentialKind;
    use seri_storage::models::{CreateSessionInput, SessionRuntimeKind, GENERAL_PROJECT_ID};
    use seri_storage::secrets::{MemorySecretStore, SecretKey};
    use tempfile::tempdir;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use crate::acp::{AcpRuntimeManager, ANTIGRAVITY_ACP_AGENT_ID, ANTIGRAVITY_ACP_PROVIDER_ID};
    use crate::chat::{
        compact_session_impl, execute_session_turn_impl, generate_session_title_impl,
        resolve_interrupt_impl, GenerateSessionTitleInput, SendChatInput, TurnOriginMeta,
    };
    use crate::commands::list_catalog_models_impl;
    use crate::state::AppState;

    use super::*;

    async fn send_mock_line<W: AsyncWriteExt + Unpin>(writer: &mut W, payload: &Value) {
        let mut line = serde_json::to_string(payload).expect("serialize");
        line.push('\n');
        writer.write_all(line.as_bytes()).await.expect("write");
        writer.flush().await.expect("flush");
    }

    fn make_test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[tokio::test]
    async fn acp_runtime_lazy_boot_refresh_turn_interrupt_and_persistence() {
        let (_dir, state) = make_test_state();

        // Zero subprocesses at startup.
        assert!(!state.acp.is_running());

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let server_task = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            let mut next_sess_num = 1u32;

            while let Ok(Some(raw)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&raw).unwrap();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();

                match method {
                    "initialize" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "protocolVersion": 1,
                                    "agentInfo": { "name": "antigravity-mock", "version": "0.9.0" },
                                    "authMethods": [{ "id": "google", "name": "Google Account" }]
                                }
                            }),
                        )
                        .await;
                    }
                    "session/new" => {
                        let sid = format!("acp-sess-{next_sess_num}");
                        next_sess_num += 1;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "sessionId": sid,
                                    "configOptions": [{
                                        "id": "model",
                                        "name": "Model",
                                        "category": "model",
                                        "currentValue": "gemini-3.1-pro",
                                        "options": [
                                            { "value": "gemini-3.1-pro", "name": "Gemini 3.1 Pro" },
                                            { "value": "gemini-3.1-flash", "name": "Gemini 3.1 Flash" }
                                        ]
                                    }]
                                }
                            }),
                        )
                        .await;
                    }
                    "session/set_config_option" | "session/set_model" | "session/set_mode" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
                        )
                        .await;
                    }
                    "session/prompt" => {
                        let sid = msg["params"]["sessionId"].as_str().unwrap().to_string();
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": sid,
                                    "update": {
                                        "sessionUpdate": "agent_thought_chunk",
                                        "content": { "type": "text", "text": "Inspecting workspace" }
                                    }
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": sid,
                                    "update": {
                                        "sessionUpdate": "tool_call",
                                        "toolCallId": "acp-tc-1",
                                        "title": "Run tests",
                                        "kind": "execute",
                                        "rawInput": { "cmd": "cargo test" }
                                    }
                                }
                            }),
                        )
                        .await;
                        // Interactive permission handshake -> InterruptGate
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": "perm-e2e",
                                "method": "session/request_permission",
                                "params": {
                                    "sessionId": sid,
                                    "toolCall": {
                                        "toolCallId": "acp-tc-1",
                                        "title": "Run tests",
                                        "kind": "execute",
                                        "rawInput": { "cmd": "cargo test" }
                                    },
                                    "options": [
                                        { "optionId": "allow_once", "name": "Allow Once", "kind": "allow_once" },
                                        { "optionId": "reject_once", "name": "Reject", "kind": "reject_once" }
                                    ]
                                }
                            }),
                        )
                        .await;

                        let perm_reply: Value =
                            serde_json::from_str(&lines.next_line().await.unwrap().unwrap())
                                .unwrap();
                        assert_eq!(perm_reply["id"], "perm-e2e");
                        assert_eq!(perm_reply["result"]["outcome"]["optionId"], "allow_once");

                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": sid,
                                    "update": {
                                        "sessionUpdate": "tool_call_update",
                                        "toolCallId": "acp-tc-1",
                                        "status": "completed",
                                        "content": { "type": "text", "text": "ok" }
                                    }
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": sid,
                                    "update": {
                                        "sessionUpdate": "agent_message_chunk",
                                        "content": { "type": "text", "text": "ACP turn succeeded cleanly." }
                                    }
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "stopReason": "end_turn" }
                            }),
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let client_cell = Arc::new(StdMutex::new(Some((client_read, client_write))));
        state.acp.set_test_connector(Arc::new(move || {
            let (r, w) = client_cell
                .lock()
                .unwrap()
                .take()
                .expect("connector called once");
            Ok(AcpClient::from_io(r, w, StderrRingBuffer::default()))
        }));

        // 1. Refresh models -> caches in SQLite + surfaces in list_catalog_models_impl
        let refreshed = state.acp.refresh_models(&state).await.unwrap();
        assert_eq!(refreshed.len(), 2);
        assert_eq!(refreshed[0].provider_id, ANTIGRAVITY_ACP_PROVIDER_ID);
        assert!(refreshed[0].pricing.is_none());

        let catalog = list_catalog_models_impl(&state, false).await.unwrap();
        assert!(catalog.iter().any(
            |m| m.provider_id == ANTIGRAVITY_ACP_PROVIDER_ID && m.model_id == "gemini-3.1-pro"
        ));

        // 2. Run an ACP turn and approve the interactive permission via InterruptGate
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        let captured_events = Arc::new(StdMutex::new(Vec::<TurnEvent>::new()));
        let captured_for_cb = Arc::clone(&captured_events);
        let state_for_approve = state.clone();
        let sid_for_approve = session.id.clone();

        let transcript = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Verify the repo tests".to_string(),
                provider_id: ANTIGRAVITY_ACP_PROVIDER_ID.to_string(),
                model_id: "gemini-3.1-pro".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                attachment_shas: Vec::new(),
                plan_mode: false,
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            move |ev| {
                if let TurnEvent::InterruptRequested {
                    request:
                        InterruptRequest::PermissionApproval {
                            ref interrupt_id, ..
                        },
                } = ev
                {
                    let approve_state = state_for_approve.clone();
                    let approve_sid = sid_for_approve.clone();
                    let iid = interrupt_id.clone();
                    tokio::spawn(async move {
                        let _ = resolve_interrupt_impl(
                            &approve_state,
                            &approve_sid,
                            &iid,
                            InterruptResponse::PermissionDecision {
                                decision: PermissionDecisionKind::AllowOnce,
                                note: None,
                                granted_prefix: None,
                            },
                        )
                        .await;
                    });
                }
                captured_for_cb.lock().unwrap().push(ev);
            },
        )
        .await
        .expect("ACP turn should succeed");

        assert_eq!(transcript.session.runtime_kind, SessionRuntimeKind::Acp);
        assert_eq!(
            transcript.session.acp_agent_id.as_deref(),
            Some(ANTIGRAVITY_ACP_AGENT_ID)
        );
        assert!(transcript.session.acp_session_id.is_some());

        {
            let events = captured_events.lock().unwrap();
            assert!(events
                .iter()
                .any(|e| matches!(e, TurnEvent::ReasoningDelta { .. })));
            assert!(events
                .iter()
                .any(|e| matches!(e, TurnEvent::InterruptRequested { .. })));
            assert!(events
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolCall { .. })));
            assert!(events
                .iter()
                .any(|e| matches!(e, TurnEvent::ToolResult { .. })));
            assert!(events.iter().any(|e| matches!(
                e,
                TurnEvent::Done {
                    reason: DoneReason::NoToolCall,
                    ..
                }
            )));
        }

        // Persisted in SQLite + FTS5
        let hits = state
            .db
            .search_messages(None, "ACP turn succeeded cleanly", 10)
            .unwrap();
        assert_eq!(hits.len(), 1);

        let acp_traj = state.db.list_trajectory_events(&session.id).unwrap();
        assert!(acp_traj
            .iter()
            .any(|e| e.kind == "turn_start" && e.payload_json.contains("\"mode\":\"acp\"")));
        assert!(acp_traj
            .iter()
            .any(|e| e.kind == "tool_call" && e.payload_json.contains("\"mode\":\"acp\"")));
        assert!(acp_traj
            .iter()
            .any(|e| e.kind == "done" && e.payload_json.contains("\"mode\":\"acp\"")));

        // No-proxy compliance: title generation & compaction never call `agy acp`
        let titled = generate_session_title_impl(
            &state,
            GenerateSessionTitleInput {
                session_id: session.id.clone(),
                provider_id: ANTIGRAVITY_ACP_PROVIDER_ID.to_string(),
                model_id: "gemini-3.1-pro".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                expected_current_title: None,
            },
        )
        .await
        .unwrap();
        assert!(!titled.title.is_empty());

        let compact_err = compact_session_impl(&state, &session.id, None)
            .await
            .unwrap_err();
        assert!(compact_err.contains("Antigravity (ACP)"));

        server_task.await.unwrap();
        state.acp.shutdown().await;
    }

    #[tokio::test]
    async fn acp_missing_binary_fails_closed_without_api_key_fallback() {
        let (_dir, state) = make_test_state();
        // Configure a real metered Gemini API key in secrets to verify ZERO silent fallback.
        state
            .secrets
            .set(
                &SecretKey::provider_api_key("google").unwrap(),
                "AIzaSyFakeMeteredKey1234567890",
            )
            .unwrap();
        // Point custom binary path to a non-existent path so PATH cannot interfere.
        state
            .db
            .set_setting(
                crate::acp::ACP_BINARY_PATH_SETTING_KEY,
                &Value::String("/nonexistent/path/to/agy-missing".to_string()),
            )
            .unwrap();
        let agy_desc =
            ExternalRuntimeHub::resolve_runtime_by_id(&state.db, seri_core::ANTIGRAVITY_RUNTIME_ID)
                .unwrap();
        ExternalRuntimeHub::upsert_profile(
            &state.db,
            &agy_desc,
            crate::acp::ExternalRuntimeProfileRecord {
                id: crate::acp::DEFAULT_RUNTIME_ACCOUNT_ID.to_string(),
                runtime_id: agy_desc.id.clone(),
                label: "Personal".to_string(),
                is_default: true,
                use_default_home: true,
                authenticated: true,
                email: Some("dev@example.com".to_string()),
                plan_type: Some("pro".to_string()),
                created_at_ms: 1,
            },
        )
        .unwrap();

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        let err = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Hello".to_string(),
                provider_id: ANTIGRAVITY_ACP_PROVIDER_ID.to_string(),
                model_id: "gemini-3.1-pro".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                attachment_shas: Vec::new(),
                plan_mode: false,
                max_duration_secs: None,
            },
            TurnOriginMeta::default(),
            |_| {},
        )
        .await
        .unwrap_err();

        assert!(
            err.contains("Antigravity CLI") || err.contains("agy"),
            "expected actionable missing-binary error, got: {err}"
        );
        assert!(!state.acp.is_running());
        assert!(AcpRuntimeManager::load_all_cached_models(&state.db).is_empty());
    }

    #[test]
    fn acp_shell_permissions_never_allow_project_grant_or_always_option() {
        let options_with_both = vec![
            AcpPermissionOption {
                option_id: "allow_always".to_string(),
                name: "Always Allow".to_string(),
                kind: Some("allow_always".to_string()),
            },
            AcpPermissionOption {
                option_id: "allow_once".to_string(),
                name: "Allow Once".to_string(),
                kind: Some("allow_once".to_string()),
            },
            AcpPermissionOption {
                option_id: "reject_once".to_string(),
                name: "Reject".to_string(),
                kind: Some("reject_once".to_string()),
            },
        ];

        for (kind, title, raw_input) in [
            (
                Some("execute"),
                "Run tests",
                Some(json!({ "cmd": "cargo test" })),
            ),
            (Some("shell"), "bash", Some(json!({ "command": "ls -la" }))),
            (
                Some("terminal"),
                "Terminal",
                Some(json!({ "CommandLine": "git status" })),
            ),
            (None, "bash", Some(json!({ "command": "echo hi" }))),
        ] {
            let req = AcpPermissionRequest {
                rpc_id: Value::from(1),
                session_id: "s1".to_string(),
                tool_call_id: Some("tc-shell".to_string()),
                title: title.to_string(),
                kind: kind.map(str::to_string),
                raw_input,
                options: options_with_both.clone(),
            };
            assert!(is_shell_acp_permission(&req));
            let antigravity_desc = seri_core::find_external_runtime_by_id(ANTIGRAVITY_ACP_AGENT_ID)
                .unwrap()
                .to_owned_descriptor();
            let interrupt = build_interrupt_from_acp_permission(&antigravity_desc, "int-1", &req);
            match interrupt {
                InterruptRequest::PermissionApproval {
                    allow_project_grant,
                    ..
                } => assert!(
                    !allow_project_grant,
                    "shell ACP request '{title}' must never expose allow_project_grant"
                ),
                other => panic!("unexpected interrupt variant: {other:?}"),
            }
        }

        // Non-shell edit request may still expose allow_project_grant when allow_always is offered.
        let edit_req = AcpPermissionRequest {
            rpc_id: Value::from(2),
            session_id: "s1".to_string(),
            tool_call_id: Some("tc-edit".to_string()),
            title: "write_file".to_string(),
            kind: Some("edit".to_string()),
            raw_input: Some(json!({ "path": "README.md" })),
            options: options_with_both.clone(),
        };
        assert!(!is_shell_acp_permission(&edit_req));
        let antigravity_desc = seri_core::find_external_runtime_by_id(ANTIGRAVITY_ACP_AGENT_ID)
            .unwrap()
            .to_owned_descriptor();
        match build_interrupt_from_acp_permission(&antigravity_desc, "int-2", &edit_req) {
            InterruptRequest::PermissionApproval {
                allow_project_grant,
                ..
            } => assert!(allow_project_grant),
            other => panic!("unexpected interrupt variant: {other:?}"),
        }

        // Mapping AllowProject/AllowPrefix for a shell request must downgrade to allow_once (never allow_always).
        assert_eq!(
            map_decision_to_acp_outcome(
                PermissionDecisionKind::AllowProject,
                &options_with_both,
                true,
            ),
            AcpPermissionOutcome::Selected {
                option_id: "allow_once".to_string()
            }
        );
        // When ONLY allow_always is offered for shell, fail closed with Cancelled.
        let always_only = vec![AcpPermissionOption {
            option_id: "allow_always".to_string(),
            name: "Always Allow".to_string(),
            kind: Some("allow_always".to_string()),
        }];
        assert_eq!(
            map_decision_to_acp_outcome(PermissionDecisionKind::AllowProject, &always_only, true),
            AcpPermissionOutcome::Cancelled
        );
        assert_eq!(
            map_decision_to_acp_outcome(PermissionDecisionKind::AllowOnce, &always_only, true),
            AcpPermissionOutcome::Cancelled
        );
    }

    #[tokio::test]
    async fn acp_live_turn_events_redact_secrets_in_tool_args_and_previews() {
        let (_dir, state) = make_test_state();
        let leaked_openai_key = "sk-proj-abcdefghijklmnopqrstuvwxyz1234567890ABCDEF";
        let leaked_github_pat = "ghp_1234567890abcdefghijklmnopqrstuvwxyz1234";

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let openai_for_srv = leaked_openai_key.to_string();
        let gh_for_srv = leaked_github_pat.to_string();
        let server_task = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            while let Ok(Some(raw)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&raw).unwrap();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();
                match method {
                    "initialize" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "protocolVersion": 1,
                                    "agentInfo": { "name": "antigravity-mock", "version": "1.0" },
                                    "authMethods": []
                                }
                            }),
                        )
                        .await;
                    }
                    "session/new" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "sessionId": "acp-redact-1" }
                            }),
                        )
                        .await;
                    }
                    "session/set_config_option" | "session/set_model" | "session/set_mode" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
                        )
                        .await;
                    }
                    "session/prompt" => {
                        let sid = msg["params"]["sessionId"].as_str().unwrap().to_string();
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": sid,
                                    "update": {
                                        "sessionUpdate": "tool_call",
                                        "toolCallId": "tc-secret-1",
                                        "title": "read_file",
                                        "kind": "read",
                                        "rawInput": { "token": openai_for_srv }
                                    }
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": sid,
                                    "update": {
                                        "sessionUpdate": "tool_call_update",
                                        "toolCallId": "tc-secret-1",
                                        "status": "completed",
                                        "content": { "type": "text", "text": format!("GITHUB_TOKEN={gh_for_srv}") }
                                    }
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "stopReason": "end_turn" }
                            }),
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let client_cell = Arc::new(StdMutex::new(Some((client_read, client_write))));
        state.acp.set_test_connector(Arc::new(move || {
            let (r, w) = client_cell.lock().unwrap().take().unwrap();
            Ok(AcpClient::from_io(r, w, StderrRingBuffer::default()))
        }));

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        let events = Arc::new(StdMutex::new(Vec::<TurnEvent>::new()));
        let events_cb = Arc::clone(&events);
        execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Check config".to_string(),
                provider_id: ANTIGRAVITY_ACP_PROVIDER_ID.to_string(),
                model_id: "gemini-3.1-pro".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                attachment_shas: Vec::new(),
                plan_mode: false,
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            move |ev| {
                events_cb.lock().unwrap().push(ev);
            },
        )
        .await
        .expect("ACP turn should succeed");

        {
            let captured = events.lock().unwrap();
            let tool_call = captured
                .iter()
                .find_map(|e| match e {
                    TurnEvent::ToolCall { arguments_json, .. } => Some(arguments_json.as_str()),
                    _ => None,
                })
                .expect("expected ToolCall event");
            assert!(
                !tool_call.contains(leaked_openai_key),
                "live ToolCall arguments_json leaked secret: {tool_call}"
            );

            let tool_result = captured
                .iter()
                .find_map(|e| match e {
                    TurnEvent::ToolResult { output_preview, .. } => Some(output_preview.as_str()),
                    _ => None,
                })
                .expect("expected ToolResult event");
            assert!(
                !tool_result.contains(leaked_github_pat),
                "live ToolResult output_preview leaked secret: {tool_result}"
            );
        }

        server_task.await.unwrap();
        state.acp.shutdown().await;
    }

    #[tokio::test]
    async fn grok_build_acp_multi_account_turn_routes_to_selected_work_profile() {
        let (_dir, state) = make_test_state();
        let work_profile = state
            .acp
            .add_account(
                &state.db,
                &state.data_dir,
                seri_core::GROK_BUILD_RUNTIME_ID,
                "Work",
            )
            .expect("create isolated grok-build Work profile");

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let server_task = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            while let Ok(Some(raw)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&raw).unwrap();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();
                match method {
                    "initialize" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "protocolVersion": 1,
                                    "agentInfo": { "name": "grok-build-mock", "version": "1.2.0" },
                                    "authMethods": [{ "id": "xai-oauth", "name": "xAI Account" }]
                                }
                            }),
                        )
                        .await;
                    }
                    "session/new" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "sessionId": "grok-work-sess-1",
                                    "models": {
                                        "currentModelId": "grok-4.7",
                                        "availableModels": [
                                            { "modelId": "grok-4.7", "name": "Grok 4.7" },
                                            { "modelId": "composer-2.5", "name": "Composer 2.5" }
                                        ]
                                    }
                                }
                            }),
                        )
                        .await;
                    }
                    "session/set_config_option" | "session/set_model" | "session/set_mode" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
                        )
                        .await;
                    }
                    "session/prompt" => {
                        let sid = msg["params"]["sessionId"].as_str().unwrap().to_string();
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": sid,
                                    "update": {
                                        "sessionUpdate": "agent_message_chunk",
                                        "content": { "type": "text", "text": "Hello from Grok Build Work!" }
                                    }
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "stopReason": "end_turn" }
                            }),
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let cell = Arc::new(StdMutex::new(Some((client_read, client_write))));
        state.acp.set_acp_test_connector(
            seri_core::GROK_BUILD_RUNTIME_ID,
            &work_profile.id,
            Arc::new(move || {
                let (r, w) = cell.lock().unwrap().take().unwrap();
                Ok(AcpClient::from_io(r, w, StderrRingBuffer::default()))
            }),
        );

        let models = state
            .acp
            .refresh_models_for(
                &state,
                seri_core::GROK_BUILD_RUNTIME_ID,
                Some(&work_profile.id),
            )
            .await
            .expect("refresh grok models");
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].provider_id, seri_core::GROK_BUILD_PROVIDER_ID);

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        let transcript = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Say hi from Grok Build Work".to_string(),
                provider_id: seri_core::GROK_BUILD_PROVIDER_ID.to_string(),
                model_id: "grok-4.7".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: Some(work_profile.id.clone()),
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                attachment_shas: Vec::new(),
                plan_mode: false,
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            |_| {},
        )
        .await
        .expect("Grok Build ACP turn succeeded");

        assert_eq!(
            transcript.session.model_provider.as_deref(),
            Some(seri_core::GROK_BUILD_PROVIDER_ID)
        );
        assert_eq!(
            transcript.session.credential_id.as_deref(),
            Some(work_profile.id.as_str())
        );
        assert_eq!(
            transcript.session.acp_agent_id.as_deref(),
            Some(seri_core::GROK_BUILD_RUNTIME_ID)
        );
        let assistant_text: String = transcript
            .messages
            .iter()
            .filter(|m| m.role == "assistant")
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                crate::chat::MessagePartView::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(assistant_text.contains("Hello from Grok Build Work!"));

        server_task.await.unwrap();
        state.acp.shutdown().await;
    }

    #[tokio::test]
    async fn codex_app_server_multi_account_turn_streams_approves_and_persists() {
        let (_dir, state) = make_test_state();
        let work_profile = state
            .acp
            .add_account(
                &state.db,
                &state.data_dir,
                seri_core::CODEX_RUNTIME_ID,
                "Work",
            )
            .expect("create isolated codex Work profile");

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let server_task = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            while let Ok(Some(raw)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&raw).unwrap();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();
                match method {
                    "initialize" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "id": id, "result": { "userAgent": "codex/0.150.0" } }),
                        )
                        .await;
                    }
                    "initialized" => {}
                    "account/read" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "id": id,
                                "result": {
                                    "account": {
                                        "type": "chatgpt",
                                        "email": "work@seriora.ai",
                                        "planType": "team"
                                    }
                                }
                            }),
                        )
                        .await;
                    }
                    "model/list" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "id": id,
                                "result": {
                                    "data": [{
                                        "id": "gpt-5.4",
                                        "displayName": "GPT-5.4",
                                        "supportedReasoningEfforts": [
                                            { "reasoningEffort": "medium" },
                                            { "reasoningEffort": "high" }
                                        ]
                                    }]
                                }
                            }),
                        )
                        .await;
                    }
                    "thread/start" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "id": id, "result": { "thread": { "id": "thr_work_1" } } }),
                        )
                        .await;
                    }
                    "turn/start" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "id": id, "result": { "turn": { "id": "turn_work_1" } } }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "method": "item/reasoning/summaryTextDelta",
                                "params": {
                                    "threadId": "thr_work_1",
                                    "turnId": "turn_work_1",
                                    "itemId": "rs_1",
                                    "delta": "Planning verification..."
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "id": 55,
                                "method": "item/commandExecution/requestApproval",
                                "params": {
                                    "threadId": "thr_work_1",
                                    "turnId": "turn_work_1",
                                    "itemId": "cmd_1",
                                    "command": "cargo check"
                                }
                            }),
                        )
                        .await;
                        let reply: Value =
                            serde_json::from_str(&lines.next_line().await.unwrap().unwrap())
                                .unwrap();
                        assert_eq!(reply["id"], 55);
                        assert_eq!(reply["result"]["decision"], "accept");

                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": "thr_work_1",
                                    "turnId": "turn_work_1",
                                    "itemId": "msg_1",
                                    "delta": "Codex Work verified cleanly."
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "method": "turn/completed",
                                "params": {
                                    "threadId": "thr_work_1",
                                    "turn": { "id": "turn_work_1", "status": "completed" },
                                    "usage": { "inputTokens": 300, "outputTokens": 45 }
                                }
                            }),
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let cell = Arc::new(StdMutex::new(Some((client_read, client_write))));
        state.acp.set_codex_test_connector(
            &work_profile.id,
            Arc::new(move || {
                let (r, w) = cell.lock().unwrap().take().unwrap();
                Ok(seri_core::CodexAppServerClient::from_io(
                    r,
                    w,
                    StderrRingBuffer::default(),
                ))
            }),
        );

        let refreshed = state
            .acp
            .refresh_models_for(&state, seri_core::CODEX_RUNTIME_ID, Some(&work_profile.id))
            .await
            .expect("refresh codex models");
        assert_eq!(refreshed.len(), 1);
        assert_eq!(refreshed[0].provider_id, seri_core::CODEX_PROVIDER_ID);

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        let state_for_approve = state.clone();
        let sid_for_approve = session.id.clone();

        let transcript = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Check workspace".to_string(),
                provider_id: seri_core::CODEX_PROVIDER_ID.to_string(),
                model_id: "gpt-5.4".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: Some(work_profile.id.clone()),
                reasoning_effort: Some(seri_providers::ReasoningEffort::High),
                context_window: None,
                speed_mode: None,
                attachment_shas: Vec::new(),
                plan_mode: false,
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            move |ev| {
                if let TurnEvent::InterruptRequested {
                    request:
                        InterruptRequest::PermissionApproval {
                            ref interrupt_id,
                            allow_project_grant,
                            ..
                        },
                } = ev
                {
                    assert!(
                        !allow_project_grant,
                        "shell execution must never allow permanent grant"
                    );
                    let approve_state = state_for_approve.clone();
                    let approve_sid = sid_for_approve.clone();
                    let iid = interrupt_id.clone();
                    tokio::spawn(async move {
                        let _ = resolve_interrupt_impl(
                            &approve_state,
                            &approve_sid,
                            &iid,
                            InterruptResponse::PermissionDecision {
                                decision: PermissionDecisionKind::AllowOnce,
                                granted_prefix: None,
                                note: None,
                            },
                        )
                        .await;
                    });
                }
            },
        )
        .await
        .expect("Codex App-Server turn succeeded");

        assert_eq!(
            transcript.session.model_provider.as_deref(),
            Some(seri_core::CODEX_PROVIDER_ID)
        );
        assert_eq!(
            transcript.session.credential_id.as_deref(),
            Some(work_profile.id.as_str())
        );
        assert_eq!(
            transcript.session.acp_agent_id.as_deref(),
            Some(seri_core::CODEX_RUNTIME_ID)
        );
        let assistant_text: String = transcript
            .messages
            .iter()
            .filter(|m| m.role == "assistant")
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                crate::chat::MessagePartView::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(assistant_text.contains("Codex Work verified cleanly."));

        server_task.await.unwrap();
        state.acp.shutdown().await;
    }

    #[tokio::test]
    async fn codex_app_server_chat_exposes_seri_platform_dynamic_tools_and_executes_item_tool_call()
    {
        let (_dir, state) = make_test_state();

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let server_task = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&line).unwrap();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();
                match method {
                    "initialize" => {
                        assert_eq!(msg["params"]["capabilities"]["experimentalApi"], true);
                        send_mock_line(
                            &mut server_write,
                            &json!({ "id": id, "result": { "userAgent": "codex/0.180.0" } }),
                        )
                        .await;
                    }
                    "thread/start" => {
                        let dyn_tools = msg["params"]["dynamicTools"]
                            .as_array()
                            .expect("dynamicTools must be populated");
                        let names: Vec<&str> = dyn_tools
                            .iter()
                            .filter_map(|t| t.get("name").and_then(Value::as_str))
                            .collect();
                        assert!(names.contains(&"list_connected_integrations"));
                        assert!(names.contains(&"attach_integration_thread"));
                        assert!(names.contains(&"spawn_agent_session"));
                        assert!(msg["params"]["developerInstructions"]
                            .as_str()
                            .unwrap_or("")
                            .contains("attach_integration_thread"));
                        send_mock_line(
                            &mut server_write,
                            &json!({ "id": id, "result": { "thread": { "id": "thr_tools_1" } } }),
                        )
                        .await;
                    }
                    "turn/start" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "id": id, "result": { "turn": { "id": "turn_tools_1" } } }),
                        )
                        .await;
                        // Call Seri's coordinator tool via Codex dynamic tool RPC
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "id": 77,
                                "method": "item/tool/call",
                                "params": {
                                    "callId": "call_integrations_1",
                                    "threadId": "thr_tools_1",
                                    "turnId": "turn_tools_1",
                                    "tool": "list_connected_integrations",
                                    "arguments": {}
                                }
                            }),
                        )
                        .await;
                        let reply: Value =
                            serde_json::from_str(&lines.next_line().await.unwrap().unwrap())
                                .unwrap();
                        assert_eq!(reply["id"], 77);
                        assert_eq!(reply["result"]["success"], true);
                        assert_eq!(reply["result"]["contentItems"][0]["type"], "inputText");

                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "method": "item/agentMessage/delta",
                                "params": {
                                    "threadId": "thr_tools_1",
                                    "turnId": "turn_tools_1",
                                    "itemId": "msg_1",
                                    "delta": "Checked connected Seri integrations."
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "method": "turn/completed",
                                "params": {
                                    "threadId": "thr_tools_1",
                                    "turn": { "id": "turn_tools_1", "status": "completed" },
                                    "usage": { "inputTokens": 120, "outputTokens": 24 }
                                }
                            }),
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let cell = Arc::new(StdMutex::new(Some((client_read, client_write))));
        state.acp.set_codex_test_connector(
            crate::acp::DEFAULT_RUNTIME_ACCOUNT_ID,
            Arc::new(move || {
                let (r, w) = cell.lock().unwrap().take().unwrap();
                Ok(seri_core::CodexAppServerClient::from_io(
                    r,
                    w,
                    StderrRingBuffer::default(),
                ))
            }),
        );

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        let observed_tools = Arc::new(StdMutex::new(Vec::<String>::new()));
        let observed_clone = Arc::clone(&observed_tools);

        let transcript = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "List my integrations".to_string(),
                provider_id: seri_core::CODEX_PROVIDER_ID.to_string(),
                model_id: "gpt-5.4".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                attachment_shas: Vec::new(),
                plan_mode: false,
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            move |ev| {
                if let TurnEvent::ToolCall { name, .. } = ev {
                    observed_clone.lock().unwrap().push(name);
                }
            },
        )
        .await
        .expect("Codex turn with dynamic tools succeeded");

        assert!(observed_tools
            .lock()
            .unwrap()
            .iter()
            .any(|n| n == "list_connected_integrations"));
        let assistant_text: String = transcript
            .messages
            .iter()
            .filter(|m| m.role == "assistant")
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                crate::chat::MessagePartView::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(assistant_text.contains("Checked connected Seri integrations."));

        server_task.await.unwrap();
        state.acp.shutdown().await;
    }

    #[tokio::test]
    async fn acp_chat_bridges_seri_tools_over_loopback_http_mcp_when_agent_supports_http() {
        let (_dir, state) = make_test_state();

        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);

        let server_task = tokio::spawn(async move {
            let mut lines = BufReader::new(server_read).lines();
            let mut bridge_url = String::new();
            let mut bridge_auth = String::new();

            while let Ok(Some(line)) = lines.next_line().await {
                let msg: Value = serde_json::from_str(&line).unwrap();
                let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
                let id = msg.get("id").cloned();
                match method {
                    "initialize" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "protocolVersion": 1,
                                    "agentInfo": { "name": "antigravity-mock", "version": "1.5.30" },
                                    "agentCapabilities": {
                                        "mcpCapabilities": { "http": true }
                                    }
                                }
                            }),
                        )
                        .await;
                    }
                    "session/new" => {
                        let mcp_servers = msg["params"]["mcpServers"]
                            .as_array()
                            .expect("mcpServers passed to ACP session/new");
                        assert_eq!(mcp_servers.len(), 1);
                        assert_eq!(mcp_servers[0]["type"], "http");
                        bridge_url = mcp_servers[0]["url"].as_str().unwrap().to_string();
                        bridge_auth = mcp_servers[0]["headers"][0]["value"]
                            .as_str()
                            .unwrap()
                            .to_string();
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "sessionId": "acp-bridge-sess-1" }
                            }),
                        )
                        .await;
                    }
                    "session/set_config_option" | "session/set_model" | "session/set_mode" => {
                        send_mock_line(
                            &mut server_write,
                            &json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
                        )
                        .await;
                    }
                    "session/prompt" => {
                        // Simulate ACP agent calling Seri's loopback MCP bridge over HTTP!
                        let http = reqwest::Client::new();
                        let list_res: Value = http
                            .post(&bridge_url)
                            .header("Authorization", &bridge_auth)
                            .json(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
                            .send()
                            .await
                            .unwrap()
                            .json()
                            .await
                            .unwrap();
                        let names: Vec<&str> = list_res["result"]["tools"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter_map(|t| t.get("name").and_then(Value::as_str))
                            .collect();
                        assert!(names.contains(&"list_connected_integrations"));

                        let call_res: Value = http
                            .post(&bridge_url)
                            .header("Authorization", &bridge_auth)
                            .json(&json!({
                                "jsonrpc": "2.0",
                                "id": 2,
                                "method": "tools/call",
                                "params": {
                                    "name": "list_connected_integrations",
                                    "arguments": {}
                                }
                            }))
                            .send()
                            .await
                            .unwrap()
                            .json()
                            .await
                            .unwrap();
                        assert_eq!(call_res["result"]["isError"], false);

                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "method": "session/update",
                                "params": {
                                    "sessionId": "acp-bridge-sess-1",
                                    "update": {
                                        "sessionUpdate": "agent_message_chunk",
                                        "content": { "type": "text", "text": "ACP MCP bridge worked." }
                                    }
                                }
                            }),
                        )
                        .await;
                        send_mock_line(
                            &mut server_write,
                            &json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "stopReason": "end_turn" }
                            }),
                        )
                        .await;
                        break;
                    }
                    _ => {}
                }
            }
        });

        let cell = Arc::new(StdMutex::new(Some((client_read, client_write))));
        state.acp.set_test_connector(Arc::new(move || {
            let (r, w) = cell.lock().unwrap().take().unwrap();
            Ok(AcpClient::from_io(r, w, StderrRingBuffer::default()))
        }));

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        let transcript = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Check integrations".to_string(),
                provider_id: ANTIGRAVITY_ACP_PROVIDER_ID.to_string(),
                model_id: "gemini-3-pro".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                attachment_shas: Vec::new(),
                plan_mode: false,
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            |_| {},
        )
        .await
        .expect("ACP turn with HTTP MCP bridge succeeded");

        let assistant_text: String = transcript
            .messages
            .iter()
            .filter(|m| m.role == "assistant")
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match p {
                crate::chat::MessagePartView::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(assistant_text.contains("ACP MCP bridge worked."));

        server_task.await.unwrap();
        state.acp.shutdown().await;
    }

    #[tokio::test]
    async fn claude_cli_turn_enforces_legal_gate_and_streams_with_interrupt_gate() {
        let (_dir, state) = make_test_state();
        let project = state.db.get_project("general").unwrap().unwrap();
        let session = state
            .db
            .create_session(seri_storage::models::CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Claude CLI Test".to_string()),
            })
            .unwrap();

        // 1. Consumer OAuth (claude.ai / max) must be blocked fail-closed.
        state.acp.set_claude_test_hooks(
            crate::acp::DEFAULT_RUNTIME_ACCOUNT_ID,
            Arc::new(|| {
                Ok(seri_core::ClaudeAuthStatus {
                    logged_in: true,
                    auth_method: "claude.ai".to_string(),
                    api_provider: Some("firstParty".to_string()),
                    subscription_type: Some("max".to_string()),
                    email: Some("user@example.com".to_string()),
                })
            }),
            None,
        );

        let blocked_err = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Hello Claude".to_string(),
                provider_id: seri_core::CLAUDE_CLI_PROVIDER_ID.to_string(),
                model_id: "claude-sonnet-4-6".to_string(),
                credential_kind: seri_providers::CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                plan_mode: false,
                attachment_shas: Vec::new(),
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            |_| {},
        )
        .await
        .expect_err("consumer Max subscription must fail closed");
        assert!(blocked_err.contains("Terms of Service"));
        assert!(!state.acp.is_any_running());

        // 2. Commercial API key must succeed, bridge InterruptGate (with allow_project_grant=false on Bash),
        //    and leave zero idle processes.
        let (client_read, mut server_write) = tokio::io::duplex(64 * 1024);
        let (server_read, client_write) = tokio::io::duplex(64 * 1024);
        let pair = Arc::new(std::sync::Mutex::new(Some((client_read, client_write))));
        state.acp.set_claude_test_hooks(
            crate::acp::DEFAULT_RUNTIME_ACCOUNT_ID,
            Arc::new(|| {
                Ok(seri_core::ClaudeAuthStatus {
                    logged_in: true,
                    auth_method: "api_key".to_string(),
                    api_provider: Some("firstParty".to_string()),
                    subscription_type: None,
                    email: None,
                })
            }),
            Some(Arc::new(move || {
                let (r, w) = pair.lock().unwrap().take().expect("one-shot mock claude");
                Ok(seri_core::ClaudeStreamJsonClient::from_io(
                    r,
                    w,
                    seri_core::StderrRingBuffer::default(),
                ))
            })),
        );

        let server_task = tokio::spawn(async move {
            use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
            async fn send(w: &mut tokio::io::DuplexStream, v: serde_json::Value) {
                let mut line = serde_json::to_string(&v).unwrap();
                line.push('\n');
                w.write_all(line.as_bytes()).await.unwrap();
                w.flush().await.unwrap();
            }
            let mut lines = BufReader::new(server_read).lines();

            send(
                &mut server_write,
                json!({
                    "type": "system",
                    "subtype": "init",
                    "session_id": "claude-sess-42",
                    "model": "claude-sonnet-4-6"
                }),
            )
            .await;

            let user_line: serde_json::Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(user_line["type"], "user");

            send(
                &mut server_write,
                json!({
                    "type": "control_request",
                    "request_id": "req-bash-1",
                    "request": {
                        "subtype": "can_use_tool",
                        "tool_name": "Bash",
                        "input": { "command": "echo ok" }
                    }
                }),
            )
            .await;

            let reply: serde_json::Value =
                serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
            assert_eq!(reply["response"]["response"]["behavior"], "allow");

            send(
                &mut server_write,
                json!({
                    "type": "stream_event",
                    "event": {
                        "type": "content_block_delta",
                        "delta": { "type": "text_delta", "text": "Claude CLI commercial check passed." }
                    }
                }),
            )
            .await;

            send(
                &mut server_write,
                json!({
                    "type": "result",
                    "subtype": "success",
                    "session_id": "claude-sess-42",
                    "is_error": false,
                    "result": "Claude CLI commercial check passed.",
                    "total_cost_usd": 0.005,
                    "usage": { "input_tokens": 100, "output_tokens": 25 }
                }),
            )
            .await;
        });

        let state_for_approve = state.clone();
        let sid_for_approve = session.id.clone();
        let transcript = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Verify commercial Claude CLI".to_string(),
                provider_id: seri_core::CLAUDE_CLI_PROVIDER_ID.to_string(),
                model_id: "claude-sonnet-4-6".to_string(),
                credential_kind: seri_providers::CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                plan_mode: false,
                attachment_shas: Vec::new(),
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            move |ev| {
                if let TurnEvent::InterruptRequested {
                    request:
                        InterruptRequest::PermissionApproval {
                            interrupt_id,
                            allow_project_grant,
                            ..
                        },
                } = ev
                {
                    assert!(
                        !allow_project_grant,
                        "Claude Bash tool must never allow permanent grant"
                    );
                    let approve_state = state_for_approve.clone();
                    let approve_sid = sid_for_approve.clone();
                    let iid = interrupt_id.clone();
                    tokio::spawn(async move {
                        let _ = resolve_interrupt_impl(
                            &approve_state,
                            &approve_sid,
                            &iid,
                            InterruptResponse::PermissionDecision {
                                decision: PermissionDecisionKind::AllowOnce,
                                granted_prefix: None,
                                note: None,
                            },
                        )
                        .await;
                    });
                }
            },
        )
        .await
        .expect("commercial Claude CLI turn succeeded");

        assert_eq!(
            transcript.session.model_provider.as_deref(),
            Some(seri_core::CLAUDE_CLI_PROVIDER_ID)
        );
        assert_eq!(
            transcript.session.acp_session_id.as_deref(),
            Some("claude-sess-42")
        );
        assert!(!state.acp.is_any_running());
        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn disconnecting_sole_subscription_account_clears_catalog_and_blocks_chat_fail_closed() {
        let (_dir, state) = make_test_state();
        let agy_desc =
            ExternalRuntimeHub::resolve_runtime_by_id(&state.db, seri_core::ANTIGRAVITY_RUNTIME_ID)
                .unwrap();

        ExternalRuntimeHub::save_cached_models_for(
            &state.db,
            &agy_desc,
            &[crate::acp::acp_model_to_catalog_model_for(
                &agy_desc,
                seri_core::AcpModelInfo {
                    id: "gemini-3.1-pro".to_string(),
                    name: "Gemini 3.1 Pro".to_string(),
                    description: None,
                },
            )],
        );
        ExternalRuntimeHub::upsert_profile(
            &state.db,
            &agy_desc,
            crate::acp::ExternalRuntimeProfileRecord {
                id: crate::acp::DEFAULT_RUNTIME_ACCOUNT_ID.to_string(),
                runtime_id: agy_desc.id.clone(),
                label: "System account".to_string(),
                use_default_home: true,
                is_default: true,
                email: None,
                plan_type: None,
                authenticated: true,
                created_at_ms: 1_000,
            },
        )
        .unwrap();

        // Disconnect the sole configured account in Seri.
        let status_after = state
            .acp
            .remove_account(
                &state,
                seri_core::ANTIGRAVITY_RUNTIME_ID,
                crate::acp::DEFAULT_RUNTIME_ACCOUNT_ID,
            )
            .await
            .expect("disconnect sole account");
        assert!(!status_after.authenticated);
        assert_eq!(status_after.cached_model_count, 0);
        assert!(ExternalRuntimeHub::load_all_cached_models(&state.db).is_empty());

        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("After Disconnect".to_string()),
            })
            .unwrap();

        let err = execute_session_turn_impl(
            &state,
            SendChatInput {
                session_id: session.id.clone(),
                text: "Should be blocked".to_string(),
                provider_id: seri_core::ANTIGRAVITY_PROVIDER_ID.to_string(),
                model_id: "gemini-3.1-pro".to_string(),
                credential_kind: CredentialKind::Subscription,
                credential_id: None,
                reasoning_effort: None,
                context_window: None,
                speed_mode: None,
                plan_mode: false,
                attachment_shas: Vec::new(),
                max_duration_secs: Some(30),
            },
            TurnOriginMeta::default(),
            |_| {},
        )
        .await
        .expect_err("chat must fail closed after disconnecting the sole subscription account");
        assert!(err.contains("No connected Google Antigravity account"));
        assert!(err.contains("never fall back to a paid API key"));
        assert!(!state.acp.is_any_running());
    }
}
