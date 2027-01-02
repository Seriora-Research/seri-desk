use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use seri_core::InterruptResponse;
use seri_providers::ModelTier;
use seri_remote::{
    ArtifactResponse, BoxFuture, RemoteHostBridge, RemoteHostConfig, RemoteHostStatus,
    RemotePairingChallenge, StaticAsset, StreamEventSink, UpdateRemoteConfigInput,
    REMOTE_HOST_CONFIG_SETTING_KEY, REMOTE_STATUS_CHANGED_EVENT,
};
use seri_storage::models::{
    CreateProjectInput, CreateSessionInput, MailboxMessageStatus, PairedDeviceRecord, PlanStatus,
    UpdateSessionMetadataInput,
};
use seri_storage::Database;
use tauri::AppHandle;

use crate::chat::{
    attach_session_image_impl, cancel_turn_impl, compact_session_impl, create_agent_session_impl,
    enqueue_chat_message_impl, fork_session_impl, generate_session_title_impl,
    list_checkpoints_impl, list_queued_messages_impl, list_session_mail_activity_impl,
    list_session_mail_impl, load_session_transcript_impl, pop_next_queued_message_impl,
    remove_queued_message_impl, resolve_interrupt_impl, send_chat_message_impl,
    send_queued_message_early_impl, send_session_mail_impl, update_queued_message_impl,
    update_session_title_impl, CreateAgentSessionRequest, EnqueueChatMessageInput,
    GenerateSessionTitleInput, SendChatInput, SendSessionMailRequest,
};
use crate::commands::{
    app_info, get_model_visibility_impl, list_catalog_models_impl, UpdateSessionRouteInput,
};
use crate::credentials::{
    collect_known_secret_literals, list_credential_accounts_impl, list_provider_statuses_impl,
};
use crate::desktop::get_desktop_preferences_impl;
use crate::diagnostics::{get_trajectory_config_impl, get_trajectory_stats_impl};
use crate::extensions::{
    approve_review_proposal_impl, decide_plan_impl, get_archivist_config_impl,
    get_memory_contents_impl, get_policy_overview_impl, list_active_skills_impl,
    list_mcp_servers_impl, list_memory_auto_writes_impl, list_pending_reviews_impl,
    list_plugins_impl, list_session_plans_impl, reject_review_proposal_impl,
    save_memory_content_impl,
};
use crate::permissions::{get_permission_policy_impl, get_session_permission_mode_impl};
use crate::recovery::get_recovery_state_impl;
use crate::settings::{get_subagent_role_routes_impl, get_web_search_config_impl};
use crate::state::AppState;

const SECRET_CACHE_TTL: Duration = Duration::from_secs(30);

pub fn should_forward_event_to_remote(event_name: &str) -> bool {
    !matches!(
        event_name,
        REMOTE_STATUS_CHANGED_EVENT
            | crate::sync::SYNC_STATUS_CHANGED_EVENT
            | crate::state::TRAY_CHECK_UPDATES_EVENT
            | crate::state::UPDATE_PROGRESS_EVENT
            | crate::state::BROWSER_SCREENCAST_FRAME_EVENT
    )
}

pub fn load_remote_host_config(db: &Database) -> RemoteHostConfig {
    db.get_setting(REMOTE_HOST_CONFIG_SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<RemoteHostConfig>(v).ok())
        .unwrap_or_default()
}

fn persist_remote_host_config(db: &Database, config: &RemoteHostConfig) -> Result<(), String> {
    let val = serde_json::to_value(config).map_err(|err| err.to_string())?;
    db.set_setting(REMOTE_HOST_CONFIG_SETTING_KEY, &val)
        .map_err(|err| err.to_string())
}

pub struct AppRemoteHostBridge {
    state: AppState,
    app_handle: Option<AppHandle>,
    secret_cache: Mutex<Option<(Instant, Vec<String>)>>,
}

impl AppRemoteHostBridge {
    pub fn new(state: AppState, app_handle: Option<AppHandle>) -> Arc<Self> {
        Arc::new(Self {
            state,
            app_handle,
            secret_cache: Mutex::new(None),
        })
    }
}

impl RemoteHostBridge for AppRemoteHostBridge {
    fn db(&self) -> &Database {
        &self.state.db
    }

    fn app_version(&self) -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    fn known_secret_literals(&self) -> Vec<String> {
        if let Ok(guard) = self.secret_cache.lock() {
            if let Some((captured_at, ref cached)) = *guard {
                if captured_at.elapsed() < SECRET_CACHE_TTL {
                    return cached.clone();
                }
            }
        }
        let fresh = collect_known_secret_literals(&self.state);
        if let Ok(mut guard) = self.secret_cache.lock() {
            *guard = Some((Instant::now(), fresh.clone()));
        }
        fresh
    }

