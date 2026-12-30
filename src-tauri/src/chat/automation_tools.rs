use std::sync::Arc;

use serde_json::{json, Value};
use seri_core::{
    CoreError, DenialKind, InterruptGate, InterruptRequest, InterruptResponse,
    PermissionDecisionKind, ToolCallContext, ToolExecutionOutcome, TurnEvent,
};
use seri_providers::ToolDefinition;
use seri_storage::models::{
    AutomationCapabilityGrant, AutomationDeliveryTarget, CreateScheduleInput, ScheduleCadenceKind,
    ScheduleMisfirePolicy, ScheduleTargetKind, UpdateScheduleInput,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::automation::{
    create_schedule_impl, delete_schedule_impl, list_schedules_impl, run_schedule_preview_impl,
    update_schedule_impl,
};
use crate::automation_catalog::list_automation_capabilities_impl;
use crate::state::AppState;

pub(super) const LIST_AUTOMATION_CAPABILITIES_TOOL_NAME: &str = "list_automation_capabilities";
pub(super) const LIST_AUTOMATIONS_TOOL_NAME: &str = "list_automations";
pub(super) const CREATE_AUTOMATION_TOOL_NAME: &str = "create_automation";
pub(super) const UPDATE_AUTOMATION_TOOL_NAME: &str = "update_automation";
pub(super) const DELETE_AUTOMATION_TOOL_NAME: &str = "delete_automation";
pub(super) const PREVIEW_AUTOMATION_TOOL_NAME: &str = "preview_automation";

pub(super) fn is_automation_chat_tool(name: &str) -> bool {
    matches!(
        name,
        LIST_AUTOMATION_CAPABILITIES_TOOL_NAME
            | LIST_AUTOMATIONS_TOOL_NAME
            | CREATE_AUTOMATION_TOOL_NAME
            | UPDATE_AUTOMATION_TOOL_NAME
            | DELETE_AUTOMATION_TOOL_NAME
            | PREVIEW_AUTOMATION_TOOL_NAME
    )
}

pub(super) fn is_automation_chat_read_only_tool(name: &str) -> bool {
    matches!(
        name,
        LIST_AUTOMATION_CAPABILITIES_TOOL_NAME
            | LIST_AUTOMATIONS_TOOL_NAME
            | PREVIEW_AUTOMATION_TOOL_NAME
    )
}

pub(super) fn automation_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: LIST_AUTOMATION_CAPABILITIES_TOOL_NAME.to_string(),
            description: "Inspect connected integrations (GitHub, Linear, Slack, Telegram, WhatsApp, Discord, Google Workspace, etc.), paired delivery channels, and approved Custom MCP servers available for automations. Always call this before creating an automation that mentions an integration or chat delivery.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "project_id": {
                        "type": "string",
                        "description": "Optional project ID (defaults to current project)."
                    }
                }
            }),
        },
        ToolDefinition {
            name: LIST_AUTOMATIONS_TOOL_NAME.to_string(),
            description: "List scheduled automations with their status, cadence, next run, and pause reason.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "project_id": {
                        "type": "string",
                        "description": "Optional project ID filter. Omit to list automations across all projects."
                    }
                }
            }),
        },
        ToolDefinition {
            name: CREATE_AUTOMATION_TOOL_NAME.to_string(),
            description: "Propose and create a recurring or one-time Seri automation (requires explicit user confirmation via interactive approval card). Supports web search, connected integrations, Custom MCP servers, and deterministic post-run delivery to Seri Inbox, Telegram, WhatsApp, Slack, or Discord.".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["name", "prompt", "cadence_kind", "cadence_value"],
                "properties": {
                    "project_id": {
                        "type": "string",
                        "description": "Workspace project ID or 'general' (defaults to 'general' for personal/web tasks or current project for repo tasks)."
                    },
                    "name": {
                        "type": "string",
                        "description": "Short human-friendly title (e.g. 'Morning AI News Briefing')."
                    },
                    "prompt": {
                        "type": "string",
                        "description": "Clear instructions Seri will execute on every run."
                    },
                    "cadence_kind": {
                        "type": "string",
                        "enum": ["cron", "interval", "once"],
                        "description": "Schedule cadence kind."
                    },
                    "cadence_value": {
                        "type": "string",
                        "description": "5-field cron (e.g. '0 9 * * 1-5'), interval seconds (e.g. '3600'), or ISO-8601 timestamp for 'once'."
                    },
                    "timezone": {
                        "type": "string",
                        "description": "Timezone ('local', 'UTC', or offset like '-03:00'). Defaults to 'local'."
                    },
                    "allow_web_tools": {
                        "type": "boolean",
                        "description": "Enable web search and web page reading."
                    },
                    "notify_only_on_actionable": {
                        "type": "boolean",
                        "description": "When true, stays quiet unless something genuinely needs attention."
                    },
                    "capability_grants": {
                        "type": "array",
                        "description": "Optional scoped read-only integration accounts or Custom MCP servers from list_automation_capabilities.",
                        "items": { "type": "object" }
                    },
                    "delivery_targets": {
                        "type": "array",
                        "description": "Optional delivery targets (SeriInbox and/or ConnectorChannel from list_automation_capabilities).",
                        "items": { "type": "object" }
                    },
                    "misfire_policy": {
                        "type": "string",
                        "enum": ["catch-up-once", "skip-missed"]
                    }
                }
            }),
        },
        ToolDefinition {
            name: UPDATE_AUTOMATION_TOOL_NAME.to_string(),
            description: "Update, pause, or resume an existing automation (requires user confirmation).".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "Automation ID from list_automations." },
                    "name": { "type": "string" },
                    "prompt": { "type": "string" },
                    "cadence_kind": { "type": "string", "enum": ["cron", "interval", "once"] },
                    "cadence_value": { "type": "string" },
                    "timezone": { "type": "string" },
                    "allow_web_tools": { "type": "boolean" },
                    "notify_only_on_actionable": { "type": "boolean" },
                    "capability_grants": { "type": "array", "items": { "type": "object" } },
                    "delivery_targets": { "type": "array", "items": { "type": "object" } },
                    "enabled": { "type": "boolean" }
                }
            }),
        },
        ToolDefinition {
            name: DELETE_AUTOMATION_TOOL_NAME.to_string(),
            description: "Delete an existing automation permanently (requires user confirmation).".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "Automation ID to delete." }
                }
            }),
        },
        ToolDefinition {
            name: PREVIEW_AUTOMATION_TOOL_NAME.to_string(),
            description: "Run an existing automation once in safe preview mode (executes real reads/searches and returns the output here WITHOUT sending messages to Telegram/Slack/WhatsApp/Discord).".to_string(),
            parameters: json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string", "description": "Automation ID to preview." }
                }
            }),
        },
    ]
}

