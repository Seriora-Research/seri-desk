use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_core::{
    is_external_runtime_provider, AcpPermissionOption, AcpPermissionOutcome, AcpPermissionRequest,
    AcpPromptBlock, AcpSessionNewParams, AcpSessionUpdate, ClaudeInboundEvent,
    ClaudePermissionDecision, ClaudeSpawnOptions, CodexApprovalDecision, CodexApprovalPolicy,
    CodexInputBlock, CodexSandboxMode, CodexThreadStartParams, CodexTurnStartParams,
    ConversationArchive, ExternalRuntimeProtocol, IsolationLevel, ModeProgressEvent,
    DEFAULT_ACP_REQUEST_TIMEOUT, DEFAULT_CODEX_REQUEST_TIMEOUT,
};
use seri_providers::{
    ChatMessage, ContentPart, CredentialKind, MessageRole, ReasoningEffort, ToolDefinition,
};
pub(crate) use seri_tools::sync_workspace_into_slot;
use seri_tools::{
    analyze_shell_command, builtin_tool_definitions, evaluate_tool_call, is_inside_roots,
    is_mcp_tool_name, is_shell_tool, match_path_denial, parse_deny_rule, resolve_against_root,
    screen_containment, CategoryAction, FileDiff, GateContext, GateVerdict, PermissionMode,
    PermissionPolicy, WorkspaceOverlay,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::acp::{
    format_acp_error, format_codex_error, AcpSessionEvent, CodexSessionEvent, ExternalRuntimeHub,
};
use crate::permissions::clamp_category_action;
use crate::state::{AppState, MODE_PROGRESS_EVENT};

const MODE_ACP_SINGLE_PROMPT_TIMEOUT: Duration = Duration::from_secs(10 * 60);

static LRU_ACCESS_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ArenaContenderSpec {
    pub label: String,
    pub provider_id: String,
    pub model_id: String,
    pub credential_kind: CredentialKind,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<ReasoningEffort>,
}

pub(crate) fn emit_mode_progress(state: &AppState, event: &ModeProgressEvent) {
    state.emit_ui_event(MODE_PROGRESS_EVENT, event);
}

pub(crate) fn next_lru_seq() -> u64 {
    LRU_ACCESS_COUNTER.fetch_add(1, Ordering::Relaxed)
}

pub(crate) fn evict_lru_inactive<V>(
    map: &mut HashMap<String, V>,
    max_entries: usize,
    incoming_key: &str,
    is_active: impl Fn(&str, &V) -> bool,
    stamp_of: impl Fn(&V) -> u64,
) -> Vec<String> {
    let mut evicted = Vec::new();
    if map.contains_key(incoming_key) {
        return evicted;
    }
    while map.len() >= max_entries {
        let victim = map
            .iter()
            .filter(|(k, v)| k.as_str() != incoming_key && !is_active(k.as_str(), v))
            .min_by_key(|(_, v)| stamp_of(v))
            .map(|(k, _)| k.clone());
        let Some(victim_key) = victim else {
            break;
        };
        map.remove(&victim_key);
        evicted.push(victim_key);
    }
    evicted
}

pub(crate) fn tool_may_mutate_overlay(tool_name: &str) -> bool {
    let lower = tool_name.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    if matches!(
        lower.as_str(),
        "read_file"
            | "glob"
            | "glob_files"
            | "grep"
            | "grep_files"
            | "web_fetch"
            | "web_search"
            | "send_session_message"
            | "read_session_summary"
            | "list_sessions"
            | "read_session_messages"
            | "list_dir"
            | "view_file"
            | "find_by_name"
            | "grep_search"
            | "lsp"
    ) || lower.starts_with("lsp_")
        || lower.starts_with("browser_")
        || lower.starts_with("todo_")
    {
        return false;
    }
    true
}

pub(crate) fn is_acp_provider_id(provider_id: &str) -> bool {
    is_external_runtime_provider(provider_id)
}

pub(crate) fn is_readonly_acp_request(
    request: &AcpPermissionRequest,
    workspace_roots: &[PathBuf],
    project_policy: &PermissionPolicy,
) -> bool {
    evaluate_isolated_acp_request(
        request,
        workspace_roots,
        project_policy,
        IsolationLevel::SharedReadOnly,
    )
}

pub(crate) fn is_safe_isolated_acp_request(
    request: &AcpPermissionRequest,
    isolated_roots: &[PathBuf],
    project_policy: &PermissionPolicy,
) -> bool {
    evaluate_isolated_acp_request(
        request,
        isolated_roots,
        project_policy,
        IsolationLevel::OverlayCow,
    )
}

pub(crate) fn select_acp_permission_outcome(
    allow: bool,
    options: &[AcpPermissionOption],
) -> AcpPermissionOutcome {
    let find_by_kinds = |kinds: &[&str]| -> Option<String> {
        options.iter().find_map(|opt| {
            let kind = opt.kind.as_deref().unwrap_or("").trim();
            if kinds.iter().any(|k| kind.eq_ignore_ascii_case(k)) {
                Some(opt.option_id.clone())
            } else {
                None
            }
        })
    };
    if allow {
        if let Some(id) = find_by_kinds(&["allow_once", "allowOnce", "allow_always", "allow"]) {
            AcpPermissionOutcome::Selected { option_id: id }
        } else if let Some(opt) = options
            .iter()
            .find(|o| o.option_id.to_ascii_lowercase().contains("allow"))
        {
            AcpPermissionOutcome::Selected {
                option_id: opt.option_id.clone(),
            }
        } else {
            AcpPermissionOutcome::Cancelled
        }
    } else if let Some(id) =
        find_by_kinds(&["reject_once", "rejectOnce", "reject_always", "reject"])
    {
        AcpPermissionOutcome::Selected { option_id: id }
    } else if let Some(opt) = options.iter().find(|o| {
        let lower = o.option_id.to_ascii_lowercase();
        lower.contains("reject") || lower.contains("deny")
    }) {
        AcpPermissionOutcome::Selected {
            option_id: opt.option_id.clone(),
        }
    } else {
        AcpPermissionOutcome::Cancelled
    }
}

pub(crate) struct ExternalModeTurnOutput {
    pub(crate) text: String,
    pub(crate) input_tokens: u64,
    pub(crate) output_tokens: u64,
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_codex_mode_turn(
    state: &AppState,
    account_id: &str,
    cwd: &Path,
    model_id: &str,
    prompt_text: &str,
    readonly: bool,
    timeout: Duration,
    cancel: CancellationToken,
) -> Result<ExternalModeTurnOutput, String> {
    let slot = state.acp.codex_slot(account_id)?;
    let client = slot.ensure_connected(&state.db, &state.data_dir).await?;
    let approval_policy = if readonly {
        CodexApprovalPolicy::OnRequest
    } else {
        CodexApprovalPolicy::Never
    };
    let sandbox = if readonly {
        CodexSandboxMode::ReadOnly
    } else {
        CodexSandboxMode::WorkspaceWrite
    };
    let cwd_str = cwd.to_string_lossy().into_owned();
    let thread = client
        .thread_start(
            CodexThreadStartParams {
                cwd: cwd_str.clone(),
                model: (!model_id.trim().is_empty()).then(|| model_id.trim().to_string()),
                approval_policy,
                sandbox,
                ephemeral: true,
                developer_instructions: None,
                dynamic_tools: Vec::new(),
            },
            DEFAULT_CODEX_REQUEST_TIMEOUT,
        )
        .await
        .map_err(|err| format_codex_error("thread/start", &err, &client.stderr_tail()))?;
    slot.mark_thread_known(&thread.thread_id);

    let (_reg, mut rx) = slot.register_turn_listener(&thread.thread_id);
    let turn = client
        .turn_start(
            CodexTurnStartParams {
                thread_id: thread.thread_id.clone(),
                input: vec![CodexInputBlock::Text {
                    text: prompt_text.to_string(),
                }],
                model: (!model_id.trim().is_empty()).then(|| model_id.trim().to_string()),
                effort: None,
                cwd: Some(cwd_str),
                approval_policy: Some(approval_policy),
                sandbox: Some(sandbox),
            },
            DEFAULT_CODEX_REQUEST_TIMEOUT,
        )
        .await
        .map_err(|err| format_codex_error("turn/start", &err, &client.stderr_tail()))?;

    let mut text = String::new();
    let input_tokens;
    let output_tokens;
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                let _ = client.turn_interrupt(&thread.thread_id, &turn.turn_id, Duration::from_secs(5)).await;
                return Err("Codex App-Server turn cancelled.".to_string());
            }
            () = &mut deadline => {
                let _ = client.turn_interrupt(&thread.thread_id, &turn.turn_id, Duration::from_secs(5)).await;
                return Err(format!("Codex App-Server turn timed out after {}s.", timeout.as_secs()));
            }
            maybe_ev = rx.recv() => {
                let Some(ev) = maybe_ev else {
                    return Err("Codex App-Server stream closed unexpectedly.".to_string());
                };
                match ev {
                    CodexSessionEvent::AgentMessageDelta { text: chunk, .. } => {
                        text.push_str(&chunk);
                    }
                    CodexSessionEvent::ApprovalRequest { responder, .. } => {
                        let decision = if readonly {
                            CodexApprovalDecision::Decline
                        } else {
                            CodexApprovalDecision::Accept
                        };
                        let _ = responder.respond(decision);
                    }
                    CodexSessionEvent::DynamicToolCall { responder, .. } => {
                        let _ = responder.respond(
                            false,
                            "Dynamic tools are not enabled for this mode turn.".to_string(),
                        );
                    }
                    CodexSessionEvent::TurnCompleted {
                        turn_id,
                        error_message,
                        input_tokens: in_tok,
                        output_tokens: out_tok,
                        ..
                    } => {
                        if turn_id.is_empty() || turn_id == turn.turn_id {
                            input_tokens = in_tok;
                            output_tokens = out_tok;
                            if let Some(err) = error_message {
                                return Err(err);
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
                        return Err(msg);
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(ExternalModeTurnOutput {
        text,
        input_tokens,
        output_tokens,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run_claude_cli_mode_turn(
    state: &AppState,
    account_id: &str,
    cwd: &Path,
    model_id: &str,
    prompt_text: &str,
    readonly: bool,
    timeout: Duration,
    cancel: CancellationToken,
) -> Result<ExternalModeTurnOutput, String> {
    let slot = state.acp.claude_slot(account_id)?;
    let _ = slot.verify_legal_gate(&state.db, &state.data_dir).await?;
    let _active_guard = slot.enter_turn();

    let options = ClaudeSpawnOptions {
        model: (!model_id.trim().is_empty()).then(|| model_id.trim().to_string()),
        resume_session_id: None,
        plan_mode: false,
        read_only_no_tools: readonly,
    };
    let (client, mut events) = slot.spawn_turn_client(&state.db, &state.data_dir, cwd, &options)?;
    client
        .send_user_message(prompt_text, &[])
        .map_err(|err| err.to_string())?;

    let mut text = String::new();
    let mut input_tokens = 0u64;
    let mut output_tokens = 0u64;
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);

    let outcome: Result<(), String> = loop {
        tokio::select! {
            biased;
            () = cancel.cancelled() => {
                let _ = client.send_interrupt();
                break Err("Claude Code CLI turn cancelled.".to_string());
            }
            () = &mut deadline => {
                let _ = client.send_interrupt();
                break Err(format!("Claude Code CLI turn timed out after {}s.", timeout.as_secs()));
            }
            maybe_ev = events.recv() => {
                let Some(ev) = maybe_ev else {
                    break Ok(());
                };
                match ev {
                    ClaudeInboundEvent::TextDelta { text: chunk } => text.push_str(&chunk),
                    ClaudeInboundEvent::PermissionRequest { responder, .. } => {
                        let decision = if readonly {
                            ClaudePermissionDecision::Deny {
                                message: "Read-only mode prohibits tool mutation.".to_string(),
                            }
                        } else {
                            ClaudePermissionDecision::Allow { updated_input: None }
                        };
                        let _ = responder.respond(decision);
                    }
                    ClaudeInboundEvent::TurnResult(res) => {
                        input_tokens = res.input_tokens;
                        output_tokens = res.output_tokens;
                        if text.trim().is_empty() && !res.result_text.trim().is_empty() {
                            text = res.result_text;
                        }
                        if res.is_error {
                            break Err(if text.trim().is_empty() {
                                "Claude Code CLI reported an error.".to_string()
                            } else {
                                text.clone()
                            });
                        }
                        break Ok(());
                    }
                    ClaudeInboundEvent::TransportClosed { stderr_tail, .. } => {
                        if text.trim().is_empty() {
                            let msg = if stderr_tail.is_empty() {
                                "Claude Code CLI disconnected unexpectedly.".to_string()
                            } else {
                                format!("Claude Code CLI disconnected: {stderr_tail}")
                            };
                            break Err(msg);
                        }
                        break Ok(());
                    }
                    _ => {}
                }
            }
        }
    };

    client.shutdown();
    outcome?;

    Ok(ExternalModeTurnOutput {
        text,
        input_tokens,
        output_tokens,
    })
}

pub(crate) async fn run_acp_single_prompt(
    state: &AppState,
    provider_id: &str,
    credential_id: Option<&str>,
    model_id: &str,
    prompt_text: &str,
    cancel: CancellationToken,
) -> Result<String, String> {
    let desc = ExternalRuntimeHub::resolve_runtime_by_provider_id(&state.db, provider_id)
        .ok_or_else(|| format!("Unknown external runtime provider '{provider_id}'."))?;
    let account_id = ExternalRuntimeHub::resolve_account_id(&state.db, &desc, credential_id);

    let judge_dir = state
        .data_dir
        .join("mode-acp-prompt")
        .join(Uuid::new_v4().to_string());
    let _ = std::fs::create_dir_all(&judge_dir);

    let outcome = match desc.protocol {
        ExternalRuntimeProtocol::CodexAppServer => run_codex_mode_turn(
            state,
            &account_id,
            &judge_dir,
            model_id,
            prompt_text,
            true,
            MODE_ACP_SINGLE_PROMPT_TIMEOUT,
            cancel,
        )
        .await
        .map(|out| out.text),
        ExternalRuntimeProtocol::ClaudeStreamJson => run_claude_cli_mode_turn(
            state,
            &account_id,
            &judge_dir,
            model_id,
            prompt_text,
            true,
            MODE_ACP_SINGLE_PROMPT_TIMEOUT,
            cancel,
        )
        .await
        .map(|out| out.text),
        ExternalRuntimeProtocol::AcpStdio => {
            async {
                let slot = state.acp.acp_slot(&state.db, &desc.id, &account_id)?;
                let client = slot.ensure_connected(&state.db, &state.data_dir).await?;
                let created = client
                    .session_new(
                        AcpSessionNewParams {
                            cwd: judge_dir.to_string_lossy().into_owned(),
                            mcp_servers: Vec::new(),
                        },
                        DEFAULT_ACP_REQUEST_TIMEOUT,
                    )
                    .await
                    .map_err(|err| {
                        format_acp_error(
                            &desc.display_name,
                            "session/new",
                            &err,
                            &client.stderr_tail(),
                        )
                    })?;
                slot.mark_session_known(&created.session_id);
                if !model_id.trim().is_empty()
                    && client
                        .session_set_config_option(
                            &created.session_id,
                            "model",
                            model_id.trim(),
                            DEFAULT_ACP_REQUEST_TIMEOUT,
                        )
                        .await
                        .is_err()
                {
                    let _ = client
                        .session_set_model(
                            &created.session_id,
                            model_id.trim(),
                            DEFAULT_ACP_REQUEST_TIMEOUT,
                        )
                        .await;
                }
                let (_reg, mut rx) = slot.register_turn_listener(&created.session_id);
                let pump = tokio::spawn(async move {
                    let mut buf = String::new();
                    while let Some(ev) = rx.recv().await {
                        match ev {
                            AcpSessionEvent::SessionUpdate(
                                AcpSessionUpdate::AgentMessageChunk { text },
                            ) => {
                                buf.push_str(&text);
                            }
                            AcpSessionEvent::PermissionRequest { request, responder } => {
                                let outcome =
                                    select_acp_permission_outcome(false, &request.options);
                                let _ = responder.respond(outcome);
                            }
                            AcpSessionEvent::TransportClosed { .. } => break,
                            _ => {}
                        }
                    }
                    buf
                });
                let prompt_res = client
                    .session_prompt(
                        &created.session_id,
                        vec![AcpPromptBlock::Text {
                            text: prompt_text.to_string(),
                        }],
                        cancel,
                        MODE_ACP_SINGLE_PROMPT_TIMEOUT,
                    )
                    .await;
                tokio::time::sleep(Duration::from_millis(150)).await;
                drop(_reg);
                let text = pump
                    .await
                    .map_err(|err| format!("ACP judge stream task failed: {err}"))?;
                prompt_res.map_err(|err| {
                    format_acp_error(
                        &desc.display_name,
                        "session/prompt",
                        &err,
                        &client.stderr_tail(),
                    )
                })?;
                Ok(text)
            }
            .await
        }
    };

    let _ = tokio::task::spawn_blocking(move || {
        let _ = std::fs::remove_dir_all(&judge_dir);
    })
    .await;
    outcome
}

pub(crate) fn mode_permission_policy(
    isolation: IsolationLevel,
    project_policy: &PermissionPolicy,
) -> PermissionPolicy {
    let web_fetch = clamp_category_action(CategoryAction::Allow, project_policy.web_fetch);
    let web_search = clamp_category_action(CategoryAction::Allow, project_policy.web_search);
    let deny_rules = project_policy.deny_rules.clone();

    match isolation {
        IsolationLevel::SharedReadOnly => PermissionPolicy {
            mode: PermissionMode::ReadOnly,
            outside_project_read: CategoryAction::Deny,
            project_write: CategoryAction::Deny,
            outside_project_write: CategoryAction::Deny,
            shell: CategoryAction::Deny,
            web_fetch,
            web_search,
            mcp: CategoryAction::Deny,
            connector_read: CategoryAction::Deny,
            connector_write: CategoryAction::Deny,
            shell_prefix_allowlist: Vec::new(),
            project_allowed_tools: Vec::new(),
            deny_rules,
        },
        IsolationLevel::OverlayCow => PermissionPolicy {
            // Preserve the user's mode ceiling so web_fetch/web_search clamped to Ask
            // are not silently auto-approved when the user is in Ask or ReadOnly mode.
            mode: if matches!(
                project_policy.mode,
                PermissionMode::Auto | PermissionMode::Turbo
            ) {
                PermissionMode::Auto
            } else {
                PermissionMode::Ask
            },
            outside_project_read: CategoryAction::Deny,
            project_write: CategoryAction::Allow,
            outside_project_write: CategoryAction::Deny,
            // Shell is deliberately denied inside CoW contender turns so contenders cannot bypass
            // the overlay; objective verification runs through VerifySlot instead.
            shell: CategoryAction::Deny,
            web_fetch,
            web_search,
            mcp: CategoryAction::Deny,
            connector_read: CategoryAction::Deny,
            connector_write: CategoryAction::Deny,
            shell_prefix_allowlist: Vec::new(),
            project_allowed_tools: Vec::new(),
            deny_rules,
        },
    }
}

pub(crate) fn mode_tool_definitions(isolation: IsolationLevel) -> Vec<ToolDefinition> {
    let allowed: &[&str] = match isolation {
        IsolationLevel::SharedReadOnly => &["read_file", "glob", "grep", "web_fetch", "web_search"],
        IsolationLevel::OverlayCow => &[
            "read_file",
            "edit",
            "write_file",
            "glob",
            "grep",
            "web_fetch",
            "web_search",
        ],
    };
    builtin_tool_definitions()
        .into_iter()
        .filter(|def| allowed.contains(&def.name.as_str()))
        .collect()
}

pub(crate) fn summarize_diffs(diffs: &[FileDiff]) -> (u32, u32, u32) {
    let files = u32::try_from(diffs.len()).unwrap_or(u32::MAX);
    let added = diffs
        .iter()
        .map(|d| d.added)
        .fold(0u32, u32::saturating_add);
    let removed = diffs
        .iter()
        .map(|d| d.removed)
        .fold(0u32, u32::saturating_add);
    (files, added, removed)
}

const SAFE_ISOLATED_ACP_SHELL_VERBS: &[&str] = &[
    "ls",
    "dir",
    "get-childitem",
    "gci",
    "pwd",
    "get-location",
    "gl",
    "tree",
    "wc",
    "file",
    "stat",
    "cat",
    "get-content",
    "gc",
    "type",
    "head",
    "tail",
    "grep",
    "rg",
    "select-string",
    "sls",
];

const SAFE_ISOLATED_ACP_GIT_SUBCOMMANDS: &[&str] = &[
    "status",
    "diff",
    "log",
    "show",
    "branch",
    "rev-parse",
    "ls-files",
];

const ACP_SINGLE_PATH_KEYS: &[&str] = &[
    "path",
    "file_path",
    "filepath",
    "target_file",
    "targetfile",
    "target_path",
    "targetpath",
    "directory_path",
    "directorypath",
    "dir",
    "search_path",
    "searchpath",
    "absolute_path",
    "absolutepath",
    "source",
    "destination",
    "dest",
    "old_path",
    "oldpath",
    "new_path",
    "newpath",
    "from",
    "to",
    "cwd",
    "working_dir",
    "workingdir",
    "uri",
    "file_uri",
    "fileuri",
    "filename",
    "file",
];

const ACP_MULTI_PATH_KEYS: &[&str] = &["paths", "files", "targets", "target_files", "targetfiles"];

fn is_shell_acp_request(request: &AcpPermissionRequest) -> bool {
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
        .and_then(Value::as_object)
        .is_some_and(|obj| {
            obj.get("CommandLine")
                .or_else(|| obj.get("command"))
                .or_else(|| obj.get("cmd"))
                .and_then(Value::as_str)
                .is_some()
        })
}

fn normalize_acp_raw_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("file://") {
        let stripped = rest.strip_prefix("localhost").unwrap_or(rest);
        let bytes = stripped.as_bytes();
        if bytes.len() >= 3
            && bytes[0] == b'/'
            && bytes[1].is_ascii_alphabetic()
            && bytes[2] == b':'
        {
            return stripped[1..].to_string();
        }
        return stripped.to_string();
    }
    trimmed.to_string()
}

fn collect_paths_from_value(value: &Value, depth: usize, out: &mut Vec<String>) {
    if depth > 4 {
        return;
    }
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                if ACP_SINGLE_PATH_KEYS.contains(&lower.as_str()) {
                    if let Some(s) = v.as_str() {
                        out.push(normalize_acp_raw_path(s));
                    }
                } else if ACP_MULTI_PATH_KEYS.contains(&lower.as_str()) {
                    if let Some(arr) = v.as_array() {
                        for item in arr {
                            if let Some(s) = item.as_str() {
                                out.push(normalize_acp_raw_path(s));
                            }
                        }
                    }
                }
                if v.is_object() || v.is_array() {
                    collect_paths_from_value(v, depth + 1, out);
                }
            }
        }
        Value::Array(arr) => {
            for item in arr {
                if item.is_object() || item.is_array() {
                    collect_paths_from_value(item, depth + 1, out);
                }
            }
        }
        _ => {}
    }
}

fn collect_acp_paths(request: &AcpPermissionRequest) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(ref raw) = request.raw_input {
        collect_paths_from_value(raw, 0, &mut paths);
    }
    if paths.is_empty() {
        let title = request.title.trim();
        if let Some(rest) = title.strip_prefix("File ") {
            paths.push(normalize_acp_raw_path(rest));
        } else if title.starts_with("file://") {
            paths.push(normalize_acp_raw_path(title));
        }
    }
    paths
}

fn check_acp_path_allowed(
    raw_path: &str,
    tool_names: &[&str],
    isolated_roots: &[PathBuf],
    gate_ctx: &GateContext,
    check_delete_rules: bool,
) -> bool {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.starts_with('~') {
        return false;
    }
    let resolved = resolve_against_root(&isolated_roots[0], Path::new(trimmed));
    if !is_inside_roots(&resolved, isolated_roots) {
        return false;
    }
    if check_delete_rules && resolved == isolated_roots[0] {
        return false;
    }
    let resolved_str = resolved.to_string_lossy().into_owned();
    let args = serde_json::json!({ "path": resolved_str });
    for tool_name in tool_names {
        if !matches!(
            evaluate_tool_call(gate_ctx, tool_name, &args, None),
            GateVerdict::Allow
        ) {
            return false;
        }
    }
    if check_delete_rules {
        for raw_rule in &gate_ctx.policy.deny_rules {
            let Ok(rule) = parse_deny_rule(raw_rule) else {
                return false;
            };
            if (rule.tool == "*" || rule.tool.eq_ignore_ascii_case("delete"))
                && match_path_denial(&rule.pattern, &resolved, &gate_ctx.workspace_roots)
            {
                return false;
            }
        }
    }
    true
}

fn split_simple_shell_tokens(command: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in command.chars() {
        match quote {
            Some(q) => {
                if ch == q {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            None => match ch {
                '\'' | '"' => quote = Some(ch),
                c if c.is_whitespace() => {
                    if !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(ch),
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    Some(tokens)
}

fn normalize_shell_verb(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let lower = base.to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stripped) = lower.strip_suffix(ext) {
            return stripped.to_string();
        }
    }
    lower
}

fn is_safe_isolated_acp_shell_command(
    request: &AcpPermissionRequest,
    isolated_roots: &[PathBuf],
    project_policy: &PermissionPolicy,
) -> bool {
    if isolated_roots.is_empty()
        || project_policy.mode == PermissionMode::ReadOnly
        || project_policy.shell == CategoryAction::Deny
    {
        return false;
    }

    let command = request
        .raw_input
        .as_ref()
        .and_then(|v| {
            v.get("CommandLine")
                .or_else(|| v.get("command"))
                .or_else(|| v.get("cmd"))
                .and_then(Value::as_str)
        })
        .unwrap_or(request.title.as_str())
        .trim();
    if command.is_empty() {
        return false;
    }

    let mut effective_cwd = isolated_roots[0].clone();
    if let Some(obj) = request.raw_input.as_ref().and_then(Value::as_object) {
        if let Some(cwd_val) = obj
            .get("working_dir")
            .or_else(|| obj.get("workingDir"))
            .or_else(|| obj.get("WorkingDir"))
            .or_else(|| obj.get("cwd"))
            .or_else(|| obj.get("Cwd"))
        {
            let Some(cwd_str) = cwd_val.as_str().map(str::trim) else {
                return false;
            };
            if cwd_str.is_empty() || cwd_str.starts_with('~') || cwd_str.contains('\0') {
                return false;
            }
            let resolved_cwd = resolve_against_root(&isolated_roots[0], Path::new(cwd_str));
            if !is_inside_roots(&resolved_cwd, isolated_roots) {
                return false;
            }
            effective_cwd = resolved_cwd;
        }
    }

    if command.chars().any(|c| {
        matches!(
            c,
            '|' | '&'
                | ';'
                | '>'
                | '<'
                | '`'
                | '$'
                | '%'
                | '~'
                | '('
                | ')'
                | '{'
                | '}'
                | '\n'
                | '\r'
                | '\0'
        )
    }) {
        return false;
    }
    let lower_cmd = command.to_ascii_lowercase();
    if ["http://", "https://", "ftp://", "ssh://", "ws://", "wss://"]
        .iter()
        .any(|scheme| lower_cmd.contains(scheme))
    {
        return false;
    }

    let Some(tokens) = split_simple_shell_tokens(command) else {
        return false;
    };
    let Some(first) = tokens.first() else {
        return false;
    };
    let verb = normalize_shell_verb(first);

    let mut arg_start = 1usize;
    if verb == "git" {
        let Some(sub) = tokens.get(1) else {
            return false;
        };
        if !SAFE_ISOLATED_ACP_GIT_SUBCOMMANDS.contains(&sub.to_ascii_lowercase().as_str()) {
            return false;
        }
        for tok in &tokens[1..] {
            let lower = tok.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "-c" | "--git-dir" | "--work-tree" | "--exec-path"
            ) || lower.starts_with("--git-dir=")
                || lower.starts_with("--work-tree=")
                || lower.starts_with("--exec-path=")
            {
                return false;
            }
        }
        arg_start = 2;
    } else if verb == "find" {
        for tok in &tokens[1..] {
            let lower = tok.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "-exec"
                    | "-execdir"
                    | "-ok"
                    | "-okdir"
                    | "-delete"
                    | "-fprint"
                    | "-fprintf"
                    | "-fls"
            ) {
                return false;
            }
        }
    } else if !SAFE_ISOLATED_ACP_SHELL_VERBS.contains(&verb.as_str()) {
        return false;
    }

    let shell_args = serde_json::json!({ "command": command });
    if screen_containment("shell", &shell_args).is_err() {
        return false;
    }

    let mut analysis_roots = Vec::with_capacity(isolated_roots.len() + 1);
    if effective_cwd != isolated_roots[0] {
        analysis_roots.push(effective_cwd.clone());
    }
    analysis_roots.extend_from_slice(isolated_roots);

    let analysis = analyze_shell_command(command, &analysis_roots);
    if analysis.catastrophic_hit.is_some() || analysis.is_destructive {
        return false;
    }
    if analysis
        .named_paths
        .iter()
        .any(|p| !is_inside_roots(p, isolated_roots))
    {
        return false;
    }

    let mut shell_policy = mode_permission_policy(IsolationLevel::OverlayCow, project_policy);
    shell_policy.mode = PermissionMode::Auto;
    shell_policy.shell = CategoryAction::Ask;
    let shell_gate = GateContext::new(analysis_roots.clone(), shell_policy);
    if !matches!(
        evaluate_tool_call(&shell_gate, "shell", &shell_args, None),
        GateVerdict::Allow
    ) {
        return false;
    }

    let read_gate = GateContext::new(
        isolated_roots.to_vec(),
        mode_permission_policy(IsolationLevel::SharedReadOnly, project_policy),
    );
    for tok in &tokens[arg_start..] {
        let candidate = if let Some((_, rhs)) = tok.split_once('=') {
            if tok.starts_with('-') {
                rhs
            } else {
                tok.as_str()
            }
        } else if tok.starts_with('-') {
            continue;
        } else {
            tok.as_str()
        };
        if candidate.is_empty() {
            continue;
        }
        let resolved = resolve_against_root(&effective_cwd, Path::new(candidate));
        if !is_inside_roots(&resolved, isolated_roots) {
            return false;
        }
        let read_args = serde_json::json!({ "path": resolved.to_string_lossy() });
        if !matches!(
            evaluate_tool_call(&read_gate, "read_file", &read_args, None),
            GateVerdict::Allow
        ) {
            return false;
        }
    }

    true
}

fn evaluate_isolated_acp_request(
    request: &AcpPermissionRequest,
    isolated_roots: &[PathBuf],
    project_policy: &PermissionPolicy,
    isolation: IsolationLevel,
) -> bool {
    if isolated_roots.is_empty() {
        return false;
    }

    if is_shell_acp_request(request) {
        if isolation == IsolationLevel::SharedReadOnly {
            return false;
        }
        return is_safe_isolated_acp_shell_command(request, isolated_roots, project_policy);
    }

    let kind = request
        .kind
        .as_deref()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let title = request.title.trim().to_ascii_lowercase();

    if kind == "mcp" || is_mcp_tool_name(&kind) || is_mcp_tool_name(&title) {
        return false;
    }

    let effective_policy = mode_permission_policy(isolation, project_policy);
    let gate_ctx = GateContext::new(isolated_roots.to_vec(), effective_policy);

    if matches!(
        kind.as_str(),
        "fetch" | "web" | "web_fetch" | "web_search" | "browser"
    ) || matches!(
        title.as_str(),
        "web_fetch" | "web_search" | "read_url_content" | "search_web"
    ) {
        let tool_name = if kind == "web_search" || title == "web_search" || title == "search_web" {
            "web_search"
        } else {
            "web_fetch"
        };
        let args = request
            .raw_input
            .clone()
            .filter(Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        if screen_containment(tool_name, &args).is_err() {
            return false;
        }
        return matches!(
            evaluate_tool_call(&gate_ctx, tool_name, &args, None),
            GateVerdict::Allow
        );
    }

    if matches!(kind.as_str(), "delete" | "remove" | "rm")
        || matches!(
            title.as_str(),
            "delete_file" | "remove_file" | "delete" | "remove"
        )
    {
        if isolation == IsolationLevel::SharedReadOnly
            || project_policy.mode == PermissionMode::ReadOnly
            || project_policy.project_write == CategoryAction::Deny
        {
            return false;
        }
        let paths = collect_acp_paths(request);
        if paths.is_empty() {
            return false;
        }
        return paths.iter().all(|p| {
            check_acp_path_allowed(p, &["write_file", "edit"], isolated_roots, &gate_ctx, true)
        });
    }

    if matches!(
        kind.as_str(),
        "edit" | "write" | "create" | "patch" | "modify" | "move" | "rename"
    ) || matches!(
        title.as_str(),
        "write_file"
            | "edit"
            | "write_to_file"
            | "replace_file_content"
            | "multi_replace_file_content"
    ) {
        if isolation == IsolationLevel::SharedReadOnly
            || project_policy.mode == PermissionMode::ReadOnly
            || project_policy.project_write == CategoryAction::Deny
        {
            return false;
        }
        let paths = collect_acp_paths(request);
        if paths.is_empty() {
            return false;
        }
        return paths.iter().all(|p| {
            check_acp_path_allowed(p, &["write_file", "edit"], isolated_roots, &gate_ctx, false)
        });
    }

    if matches!(
        kind.as_str(),
        "read" | "search" | "list" | "view" | "grep" | "glob" | "inspect"
    ) || matches!(
        title.as_str(),
        "read_file" | "grep" | "glob" | "view_file" | "list_dir" | "find_by_name" | "grep_search"
    ) {
        let paths = collect_acp_paths(request);
        let requires_explicit_path = matches!(kind.as_str(), "read" | "view")
            || matches!(title.as_str(), "read_file" | "view_file");
        if paths.is_empty() {
            if requires_explicit_path {
                return false;
            }
            let root_args = serde_json::json!({ "path": isolated_roots[0].to_string_lossy() });
            return matches!(
                evaluate_tool_call(&gate_ctx, "glob", &root_args, None),
                GateVerdict::Allow
            );
        }
        return paths
            .iter()
            .all(|p| check_acp_path_allowed(p, &["read_file"], isolated_roots, &gate_ctx, false));
    }

    kind == "think" && collect_acp_paths(request).is_empty() && request.raw_input.is_none()
}

fn clean_file_basename(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches("File ")
        .trim_start_matches("file://");
    let normalized = trimmed.replace('\\', "/");
    normalized
        .rsplit('/')
        .find(|seg| !seg.is_empty())
        .unwrap_or(trimmed)
        .to_string()
}

pub(crate) fn format_acp_activity(
    title: &str,
    kind: Option<&str>,
    raw_input: Option<&Value>,
) -> String {
    if let Some(summary) = raw_input
        .and_then(|v| v.get("toolSummary"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return summary.to_string();
    }
    let path_arg = raw_input.and_then(|v| {
        v.get("Path")
            .or_else(|| v.get("path"))
            .and_then(Value::as_str)
    });
    match kind.map(|k| k.trim().to_ascii_lowercase()).as_deref() {
        Some("read") => match path_arg {
            Some(p) => format!("Reading {}", clean_file_basename(p)),
            None => "Reading files".to_string(),
        },
        Some("edit") => match path_arg {
            Some(p) => format!("Editing {}", clean_file_basename(p)),
            None => "Editing files".to_string(),
        },
        Some("search") => "Searching codebase".to_string(),
        Some("execute" | "shell" | "terminal") => "Inspecting workspace".to_string(),
        _ => {
            if let Some(p) = path_arg {
                format!("Inspecting {}", clean_file_basename(p))
            } else {
                let clean = title.trim();
                if clean.is_empty() || clean.starts_with("File ") {
                    "Working on files".to_string()
                } else {
                    truncate_chars(clean, 48)
                }
            }
        }
    }
}

pub(crate) fn post_tool_status_phrase(name: &str) -> String {
    match name {
        "read_file" | "glob" | "grep" => "Analyzing codebase…".to_string(),
        "edit" | "write_file" => "Refining changes…".to_string(),
        "web_search" | "web_fetch" => "Reviewing findings…".to_string(),
        "send_session_message" => "Coordinating with swarm…".to_string(),
        _ => "Thinking…".to_string(),
    }
}

pub(crate) fn format_tool_activity(name: &str, arguments_json: &str) -> String {
    let parsed = serde_json::from_str::<Value>(arguments_json).ok();
    let path = parsed
        .as_ref()
        .and_then(|v| v.get("path").and_then(Value::as_str))
        .map(clean_file_basename);
    let pattern = parsed
        .as_ref()
        .and_then(|v| v.get("pattern").and_then(Value::as_str));
    let target = parsed
        .as_ref()
        .and_then(|v| v.get("target").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match name {
        "read_file" => match path {
            Some(p) => format!("Reading {p}"),
            None => "Reading file".to_string(),
        },
        "edit" => match path {
            Some(p) => format!("Editing {p}"),
            None => "Editing file".to_string(),
        },
        "write_file" => match path {
            Some(p) => format!("Writing {p}"),
            None => "Writing file".to_string(),
        },
        "glob" => match pattern {
            Some(pat) => format!("Scanning {pat}"),
            None => "Scanning workspace".to_string(),
        },
        "grep" => match pattern {
            Some(pat) => format!("Searching \"{}\"", truncate_chars(pat, 24)),
            None => "Searching codebase".to_string(),
        },
        "web_search" => "Searching web".to_string(),
        "web_fetch" => "Reading web page".to_string(),
        "send_session_message" => match target {
            Some(t) => format!(
                "Messaging {}",
                if t.starts_with('@') {
                    t.to_string()
                } else {
                    format!("@{t}")
                }
            ),
            None => "Sharing handoff".to_string(),
        },
        _ => "Working…".to_string(),
    }
}

pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

pub(crate) fn extract_last_assistant_text(archive: &ConversationArchive) -> String {
    for msg in archive.messages.iter().rev() {
        if msg.role == MessageRole::Assistant {
            let text: String = msg
                .parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text { text } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            if !text.trim().is_empty() {
                return text.trim().to_string();
            }
        }
    }
    String::new()
}

pub(crate) fn extract_outermost_json_object(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if let Some(fenced) = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(str::trim)
        .and_then(|s| s.strip_suffix("```"))
        .map(str::trim)
    {
        if fenced.starts_with('{') && fenced.ends_with('}') {
            return Some(fenced);
        }
    }
    let start = raw.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (offset, ch) in raw[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&raw[start..=start + offset]);
                }
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn resolve_safe_relative_path(
    primary_root: &Path,
    rel_path: &str,
    workspace_roots: &[PathBuf],
) -> Result<PathBuf, String> {
    let trimmed = rel_path.trim();
    if trimmed.is_empty() {
        return Err("Graft file path cannot be empty.".to_string());
    }
    let candidate = Path::new(trimmed);
    if candidate.is_absolute() {
        return Err(format!("Graft rejected absolute path '{trimmed}'."));
    }
    for comp in candidate.components() {
        if matches!(comp, std::path::Component::ParentDir) {
            return Err(format!("Graft rejected path traversal '{trimmed}'."));
        }
    }
    let resolved = resolve_against_root(primary_root, candidate);
    if !is_inside_roots(&resolved, workspace_roots) {
        return Err(format!(
            "Graft path '{trimmed}' escapes allowed workspace roots."
        ));
    }
    Ok(resolved)
}

pub(crate) fn ensure_overlay_contained(
    overlay: &WorkspaceOverlay,
    workspace_roots: &[PathBuf],
) -> Result<(), String> {
    if workspace_roots.is_empty() {
        return Err("Cannot apply edits: project has no workspace roots.".to_string());
    }
    for path in overlay.touched_paths() {
        if !is_inside_roots(&path, workspace_roots) {
            return Err(format!(
                "Refusing to apply path '{}' outside workspace roots.",
                path.display()
            ));
        }
    }
    Ok(())
}

pub(crate) fn format_rel_display(path: &Path, display_root: Option<&Path>) -> String {
    if let Some(root) = display_root {
        if let Ok(rel) = path.strip_prefix(root) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    path.to_string_lossy().replace('\\', "/")
}

pub(crate) fn append_mode_session_message(
    state: &AppState,
    session_id: &str,
    role: MessageRole,
    text: &str,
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
        .append_session_message(session_id, role_str, &json, trimmed, now_ms);
}
