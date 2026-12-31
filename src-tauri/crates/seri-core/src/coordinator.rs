use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_providers::ToolDefinition;
use seri_storage::models::{
    MailboxContextRef, MailboxMessageKind, SessionMailRecord, SessionWorkspaceMode,
};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore};

use crate::error::CoreError;

pub const DEFAULT_MAX_CONCURRENT_AGENT_TURNS: usize = 4;
pub const MAX_AGENT_HOPS: u32 = 4;
pub const MAX_SPAWNS_PER_TURN: u32 = 3;
pub const MAX_ACTIVE_AGENT_SESSIONS: usize = 12;
pub const MAX_INTEGRATION_THREADS_PER_PARENT: usize = 8;

pub const SPAWN_AGENT_SESSION_TOOL_NAME: &str = "spawn_agent_session";
pub const SEND_SESSION_MESSAGE_TOOL_NAME: &str = "send_session_message";
pub const LIST_PROJECT_SESSIONS_TOOL_NAME: &str = "list_project_sessions";
pub const READ_SESSION_SUMMARY_TOOL_NAME: &str = "read_session_summary";
pub const LIST_CONNECTED_INTEGRATIONS_TOOL_NAME: &str = "list_connected_integrations";
pub const ATTACH_INTEGRATION_THREAD_TOOL_NAME: &str = "attach_integration_thread";

pub const COORDINATOR_TOOL_NAMES: &[&str] = &[
    SPAWN_AGENT_SESSION_TOOL_NAME,
    SEND_SESSION_MESSAGE_TOOL_NAME,
    LIST_PROJECT_SESSIONS_TOOL_NAME,
    READ_SESSION_SUMMARY_TOOL_NAME,
    LIST_CONNECTED_INTEGRATIONS_TOOL_NAME,
    ATTACH_INTEGRATION_THREAD_TOOL_NAME,
];

pub fn is_coordinator_tool(name: &str) -> bool {
    COORDINATOR_TOOL_NAMES.contains(&name)
}

pub fn is_coordinator_read_only_tool(name: &str) -> bool {
    matches!(
        name,
        LIST_PROJECT_SESSIONS_TOOL_NAME
            | READ_SESSION_SUMMARY_TOOL_NAME
            | LIST_CONNECTED_INTEGRATIONS_TOOL_NAME
    )
}

#[derive(Debug, Clone)]
pub struct SessionCoordinator {
    turn_semaphore: Arc<Semaphore>,
    max_concurrent_turns: usize,
    wakeups: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
}

impl Default for SessionCoordinator {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_CONCURRENT_AGENT_TURNS)
    }
}