async fn request_human_confirmation(
    interrupts: &InterruptGate,
    emit_event: &Arc<dyn Fn(TurnEvent) + Send + Sync>,
    ctx: &ToolCallContext,
    tool_name: &str,
    summary: String,
    detail: String,
    cancel: &CancellationToken,
) -> Result<(), ToolExecutionOutcome> {
    let interrupt_id = Uuid::new_v4().to_string();
    let request = InterruptRequest::PermissionApproval {
        interrupt_id: interrupt_id.clone(),
        call_id: ctx.tool_call_id.clone(),
        tool_name: tool_name.to_string(),
        category: "automation".to_string(),
        summary,
        detail,
        allow_project_grant: false,
        suggested_shell_prefix: None,
    };

    emit_event(TurnEvent::InterruptRequested {
        request: request.clone(),
    });

    let response = interrupts.request(&ctx.session_id, request, cancel).await;

    emit_event(TurnEvent::InterruptResolved {
        interrupt_id: interrupt_id.clone(),
    });

    match response {
        Ok(InterruptResponse::PermissionDecision { decision, note, .. }) => match decision {
            PermissionDecisionKind::AllowOnce
            | PermissionDecisionKind::AllowProject
            | PermissionDecisionKind::AllowPrefix => Ok(()),
            PermissionDecisionKind::Deny => {
                let reason = match note.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(n) => format!("User declined automation change: {n}"),
                    None => "User declined automation change.".to_string(),
                };
                Err(ToolExecutionOutcome::Denied {
                    kind: DenialKind::Declined,
                    reason,
                    is_destructive: false,
                    withhold_arguments: false,
                })
            }
        },
        Err(CoreError::Cancelled) => Err(ToolExecutionOutcome::Error {
            message: "Automation confirmation cancelled.".to_string(),
        }),
        Err(err) => Err(ToolExecutionOutcome::Error {
            message: format!("Automation confirmation failed: {err}"),
        }),
        Ok(_) => Err(ToolExecutionOutcome::Error {
            message: "Unexpected interrupt response for automation confirmation.".to_string(),
        }),
    }
}