    fn call_rpc(&self, method: String, params: Value) -> BoxFuture<Result<Value, String>> {
        let state = self.state.clone();
        Box::pin(async move { dispatch_remote_rpc(state, method, params).await })
    }

    fn start_stream_rpc(
        &self,
        method: String,
        params: Value,
        on_event: StreamEventSink,
    ) -> BoxFuture<Result<Value, String>> {
        let state = self.state.clone();
        Box::pin(async move { dispatch_remote_stream_rpc(state, method, params, on_event).await })
    }

    fn read_artifact(&self, session_id: &str, sha256: &str) -> Result<ArtifactResponse, String> {
        self.state
            .artifacts
            .read_artifact(&self.state.db, session_id, sha256)
            .map(|(mime, bytes)| ArtifactResponse { mime, bytes })
            .map_err(|err| err.to_string())
    }

    fn resolve_static_asset(&self, path: &str) -> Option<StaticAsset> {
        let clean = path.trim_start_matches('/');
        let normalized = if clean.is_empty() {
            "index.html"
        } else {
            clean
        };

        if let Some(ref handle) = self.app_handle {
            if let Some(asset) = handle.asset_resolver().get(normalized.to_string()) {
                let mime = known_mime_from_path(normalized)
                    .map(str::to_string)
                    .unwrap_or(asset.mime_type);
                return Some(StaticAsset {
                    mime,
                    bytes: asset.bytes,
                });
            }
        }

        // Custom static PWA dir (e.g. `seri-daemon --static-dir /opt/seri/dist`) + dev fallback.
        let mut search_bases: Vec<PathBuf> = Vec::new();
        if let Ok(custom_dir) = std::env::var("SERI_REMOTE_STATIC_DIR") {
            let trimmed = custom_dir.trim();
            if !trimmed.is_empty() {
                search_bases.push(PathBuf::from(trimmed));
            }
        }
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        search_bases.push(manifest_dir.join("../dist"));
        search_bases.push(manifest_dir.join("../public"));

        for base in search_bases {
            let candidate = base.join(normalized);
            if candidate.is_file() {
                if let Ok(canon_base) = base.canonicalize() {
                    if let Ok(canon_file) = candidate.canonicalize() {
                        if canon_file.starts_with(&canon_base) {
                            if let Ok(bytes) = std::fs::read(&canon_file) {
                                return Some(StaticAsset {
                                    mime: mime_from_path(normalized).to_string(),
                                    bytes,
                                });
                            }
                        }
                    }
                }
            }
        }

        None
    }

    fn on_status_changed(&self, status: RemoteHostStatus) {
        self.state
            .emit_ui_event(REMOTE_STATUS_CHANGED_EVENT, &status);
    }
}

fn known_mime_from_path(path: &str) -> Option<&'static str> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".html") {
        Some("text/html; charset=utf-8")
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        Some("application/javascript; charset=utf-8")
    } else if lower.ends_with(".css") {
        Some("text/css; charset=utf-8")
    } else if lower.ends_with(".webmanifest") {
        Some("application/manifest+json; charset=utf-8")
    } else if lower.ends_with(".json") {
        Some("application/json; charset=utf-8")
    } else if lower.ends_with(".svg") {
        Some("image/svg+xml")
    } else if lower.ends_with(".png") {
        Some("image/png")
    } else if lower.ends_with(".ico") {
        Some("image/x-icon")
    } else if lower.ends_with(".woff2") {
        Some("font/woff2")
    } else if lower.ends_with(".woff") {
        Some("font/woff")
    } else {
        None
    }
}

fn mime_from_path(path: &str) -> &'static str {
    known_mime_from_path(path).unwrap_or("application/octet-stream")
}

fn to_json<T: Serialize>(value: T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|err| err.to_string())
}

fn req_field<T: DeserializeOwned>(params: &Value, key: &str) -> Result<T, String> {
    let val = params
        .get(key)
        .cloned()
        .ok_or_else(|| format!("Missing required parameter '{key}'."))?;
    serde_json::from_value(val).map_err(|err| format!("Invalid parameter '{key}': {err}"))
}

fn opt_field<T: DeserializeOwned>(params: &Value, key: &str) -> Result<Option<T>, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(val) => serde_json::from_value(val.clone())
            .map(Some)
            .map_err(|err| format!("Invalid parameter '{key}': {err}")),
    }
}

