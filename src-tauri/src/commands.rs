use serde::{Deserialize, Serialize};
use seri_storage::models::{
    CreateProjectInput, CreateSessionInput, MessageSearchHit, Project, SessionSummary,
    UpdateProjectInput,
};
use tauri::State;

use crate::state::AppState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub platform: String,
}

#[tauri::command]
#[specta::specta]
pub fn app_info() -> AppInfo {
    AppInfo {
        name: "Seri".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        platform: std::env::consts::OS.to_string(),
    }
}

#[tauri::command]
#[specta::specta]
pub fn list_projects(
    state: State<'_, AppState>,
    include_archived: bool,
) -> Result<Vec<Project>, String> {
    state
        .db
        .list_projects(include_archived)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn create_project(
    state: State<'_, AppState>,
    input: CreateProjectInput,
) -> Result<Project, String> {
    state
        .db
        .create_project(input)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn update_project(
    state: State<'_, AppState>,
    id: String,
    input: UpdateProjectInput,
) -> Result<Project, String> {
    state
        .db
        .update_project(&id, input)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn delete_project(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let deleted_sessions = state
        .db
        .delete_project(&id)
        .map_err(|err| err.to_string())?;
    for session_id in deleted_sessions {
        state
            .artifacts
            .delete_session_artifacts(&session_id)
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn list_sessions(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<Vec<SessionSummary>, String> {
    state
        .db
        .list_sessions(&project_id)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn create_session(
    state: State<'_, AppState>,
    input: CreateSessionInput,
) -> Result<SessionSummary, String> {
    state
        .db
        .create_session(input)
        .map_err(|err| err.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn delete_session(state: State<'_, AppState>, id: String) -> Result<(), String> {
    if state
        .db
        .delete_session(&id)
        .map_err(|err| err.to_string())?
    {
        state
            .artifacts
            .delete_session_artifacts(&id)
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn search_messages(
    state: State<'_, AppState>,
    project_id: Option<String>,
    query: String,
    limit: Option<u32>,
) -> Result<Vec<MessageSearchHit>, String> {
    state
        .db
        .search_messages(project_id.as_deref(), &query, limit.unwrap_or(0))
        .map_err(|err| err.to_string())
}