fn parse_cadence_kind_arg(raw: &str) -> Result<ScheduleCadenceKind, String> {
    ScheduleCadenceKind::from_db_str(raw.trim().to_ascii_lowercase().as_str())
        .ok_or_else(|| format!("Invalid cadence_kind '{raw}'. Use 'cron', 'interval', or 'once'."))
}

fn parse_misfire_policy_arg(raw: &str) -> Result<ScheduleMisfirePolicy, String> {
    ScheduleMisfirePolicy::from_db_str(raw.trim().to_ascii_lowercase().as_str()).ok_or_else(|| {
        format!("Invalid misfire_policy '{raw}'. Use 'catch-up-once' or 'skip-missed'.")
    })
}

fn parse_grants_arg(
    value: Option<&Value>,
) -> Result<Option<Vec<AutomationCapabilityGrant>>, String> {
    let Some(val) = value else {
        return Ok(None);
    };
    let parsed: Vec<AutomationCapabilityGrant> = serde_json::from_value(val.clone())
        .map_err(|err| format!("Invalid capability_grants: {err}"))?;
    // Enforce read_only = true on chat-created automation grants (Tier 1 & Tier 2).
    let sanitized = parsed
        .into_iter()
        .map(|g| match g {
            AutomationCapabilityGrant::ConnectorAccount {
                account_id,
                connector_id,
                ..
            } => AutomationCapabilityGrant::ConnectorAccount {
                account_id,
                connector_id,
                read_only: true,
            },
            AutomationCapabilityGrant::McpServer { server_name, .. } => {
                AutomationCapabilityGrant::McpServer {
                    server_name,
                    read_only: true,
                }
            }
        })
        .collect();
    Ok(Some(sanitized))
}

fn parse_deliveries_arg(
    value: Option<&Value>,
) -> Result<Option<Vec<AutomationDeliveryTarget>>, String> {
    let Some(val) = value else {
        return Ok(None);
    };
    let parsed: Vec<AutomationDeliveryTarget> = serde_json::from_value(val.clone())
        .map_err(|err| format!("Invalid delivery_targets: {err}"))?;
    Ok(Some(parsed))
}