async fn blocking<T, F>(state: &AppState, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(AppState) -> Result<T, String> + Send + 'static,
{
    let cloned = state.clone();
    tokio::task::spawn_blocking(move || f(cloned))
        .await
        .map_err(|err| format!("Background task failed: {err}"))?
}

pub(crate) async fn dispatch_remote_stream_rpc_public(
    state: AppState,
    method: String,
    params: Value,
    on_event: StreamEventSink,
) -> Result<Value, String> {
    dispatch_remote_stream_rpc(state, method, params, on_event).await
}

pub(crate) async fn dispatch_remote_rpc_public(
    state: AppState,
    method: String,
    params: Value,
) -> Result<Value, String> {
    dispatch_remote_rpc(state, method, params).await
}

async fn dispatch_remote_stream_rpc(
    state: AppState,
    method: String,
    params: Value,
    on_event: StreamEventSink,
) -> Result<Value, String> {
    match method.as_str() {
        "send_chat_message" => {
            let input: SendChatInput = req_field(&params, "input")?;
            let transcript = send_chat_message_impl(&state, input, move |event| {
                if let Ok(val) = serde_json::to_value(&event) {
                    on_event(val);
                }
            })
            .await?;
            to_json(transcript)
        }
        other => Err(format!("Unsupported streaming method '{other}'.")),
    }
}

async fn dispatch_remote_rpc(
    state: AppState,
    method: String,
    params: Value,
) -> Result<Value, String> {
    match method.as_str() {
        "app_info" => to_json(app_info()),
        "list_projects" => {
            let include_archived: bool = opt_field(&params, "includeArchived")?.unwrap_or(false);
            let list = blocking(&state, move |s| {
                s.db.list_projects(include_archived)
                    .map_err(|err| err.to_string())
            })
            .await?;
            to_json(list)
        }
        "create_project" => {
            let input: CreateProjectInput = req_field(&params, "input")?;
            let project = blocking(&state, move |s| {
                s.db.create_project(input).map_err(|err| err.to_string())
            })
            .await?;
            to_json(project)
        }
        "list_sessions" => {
            let project_id: String = req_field(&params, "projectId")?;
            let list = blocking(&state, move |s| {
                s.db.list_sessions(&project_id)
                    .map_err(|err| err.to_string())
            })
            .await?;
            to_json(list)
        }
        "create_session" => {
            let input: CreateSessionInput = req_field(&params, "input")?;
            let session = blocking(&state, move |s| {
                s.db.create_session(input).map_err(|err| err.to_string())
            })
            .await?;
            to_json(session)
        }
        "create_agent_session" => {
            let input: CreateAgentSessionRequest = req_field(&params, "input")?;
            let session = blocking(&state, move |s| create_agent_session_impl(&s, input)).await?;
            to_json(session)
        }
        "delete_session" => {
            let id: String = req_field(&params, "id")?;
            crate::commands::delete_session_impl(&state, &id).await?;
            Ok(Value::Null)
        }
        "load_session_transcript" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let view = blocking(&state, move |s| {
                load_session_transcript_impl(&s, &session_id)
            })
            .await?;
            to_json(view)
        }
        "cancel_turn" => {
            let session_id: String = req_field(&params, "sessionId")?;
            to_json(cancel_turn_impl(&state, &session_id).await)
        }
        "list_queued_messages" => {
            let session_id: String = req_field(&params, "sessionId")?;
            to_json(list_queued_messages_impl(&state, &session_id))
        }
        "enqueue_chat_message" => {
            let input: EnqueueChatMessageInput = req_field(&params, "input")?;
            let queued = blocking(&state, move |s| enqueue_chat_message_impl(&s, input)).await?;
            to_json(queued)
        }
        "update_queued_message" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let message_id: String = req_field(&params, "messageId")?;
            let text: String = req_field(&params, "text")?;
            let updated = blocking(&state, move |s| {
                update_queued_message_impl(&s, &session_id, &message_id, &text)
            })
            .await?;
            to_json(updated)
        }
        "remove_queued_message" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let message_id: String = req_field(&params, "messageId")?;
            let removed = blocking(&state, move |s| {
                remove_queued_message_impl(&s, &session_id, &message_id)
            })
            .await?;
            to_json(removed)
        }
        "pop_next_queued_message" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let next = blocking(&state, move |s| {
                Ok(pop_next_queued_message_impl(&s, &session_id))
            })
            .await?;
            to_json(next)
        }
        "send_queued_message_early" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let message_id: String = req_field(&params, "messageId")?;
            let res = send_queued_message_early_impl(&state, &session_id, &message_id).await?;
            to_json(res)
        }
        "compact_session" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let instructions: Option<String> = opt_field(&params, "instructions")?;
            let res = compact_session_impl(&state, &session_id, instructions).await?;
            to_json(res)
        }
        "fork_session" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let up_to_seq: u32 = req_field(&params, "upToSeq")?;
            let new_title: Option<String> = opt_field(&params, "newTitle")?;
            let forked = blocking(&state, move |s| {
                fork_session_impl(&s, &session_id, up_to_seq, new_title)
            })
            .await?;
            to_json(forked)
        }
        "update_session_title" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let title: String = req_field(&params, "title")?;
            let updated = blocking(&state, move |s| {
                update_session_title_impl(&s, &session_id, title)
            })
            .await?;
            to_json(updated)
        }
        "update_session_route" => {
            let input: UpdateSessionRouteInput = req_field(&params, "input")?;
            let updated = blocking(&state, move |s| {
                let credential_kind = input
                    .credential_kind
                    .map(crate::chat::credential_kind_to_str);
                let reasoning_effort = input
                    .reasoning_effort
                    .map(crate::chat::routing::reasoning_effort_to_str);
                s.db.set_session_route_and_cascade(
                    &input.session_id,
                    input.provider_id.as_deref(),
                    input.model_id.as_deref(),
                    credential_kind,
                    input.credential_id.as_deref(),
                    reasoning_effort,
                    input.inherit_from_parent,
                )
                .map_err(|err| err.to_string())
            })
            .await?;
            to_json(updated)
        }
        "update_session_metadata" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let input: UpdateSessionMetadataInput = req_field(&params, "input")?;
            let updated = blocking(&state, move |s| {
                s.db.update_session_metadata(&session_id, input)
                    .map_err(|err| err.to_string())
            })
            .await?;
            to_json(updated)
        }
        "mark_session_read" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let include_children: bool = opt_field(&params, "includeChildren")?.unwrap_or(false);
            let res = blocking(&state, move |s| {
                s.db.mark_session_read(&session_id, include_children)
                    .map_err(|err| err.to_string())
            })
            .await?;
            to_json(res)
        }
        "mark_project_read" => {
            let project_id: String = req_field(&params, "projectId")?;
            let res = blocking(&state, move |s| {
                s.db.mark_project_read(&project_id)
                    .map_err(|err| err.to_string())
            })
            .await?;
            to_json(res)
        }
        "mark_all_sessions_read" => {
            let res = blocking(&state, move |s| {
                s.db.mark_all_sessions_read().map_err(|err| err.to_string())
            })
            .await?;
            to_json(res)
        }
        "reorder_sessions" => {
            let project_id: String = req_field(&params, "projectId")?;
            let ordered_ids: Vec<String> = req_field(&params, "orderedSessionIds")?;
            let res = blocking(&state, move |s| {
                s.db.reorder_sessions(&project_id, &ordered_ids)
                    .map_err(|err| err.to_string())
            })
            .await?;
            to_json(res)
        }
        "generate_session_title" => {
            let input: GenerateSessionTitleInput = req_field(&params, "input")?;
            let updated = generate_session_title_impl(&state, input).await?;
            to_json(updated)
        }
        "attach_session_image" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let bytes_base64: String = req_field(&params, "bytesBase64")?;
            let attached = blocking(&state, move |s| {
                attach_session_image_impl(&s, &session_id, bytes_base64)
            })
            .await?;
            to_json(attached)
        }
        "search_messages" => {
            let project_id: Option<String> = opt_field(&params, "projectId")?;
            let query: String = req_field(&params, "query")?;
            let limit: Option<u32> = opt_field(&params, "limit")?;
            let hits = blocking(&state, move |s| {
                s.db.search_messages(project_id.as_deref(), &query, limit.unwrap_or(0))
                    .map_err(|err| err.to_string())
            })
            .await?;
            to_json(hits)
        }
        "list_provider_statuses" => {
            let list = blocking(&state, |s| list_provider_statuses_impl(&s)).await?;
            to_json(list)
        }
        "list_credential_accounts" => {
            let overview = blocking(&state, |s| list_credential_accounts_impl(&s)).await?;
            to_json(overview)
        }
        "list_local_endpoints" => {
            let list = blocking(&state, |s| {
                s.db.list_local_endpoints().map_err(|err| err.to_string())
            })
            .await?;
            to_json(list)
        }
        "list_catalog_models" => {
            let refresh_remote: bool = opt_field(&params, "refreshRemote")?.unwrap_or(false);
            let models = list_catalog_models_impl(&state, refresh_remote).await?;
            to_json(models)
        }
        "get_model_visibility" => {
            let vis = blocking(&state, |s| get_model_visibility_impl(&s)).await?;
            to_json(vis)
        }
        "get_permission_policy" => {
            let project_id: Option<String> = opt_field(&params, "projectId")?;
            let policy = blocking(&state, move |s| {
                get_permission_policy_impl(&s, project_id.as_deref())
            })
            .await?;
            to_json(policy)
        }
        "get_session_permission_mode" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let mode = blocking(&state, move |s| {
                get_session_permission_mode_impl(&s, &session_id)
            })
            .await?;
            to_json(mode)
        }
        "resolve_interrupt" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let interrupt_id: String = req_field(&params, "interruptId")?;
            let response: InterruptResponse = req_field(&params, "response")?;
            resolve_interrupt_impl(&state, &session_id, &interrupt_id, response).await?;
            Ok(Value::Null)
        }
        "list_checkpoints" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let list = blocking(&state, move |s| list_checkpoints_impl(&s, &session_id)).await?;
            to_json(list)
        }
        "list_session_plans" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let plans = blocking(&state, move |s| list_session_plans_impl(&s, &session_id)).await?;
            to_json(plans)
        }
        "decide_plan" => {
            let plan_id: String = req_field(&params, "planId")?;
            let status: PlanStatus = req_field(&params, "status")?;
            let feedback: Option<String> = opt_field(&params, "feedback")?;
            let updated = blocking(&state, move |s| {
                decide_plan_impl(&s, &plan_id, status, feedback)
            })
            .await?;
            to_json(updated)
        }
        "list_pending_reviews" => {
            let list = blocking(&state, |s| list_pending_reviews_impl(&s)).await?;
            to_json(list)
        }
        "approve_review_proposal" => {
            let id: String = req_field(&params, "id")?;
            let edited: Option<String> = opt_field(&params, "editedContent")?;
            let expected_sha: Option<String> = opt_field(&params, "expectedBaseSha256")?;
            approve_review_proposal_impl(&state, &id, edited, expected_sha).await?;
            Ok(Value::Null)
        }
        "reject_review_proposal" => {
            let id: String = req_field(&params, "id")?;
            blocking(&state, move |s| reject_review_proposal_impl(&s, &id)).await?;
            Ok(Value::Null)
        }
        "get_memory_contents" => {
            let project_id: Option<String> = opt_field(&params, "projectId")?;
            let view = blocking(&state, move |s| {
                get_memory_contents_impl(&s, project_id.as_deref())
            })
            .await?;
            to_json(view)
        }
        "save_memory_content" => {
            let scope: String = req_field(&params, "scope")?;
            let project_id: Option<String> = opt_field(&params, "projectId")?;
            let content: String = req_field(&params, "content")?;
            blocking(&state, move |s| {
                save_memory_content_impl(&s, &scope, project_id.as_deref(), &content)
            })
            .await?;
            Ok(Value::Null)
        }
        "get_archivist_config" => {
            let cfg = blocking(&state, |s| get_archivist_config_impl(&s)).await?;
            to_json(cfg)
        }
        "list_memory_auto_writes" => {
            let list = blocking(&state, |s| list_memory_auto_writes_impl(&s)).await?;
            to_json(list)
        }
        "get_policy_overview" => {
            let tier: ModelTier = req_field(&params, "tier")?;
            let overview = blocking(&state, move |s| get_policy_overview_impl(&s, tier)).await?;
            to_json(overview)
        }
        "list_active_skills" => {
            let project_id: String = req_field(&params, "projectId")?;
            let skills =
                blocking(&state, move |s| list_active_skills_impl(&s, &project_id)).await?;
            to_json(skills)
        }
        "list_plugins" => {
            let project_id: Option<String> = opt_field(&params, "projectId")?;
            let list = blocking(&state, move |s| {
                list_plugins_impl(&s, project_id.as_deref())
            })
            .await?;
            to_json(list)
        }
        "list_mcp_servers" => {
            let project_id: String = req_field(&params, "projectId")?;
            let list = blocking(&state, move |s| list_mcp_servers_impl(&s, &project_id)).await?;
            to_json(list)
        }
        "list_schedules" => {
            let project_id: Option<String> = opt_field(&params, "projectId")?;
            let list = blocking(&state, move |s| {
                crate::automation::list_schedules_impl(&s, project_id.as_deref())
            })
            .await?;
            to_json(list)
        }
        "list_schedule_runs" => {
            let schedule_id: String = req_field(&params, "scheduleId")?;
            let limit: Option<u32> = opt_field(&params, "limit")?;
            let list = blocking(&state, move |s| {
                crate::automation::list_schedule_runs_impl(&s, &schedule_id, limit)
            })
            .await?;
            to_json(list)
        }
        "list_connectors_overview" => {
            let overview = blocking(&state, |s| {
                crate::connectors::list_connectors_overview_impl(&s)
            })
            .await?;
            to_json(overview)
        }
        "list_tree_blueprints" => {
            let list =
                blocking(&state, |s| crate::connectors::list_tree_blueprints_impl(&s)).await?;
            to_json(list)
        }
        "send_session_mail" => {
            let input: SendSessionMailRequest = req_field(&params, "input")?;
            let res = blocking(&state, move |s| send_session_mail_impl(&s, input)).await?;
            to_json(res)
        }
        "list_session_mail" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let status: Option<MailboxMessageStatus> = opt_field(&params, "status")?;
            let limit: Option<u32> = opt_field(&params, "limit")?;
            let list = blocking(&state, move |s| {
                list_session_mail_impl(&s, &session_id, status, limit)
            })
            .await?;
            to_json(list)
        }
        "list_session_mail_activity" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let limit: Option<u32> = opt_field(&params, "limit")?;
            let list = blocking(&state, move |s| {
                list_session_mail_activity_impl(&s, &session_id, limit)
            })
            .await?;
            to_json(list)
        }
        "get_desktop_preferences" => {
            let prefs = blocking(&state, |s| get_desktop_preferences_impl(&s)).await?;
            to_json(prefs)
        }
        "get_recovery_state" => {
            let snap = blocking(&state, |s| Ok(get_recovery_state_impl(&s))).await?;
            to_json(snap)
        }
        "list_background_processes" => {
            let session_id: Option<String> = opt_field(&params, "sessionId")?;
            let mut list = crate::terminal::list_projected_bg_processes(&state.terminals);
            if let Some(sid) = session_id {
                list.retain(|p| p.session_id == sid);
            }
            to_json(list)
        }
        "get_background_process_logs" => {
            let process_id: String = req_field(&params, "processId")?;
            let tail_lines: Option<u32> = opt_field(&params, "tailLines")?;
            let logs =
                crate::terminal::get_projected_bg_logs(&state.terminals, &process_id, tail_lines)?;
            to_json(logs)
        }
        "get_persistent_run_by_session" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let run = blocking(&state, move |s| {
                crate::persistent::get_persistent_run_by_session_impl(&s, &session_id)
            })
            .await?;
            to_json(run)
        }
        "start_persistent_run" => {
            let input: crate::persistent::StartPersistentRunInput = req_field(&params, "input")?;
            let run = crate::persistent::start_persistent_run_impl(&state, None, input).await?;
            to_json(run)
        }
        "get_swarm_run_by_session" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let run = blocking(&state, move |s| {
                crate::swarm::get_swarm_run_by_session_impl(&s, &session_id)
            })
            .await?;
            to_json(run)
        }
        "run_swarm" => {
            let input: crate::swarm::RunSwarmInput = req_field(&params, "input")?;
            let run = crate::swarm::run_swarm_impl(&state, None, input).await?;
            to_json(run)
        }
        "get_execution_environments" => {
            let project_id: String = req_field(&params, "projectId")?;
            let view = blocking(&state, move |s| {
                crate::mesh::get_execution_environments_impl(&s, &project_id)
            })
            .await?;
            to_json(view)
        }
        "refresh_mesh_capabilities" => {
            let project_id: String = req_field(&params, "projectId")?;
            let view = crate::mesh::refresh_mesh_capabilities_impl(&state, &project_id).await?;
            to_json(view)
        }
        "update_session_execution_target" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let input: seri_storage::models::UpdateSessionExecutionTargetInput =
                req_field(&params, "input")?;
            let outcome = blocking(&state, move |s| {
                crate::mesh::update_session_execution_target_impl(&s, &session_id, input)
            })
            .await?;
            to_json(outcome)
        }
        "fork_session_to_environment" => {
            let session_id: String = req_field(&params, "sessionId")?;
            let target_device_id: Option<String> = opt_field(&params, "targetDeviceId")?;
            let isolation_mode: Option<seri_storage::models::WorkspaceIsolationMode> =
                opt_field(&params, "isolationMode")?;
            let new_title: Option<String> = opt_field(&params, "newTitle")?;
            let forked = blocking(&state, move |s| {
                crate::mesh::fork_session_to_environment_impl(
                    &s,
                    &session_id,
                    target_device_id,
                    isolation_mode,
                    new_title,
                )
            })
            .await?;
            to_json(forked)
        }
        "mesh_fetch_project_file" => {
            let device_id: String = req_field(&params, "deviceId")?;
            let project_id: String = req_field(&params, "projectId")?;
            let relative_path: String = req_field(&params, "relativePath")?;
            let max_bytes: Option<u32> = opt_field(&params, "maxBytes")?;
            let file = crate::mesh::mesh_fetch_project_file_impl(
                &state,
                &device_id,
                &project_id,
                &relative_path,
                max_bytes,
            )
            .await?;
            to_json(file)
        }
        "mesh_proxy_local_model" => {
            let device_id: String = req_field(&params, "deviceId")?;
            let endpoint_id: Option<String> = opt_field(&params, "endpointId")?;
            let path: String = req_field(&params, "path")?;
            let body_json: String = opt_field(&params, "bodyJson")?.unwrap_or_default();
            let res = crate::mesh::mesh_proxy_local_model_impl(
                &state,
                &device_id,
                endpoint_id,
                path,
                body_json,
            )
            .await?;
            to_json(res)
        }
        "get_arena_run" => {
            let run_id: String = req_field(&params, "runId")?;
            let run = blocking(&state, move |s| {
                Ok(crate::arena::get_arena_run_impl(&s, &run_id))
            })
            .await?;
            to_json(run)
        }
        "list_reflexes" => {
            let project_id: Option<String> = opt_field(&params, "projectId")?;
            let list = blocking(&state, move |s| {
                crate::reflex::list_reflexes_impl(&s, project_id.as_deref())
            })
            .await?;
            to_json(list)
        }
        "list_reflex_runs" => {
            let reflex_id: String = req_field(&params, "reflexId")?;
            let limit: Option<u32> = opt_field(&params, "limit")?;
            let list = blocking(&state, move |s| {
                crate::reflex::list_reflex_runs_impl(&s, &reflex_id, limit)
            })
            .await?;
            to_json(list)
        }
        "get_lsp_status" => to_json(state.lsp.status().await),
        "get_browser_runtime_status" => to_json(state.browser.status().await),
        "list_external_runtimes" => to_json(state.acp.list_statuses(&state.db).await),
        "test_custom_acp_agent" => {
            let input: crate::acp::CustomAcpAgentInput = req_field(&params, "input")?;
            to_json(state.acp.test_custom_acp_agent(&input).await?)
        }
        "add_custom_acp_agent" => {
            let input: crate::acp::CustomAcpAgentInput = req_field(&params, "input")?;
            to_json(state.acp.add_custom_acp_agent(&state, &input).await?)
        }
        "remove_custom_acp_agent" => {
            let runtime_id: String = req_field(&params, "runtimeId")?;
            to_json(
                state
                    .acp
                    .remove_custom_acp_agent(&state, &runtime_id)
                    .await?,
            )
        }
        "get_voice_config" => to_json(crate::voice::get_voice_config_impl(&state).await?),
        "get_voice_session_state" => {
            to_json(crate::voice::get_voice_session_state_impl(&state).await)
        }
        "get_web_search_config" => {
            let cfg = blocking(&state, |s| get_web_search_config_impl(&s)).await?;
            to_json(cfg)
        }
        "get_subagent_role_routes" => {
            let routes = blocking(&state, |s| get_subagent_role_routes_impl(&s)).await?;
            to_json(routes)
        }
        "get_trajectory_config" => {
            let cfg = blocking(&state, |s| Ok(get_trajectory_config_impl(&s))).await?;
            to_json(cfg)
        }
        "get_trajectory_stats" => {
            let stats = blocking(&state, |s| get_trajectory_stats_impl(&s)).await?;
            to_json(stats)
        }
        "create_preview_tunnel" => {
            let input: seri_remote::CreatePreviewTunnelInput = req_field(&params, "input")?;
            let view = crate::preview_tunnel::create_preview_tunnel_impl(&state, input).await?;
            to_json(view)
        }
        "list_preview_tunnels" => {
            let list = crate::preview_tunnel::list_preview_tunnels_impl(&state).await;
            to_json(list)
        }
        "revoke_preview_tunnel" => {
            let tunnel_id: String = req_field(&params, "tunnelId")?;
            let revoked =
                crate::preview_tunnel::revoke_preview_tunnel_impl(&state, &tunnel_id).await?;
            to_json(revoked)
        }
        "peek_terminal_snapshot" => {
            let terminal_id: String = req_field(&params, "terminalId")?;
            let tail_lines: Option<u32> = opt_field(&params, "tailLines")?;
            let snap = blocking(&state, move |s| {
                crate::preview_tunnel::peek_terminal_snapshot_impl(&s, &terminal_id, tail_lines)
            })
            .await?;
            to_json(snap)
        }
        "get_webauthn_status" => to_json(crate::preview_tunnel::get_webauthn_status_impl(&state)),
        "transcribe_remote_audio" => {
            let audio_b64: String = req_field(&params, "audioB64")?;
            let mime_type: Option<String> = opt_field(&params, "mimeType")?;
            let filename: Option<String> = opt_field(&params, "filename")?;
            let res = crate::preview_tunnel::transcribe_remote_audio_impl(
                &state,
                &audio_b64,
                mime_type.as_deref(),
                filename.as_deref(),
            )
            .await?;
            to_json(res)
        }
        "get_os_watcher_status" => {
            let status = crate::os_watchers::get_os_watcher_status_impl(&state).await;
            to_json(status)
        }
        "send_wake_on_lan" => {
            let mac_address: String = req_field(&params, "macAddress")?;
            let broadcast_addr: Option<String> = opt_field(&params, "broadcastAddr")?;
            let res = tokio::task::spawn_blocking(move || {
                crate::os_watchers::send_wake_on_lan_impl(&mac_address, broadcast_addr.as_deref())
            })
            .await
            .map_err(|err| err.to_string())??;
            to_json(res)
        }
        other => Err(format!("Unsupported remote RPC method '{other}'.")),
    }
}

