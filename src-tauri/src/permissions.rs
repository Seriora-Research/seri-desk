use std::collections::HashSet;

use seri_storage::models::IntegrationThreadKind;
use seri_storage::Database;
use seri_tools::{can_grant_project_tool, CategoryAction, PermissionMode, PermissionPolicy};

use crate::state::AppState;

pub const GLOBAL_PERMISSION_POLICY_KEY: &str = "permissions.global";

/// Clamp a desired category action against the user's configured policy so automated
/// or isolated modes can never elevate `Deny` -> `Ask`/`Allow` or `Ask` -> `Allow`.
pub fn clamp_category_action(
    desired: CategoryAction,
    user_configured: CategoryAction,
) -> CategoryAction {
    match (desired, user_configured) {
        (CategoryAction::Deny, _) | (_, CategoryAction::Deny) => CategoryAction::Deny,
        (CategoryAction::Ask, _) | (_, CategoryAction::Ask) => CategoryAction::Ask,
        (CategoryAction::Allow, CategoryAction::Allow) => CategoryAction::Allow,
    }
}

fn project_policy_key(project_id: &str) -> Result<String, String> {
    let trimmed = project_id.trim();
    if trimmed.is_empty() {
        return Err("Project ID cannot be empty.".to_string());
    }
    Ok(format!("permissions.project.{trimmed}"))
}

fn session_permission_mode_key(session_id: &str) -> Result<String, String> {
    let trimmed = session_id.trim();
    if trimmed.is_empty() {
        return Err("Session ID cannot be empty.".to_string());
    }
    Ok(format!("permissions.session.{trimmed}"))
}