pub(super) async fn execute_automation_chat_tool(
    state: &AppState,
    interrupts: &InterruptGate,
    emit_event: &Arc<dyn Fn(TurnEvent) + Send + Sync>,
    name: &str,
    arguments: &Value,
    ctx: ToolCallContext,
    cancel: CancellationToken,
) -> ToolExecutionOutcome {
    match name {
        LIST_AUTOMATION_CAPABILITIES_TOOL_NAME => {
            let project_id = arguments
                .get("project_id")
                .and_then(Value::as_str)
                .unwrap_or(&ctx.project_id);
            match list_automation_capabilities_impl(state, Some(project_id)) {
                Ok(catalog) => {
                    let connected_count = catalog
                        .integrations
                        .iter()
                        .filter(|i| i.accounts.iter().any(|a| a.enabled))
                        .count();
                    let mcp_count = catalog.mcp_servers.iter().filter(|m| m.approved).count();
                    let output =
                        serde_json::to_string_pretty(&catalog).unwrap_or_else(|_| "{}".to_string());
                    ToolExecutionOutcome::Ok {
                        output_preview: format!(
                            "{connected_count} connected integration(s), {mcp_count} approved MCP server(s)"
                        ),
                        output,
                    }
                }
                Err(message) => ToolExecutionOutcome::Error { message },
            }
        }
        LIST_AUTOMATIONS_TOOL_NAME => {
            let project_id = arguments
                .get("project_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match list_schedules_impl(state, project_id) {
                Ok(schedules) => {
                    let count = schedules.len();
                    let output = serde_json::to_string_pretty(&schedules)
                        .unwrap_or_else(|_| "[]".to_string());
                    ToolExecutionOutcome::Ok {
                        output_preview: format!("Found {count} automation(s)"),
                        output,
                    }
                }
                Err(message) => ToolExecutionOutcome::Error { message },
            }
        }
        PREVIEW_AUTOMATION_TOOL_NAME => {
            let Some(id) = arguments
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return ToolExecutionOutcome::Error {
                    message: "preview_automation requires a non-empty 'id'.".to_string(),
                };
            };
            match run_schedule_preview_impl(state, id).await {
                Ok(preview) => {
                    let output = serde_json::to_string_pretty(&preview)
                        .unwrap_or_else(|_| preview.summary.clone());
                    ToolExecutionOutcome::Ok {
                        output_preview: format!("Preview {}: {}", preview.status, preview.summary),
                        output,
                    }
                }
                Err(message) => ToolExecutionOutcome::Error { message },
            }
        }
        CREATE_AUTOMATION_TOOL_NAME => {
            let name_arg = arguments
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let prompt_arg = arguments
                .get("prompt")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let cadence_kind_raw = arguments
                .get("cadence_kind")
                .and_then(Value::as_str)
                .unwrap_or("");
            let cadence_value = arguments
                .get("cadence_value")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if name_arg.is_empty() || prompt_arg.is_empty() || cadence_value.is_empty() {
                return ToolExecutionOutcome::Error {
                    message: "create_automation requires non-empty 'name', 'prompt', 'cadence_kind', and 'cadence_value'.".to_string(),
                };
            }
            let cadence_kind = match parse_cadence_kind_arg(cadence_kind_raw) {
                Ok(k) => k,
                Err(message) => return ToolExecutionOutcome::Error { message },
            };
            let misfire_policy = match arguments.get("misfire_policy").and_then(Value::as_str) {
                Some(raw) => match parse_misfire_policy_arg(raw) {
                    Ok(p) => Some(p),
                    Err(message) => return ToolExecutionOutcome::Error { message },
                },
                None => None,
            };
            let capability_grants = match parse_grants_arg(arguments.get("capability_grants")) {
                Ok(v) => v,
                Err(message) => return ToolExecutionOutcome::Error { message },
            };
            let delivery_targets = match parse_deliveries_arg(arguments.get("delivery_targets")) {
                Ok(v) => v,
                Err(message) => return ToolExecutionOutcome::Error { message },
            };
            let project_id = arguments
                .get("project_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&ctx.project_id)
                .to_string();
            let timezone = arguments
                .get("timezone")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("local")
                .to_string();
            let allow_web_tools = arguments
                .get("allow_web_tools")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let notify_only_on_actionable = arguments
                .get("notify_only_on_actionable")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            // Validate cadence & timezone upfront before prompting the user.
            if let Err(err) = seri_core::parse_cadence(cadence_kind, cadence_value) {
                return ToolExecutionOutcome::Error {
                    message: format!("Invalid schedule cadence: {err}"),
                };
            }
            if let Err(err) = seri_core::parse_timezone(&timezone) {
                return ToolExecutionOutcome::Error {
                    message: format!("Invalid timezone: {err}"),
                };
            }

            let input = CreateScheduleInput {
                project_id,
                name: name_arg.to_string(),
                prompt: prompt_arg.to_string(),
                target_kind: ScheduleTargetKind::Prompt,
                reflex_id: None,
                cadence_kind,
                cadence_value: cadence_value.to_string(),
                timezone: Some(timezone),
                allow_web_tools,
                capability_grants,
                delivery_targets,
                notify_only_on_actionable: Some(notify_only_on_actionable),
                misfire_policy,
                enabled: Some(true),
                ..Default::default()
            };

            let summary = format!(
                "Create automation \"{}\" ({}: {})",
                input.name,
                input.cadence_kind.as_str(),
                input.cadence_value
            );
            let detail = serde_json::to_string_pretty(&input).unwrap_or_default();

            if let Err(denied) = request_human_confirmation(
                interrupts,
                emit_event,
                &ctx,
                CREATE_AUTOMATION_TOOL_NAME,
                summary,
                detail,
                &cancel,
            )
            .await
            {
                return denied;
            }

            match create_schedule_impl(state, input) {
                Ok(created) => {
                    let output = serde_json::to_string_pretty(&created)
                        .unwrap_or_else(|_| created.id.clone());
                    ToolExecutionOutcome::Ok {
                        output_preview: format!("Created automation \"{}\"", created.name),
                        output,
                    }
                }
                Err(message) => ToolExecutionOutcome::Error { message },
            }
        }
        UPDATE_AUTOMATION_TOOL_NAME => {
            let Some(id) = arguments
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return ToolExecutionOutcome::Error {
                    message: "update_automation requires a non-empty 'id'.".to_string(),
                };
            };
            let cadence_kind = match arguments.get("cadence_kind").and_then(Value::as_str) {
                Some(raw) => match parse_cadence_kind_arg(raw) {
                    Ok(k) => Some(k),
                    Err(message) => return ToolExecutionOutcome::Error { message },
                },
                None => None,
            };
            let capability_grants = match parse_grants_arg(arguments.get("capability_grants")) {
                Ok(v) => v,
                Err(message) => return ToolExecutionOutcome::Error { message },
            };
            let delivery_targets = match parse_deliveries_arg(arguments.get("delivery_targets")) {
                Ok(v) => v,
                Err(message) => return ToolExecutionOutcome::Error { message },
            };
            let input = UpdateScheduleInput {
                name: arguments
                    .get("name")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                prompt: arguments
                    .get("prompt")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                cadence_kind,
                cadence_value: arguments
                    .get("cadence_value")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                timezone: arguments
                    .get("timezone")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned),
                allow_web_tools: arguments.get("allow_web_tools").and_then(Value::as_bool),
                capability_grants,
                delivery_targets,
                notify_only_on_actionable: arguments
                    .get("notify_only_on_actionable")
                    .and_then(Value::as_bool),
                enabled: arguments.get("enabled").and_then(Value::as_bool),
                ..Default::default()
            };

            let summary = format!("Update automation '{id}'");
            let detail = serde_json::to_string_pretty(&input).unwrap_or_default();
            if let Err(denied) = request_human_confirmation(
                interrupts,
                emit_event,
                &ctx,
                UPDATE_AUTOMATION_TOOL_NAME,
                summary,
                detail,
                &cancel,
            )
            .await
            {
                return denied;
            }

            match update_schedule_impl(state, id, input) {
                Ok(updated) => {
                    let output = serde_json::to_string_pretty(&updated)
                        .unwrap_or_else(|_| updated.id.clone());
                    ToolExecutionOutcome::Ok {
                        output_preview: format!("Updated automation \"{}\"", updated.name),
                        output,
                    }
                }
                Err(message) => ToolExecutionOutcome::Error { message },
            }
        }
        DELETE_AUTOMATION_TOOL_NAME => {
            let Some(id) = arguments
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return ToolExecutionOutcome::Error {
                    message: "delete_automation requires a non-empty 'id'.".to_string(),
                };
            };
            let existing_name = state
                .db
                .get_schedule(id)
                .ok()
                .flatten()
                .map(|s| s.name)
                .unwrap_or_else(|| id.to_string());
            let summary = format!("Delete automation \"{existing_name}\"");
            let detail = json!({ "id": id, "name": existing_name }).to_string();
            if let Err(denied) = request_human_confirmation(
                interrupts,
                emit_event,
                &ctx,
                DELETE_AUTOMATION_TOOL_NAME,
                summary,
                detail,
                &cancel,
            )
            .await
            {
                return denied;
            }
            match delete_schedule_impl(state, id) {
                Ok(true) => ToolExecutionOutcome::Ok {
                    output_preview: format!("Deleted automation \"{existing_name}\""),
                    output: format!("Deleted automation '{id}' (\"{existing_name}\")."),
                },
                Ok(false) => ToolExecutionOutcome::Error {
                    message: format!("Automation '{id}' was not found."),
                },
                Err(message) => ToolExecutionOutcome::Error { message },
            }
        }
        _ => ToolExecutionOutcome::Error {
            message: format!("Unknown automation tool '{name}'."),
        },
    }
}