pub(crate) fn get_remote_host_status_impl(state: &AppState) -> RemoteHostStatus {
    state.remote.status()
}

pub(crate) async fn set_remote_host_enabled_impl(
    state: &AppState,
    enabled: bool,
) -> Result<RemoteHostStatus, String> {
    update_remote_host_config_impl(
        state,
        UpdateRemoteConfigInput {
            enabled: Some(enabled),
            ..Default::default()
        },
    )
    .await
}

pub(crate) async fn update_remote_host_config_impl(
    state: &AppState,
    input: UpdateRemoteConfigInput,
) -> Result<RemoteHostStatus, String> {
    let status = state
        .remote
        .apply_config(input)
        .await
        .map_err(|err| err.to_string())?;
    persist_remote_host_config(&state.db, &status.config)?;
    Ok(status)
}

pub(crate) async fn start_remote_pairing_impl(
    state: &AppState,
) -> Result<RemotePairingChallenge, String> {
    let challenge = state
        .remote
        .start_pairing()
        .await
        .map_err(|err| err.to_string())?;
    let cfg = state.remote.config();
    persist_remote_host_config(&state.db, &cfg)?;
    Ok(challenge)
}

pub(crate) fn cancel_remote_pairing_impl(state: &AppState) {
    state.remote.cancel_pairing();
}