fn dedupe_trimmed(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for raw in items {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn sanitize_and_validate_policy(
    mut policy: PermissionPolicy,
) -> Result<PermissionPolicy, String> {
    policy.project_allowed_tools = dedupe_trimmed(policy.project_allowed_tools)
        .into_iter()
        .filter(|tool| can_grant_project_tool(tool))
        .collect();
    policy.shell_prefix_allowlist = dedupe_trimmed(policy.shell_prefix_allowlist);
    policy.deny_rules = dedupe_trimmed(policy.deny_rules);
    policy.validate().map_err(|err| err.to_string())?;
    Ok(policy)
}

fn sanitize_loaded_policy(mut policy: PermissionPolicy) -> PermissionPolicy {
    policy.project_allowed_tools = dedupe_trimmed(policy.project_allowed_tools)
        .into_iter()
        .filter(|tool| can_grant_project_tool(tool))
        .collect();
    policy.shell_prefix_allowlist = dedupe_trimmed(policy.shell_prefix_allowlist);
    policy.deny_rules = dedupe_trimmed(policy.deny_rules);
    policy
}

pub fn load_global_policy(db: &Database) -> Result<PermissionPolicy, String> {
    let Some(value) = db
        .get_setting(GLOBAL_PERMISSION_POLICY_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(PermissionPolicy::default());
    };
    let parsed: PermissionPolicy = serde_json::from_value(value).unwrap_or_default();
    Ok(sanitize_loaded_policy(parsed))
}

pub fn resolve_effective_policy(
    db: &Database,
    project_id: &str,
) -> Result<PermissionPolicy, String> {
    let key = project_policy_key(project_id)?;
    if let Some(value) = db.get_setting(&key).map_err(|err| err.to_string())? {
        if let Ok(parsed) = serde_json::from_value::<PermissionPolicy>(value) {
            return Ok(sanitize_loaded_policy(parsed));
        }
    }
    load_global_policy(db)
}

pub fn save_project_policy_override(
    db: &Database,
    project_id: &str,
    policy: &PermissionPolicy,
) -> Result<PermissionPolicy, String> {
    let key = project_policy_key(project_id)?;
    let validated = sanitize_and_validate_policy(policy.clone())?;
    let value = serde_json::to_value(&validated).map_err(|err| err.to_string())?;
    db.set_setting(&key, &value)
        .map_err(|err| err.to_string())?;
    Ok(validated)
}

pub fn delete_project_policy_override(db: &Database, project_id: &str) -> Result<(), String> {
    let key = project_policy_key(project_id)?;
    db.delete_setting(&key).map_err(|err| err.to_string())?;
    Ok(())
}

pub fn load_session_permission_mode(
    db: &Database,
    session_id: &str,
) -> Result<Option<PermissionMode>, String> {
    let key = session_permission_mode_key(session_id)?;
    let Some(value) = db.get_setting(&key).map_err(|err| err.to_string())? else {
        return Ok(None);
    };
    Ok(serde_json::from_value::<PermissionMode>(value).ok())
}

pub fn save_session_permission_mode(
    db: &Database,
    session_id: &str,
    mode: Option<PermissionMode>,
) -> Result<Option<PermissionMode>, String> {
    let key = session_permission_mode_key(session_id)?;
    match mode {
        Some(m) => {
            let value = serde_json::to_value(m).map_err(|err| err.to_string())?;
            db.set_setting(&key, &value)
                .map_err(|err| err.to_string())?;
            Ok(Some(m))
        }
        None => {
            db.delete_setting(&key).map_err(|err| err.to_string())?;
            Ok(None)
        }
    }
}

pub fn delete_session_permission_mode(db: &Database, session_id: &str) {
    if let Ok(key) = session_permission_mode_key(session_id) {
        let _ = db.delete_setting(&key);
    }
}

fn permission_mode_rank(mode: PermissionMode) -> u8 {
    match mode {
        PermissionMode::ReadOnly => 0,
        PermissionMode::Ask => 1,
        PermissionMode::Auto => 2,
        PermissionMode::Turbo => 3,
    }
}

fn more_restrictive_permission_mode(a: PermissionMode, b: PermissionMode) -> PermissionMode {
    if permission_mode_rank(a) <= permission_mode_rank(b) {
        a
    } else {
        b
    }
}

pub fn load_effective_session_permission_mode(
    db: &Database,
    session_id: &str,
) -> Result<Option<PermissionMode>, String> {
    let explicit = load_session_permission_mode(db, session_id)?;
    let Ok(Some(session)) = db.get_session(session_id) else {
        return Ok(explicit);
    };
    let Some(meta) = session.integration_thread.as_ref() else {
        return Ok(explicit);
    };
    let parent_mode = session
        .parent_session_id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|parent_id| load_session_permission_mode(db, parent_id))
        .transpose()?
        .flatten();

    match (explicit, parent_mode, meta.kind) {
        (Some(child), Some(parent), IntegrationThreadKind::McpThread) => {
            Ok(Some(more_restrictive_permission_mode(child, parent)))
        }
        (Some(child), _, _) => Ok(Some(child)),
        (None, Some(parent), _) => Ok(Some(parent)),
        (None, None, _) => Ok(None),
    }
}

pub fn resolve_effective_policy_for_session(
    db: &Database,
    project_id: &str,
    session_id: &str,
) -> Result<PermissionPolicy, String> {
    let mut policy = resolve_effective_policy(db, project_id)?;
    let project_default_mode = policy.mode;
    if let Some(session_mode) = load_effective_session_permission_mode(db, session_id)? {
        policy.mode = session_mode;
    }
    if let Ok(Some(session)) = db.get_session(session_id) {
        if session
            .integration_thread
            .as_ref()
            .is_some_and(|meta| meta.kind == IntegrationThreadKind::McpThread)
        {
            if let Some(parent_id) = session
                .parent_session_id
                .as_deref()
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                let parent_effective_mode =
                    load_session_permission_mode(db, parent_id)?.unwrap_or(project_default_mode);
                policy.mode = more_restrictive_permission_mode(policy.mode, parent_effective_mode);
            }
        }
    }
    Ok(policy)
}

pub(crate) fn get_session_permission_mode_impl(
    state: &AppState,
    session_id: &str,
) -> Result<Option<PermissionMode>, String> {
    load_effective_session_permission_mode(&state.db, session_id)
}

pub(crate) fn set_session_permission_mode_impl(
    state: &AppState,
    session_id: &str,
    mode: Option<PermissionMode>,
) -> Result<Option<PermissionMode>, String> {
    save_session_permission_mode(&state.db, session_id, mode)
}

pub(crate) fn get_permission_policy_impl(
    state: &AppState,
    project_id: Option<&str>,
) -> Result<PermissionPolicy, String> {
    match project_id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(pid) => resolve_effective_policy(&state.db, pid),
        None => load_global_policy(&state.db),
    }
}

pub(crate) fn update_permission_policy_impl(
    state: &AppState,
    project_id: Option<&str>,
    policy: PermissionPolicy,
) -> Result<PermissionPolicy, String> {
    let validated = sanitize_and_validate_policy(policy)?;
    let key = match project_id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(pid) => project_policy_key(pid)?,
        None => GLOBAL_PERMISSION_POLICY_KEY.to_string(),
    };
    let value = serde_json::to_value(&validated).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(&key, &value)
        .map_err(|err| err.to_string())?;
    Ok(validated)
}

