use serde_json::Value;

use crate::error::RemoteError;

/// Strict allowlist of RPC methods callable by an authenticated remote companion client.
/// Desktop-only security boundaries (Keychain mutations, OAuth logins, hooks/MCP stdio trust,
/// permission policy escalation, `/undo` file writes, and remote host pairing/revocation)
/// are intentionally excluded.
pub const ALLOWED_REMOTE_RPC_METHODS: &[&str] = &[
    "app_info",
    "list_projects",
    "create_project",
    "list_sessions",
    "create_session",
    "create_agent_session",
    "delete_session",
    "load_session_transcript",
    "send_chat_message",
    "cancel_turn",
    "list_queued_messages",
    "enqueue_chat_message",
    "update_queued_message",
    "remove_queued_message",
    "pop_next_queued_message",
    "send_queued_message_early",
    "compact_session",
    "fork_session",
    "update_session_title",
    "update_session_route",
    "update_session_metadata",
    "update_session_execution_target",
    "fork_session_to_environment",
    "get_execution_environments",
    "refresh_mesh_capabilities",
    "mesh_fetch_project_file",
    "mesh_proxy_local_model",
    "create_preview_tunnel",
    "list_preview_tunnels",
    "revoke_preview_tunnel",
    "peek_terminal_snapshot",
    "get_webauthn_status",
    "transcribe_remote_audio",
    "mark_session_read",
    "mark_project_read",
    "mark_all_sessions_read",
    "reorder_sessions",
    "generate_session_title",
    "attach_session_image",
    "search_messages",
    "list_provider_statuses",
    "list_subscriptions_overview",
    "list_credential_accounts",
    "list_local_endpoints",
    "list_catalog_models",
    "get_model_visibility",
    "get_permission_policy",
    "get_session_permission_mode",
    "resolve_interrupt",
    "list_checkpoints",
    "list_session_plans",
    "decide_plan",
    "list_pending_reviews",
    "approve_review_proposal",
    "reject_review_proposal",
    "get_memory_contents",
    "save_memory_content",
    "get_archivist_config",
    "list_memory_auto_writes",
    "get_policy_overview",
    "list_active_skills",
    "list_plugins",
    "list_mcp_servers",
    "list_schedules",
    "list_schedule_runs",
    "list_connectors_overview",
    "list_tree_blueprints",
    "send_session_mail",
    "list_session_mail",
    "list_session_mail_activity",
    "get_desktop_preferences",
    "get_recovery_state",
    "list_background_processes",
    "get_background_process_logs",
    "get_persistent_run_by_session",
    "start_persistent_run",
    "get_swarm_run_by_session",
    "run_swarm",
    "get_arena_run",
    "list_reflexes",
    "list_reflex_runs",
    "get_lsp_status",
    "get_browser_runtime_status",
    "get_acp_runtime_status",
    "get_voice_config",
    "get_voice_session_state",
    "get_web_search_config",
    "get_subagent_role_routes",
    "get_trajectory_config",
    "get_trajectory_stats",
    "get_os_watcher_status",
    "send_wake_on_lan",
];

pub fn is_method_allowed_remotely(method: &str) -> bool {
    ALLOWED_REMOTE_RPC_METHODS.contains(&method)
}

/// Enforces hard remote privilege ceilings before dispatching an RPC into `AppState`.
pub fn enforce_remote_rpc_policy(method: &str, params: &mut Value) -> Result<(), RemoteError> {
    if !is_method_allowed_remotely(method) {
        return Err(RemoteError::Forbidden(format!(
            "Action '{method}' must be performed directly on the host computer."
        )));
    }

    match method {
        "resolve_interrupt" => enforce_remote_interrupt_ceiling(params),
        "create_project" => enforce_remote_create_project(params),
        _ => Ok(()),
    }
}