pub(crate) fn confirm_remote_pairing_impl(
    state: &AppState,
    request_id: &str,
    device_name: Option<&str>,
) -> Result<PairedDeviceRecord, String> {
    state
        .remote
        .confirm_pairing(request_id, device_name)
        .map_err(|err| err.to_string())
}

pub(crate) fn reject_remote_pairing_impl(state: &AppState, request_id: &str) -> bool {
    state.remote.reject_pairing(request_id)
}

pub(crate) fn rename_paired_device_impl(
    state: &AppState,
    device_id: &str,
    name: &str,
) -> Result<PairedDeviceRecord, String> {
    state
        .remote
        .rename_device(device_id, name)
        .map_err(|err| err.to_string())
}

pub(crate) fn revoke_paired_device_impl(state: &AppState, device_id: &str) -> Result<bool, String> {
    state
        .remote
        .revoke_device(device_id)
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    #[tokio::test]
    async fn app_remote_bridge_dispatches_real_app_state_commands() {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let bridge = AppRemoteHostBridge::new(state.clone(), None);
        state.remote.set_bridge(bridge.clone());

        let projects = bridge
            .call_rpc(
                "list_projects".to_string(),
                json!({ "includeArchived": false }),
            )
            .await
            .unwrap();
        assert!(projects.as_array().is_some_and(|arr| !arr.is_empty()));

        let created = bridge
            .call_rpc(
                "create_session".to_string(),
                json!({ "input": { "projectId": "general", "title": "Phone chat" } }),
            )
            .await
            .unwrap();
        assert_eq!(created["title"], "Phone chat");
    }

    #[test]
    fn known_mime_from_path_returns_correct_pwa_content_types() {
        assert_eq!(
            known_mime_from_path("manifest.webmanifest"),
            Some("application/manifest+json; charset=utf-8")
        );
        assert_eq!(
            known_mime_from_path("sw.js"),
            Some("application/javascript; charset=utf-8")
        );
        assert_eq!(
            known_mime_from_path("icon-maskable-512.png"),
            Some("image/png")
        );
        assert_eq!(
            known_mime_from_path("data.json"),
            Some("application/json; charset=utf-8")
        );
        assert_eq!(known_mime_from_path("README"), None);
    }
}