pub(crate) fn reset_project_permission_policy_impl(
    state: &AppState,
    project_id: &str,
) -> Result<PermissionPolicy, String> {
    delete_project_policy_override(&state.db, project_id)?;
    load_global_policy(&state.db)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_storage::secrets::MemorySecretStore;
    use seri_tools::{CategoryAction, PermissionMode};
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

    #[test]
    fn permission_policy_inherits_global_supports_project_override_and_resets() {
        let (_dir, state) = test_state();

        let default_global = get_permission_policy_impl(&state, None).unwrap();
        assert_eq!(default_global, PermissionPolicy::default());

        let global = PermissionPolicy {
            mode: PermissionMode::ReadOnly,
            web_search: CategoryAction::Allow,
            ..PermissionPolicy::default()
        };
        let saved_global = update_permission_policy_impl(&state, None, global).unwrap();
        assert_eq!(saved_global.mode, PermissionMode::ReadOnly);

        let inherited = get_permission_policy_impl(&state, Some("proj-1")).unwrap();
        assert_eq!(inherited.mode, PermissionMode::ReadOnly);
        assert_eq!(inherited.web_search, CategoryAction::Allow);

        let mut proj_override = inherited.clone();
        proj_override.mode = PermissionMode::Auto;
        proj_override.shell_prefix_allowlist = vec!["cargo test".to_string()];
        let saved_proj =
            update_permission_policy_impl(&state, Some("proj-1"), proj_override).unwrap();
        assert_eq!(saved_proj.mode, PermissionMode::Auto);
        assert_eq!(saved_proj.shell_prefix_allowlist, vec!["cargo test"]);

        let still_global = get_permission_policy_impl(&state, None).unwrap();
        assert_eq!(still_global.mode, PermissionMode::ReadOnly);

        let reset = reset_project_permission_policy_impl(&state, "proj-1").unwrap();
        assert_eq!(reset.mode, PermissionMode::ReadOnly);
        assert!(reset.shell_prefix_allowlist.is_empty());
    }

    #[test]
    fn update_permission_policy_strips_illegal_shell_grants_and_validates_rules() {
        let (_dir, state) = test_state();

        let policy = PermissionPolicy {
            project_allowed_tools: vec![
                "shell".to_string(),
                "bash".to_string(),
                "powershell".to_string(),
                "write_file".to_string(),
                "write_file".to_string(),
            ],
            shell_prefix_allowlist: vec!["cargo test".to_string()],
            deny_rules: vec!["read_file(**/.env*)".to_string()],
            ..PermissionPolicy::default()
        };

        let saved = update_permission_policy_impl(&state, Some("proj-1"), policy).unwrap();
        assert_eq!(saved.project_allowed_tools, vec!["write_file"]);

        let bad_prefix = PermissionPolicy {
            shell_prefix_allowlist: vec!["rm -rf".to_string()],
            ..PermissionPolicy::default()
        };
        assert!(update_permission_policy_impl(&state, None, bad_prefix).is_err());

        let bad_deny = PermissionPolicy {
            deny_rules: vec!["not-a-valid-rule".to_string()],
            ..PermissionPolicy::default()
        };
        assert!(update_permission_policy_impl(&state, None, bad_deny).is_err());
    }

    #[test]
    fn session_permission_mode_overrides_only_that_session_without_mutating_project_policy() {
        let (_dir, state) = test_state();

        let global = PermissionPolicy {
            mode: PermissionMode::Auto,
            ..PermissionPolicy::default()
        };
        update_permission_policy_impl(&state, None, global).unwrap();

        assert_eq!(
            get_session_permission_mode_impl(&state, "sess-1").unwrap(),
            None
        );
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, "proj-1", "sess-1")
                .unwrap()
                .mode,
            PermissionMode::Auto
        );

        set_session_permission_mode_impl(&state, "sess-1", Some(PermissionMode::Turbo)).unwrap();
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, "proj-1", "sess-1")
                .unwrap()
                .mode,
            PermissionMode::Turbo
        );
        // Other sessions and project settings stay untouched.
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, "proj-1", "sess-2")
                .unwrap()
                .mode,
            PermissionMode::Auto
        );
        assert_eq!(
            get_permission_policy_impl(&state, Some("proj-1"))
                .unwrap()
                .mode,
            PermissionMode::Auto
        );

        set_session_permission_mode_impl(&state, "sess-1", None).unwrap();
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, "proj-1", "sess-1")
                .unwrap()
                .mode,
            PermissionMode::Auto
        );
    }

    #[test]
    fn bridge_subthread_inherits_parent_session_permission_mode_and_supports_own_override() {
        let (_dir, state) = test_state();
        let project = state
            .db
            .create_project(seri_storage::models::CreateProjectInput {
                name: "Bridge Perm Test".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let parent = state
            .db
            .create_session(seri_storage::models::CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Saludo inicial".to_string()),
            })
            .unwrap();
        let bridge_child = state
            .db
            .create_integration_thread_session(seri_storage::models::CreateIntegrationThreadInput {
                project_id: project.id.clone(),
                parent_session_id: Some(parent.id.clone()),
                title: Some("Discord".to_string()),
                connector_id: "discord".to_string(),
                account_id: None,
                kind: IntegrationThreadKind::Bridge,
                scope_label: "lio".to_string(),
                scoped_tools_only: false,
                read_only: false,
                watch_interval_mins: None,
                model_provider: None,
                model_id: None,
                credential_kind: None,
                credential_id: None,
                reasoning_effort: None,
            })
            .unwrap();

        set_session_permission_mode_impl(&state, &parent.id, Some(PermissionMode::Turbo)).unwrap();
        assert_eq!(
            get_session_permission_mode_impl(&state, &bridge_child.id).unwrap(),
            Some(PermissionMode::Turbo)
        );
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, &project.id, &bridge_child.id)
                .unwrap()
                .mode,
            PermissionMode::Turbo
        );

        // Explicit child override takes precedence over parent mode.
        set_session_permission_mode_impl(&state, &bridge_child.id, Some(PermissionMode::Ask))
            .unwrap();
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, &project.id, &bridge_child.id)
                .unwrap()
                .mode,
            PermissionMode::Ask
        );
    }

    #[test]
    fn mcp_thread_inherits_parent_permission_mode_and_never_escalates_above_parent() {
        let (_dir, state) = test_state();
        let project = state
            .db
            .create_project(seri_storage::models::CreateProjectInput {
                name: "Mcp Perm Test".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        update_permission_policy_impl(
            &state,
            Some(&project.id),
            PermissionPolicy {
                mode: PermissionMode::Auto,
                ..Default::default()
            },
        )
        .unwrap();

        let parent = state
            .db
            .create_session(seri_storage::models::CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Parent".to_string()),
            })
            .unwrap();
        let mcp_child = state
            .db
            .create_integration_thread_session(seri_storage::models::CreateIntegrationThreadInput {
                project_id: project.id.clone(),
                parent_session_id: Some(parent.id.clone()),
                title: Some("Upstash".to_string()),
                connector_id: "upstash".to_string(),
                account_id: None,
                kind: IntegrationThreadKind::McpThread,
                scope_label: "Upstash".to_string(),
                scoped_tools_only: true,
                read_only: false,
                watch_interval_mins: None,
                model_provider: None,
                model_id: None,
                credential_kind: None,
                credential_id: None,
                reasoning_effort: None,
            })
            .unwrap();

        // Parent in Ask overrides project Auto; child inherits Ask.
        set_session_permission_mode_impl(&state, &parent.id, Some(PermissionMode::Ask)).unwrap();
        assert_eq!(
            get_session_permission_mode_impl(&state, &mcp_child.id).unwrap(),
            Some(PermissionMode::Ask)
        );
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, &project.id, &mcp_child.id)
                .unwrap()
                .mode,
            PermissionMode::Ask
        );

        // Even if child explicitly requests Turbo, it is clamped to parent Ask.
        set_session_permission_mode_impl(&state, &mcp_child.id, Some(PermissionMode::Turbo))
            .unwrap();
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, &project.id, &mcp_child.id)
                .unwrap()
                .mode,
            PermissionMode::Ask
        );

        // Stricter child override (ReadOnly) is honored under parent Ask.
        set_session_permission_mode_impl(&state, &mcp_child.id, Some(PermissionMode::ReadOnly))
            .unwrap();
        assert_eq!(
            resolve_effective_policy_for_session(&state.db, &project.id, &mcp_child.id)
                .unwrap()
                .mode,
            PermissionMode::ReadOnly
        );
    }
}