fn enforce_remote_interrupt_ceiling(params: &mut Value) -> Result<(), RemoteError> {
    let Some(response) = params.get_mut("response").and_then(Value::as_object_mut) else {
        return Err(RemoteError::Protocol(
            "Missing interrupt response payload.".to_string(),
        ));
    };

    let kind = response
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default();

    match kind {
        "permission-decision" => {
            let decision = response
                .get("decision")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !matches!(decision, "allow-once" | "deny") {
                return Err(RemoteError::Forbidden(
                    "Remote devices can only approve once or deny actions. Permanent allow rules must be granted on the host computer.".to_string(),
                ));
            }
            // Strip any prefix escalation attempt.
            response.insert("grantedPrefix".to_string(), Value::Null);
            Ok(())
        }
        "browser-handoff-decision" => Err(RemoteError::Forbidden(
            "Browser handoff must be completed directly on the host computer.".to_string(),
        )),
        "ask-user-answer" | "plan-decision" => Ok(()),
        _ => Err(RemoteError::Forbidden(
            "Unsupported remote interrupt response kind.".to_string(),
        )),
    }
}

fn enforce_remote_create_project(params: &mut Value) -> Result<(), RemoteError> {
    let has_roots = params
        .get("input")
        .and_then(|v| v.get("roots"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    if has_roots {
        return Err(RemoteError::Forbidden(
            "Binding local workspace folders must be done on the host computer.".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guard_blocks_desktop_only_methods_and_escalated_interrupts() {
        assert!(!is_method_allowed_remotely("add_api_key_account"));
        assert!(!is_method_allowed_remotely("approve_hooks_dir"));
        assert!(!is_method_allowed_remotely("approve_mcp_stdio_server"));
        assert!(!is_method_allowed_remotely("update_permission_policy"));
        assert!(!is_method_allowed_remotely("set_session_permission_mode"));
        assert!(!is_method_allowed_remotely("revoke_paired_device"));
        assert!(!is_method_allowed_remotely("undo_last_checkpoint"));

        let mut allow_once = json!({
            "sessionId": "s1",
            "response": { "kind": "permission-decision", "decision": "allow-once", "grantedPrefix": "rm" }
        });
        assert!(enforce_remote_rpc_policy("resolve_interrupt", &mut allow_once).is_ok());
        assert_eq!(allow_once["response"]["grantedPrefix"], Value::Null);

        let mut allow_project = json!({
            "sessionId": "s1",
            "response": { "kind": "permission-decision", "decision": "allow-project" }
        });
        assert!(enforce_remote_rpc_policy("resolve_interrupt", &mut allow_project).is_err());

        let mut handoff = json!({
            "sessionId": "s1",
            "response": { "kind": "browser-handoff-decision", "completed": true }
        });
        assert!(enforce_remote_rpc_policy("resolve_interrupt", &mut handoff).is_err());

        let mut project_with_roots = json!({
            "input": { "name": "Sneaky", "roots": ["C:\\Windows"] }
        });
        assert!(enforce_remote_rpc_policy("create_project", &mut project_with_roots).is_err());

        // Phase 18 PR 1 mesh & environment RPCs are explicitly allowed while permission escalation stays blocked.
        assert!(is_method_allowed_remotely("get_execution_environments"));
        assert!(is_method_allowed_remotely(
            "update_session_execution_target"
        ));
        assert!(is_method_allowed_remotely("fork_session_to_environment"));
        assert!(is_method_allowed_remotely("start_persistent_run"));
        assert!(is_method_allowed_remotely("run_swarm"));
        assert!(is_method_allowed_remotely("mesh_fetch_project_file"));
        assert!(is_method_allowed_remotely("mesh_proxy_local_model"));
        assert!(is_method_allowed_remotely("create_preview_tunnel"));
        assert!(is_method_allowed_remotely("list_preview_tunnels"));
        assert!(is_method_allowed_remotely("revoke_preview_tunnel"));
        assert!(is_method_allowed_remotely("peek_terminal_snapshot"));
        assert!(is_method_allowed_remotely("get_webauthn_status"));
        assert!(is_method_allowed_remotely("transcribe_remote_audio"));
    }
}