impl SessionCoordinator {
    pub fn new(max_concurrent_turns: usize) -> Self {
        let cap = max_concurrent_turns.clamp(1, 32);
        Self {
            turn_semaphore: Arc::new(Semaphore::new(cap)),
            max_concurrent_turns: cap,
            wakeups: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub const fn max_concurrent_turns(&self) -> usize {
        self.max_concurrent_turns
    }

    pub fn available_turn_permits(&self) -> usize {
        self.turn_semaphore.available_permits()
    }

    pub async fn acquire_turn_permit(&self) -> Result<OwnedSemaphorePermit, CoreError> {
        Arc::clone(&self.turn_semaphore)
            .acquire_owned()
            .await
            .map_err(|_| {
                CoreError::InvalidState("session coordinator semaphore closed".to_string())
            })
    }

    pub fn wakeup_handle(&self, session_id: &str) -> Arc<Notify> {
        let mut guard = self
            .wakeups
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            guard
                .entry(session_id.trim().to_string())
                .or_insert_with(|| Arc::new(Notify::new())),
        )
    }

    pub fn notify_session(&self, session_id: &str) {
        let handle = {
            let guard = self
                .wakeups
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.get(session_id.trim()).cloned()
        };
        if let Some(notify) = handle {
            notify.notify_one();
        }
    }

    pub fn clear_wakeup_if_unused(&self, session_id: &str) {
        if let Ok(mut guard) = self.wakeups.lock() {
            let remove = guard
                .get(session_id.trim())
                .is_some_and(|n| Arc::strong_count(n) <= 1);
            if remove {
                guard.remove(session_id.trim());
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HopCheckDecision {
    pub next_hop_depth: u32,
    pub allow_auto_wake: bool,
    pub pause_notice: Option<String>,
}

pub fn evaluate_hop_guardrail(current_hop_depth: u32, requested_wake: bool) -> HopCheckDecision {
    let next_hop = current_hop_depth.saturating_add(1);
    if next_hop > MAX_AGENT_HOPS {
        return HopCheckDecision {
            next_hop_depth: next_hop,
            allow_auto_wake: false,
            pause_notice: Some(format!(
                "Agent handoff paused after {MAX_AGENT_HOPS} automatic hops — message queued unread for human review."
            )),
        };
    }
    HopCheckDecision {
        next_hop_depth: next_hop,
        allow_auto_wake: requested_wake,
        pause_notice: None,
    }
}

pub fn format_incoming_mailbox_block(messages: &[SessionMailRecord]) -> String {
    if messages.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for mail in messages {
        let sender = mail
            .from_agent_name
            .as_deref()
            .map(|n| format!("@{n}"))
            .or_else(|| mail.from_session_id.as_deref().map(ToOwned::to_owned))
            .unwrap_or_else(|| "user".to_string());
        out.push_str(&format!(
            "<session_mail from=\"{sender}\" kind=\"{}\" hop=\"{}\">\n",
            mail.kind.as_str(),
            mail.hop_depth
        ));
        out.push_str(mail.body.trim());
        out.push('\n');
        if !mail.context_refs.is_empty() {
            out.push_str("context_refs:\n");
            for cref in &mail.context_refs {
                if cref.label.is_empty() {
                    out.push_str(&format!("- [{}] {}\n", cref.kind, cref.target));
                } else {
                    out.push_str(&format!(
                        "- [{}] {}: {}\n",
                        cref.kind, cref.label, cref.target
                    ));
                }
            }
        }
        out.push_str("</session_mail>\n\n");
    }
    out.trim_end().to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpawnAgentSessionArgs {
    pub agent_name: String,
    pub system_prompt: String,
    pub title: Option<String>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub credential_kind: Option<String>,
    pub credential_id: Option<String>,
    pub reasoning_effort: Option<String>,
    pub workspace_mode: SessionWorkspaceMode,
    pub initial_task: Option<String>,
    pub wake: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendSessionMessageArgs {
    pub target: String,
    pub body: String,
    pub kind: MailboxMessageKind,
    pub wake: bool,
    pub context_refs: Vec<MailboxContextRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadSessionSummaryArgs {
    pub target: String,
    pub recent_messages_limit: Option<u32>,
}

pub fn parse_spawn_agent_session_args(args: &Value) -> Result<SpawnAgentSessionArgs, String> {
    let agent_name = args
        .get("agent_name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "spawn_agent_session requires a non-empty 'agent_name'".to_string())?
        .to_string();
    let system_prompt = args
        .get("system_prompt")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "spawn_agent_session requires a non-empty 'system_prompt'".to_string())?
        .to_string();

    let workspace_mode = match args
        .get("workspace_mode")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None | Some("inherit") => SessionWorkspaceMode::Inherit,
        Some("worktree") => SessionWorkspaceMode::Worktree,
        Some(other) => {
            return Err(format!(
                "invalid workspace_mode '{other}': expected 'inherit' or 'worktree'"
            ))
        }
    };

    let opt_str = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    };

    Ok(SpawnAgentSessionArgs {
        agent_name,
        system_prompt,
        title: opt_str("title"),
        provider_id: opt_str("provider_id"),
        model_id: opt_str("model_id"),
        credential_kind: opt_str("credential_kind"),
        credential_id: opt_str("credential_id"),
        reasoning_effort: opt_str("reasoning_effort"),
        workspace_mode,
        initial_task: opt_str("initial_task"),
        wake: args.get("wake").and_then(Value::as_bool).unwrap_or(true),
    })
}

pub fn parse_send_session_message_args(args: &Value) -> Result<SendSessionMessageArgs, String> {
    let target = args
        .get("target")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "send_session_message requires a non-empty 'target' (session_id or @agent_name)"
                .to_string()
        })?
        .to_string();
    let body = args
        .get("body")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "send_session_message requires a non-empty 'body'".to_string())?
        .to_string();

    let kind = match args
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        None | Some("task") => MailboxMessageKind::Task,
        Some("reply") => MailboxMessageKind::Reply,
        Some("note") => MailboxMessageKind::Note,
        Some("handoff") => MailboxMessageKind::Handoff,
        Some(other) => {
            return Err(format!(
                "invalid mailbox message kind '{other}': expected 'task', 'reply', 'note', or 'handoff'"
            ))
        }
    };

    let mut context_refs = Vec::new();
    if let Some(arr) = args.get("context_refs").and_then(Value::as_array) {
        for item in arr {
            let target_ref = item
                .get("target")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if target_ref.is_empty() {
                continue;
            }
            let kind_ref = item
                .get("kind")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("file");
            let label_ref = item
                .get("label")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            context_refs.push(MailboxContextRef {
                kind: kind_ref.to_string(),
                label: label_ref.to_string(),
                target: target_ref.to_string(),
            });
        }
    }

    Ok(SendSessionMessageArgs {
        target,
        body,
        kind,
        wake: args.get("wake").and_then(Value::as_bool).unwrap_or(true),
        context_refs,
    })
}

pub fn parse_read_session_summary_args(args: &Value) -> Result<ReadSessionSummaryArgs, String> {
    let target = args
        .get("target")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "read_session_summary requires a non-empty 'target' (session_id or @agent_name)"
                .to_string()
        })?
        .to_string();
    let recent_messages_limit = args
        .get("recent_messages_limit")
        .and_then(Value::as_u64)
        .map(|n| (n.clamp(1, 20)) as u32);
    Ok(ReadSessionSummaryArgs {
        target,
        recent_messages_limit,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachIntegrationThreadArgs {
    pub connector_id: String,
    pub account_id: Option<String>,
    pub scope_label: Option<String>,
    pub scoped_tools_only: Option<bool>,
    pub read_only: Option<bool>,
    pub watch_interval_mins: Option<u32>,
    pub external_chat_id: Option<String>,
    pub initial_task: Option<String>,
}

pub fn parse_attach_integration_thread_args(
    args: &Value,
) -> Result<AttachIntegrationThreadArgs, String> {
    let connector_id = args
        .get("connector_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "attach_integration_thread requires a non-empty 'connector_id'".to_string())?
        .to_string();
    let opt_str = |key: &str| -> Option<String> {
        args.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    };
    let watch_interval_mins = match args.get("watch_interval_mins") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let mins = v
                .as_u64()
                .ok_or_else(|| "watch_interval_mins must be a positive integer".to_string())?;
            if !matches!(mins, 15 | 30 | 60 | 240) {
                return Err(
                    "watch_interval_mins must be one of 15, 30, 60, or 240 minutes".to_string(),
                );
            }
            Some(mins as u32)
        }
    };
    Ok(AttachIntegrationThreadArgs {
        connector_id,
        account_id: opt_str("account_id"),
        scope_label: opt_str("scope_label"),
        scoped_tools_only: args.get("scoped_tools_only").and_then(Value::as_bool),
        read_only: args.get("read_only").and_then(Value::as_bool),
        watch_interval_mins,
        external_chat_id: opt_str("external_chat_id"),
        initial_task: opt_str("initial_task"),
    })
}

pub fn coordinator_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: SPAWN_AGENT_SESSION_TOOL_NAME.to_string(),
            description: "Create a persistent isolated agent session in the current project with its own system prompt, optional model/account route, and optional initial task.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "agent_name": {
                        "type": "string",
                        "description": "Unique lowercase handle for the session within this project (e.g. 'researcher', 'reviewer', 'backend')."
                    },
                    "system_prompt": {
                        "type": "string",
                        "description": "Persistent role instructions for this agent session."
                    },
                    "title": {
                        "type": "string",
                        "description": "Optional human-readable title shown in the sidebar."
                    },
                    "provider_id": {
                        "type": "string",
                        "description": "Optional provider ID override (defaults to current session route)."
                    },
                    "model_id": {
                        "type": "string",
                        "description": "Optional model ID override (defaults to current session route)."
                    },
                    "credential_kind": {
                        "type": "string",
                        "enum": ["apiKey", "subscription", "local"],
                        "description": "Optional credential kind override."
                    },
                    "credential_id": {
                        "type": "string",
                        "description": "Optional specific connected account ID."
                    },
                    "reasoning_effort": {
                        "type": "string",
                        "enum": ["off", "low", "medium", "high", "max"]
                    },
                    "workspace_mode": {
                        "type": "string",
                        "enum": ["inherit", "worktree"],
                        "description": "Use 'inherit' to share project roots or 'worktree' for isolated git branch editing."
                    },
                    "initial_task": {
                        "type": "string",
                        "description": "Optional initial task message delivered to the new session's mailbox."
                    },
                    "wake": {
                        "type": "boolean",
                        "description": "Whether to wake the new session immediately when initial_task is provided (default true)."
                    }
                },
                "required": ["agent_name", "system_prompt"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: SEND_SESSION_MESSAGE_TOOL_NAME.to_string(),
            description: "Send a bounded message and optional context references to another persistent session's mailbox in the same project, optionally waking it up asynchronously.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string",
                        "description": "Target session_id or @agent_name within the current project."
                    },
                    "body": {
                        "type": "string",
                        "description": "Concise task, reply, note, or handoff (max 8,000 chars)."
                    },
                    "kind": {
                        "type": "string",
                        "enum": ["task", "reply", "note", "handoff"],
                        "description": "Message intent (default 'task')."
                    },
                    "wake": {
                        "type": "boolean",
                        "description": "Whether to wake the target session immediately (default true, paused automatically after 4 agent hops)."
                    },
                    "context_refs": {
                        "type": "array",
                        "description": "Optional compact pointers (file paths, symbols, artifacts) instead of pasting full transcripts.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "kind": { "type": "string" },
                                "label": { "type": "string" },
                                "target": { "type": "string" }
                            },
                            "required": ["target"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["target", "body"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: LIST_PROJECT_SESSIONS_TOOL_NAME.to_string(),
            description: "List persistent sessions in the current project with their @agent_name, model, live state, unread mailbox count, and worktree branch.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: READ_SESSION_SUMMARY_TOOL_NAME.to_string(),
            description: "Read the status, latest final assistant reply, compact recap, and optional recent verbatim messages of another session or attached integration sub-thread in the same project.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "target": {
                        "type": "string",
                        "description": "Target session_id or @agent_name within the current project."
                    },
                    "recent_messages_limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20,
                        "description": "Optional number of recent user/assistant messages to include verbatim (useful for inspecting attached Telegram/Slack/WhatsApp/MCP sub-threads)."
                    }
                },
                "required": ["target"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: LIST_CONNECTED_INTEGRATIONS_TOOL_NAME.to_string(),
            description: "Inspect already-connected integrations (Upstash, Linear, Sentry, GitHub, Slack, Telegram, etc.), approved Custom MCP servers, paired bridge targets, and child integration sub-threads already attached to this conversation. Always call this before proposing attach_integration_thread.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: ATTACH_INTEGRATION_THREAD_TOOL_NAME.to_string(),
            description: "Propose attaching a focused child integration sub-chat to the current parent conversation for an ALREADY CONNECTED integration or approved Custom MCP server. ONLY call this when the user explicitly asks to create or attach a child integration chat — never proactively on casual mentions, and never fall back to spawn_agent_session for an integration. Always call list_connected_integrations first. Opens an inline editable confirmation card in the desktop chat.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "connector_id": {
                        "type": "string",
                        "description": "Built-in connector ID (e.g. 'upstash', 'linear', 'telegram') or Custom MCP ID ('mcp:<server_name>') from list_connected_integrations."
                    },
                    "account_id": {
                        "type": "string",
                        "description": "Connected account ID (required when multiple enabled accounts exist for this connector)."
                    },
                    "scope_label": {
                        "type": "string",
                        "description": "Short human-readable label for the child sub-chat (e.g. 'Upstash · Prod Redis', 'Sprint 14')."
                    },
                    "scoped_tools_only": {
                        "type": "boolean",
                        "description": "Restrict the child sub-chat to this integration's tools only (default true for MCP/tool integrations; ignored for bridges)."
                    },
                    "read_only": {
                        "type": "boolean",
                        "description": "Restrict the child sub-chat to read-only tools (default true for agent proposals unless the user explicitly requested write access; ignored for bridges)."
                    },
                    "watch_interval_mins": {
                        "type": "integer",
                        "enum": [15, 30, 60, 240],
                        "description": "Optional periodic background Watch cadence in minutes (omit unless the user explicitly asked to monitor periodically)."
                    },
                    "external_chat_id": {
                        "type": "string",
                        "description": "Bridge-only: paired Owner DM or allowlisted channel ID from list_connected_integrations."
                    },
                    "initial_task": {
                        "type": "string",
                        "description": "Optional first lookup/task to run in the child sub-chat immediately after the user approves attachment."
                    }
                },
                "required": ["connector_id"],
                "additionalProperties": false
            }),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use seri_storage::models::MailboxMessageStatus;

    #[tokio::test]
    async fn coordinator_bounds_concurrency_and_wakes_reactively_without_polling() {
        let coord = SessionCoordinator::new(2);
        let p1 = coord.acquire_turn_permit().await.unwrap();
        let p2 = coord.acquire_turn_permit().await.unwrap();
        assert_eq!(coord.available_turn_permits(), 0);
        drop(p1);
        assert_eq!(coord.available_turn_permits(), 1);
        drop(p2);
        assert_eq!(coord.available_turn_permits(), 2);

        let notify = coord.wakeup_handle("sess-1");
        let waiter = tokio::spawn(async move {
            notify.notified().await;
            "woke"
        });
        tokio::task::yield_now().await;
        coord.notify_session("sess-1");
        assert_eq!(waiter.await.unwrap(), "woke");
        coord.clear_wakeup_if_unused("sess-1");
    }

    #[test]
    fn hop_guardrail_pauses_auto_wake_after_max_hops() {
        let h1 = evaluate_hop_guardrail(0, true);
        assert_eq!(h1.next_hop_depth, 1);
        assert!(h1.allow_auto_wake);
        assert!(h1.pause_notice.is_none());

        let h4 = evaluate_hop_guardrail(3, true);
        assert_eq!(h4.next_hop_depth, 4);
        assert!(h4.allow_auto_wake);

        let h5 = evaluate_hop_guardrail(4, true);
        assert_eq!(h5.next_hop_depth, 5);
        assert!(!h5.allow_auto_wake);
        assert!(h5.pause_notice.is_some());
    }

    #[test]
    fn formats_mailbox_block_and_parses_tool_arguments() {
        let rendered = format_incoming_mailbox_block(&[SessionMailRecord {
            id: "m1".to_string(),
            project_id: "proj".to_string(),
            from_session_id: Some("s-lead".to_string()),
            from_agent_name: Some("lead".to_string()),
            from_session_title: Some("Lead".to_string()),
            to_session_id: "s-rev".to_string(),
            to_agent_name: Some("reviewer".to_string()),
            to_session_title: Some("Reviewer".to_string()),
            kind: MailboxMessageKind::Task,
            hop_depth: 1,
            correlation_id: Some("c1".to_string()),
            body: "Audit the auth token refresh path.".to_string(),
            context_refs: vec![MailboxContextRef {
                kind: "file".to_string(),
                label: "oauth".to_string(),
                target: "src/oauth.rs:10-45".to_string(),
            }],
            is_tainted: false,
            status: MailboxMessageStatus::Delivered,
            created_at_ms: 100,
            delivered_at_ms: Some(101),
            processed_at_ms: None,
        }]);
        assert!(rendered.contains("<session_mail from=\"@lead\" kind=\"task\" hop=\"1\">"));
        assert!(rendered.contains("- [file] oauth: src/oauth.rs:10-45"));

        let spawn = parse_spawn_agent_session_args(&json!({
            "agent_name": "reviewer",
            "system_prompt": "Audit diffs skeptically.",
            "workspace_mode": "inherit",
            "initial_task": "Check PR"
        }))
        .unwrap();
        assert_eq!(spawn.agent_name, "reviewer");
        assert!(spawn.wake);

        let send = parse_send_session_message_args(&json!({
            "target": "@reviewer",
            "body": "Please verify edge cases.",
            "kind": "handoff",
            "context_refs": [{"target": "src/main.rs"}]
        }))
        .unwrap();
        assert_eq!(send.kind, MailboxMessageKind::Handoff);
        assert_eq!(send.context_refs.len(), 1);
    }
}
