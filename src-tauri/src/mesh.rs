use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_core::TurnEvent;
use seri_storage::models::{
    SessionSummary, SessionWorkspaceMode, UpdateSessionExecutionTargetInput,
    WorkspaceIsolationMode, GENERAL_PROJECT_ID,
};
use seri_storage::redact::redact_text;
use seri_sync::{
    MeshBoxFuture, MeshFetchedFile, MeshNodeRole, MeshOsKind, MeshRequestHandler, MeshStreamSink,
    NodeCapabilities, NodeProjectGitState, TrustedPeerRecord, MAX_MESH_FETCH_BYTES,
};
use specta_typescript::Number;

use crate::chat::{fork_session_impl, SessionTranscriptView};
use crate::remote::{dispatch_remote_rpc_public, dispatch_remote_stream_rpc_public};
use crate::state::AppState;
use crate::sync::{
    default_device_name, ensure_p2p_node, load_sync_transport_config, load_trusted_p2p_peers,
    run_sync_now_impl, SYNC_DATA_PULLED_EVENT,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionEnvironmentOption {
    /// Canonical `sync_device_state.device_id` (or peer `node_id` fallback before first capability exchange).
    pub device_id: String,
    #[serde(default)]
    pub node_id: Option<String>,
    pub name: String,
    pub is_local: bool,
    pub online: bool,
    pub os: MeshOsKind,
    pub role: MeshNodeRole,
    #[serde(default)]
    pub gpu_summary: Option<String>,
    #[serde(default)]
    pub local_models: Vec<String>,
    pub has_local_root: bool,
    #[serde(default)]
    pub git_state: Option<NodeProjectGitState>,
    #[serde(default)]
    #[specta(type = Option<Number>)]
    pub last_seen_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionEnvironmentsView {
    pub self_device_id: String,
    pub self_device_name: String,
    pub sync_configured: bool,
    pub environments: Vec<ExecutionEnvironmentOption>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionTargetUpdateOutcome {
    pub session: SessionSummary,
    pub requires_fork: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SwitchLocalGitBranchResult {
    pub branch: String,
    pub git_state: NodeProjectGitState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MeshProxyLocalModelResponse {
    pub status: u16,
    pub body_json: String,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn run_git_cmd(cwd: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(cwd).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn is_github_connector_connected(state: &AppState) -> bool {
    state
        .db
        .list_connector_accounts()
        .ok()
        .map(|accounts| {
            accounts.iter().any(|acc| {
                acc.connector_id.eq_ignore_ascii_case("github")
                    && acc.enabled
                    && matches!(acc.status.as_str(), "connected" | "active" | "ok")
            })
        })
        .unwrap_or(false)
}

/// Inspects local `.git` repository state for a project without requiring `gh` or network access.
pub fn inspect_project_git_state(state: &AppState, project_id: &str) -> NodeProjectGitState {
    if project_id == GENERAL_PROJECT_ID {
        return NodeProjectGitState {
            project_id: project_id.to_string(),
            has_local_root: false,
            is_git_repo: false,
            current_branch: None,
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            has_remote: false,
            github_connected: false,
        };
    }

    let Ok(Some(project)) = state.db.get_project(project_id) else {
        return NodeProjectGitState {
            project_id: project_id.to_string(),
            has_local_root: false,
            is_git_repo: false,
            current_branch: None,
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            has_remote: false,
            github_connected: false,
        };
    };

    let existing_root = project
        .roots
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists() && p.is_dir());

    let Some(root) = existing_root else {
        return NodeProjectGitState {
            project_id: project_id.to_string(),
            has_local_root: false,
            is_git_repo: false,
            current_branch: None,
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            has_remote: false,
            github_connected: false,
        };
    };

    let is_git_repo = run_git_cmd(&root, &["rev-parse", "--is-inside-work-tree"])
        .is_some_and(|out| out.eq_ignore_ascii_case("true"));

    if !is_git_repo {
        return NodeProjectGitState {
            project_id: project_id.to_string(),
            has_local_root: true,
            is_git_repo: false,
            current_branch: None,
            local_branches: Vec::new(),
            remote_branches: Vec::new(),
            has_remote: false,
            github_connected: false,
        };
    }

    let current_branch = run_git_cmd(&root, &["rev-parse", "--abbrev-ref", "HEAD"])
        .filter(|b| !b.is_empty() && b != "HEAD")
        .or_else(|| {
            run_git_cmd(&root, &["rev-parse", "--short", "HEAD"])
                .filter(|h| !h.is_empty())
                .map(|h| format!("detached@{h}"))
        });

    let local_branches: Vec<String> = run_git_cmd(
        &root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
    )
    .map(|out| {
        out.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .take(40)
            .map(str::to_string)
            .collect()
    })
    .unwrap_or_default();

    let remote_branches: Vec<String> = run_git_cmd(
        &root,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/remotes",
        ],
    )
    .map(|out| {
        out.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && l.contains('/') && !l.ends_with("/HEAD"))
            .take(30)
            .map(str::to_string)
            .collect()
    })
    .unwrap_or_default();

    let has_remote = !remote_branches.is_empty()
        || run_git_cmd(&root, &["remote"]).is_some_and(|out| !out.trim().is_empty());

    NodeProjectGitState {
        project_id: project_id.to_string(),
        has_local_root: true,
        is_git_repo: true,
        current_branch,
        local_branches,
        remote_branches,
        has_remote,
        github_connected: is_github_connector_connected(state),
    }
}

fn collect_local_model_names(state: &AppState) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(endpoints) = state.db.list_local_endpoints() {
        for ep in endpoints {
            if ep.enabled {
                let label = ep.name.trim();
                if !label.is_empty() && !names.iter().any(|n| n == label) {
                    names.push(label.to_string());
                }
            }
        }
    }
    names
}

pub fn build_local_node_capabilities(
    state: &AppState,
    project_id: Option<&str>,
    node_id: Option<String>,
) -> Result<NodeCapabilities, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;

    let role = if state.remote.config().enabled {
        MeshNodeRole::AlwaysOnHost
    } else {
        MeshNodeRole::Workstation
    };

    let mut project_git_states = Vec::new();
    if let Some(pid) = project_id {
        project_git_states.push(inspect_project_git_state(state, pid));
    } else if let Ok(projects) = state.db.list_projects(false) {
        for proj in projects.into_iter().take(24) {
            project_git_states.push(inspect_project_git_state(state, &proj.id));
        }
    }

    Ok(NodeCapabilities {
        device_id: dev.device_id,
        node_id,
        device_name: dev.device_name,
        os: MeshOsKind::current(),
        role,
        online: true,
        on_ac_power: None,
        battery_pct: None,
        gpu_summary: None,
        local_models: collect_local_model_names(state),
        project_git_states,
        updated_at_ms: now_ms(),
    })
}

fn parse_cached_capabilities(state: &AppState) -> Vec<NodeCapabilities> {
    state
        .db
        .list_device_capabilities_cache()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|rec| serde_json::from_str::<NodeCapabilities>(&rec.capabilities_json).ok())
        .collect()
}

pub fn get_execution_environments_impl(
    state: &AppState,
    project_id: &str,
) -> Result<ExecutionEnvironmentsView, String> {
    let local_caps = build_local_node_capabilities(state, Some(project_id), None)?;
    let local_git = local_caps
        .project_git_states
        .iter()
        .find(|g| g.project_id == project_id)
        .cloned();

    let sync_configured = !matches!(
        load_sync_transport_config(state),
        seri_sync::SyncTransportConfig::None
    ) || state
        .db
        .get_sync_device_state()
        .ok()
        .flatten()
        .and_then(|d| d.vault_id)
        .is_some();

    let mut environments = vec![ExecutionEnvironmentOption {
        device_id: local_caps.device_id.clone(),
        node_id: local_caps.node_id.clone(),
        name: local_caps.device_name.clone(),
        is_local: true,
        online: true,
        os: local_caps.os,
        role: local_caps.role,
        gpu_summary: local_caps.gpu_summary.clone(),
        local_models: local_caps.local_models.clone(),
        has_local_root: local_git.as_ref().is_some_and(|g| g.has_local_root),
        git_state: local_git,
        last_seen_ms: Some(local_caps.updated_at_ms),
    }];

    let cached_caps = parse_cached_capabilities(state);
    let peers = load_trusted_p2p_peers(state);

    for peer in peers {
        let matched_cap = cached_caps.iter().find(|c| {
            c.node_id.as_deref() == Some(peer.node_id.as_str()) || c.device_id == peer.node_id
        });
        let (device_id, name, os, role, online, gpu_summary, local_models, git_state) =
            if let Some(cap) = matched_cap {
                let pgit = cap
                    .project_git_states
                    .iter()
                    .find(|g| g.project_id == project_id)
                    .cloned();
                let recently_seen = now_ms().saturating_sub(cap.updated_at_ms) < 5 * 60 * 1_000;
                (
                    cap.device_id.clone(),
                    cap.device_name.clone(),
                    cap.os,
                    cap.role,
                    cap.online && recently_seen,
                    cap.gpu_summary.clone(),
                    cap.local_models.clone(),
                    pgit,
                )
            } else {
                (
                    peer.node_id.clone(),
                    peer.name.clone(),
                    MeshOsKind::Linux,
                    MeshNodeRole::AlwaysOnHost,
                    false,
                    None,
                    Vec::new(),
                    None,
                )
            };

        if device_id == local_caps.device_id {
            continue;
        }

        environments.push(ExecutionEnvironmentOption {
            device_id,
            node_id: Some(peer.node_id.clone()),
            name,
            is_local: false,
            online,
            os,
            role,
            gpu_summary,
            local_models,
            has_local_root: git_state.as_ref().is_some_and(|g| g.has_local_root),
            git_state,
            last_seen_ms: peer.last_seen_ms,
        });
    }

    Ok(ExecutionEnvironmentsView {
        self_device_id: local_caps.device_id,
        self_device_name: local_caps.device_name,
        sync_configured,
        environments,
    })
}

pub async fn refresh_mesh_capabilities_impl(
    state: &AppState,
    project_id: &str,
) -> Result<ExecutionEnvironmentsView, String> {
    let peers = load_trusted_p2p_peers(state);
    if !peers.is_empty() {
        if let Ok(node) = ensure_p2p_node(state, true).await {
            for peer in peers {
                match node
                    .mesh_get_capabilities(&peer, Some(project_id.to_string()))
                    .await
                {
                    Ok(mut cap) => {
                        cap.node_id = Some(peer.node_id.clone());
                        cap.online = true;
                        cap.updated_at_ms = now_ms();
                        if let Ok(json_str) = serde_json::to_string(&cap) {
                            let _ = state
                                .db
                                .upsert_device_capabilities_cache(&cap.device_id, &json_str);
                        }
                    }
                    Err(_) => {
                        // Mark cached entry offline if present without discarding last known metadata.
                        for mut cap in parse_cached_capabilities(state) {
                            if cap.node_id.as_deref() == Some(peer.node_id.as_str()) {
                                cap.online = false;
                                if let Ok(json_str) = serde_json::to_string(&cap) {
                                    let _ = state.db.upsert_device_capabilities_cache(
                                        &cap.device_id,
                                        &json_str,
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    get_execution_environments_impl(state, project_id)
}

pub fn update_session_execution_target_impl(
    state: &AppState,
    session_id: &str,
    input: UpdateSessionExecutionTargetInput,
) -> Result<ExecutionTargetUpdateOutcome, String> {
    let session = state
        .db
        .get_session(session_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Session '{session_id}' not found."))?;

    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;

    let current_effective = session
        .execution_device_id
        .as_deref()
        .unwrap_or(dev.device_id.as_str());

    let next_effective = match &input.execution_device_id {
        Some(Some(id)) if !id.trim().is_empty() => id.trim(),
        Some(None) | Some(Some(_)) => dev.device_id.as_str(),
        None => current_effective,
    };

    let next_ssh_host = match &input.execution_ssh_host {
        Some(opt) => opt.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        None if input.execution_device_id.is_some() => None,
        None => session.execution_ssh_host.as_deref(),
    };

    let switching_host = next_effective != current_effective
        || next_ssh_host != session.execution_ssh_host.as_deref();
    if switching_host {
        let has_messages = !state
            .db
            .load_session_messages(session_id)
            .map_err(|err| err.to_string())?
            .is_empty();

        if has_messages && session.worktree_path.is_some() {
            return Ok(ExecutionTargetUpdateOutcome {
                session,
                requires_fork: true,
                reason: Some(
                    "This conversation has an active local worktree. Fork into a sub-thread on the target device to keep local /undo intact."
                        .to_string(),
                ),
            });
        }

        let sync_configured = !matches!(
            load_sync_transport_config(state),
            seri_sync::SyncTransportConfig::None
        );
        if has_messages
            && !sync_configured
            && (next_effective != dev.device_id || next_ssh_host.is_some())
        {
            return Ok(ExecutionTargetUpdateOutcome {
                session,
                requires_fork: true,
                reason: Some(
                    "Sync is not configured yet. Start a forked sub-thread or enable E2EE sync to hand off conversation history."
                        .to_string(),
                ),
            });
        }
    }

    let updated = state
        .db
        .update_session_execution_target(session_id, input)
        .map_err(|err| err.to_string())?;
    state.sync_runtime.notify_local_change();

    Ok(ExecutionTargetUpdateOutcome {
        session: updated,
        requires_fork: false,
        reason: None,
    })
}

pub fn fork_session_to_environment_impl(
    state: &AppState,
    session_id: &str,
    target_device_id: Option<String>,
    isolation_mode: Option<WorkspaceIsolationMode>,
    new_title: Option<String>,
) -> Result<SessionSummary, String> {
    let stored = state
        .db
        .load_session_messages(session_id)
        .map_err(|err| err.to_string())?;
    let up_to_seq = stored
        .last()
        .and_then(|m| u32::try_from(m.seq).ok())
        .unwrap_or(0);

    let forked = fork_session_impl(state, session_id, up_to_seq, new_title)?;
    let updated = state
        .db
        .update_session_execution_target(
            &forked.id,
            UpdateSessionExecutionTargetInput {
                execution_device_id: Some(target_device_id),
                execution_ssh_host: None,
                isolation_mode,
            },
        )
        .map_err(|err| err.to_string())?;
    state.sync_runtime.notify_local_change();
    Ok(updated)
}

/// Local-only branch switcher for `LocalCheckout` mode (intentionally NOT exposed to remote RPCs).
pub fn switch_local_git_branch_impl(
    state: &AppState,
    project_id: &str,
    branch: &str,
) -> Result<SwitchLocalGitBranchResult, String> {
    let trimmed = branch.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.contains("..")
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_whitespace)
    {
        return Err("Invalid git branch name.".to_string());
    }

    let project = state
        .db
        .get_project(project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{project_id}' not found."))?;

    let root = project
        .roots
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists() && p.is_dir())
        .ok_or_else(|| "Project has no linked local folder on this computer.".to_string())?;

    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(&root).args(["switch", trimmed]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd
        .output()
        .map_err(|err| format!("Failed running git switch: {err}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if stderr.is_empty() {
            format!("Failed switching to branch '{trimmed}'.")
        } else {
            stderr
        });
    }

    let git_state = inspect_project_git_state(state, project_id);
    Ok(SwitchLocalGitBranchResult {
        branch: trimmed.to_string(),
        git_state,
    })
}

pub fn find_peer_for_device_id(state: &AppState, device_id: &str) -> Option<TrustedPeerRecord> {
    let target = device_id.trim();
    if target.is_empty() {
        return None;
    }
    let peers = load_trusted_p2p_peers(state);
    if let Some(direct) = peers.iter().find(|p| p.node_id == target) {
        return Some(direct.clone());
    }
    for cap in parse_cached_capabilities(state) {
        if cap.device_id == target {
            if let Some(ref node_id) = cap.node_id {
                if let Some(found) = peers.iter().find(|p| p.node_id == *node_id) {
                    return Some(found.clone());
                }
            }
        }
    }
    None
}

/// Ensures a local session targeting `GitWorktree` has an isolated worktree bound before turn start.
pub fn ensure_session_worktree_for_isolation(
    state: &AppState,
    session: &SessionSummary,
) -> Result<(), String> {
    if session.isolation_mode != WorkspaceIsolationMode::GitWorktree {
        return Ok(());
    }
    if session.worktree_path.is_some() {
        return Ok(());
    }
    let project = state
        .db
        .get_project(&session.project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{}' not found.", session.project_id))?;
    let Some(root) = project
        .roots
        .iter()
        .map(PathBuf::from)
        .find(|p| p.exists() && p.is_dir())
    else {
        return Ok(());
    };
    let git_state = inspect_project_git_state(state, &session.project_id);
    if !git_state.is_git_repo {
        return Ok(());
    }

    let created = seri_tools::worktree::create_session_worktree(
        &root,
        &state.data_dir,
        &session.project_id,
        &session.id,
    )
    .map_err(|err| err.to_string())?;

    state
        .db
        .update_session_worktree(
            &session.id,
            SessionWorkspaceMode::Worktree,
            Some(&created.worktree_path.to_string_lossy()),
            Some(&created.branch),
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

/// If a session targets a paired remote node (`execution_device_id != self_device_id`),
/// executes a synchronous pre-turn sync barrier over `iroh` and streams the turn from that peer.
/// Returns `Ok(None)` when the session should run locally on this machine.
pub async fn maybe_route_turn_to_mesh<F>(
    state: &AppState,
    session: &SessionSummary,
    input: &crate::chat::SendChatInput,
    on_event: &mut F,
) -> Result<Option<SessionTranscriptView>, String>
where
    F: FnMut(TurnEvent) + Send + 'static,
{
    if let Some(ref ssh_host) = session.execution_ssh_host {
        let trimmed = ssh_host.trim();
        if !trimmed.is_empty() {
            let transcript =
                crate::ssh_tunnel::route_turn_over_ssh_daemon(state, trimmed, input, on_event)
                    .await?;
            return Ok(Some(transcript));
        }
    }

    let Some(ref target_device_id) = session.execution_device_id else {
        return Ok(None);
    };
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    if target_device_id == &dev.device_id {
        return Ok(None);
    }

    let peer = find_peer_for_device_id(state, target_device_id).ok_or_else(|| {
        format!(
            "Target device '{target_device_id}' is not paired or reachable from this machine. Check Settings -> Devices."
        )
    })?;

    let node = ensure_p2p_node(state, true).await?;

    // Explicit synchronous pre-turn sync barrier so the target node owns seq 1..N before starting.
    let _ = run_sync_now_impl(state).await;
    node.mesh_sync_flush(&peer)
        .await
        .map_err(|err| format!("Pre-turn sync barrier failed on '{}': {err}", peer.name))?;

    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel::<TurnEvent>();
    let sink: MeshStreamSink = Arc::new(move |payload| {
        if let Ok(event) = serde_json::from_value::<TurnEvent>(payload) {
            let _ = ev_tx.send(event);
        }
    });

    let params = json!({ "input": input });
    let node_clone = Arc::clone(&node);
    let peer_clone = peer.clone();
    let rpc_fut =
        node_clone.mesh_stream_rpc(&peer_clone, "send_chat_message".to_string(), params, sink);
    tokio::pin!(rpc_fut);

    let result_value = loop {
        tokio::select! {
            Some(ev) = ev_rx.recv() => {
                on_event(ev);
            }
            res = &mut rpc_fut => {
                while let Ok(ev) = ev_rx.try_recv() {
                    on_event(ev);
                }
                break res.map_err(|err| format!("Remote execution on '{}' failed: {err}", peer.name))?;
            }
        }
    };

    let transcript: SessionTranscriptView =
        serde_json::from_value(result_value).map_err(|err| {
            format!(
                "Invalid remote transcript payload from '{}': {err}",
                peer.name
            )
        })?;

    // Pull updated history back immediately so local SQLite converges.
    if let Ok(report) = run_sync_now_impl(state).await {
        if report.applied_ops > 0 {
            state.emit_ui_event(SYNC_DATA_PULLED_EVENT, &report);
        }
    }

    Ok(Some(transcript))
}

pub async fn mesh_fetch_project_file_impl(
    state: &AppState,
    device_id: &str,
    project_id: &str,
    relative_path: &str,
    max_bytes: Option<u32>,
) -> Result<MeshFetchedFile, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    let clamped = max_bytes
        .unwrap_or(MAX_MESH_FETCH_BYTES)
        .clamp(1, MAX_MESH_FETCH_BYTES);

    if device_id == dev.device_id {
        return read_local_project_file_bounded(state, project_id, relative_path, clamped);
    }

    let peer = find_peer_for_device_id(state, device_id)
        .ok_or_else(|| format!("Paired device '{device_id}' not found."))?;
    let node = ensure_p2p_node(state, true).await?;
    node.mesh_fetch_project_file(
        &peer,
        project_id.to_string(),
        relative_path.to_string(),
        Some(clamped),
    )
    .await
    .map_err(|err| err.to_string())
}

pub async fn mesh_proxy_local_model_impl(
    state: &AppState,
    device_id: &str,
    endpoint_id: Option<String>,
    path: String,
    body_json: String,
) -> Result<MeshProxyLocalModelResponse, String> {
    let parsed_body = if body_json.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(&body_json)
            .map_err(|err| format!("Invalid JSON body for local model proxy: {err}"))?
    };
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    if device_id == dev.device_id {
        let (status, body) =
            execute_local_model_proxy_request(state, endpoint_id, path, parsed_body).await?;
        let serialized = serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string());
        return Ok(MeshProxyLocalModelResponse {
            status,
            body_json: serialized,
        });
    }

    let peer = find_peer_for_device_id(state, device_id)
        .ok_or_else(|| format!("Paired device '{device_id}' not found."))?;
    let node = ensure_p2p_node(state, true).await?;
    let (status, body) = node
        .mesh_proxy_local_model(&peer, endpoint_id, path, parsed_body)
        .await
        .map_err(|err| err.to_string())?;
    let serialized = serde_json::to_string(&body).unwrap_or_else(|_| "{}".to_string());
    Ok(MeshProxyLocalModelResponse {
        status,
        body_json: serialized,
    })
}

fn read_local_project_file_bounded(
    state: &AppState,
    project_id: &str,
    relative_path: &str,
    max_bytes: u32,
) -> Result<MeshFetchedFile, String> {
    let rel = relative_path.trim();
    if rel.is_empty() || rel.contains('\0') {
        return Err("Relative file path cannot be empty.".to_string());
    }
    let rel_pb = Path::new(rel);
    if rel_pb.is_absolute()
        || rel_pb
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("File fetch path must be relative to the project workspace.".to_string());
    }

    // Block sensitive secret files from cross-device file fetch.
    let lower = rel.to_ascii_lowercase();
    if lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with("/.env")
        || lower.contains("/.env.")
        || lower.contains("secrets.vault")
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
    {
        return Err("Refusing to transfer secret or key files across devices.".to_string());
    }

    let project = state
        .db
        .get_project(project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{project_id}' not found."))?;
    let roots: Vec<PathBuf> = project.roots.iter().map(PathBuf::from).collect();
    if roots.is_empty() {
        return Err("Project has no local folder linked on this device.".to_string());
    }

    let mut canonical_found = None;
    for root in &roots {
        let candidate = root.join(rel_pb);
        if let Ok(canon) = std::fs::canonicalize(&candidate) {
            if seri_tools::safety::is_inside_roots(&canon, &roots) && canon.is_file() {
                canonical_found = Some(canon);
                break;
            }
        }
    }
    let canon = canonical_found
        .ok_or_else(|| format!("File '{rel}' not found inside project workspace."))?;

    let meta = std::fs::metadata(&canon).map_err(|err| err.to_string())?;
    if meta.len() > u64::from(max_bytes) {
        return Err(format!(
            "File exceeds maximum mesh transfer limit ({} bytes).",
            max_bytes
        ));
    }

    let raw_bytes = std::fs::read(&canon).map_err(|err| err.to_string())?;
    let filename = canon
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file")
        .to_string();

    let (mime, final_bytes) = if let Ok(text) = std::str::from_utf8(&raw_bytes) {
        let redacted = redact_text(text).text;
        (
            "text/plain; charset=utf-8".to_string(),
            redacted.into_bytes(),
        )
    } else {
        ("application/octet-stream".to_string(), raw_bytes)
    };

    let sha256 = blake3::hash(&final_bytes).to_hex().to_string();
    let bytes_len = u32::try_from(final_bytes.len()).unwrap_or(u32::MAX);

    Ok(MeshFetchedFile {
        filename,
        mime,
        bytes_b64: URL_SAFE_NO_PAD.encode(&final_bytes),
        sha256,
        bytes: bytes_len,
    })
}

async fn execute_local_model_proxy_request(
    state: &AppState,
    endpoint_id: Option<String>,
    path: String,
    body_json: Value,
) -> Result<(u16, Value), String> {
    let clean_path = path.trim();
    if !clean_path.starts_with('/') || clean_path.contains("..") || clean_path.contains("://") {
        return Err("Local model proxy path must start with '/' and stay relative.".to_string());
    }
    let endpoints = state
        .db
        .list_local_endpoints()
        .map_err(|err| err.to_string())?;
    let endpoint = match endpoint_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(id) => endpoints
            .into_iter()
            .find(|e| e.id == id && e.enabled)
            .ok_or_else(|| format!("Local model endpoint '{id}' not found or disabled."))?,
        None => endpoints.into_iter().find(|e| e.enabled).ok_or_else(|| {
            "No enabled local model endpoint configured on this device.".to_string()
        })?,
    };

    let base = endpoint.base_url.trim_end_matches('/');
    let url = format!("{base}{clean_path}");
    let parsed = url::Url::parse(&url).map_err(|err| err.to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    let is_loopback = host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !is_loopback {
        return Err(
            "Cross-device local model proxy only forwards to loopback local model servers."
                .to_string(),
        );
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|err| err.to_string())?;

    let resp = if body_json.is_null() {
        client.get(&url).send().await
    } else {
        client.post(&url).json(&body_json).send().await
    }
    .map_err(|err| format!("Local model endpoint unreachable: {err}"))?;

    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap_or_default();
    let parsed_body = serde_json::from_str::<Value>(&text)
        .unwrap_or_else(|_| json!({ "raw": redact_text(&text).text }));
    Ok((status, parsed_body))
}

pub struct AppMeshRequestHandler {
    state: AppState,
}

impl AppMeshRequestHandler {
    pub fn new(state: AppState) -> Arc<Self> {
        Arc::new(Self { state })
    }
}

impl MeshRequestHandler for AppMeshRequestHandler {
    fn get_capabilities(
        &self,
        project_id: Option<String>,
    ) -> MeshBoxFuture<Result<NodeCapabilities, String>> {
        let state = self.state.clone();
        Box::pin(async move {
            let node_id = state
                .sync_runtime
                .p2p_node
                .lock()
                .await
                .as_ref()
                .map(|n| n.node_id());
            tokio::task::spawn_blocking(move || {
                build_local_node_capabilities(&state, project_id.as_deref(), node_id)
            })
            .await
            .map_err(|err| err.to_string())?
        })
    }

    fn sync_flush(&self) -> MeshBoxFuture<Result<i64, String>> {
        let state = self.state.clone();
        Box::pin(async move {
            let report = run_sync_now_impl(&state).await?;
            Ok(report.synced_at_ms)
        })
    }

    fn call_rpc(&self, method: String, mut params: Value) -> MeshBoxFuture<Result<Value, String>> {
        let state = self.state.clone();
        Box::pin(async move {
            seri_remote::enforce_remote_rpc_policy(&method, &mut params)
                .map_err(|err| err.to_string())?;
            let mut result = dispatch_remote_rpc_public(state.clone(), method, params).await?;
            let known = crate::credentials::collect_known_secret_literals(&state);
            seri_remote::sanitize_remote_json(&mut result, &known);
            Ok(result)
        })
    }

    fn start_stream_rpc(
        &self,
        method: String,
        mut params: Value,
        on_event: MeshStreamSink,
    ) -> MeshBoxFuture<Result<Value, String>> {
        let state = self.state.clone();
        Box::pin(async move {
            seri_remote::enforce_remote_rpc_policy(&method, &mut params)
                .map_err(|err| err.to_string())?;
            let known = Arc::new(crate::credentials::collect_known_secret_literals(&state));
            let known_for_stream = Arc::clone(&known);
            let wrapped_sink: seri_remote::StreamEventSink = Arc::new(move |mut ev| {
                seri_remote::sanitize_remote_json(&mut ev, &known_for_stream);
                on_event(ev);
            });
            let mut result =
                dispatch_remote_stream_rpc_public(state, method, params, wrapped_sink).await?;
            seri_remote::sanitize_remote_json(&mut result, &known);
            Ok(result)
        })
    }

    fn proxy_local_model(
        &self,
        endpoint_id: Option<String>,
        path: String,
        body_json: Value,
    ) -> MeshBoxFuture<Result<(u16, Value), String>> {
        let state = self.state.clone();
        Box::pin(async move {
            execute_local_model_proxy_request(&state, endpoint_id, path, body_json).await
        })
    }

    fn fetch_project_file(
        &self,
        project_id: String,
        relative_path: String,
        max_bytes: u32,
    ) -> MeshBoxFuture<Result<MeshFetchedFile, String>> {
        let state = self.state.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                read_local_project_file_bounded(&state, &project_id, &relative_path, max_bytes)
            })
            .await
            .map_err(|err| err.to_string())?
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use seri_storage::models::{CreateProjectInput, CreateSessionInput};
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    #[test]
    fn inspect_git_state_distinguishes_general_non_git_and_git_repo() {
        let data_dir = tempdir().unwrap();
        let non_git_dir = tempdir().unwrap();
        let git_dir = tempdir().unwrap();

        // Initialize a real local git repo (no gh, no remote required).
        let init = Command::new("git")
            .arg("-C")
            .arg(git_dir.path())
            .args(["init", "-b", "main"])
            .output()
            .unwrap();
        assert!(init.status.success());
        Command::new("git")
            .arg("-C")
            .arg(git_dir.path())
            .args(["config", "user.email", "test@seri.local"])
            .output()
            .unwrap();
        Command::new("git")
            .arg("-C")
            .arg(git_dir.path())
            .args(["config", "user.name", "Seri Test"])
            .output()
            .unwrap();
        std::fs::write(git_dir.path().join("README.md"), "hello\n").unwrap();
        Command::new("git")
            .arg("-C")
            .arg(git_dir.path())
            .args(["add", "."])
            .output()
            .unwrap();
        Command::new("git")
            .arg("-C")
            .arg(git_dir.path())
            .args(["commit", "-m", "init"])
            .output()
            .unwrap();

        let state = AppState::init_with_secrets(
            data_dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();

        // General has no root and no git state.
        let general_git = inspect_project_git_state(&state, GENERAL_PROJECT_ID);
        assert!(!general_git.has_local_root);
        assert!(!general_git.is_git_repo);

        // Non-git folder has local root but is_git_repo == false.
        let non_git_proj = state
            .db
            .create_project(CreateProjectInput {
                name: "Docs".to_string(),
                roots: vec![non_git_dir.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let non_git = inspect_project_git_state(&state, &non_git_proj.id);
        assert!(non_git.has_local_root);
        assert!(!non_git.is_git_repo);
        assert!(non_git.current_branch.is_none());

        // Git repo has local root, is_git_repo == true, branch == main, without needing gh!
        let git_proj = state
            .db
            .create_project(CreateProjectInput {
                name: "Repo".to_string(),
                roots: vec![git_dir.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let git_state = inspect_project_git_state(&state, &git_proj.id);
        assert!(git_state.has_local_root);
        assert!(git_state.is_git_repo);
        assert_eq!(git_state.current_branch.as_deref(), Some("main"));
        assert!(git_state.local_branches.contains(&"main".to_string()));
        assert!(!git_state.has_remote);
        assert!(!git_state.github_connected);

        // Check environments view includes canonical self device id.
        let env_view = get_execution_environments_impl(&state, &git_proj.id).unwrap();
        assert_eq!(env_view.environments.len(), 1);
        assert!(env_view.environments[0].is_local);
        assert_eq!(env_view.environments[0].device_id, env_view.self_device_id);
        assert!(env_view.environments[0]
            .git_state
            .as_ref()
            .is_some_and(|g| g.is_git_repo));
    }

    #[test]
    fn switching_environment_mid_session_without_sync_prompts_fork() {
        let data_dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            data_dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Mid-session".to_string()),
            })
            .unwrap();
        state
            .db
            .append_session_message(
                &session.id,
                "user",
                &json!({"role":"user","parts":[{"type":"text","text":"hello"}]}),
                "hello",
                1000,
            )
            .unwrap();

        let outcome = update_session_execution_target_impl(
            &state,
            &session.id,
            UpdateSessionExecutionTargetInput {
                execution_device_id: Some(Some("dev-mac-mini".to_string())),
                execution_ssh_host: None,
                isolation_mode: None,
            },
        )
        .unwrap();
        assert!(outcome.requires_fork);
        assert!(outcome.reason.is_some());

        // Forking to target environment succeeds cleanly and binds canonical device id.
        let forked = fork_session_to_environment_impl(
            &state,
            &session.id,
            Some("dev-mac-mini".to_string()),
            Some(WorkspaceIsolationMode::GitWorktree),
            Some("Mac Mini branch".to_string()),
        )
        .unwrap();
        assert_eq!(
            forked.parent_session_id.as_deref(),
            Some(session.id.as_str())
        );
        assert_eq!(forked.execution_device_id.as_deref(), Some("dev-mac-mini"));
        assert_eq!(forked.isolation_mode, WorkspaceIsolationMode::GitWorktree);
    }

    #[test]
    fn mesh_file_fetch_blocks_env_and_traversal() {
        let data_dir = tempdir().unwrap();
        let proj_dir = tempdir().unwrap();
        std::fs::write(proj_dir.path().join(".env"), "SECRET=123").unwrap();
        std::fs::write(proj_dir.path().join("notes.txt"), "safe note").unwrap();

        let state = AppState::init_with_secrets(
            data_dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let proj = state
            .db
            .create_project(CreateProjectInput {
                name: "Bounded".to_string(),
                roots: vec![proj_dir.path().to_string_lossy().to_string()],
            })
            .unwrap();

        assert!(read_local_project_file_bounded(&state, &proj.id, ".env", 1024).is_err());
        assert!(read_local_project_file_bounded(&state, &proj.id, "../secret", 1024).is_err());
        let ok = read_local_project_file_bounded(&state, &proj.id, "notes.txt", 1024).unwrap();
        assert_eq!(ok.filename, "notes.txt");
        assert_eq!(ok.bytes, 9);
    }
}