#[cfg(test)]
mod tests {
    use seri_storage::models::GENERAL_PROJECT_ID;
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
    async fn chat_create_automation_requires_human_confirmation_and_creates_on_allow_once() {
        let (_dir, state) = test_state();
        let gate = InterruptGate::new();
        let emit: Arc<dyn Fn(TurnEvent) + Send + Sync> = Arc::new(|_| {});
        let ctx = ToolCallContext {
            project_id: GENERAL_PROJECT_ID.to_string(),
            session_id: "sess-chat-auto".to_string(),
            tool_call_id: "call-auto-1".to_string(),
            workspace_roots: Vec::new(),
        };

        let args = json!({
            "name": "Morning AI News",
            "prompt": "Search AI news and summarize top 5 stories.",
            "cadence_kind": "cron",
            "cadence_value": "0 9 * * *",
            "allow_web_tools": true
        });

        let gate_for_reply = gate.clone();
        let approver = tokio::spawn(async move {
            for _ in 0..50 {
                if let Some(InterruptRequest::PermissionApproval {
                    interrupt_id,
                    tool_name,
                    category,
                    ..
                }) = gate_for_reply.pending_request("sess-chat-auto").await
                {
                    assert_eq!(tool_name, CREATE_AUTOMATION_TOOL_NAME);
                    assert_eq!(category, "automation");
                    gate_for_reply
                        .resolve(
                            "sess-chat-auto",
                            &interrupt_id,
                            InterruptResponse::PermissionDecision {
                                decision: PermissionDecisionKind::AllowOnce,
                                note: None,
                                granted_prefix: None,
                            },
                        )
                        .await
                        .unwrap();
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            panic!("timed out waiting for create_automation interrupt");
        });

        let outcome = execute_automation_chat_tool(
            &state,
            &gate,
            &emit,
            CREATE_AUTOMATION_TOOL_NAME,
            &args,
            ctx.clone(),
            CancellationToken::new(),
        )
        .await;
        approver.await.unwrap();
        assert!(matches!(outcome, ToolExecutionOutcome::Ok { .. }));

        let schedules = list_schedules_impl(&state, None).unwrap();
        assert_eq!(schedules.len(), 1);
        assert_eq!(schedules[0].name, "Morning AI News");
        assert!(schedules[0].allow_web_tools);

        // Decline path leaves schedule intact.
        let del_args = json!({ "id": schedules[0].id });
        let gate_for_deny = gate.clone();
        let denier = tokio::spawn(async move {
            for _ in 0..50 {
                if let Some(InterruptRequest::PermissionApproval { interrupt_id, .. }) =
                    gate_for_deny.pending_request("sess-chat-auto").await
                {
                    gate_for_deny
                        .resolve(
                            "sess-chat-auto",
                            &interrupt_id,
                            InterruptResponse::PermissionDecision {
                                decision: PermissionDecisionKind::Deny,
                                note: Some("keep it".to_string()),
                                granted_prefix: None,
                            },
                        )
                        .await
                        .unwrap();
                    return;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        });
        let denied = execute_automation_chat_tool(
            &state,
            &gate,
            &emit,
            DELETE_AUTOMATION_TOOL_NAME,
            &del_args,
            ctx,
            CancellationToken::new(),
        )
        .await;
        denier.await.unwrap();
        assert!(matches!(
            denied,
            ToolExecutionOutcome::Denied {
                kind: DenialKind::Declined,
                ..
            }
        ));
        assert_eq!(list_schedules_impl(&state, None).unwrap().len(), 1);
    }
}
