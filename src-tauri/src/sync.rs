use std::path::Path;

use seri_storage::models::{Project, GENERAL_PROJECT_ID};
use seri_sync::{InitSyncVaultResult, SyncStatusView, SyncTransportKind};

use crate::state::AppState;

pub const SYNC_STATUS_CHANGED_EVENT: &str = "seri:sync-status-changed";

pub fn default_device_name() -> String {
    for key in ["COMPUTERNAME", "HOSTNAME", "HOST"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(64).collect();
            }
        }
    }
    "This computer".to_string()
}

pub fn get_sync_status_impl(state: &AppState) -> Result<SyncStatusView, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    Ok(SyncStatusView {
        configured: dev.vault_id.is_some(),
        device_id: dev.device_id,
        device_name: dev.device_name,
        vault_id: dev.vault_id,
        transport_kind: SyncTransportKind::None,
        transport_label: None,
        last_sync_at_ms: dev.last_sync_at_ms,
        last_error: None,
    })
}

pub fn initialize_sync_vault_impl(
    state: &AppState,
    device_name: Option<&str>,
) -> Result<InitSyncVaultResult, String> {
    let fallback = default_device_name();
    let effective_name = device_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback);
    let result = state
        .sync
        .initialize_vault(effective_name)
        .map_err(|err| err.to_string())?;
    if let Ok(status) = get_sync_status_impl(state) {
        state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    }
    Ok(result)
}

pub fn join_sync_vault_impl(
    state: &AppState,
    vault_id: &str,
    recovery_code: &str,
    device_name: Option<&str>,
) -> Result<SyncStatusView, String> {
    let fallback = default_device_name();
    let effective_name = device_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback);
    state
        .sync
        .join_vault(vault_id, recovery_code, effective_name)
        .map_err(|err| err.to_string())?;
    let status = get_sync_status_impl(state)?;
    state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    Ok(status)
}

pub fn get_sync_recovery_code_impl(state: &AppState) -> Result<String, String> {
    state
        .sync
        .export_recovery_code()
        .map_err(|err| err.to_string())
}

pub fn bind_project_local_roots_impl(
    state: &AppState,
    project_id: &str,
    roots: Vec<String>,
) -> Result<Project, String> {
    let clean_project_id = project_id.trim();
    if clean_project_id.is_empty() {
        return Err("Project ID cannot be empty.".to_string());
    }
    if clean_project_id == GENERAL_PROJECT_ID {
        return Err("The General workspace cannot be bound to local folders.".to_string());
    }
    let existing = state
        .db
        .get_project(clean_project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{clean_project_id}' not found."))?;
    let _ = existing;

    let mut validated: Vec<String> = Vec::with_capacity(roots.len());
    for raw in roots {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = Path::new(trimmed);
        if !path.is_dir() {
            return Err(format!(
                "Selected folder '{}' does not exist on this computer.",
                trimmed
            ));
        }
        let normalized = std::fs::canonicalize(path)
            .ok()
            .map(|p| {
                let s = p.to_string_lossy().to_string();
                s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
            })
            .unwrap_or_else(|| trimmed.to_string());
        if !validated.contains(&normalized) {
            validated.push(normalized);
        }
    }

    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    state
        .db
        .set_device_project_roots(clean_project_id, &dev.device_id, &validated)
        .map_err(|err| err.to_string())?;
    state
        .db
        .get_project(clean_project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{clean_project_id}' not found."))
}

pub fn claim_schedule_ownership_impl(state: &AppState, schedule_id: &str) -> Result<bool, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    state
        .db
        .set_schedule_owner_device(schedule_id, Some(&dev.device_id))
        .map_err(|err| err.to_string())
}

pub fn claim_connector_ownership_impl(state: &AppState, account_id: &str) -> Result<bool, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    state
        .db
        .set_connector_owner_device(account_id, Some(&dev.device_id))
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_storage::models::CreateProjectInput;
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::TempDir;

    use super::*;

    #[test]
    fn sync_vault_init_join_and_local_root_binding_work() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let repo_dir = TempDir::new().unwrap();

        let state_a = AppState::init_with_secrets(
            dir_a.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let status_initial = get_sync_status_impl(&state_a).unwrap();
        assert!(!status_initial.configured);

        let init = initialize_sync_vault_impl(&state_a, Some("Studio PC")).unwrap();
        assert!(init.vault_id.starts_with("vault-"));
        assert!(init.recovery_code.starts_with("SERI-"));
        assert_eq!(
            get_sync_recovery_code_impl(&state_a).unwrap(),
            init.recovery_code
        );

        let status_after = get_sync_status_impl(&state_a).unwrap();
        assert!(status_after.configured);
        assert_eq!(status_after.device_name, "Studio PC");
        assert_eq!(
            status_after.vault_id.as_deref(),
            Some(init.vault_id.as_str())
        );

        let state_b = AppState::init_with_secrets(
            dir_b.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let joined = join_sync_vault_impl(
            &state_b,
            &init.vault_id,
            &init.recovery_code,
            Some("MacBook"),
        )
        .unwrap();
        assert!(joined.configured);
        assert_eq!(joined.vault_id.as_deref(), Some(init.vault_id.as_str()));
        assert_eq!(
            get_sync_recovery_code_impl(&state_b).unwrap(),
            init.recovery_code
        );

        let proj = state_a
            .db
            .create_project(CreateProjectInput {
                name: "Synced App".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let bound = bind_project_local_roots_impl(
            &state_a,
            &proj.id,
            vec![repo_dir.path().to_string_lossy().to_string()],
        )
        .unwrap();
        assert_eq!(bound.roots.len(), 1);
    }
}
