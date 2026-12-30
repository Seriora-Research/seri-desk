use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use seri_storage::Database;
use seri_terminal::{
    CreateTerminalRequest, ShellProfile, TerminalError, TerminalKind, TerminalManager,
    TerminalMeta, TerminalReadRequest, TerminalReadView, TerminalScope, TerminalSignal,
    TerminalSize, TerminalStreamEvent, TerminalStreamSink,
};
use seri_tools::{
    terminal_meta_to_bg_summary, BackgroundProcessLogsView, BackgroundProcessSummary,
    TerminalToolConfig,
};
use tauri::ipc::Channel;

use crate::state::AppState;

pub const TERMINALS_UPDATED_EVENT: &str = "seri:terminals-updated";
pub const TERMINAL_CONFIG_SETTING_KEY: &str = "terminal_config";

pub struct TauriTerminalChannelSink {
    channel: Channel<TerminalStreamEvent>,
}

impl TauriTerminalChannelSink {
    pub fn new(channel: Channel<TerminalStreamEvent>) -> Self {
        Self { channel }
    }
}

impl TerminalStreamSink for TauriTerminalChannelSink {
    fn send(&self, event: TerminalStreamEvent) -> Result<(), TerminalError> {
        self.channel
            .send(event)
            .map_err(|err| TerminalError::Closed(format!("IPC channel closed: {err}")))
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalCreateInput {
    pub project_id: String,
    pub session_id: Option<String>,
    pub scope: Option<TerminalScope>,
    pub label: Option<String>,
    pub working_dir: Option<String>,
    pub shell_id: Option<String>,
    pub cols: Option<u16>,
    pub rows: Option<u16>,
}

pub fn load_terminal_config(db: &Database) -> TerminalToolConfig {
    db.get_setting(TERMINAL_CONFIG_SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_value::<TerminalToolConfig>(raw).ok())
        .unwrap_or_default()
}

pub fn save_terminal_config(
    db: &Database,
    cfg: &TerminalToolConfig,
) -> Result<TerminalToolConfig, String> {
    let serialized = serde_json::to_value(cfg).map_err(|err| err.to_string())?;
    db.set_setting(TERMINAL_CONFIG_SETTING_KEY, &serialized)
        .map_err(|err| err.to_string())?;
    Ok(cfg.clone())
}

pub fn list_projected_bg_processes(terminals: &TerminalManager) -> Vec<BackgroundProcessSummary> {
    terminals
        .list(None)
        .into_iter()
        .filter(|m| m.kind == TerminalKind::Task)
        .map(|m| terminal_meta_to_bg_summary(&m))
        .collect()
}

pub fn get_projected_bg_logs(
    terminals: &TerminalManager,
    process_id: &str,
    tail_lines: Option<u32>,
) -> Result<BackgroundProcessLogsView, String> {
    let meta = terminals
        .get_meta(process_id)
        .map_err(|err| err.to_string())?;
    let summary = terminal_meta_to_bg_summary(&meta);
    let snap = terminals
        .read_snapshot(
            process_id,
            None,
            &TerminalReadRequest {
                view: TerminalReadView::Scrollback,
                limit_lines: tail_lines.unwrap_or(120),
                advance_cursor: false,
                ..Default::default()
            },
            &[],
        )
        .map_err(|err| err.to_string())?;
    Ok(BackgroundProcessLogsView {
        summary,
        logs: snap.content,
        truncated: snap.truncated,
    })
}

pub fn list_shells_impl(state: &AppState, refresh: bool) -> Vec<ShellProfile> {
    if refresh {
        state.terminals.invalidate_shell_cache();
    }
    let cfg = load_terminal_config(&state.db);
    state
        .terminals
        .list_available_shells(cfg!(windows), cfg.custom_shell.as_ref())
}

pub fn create_user_terminal_impl(
    state: &AppState,
    input: TerminalCreateInput,
) -> Result<TerminalMeta, String> {
    let cfg = load_terminal_config(&state.db);
    let project = state
        .db
        .get_project(&input.project_id)
        .map_err(|err| err.to_string())?;

    let mut worktree_branch: Option<String> = None;
    let session_worktree_dir = if let Some(ref sid) = input.session_id {
        state
            .db
            .get_session(sid)
            .ok()
            .flatten()
            .and_then(|s| {
                worktree_branch = s.worktree_branch;
                s.worktree_path.map(PathBuf::from)
            })
            .filter(|p| p.is_dir())
    } else {
        None
    };

    let working_dir = input
        .working_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or(session_worktree_dir)
        .or_else(|| {
            project
                .as_ref()
                .and_then(|p| p.roots.first())
                .map(PathBuf::from)
        })
        .filter(|p| p.is_dir())
        .or_else(default_home_dir)
        .ok_or_else(|| "Unable to determine a valid working directory for terminal.".to_string())?;

    let scope = input.scope.unwrap_or_else(|| {
        if input.session_id.is_some() {
            TerminalScope::Session
        } else {
            TerminalScope::Project
        }
    });

    let size = TerminalSize {
        cols: input.cols.unwrap_or(100),
        rows: input.rows.unwrap_or(32),
    };

    state
        .terminals
        .open(CreateTerminalRequest {
            project_id: input.project_id,
            session_id: input.session_id,
            subagent_run_id: None,
            scope,
            kind: TerminalKind::Shell,
            label: input.label,
            working_dir,
            shell_id: input.shell_id.or(cfg.default_shell_id),
            command: None,
            size,
            user_owned: true,
            load_user_profile: true,
            allow_wsl_for_agent: cfg.allow_wsl_for_agent,
            os_containment_enabled: false,
            workspace_roots: project
                .as_ref()
                .map(|p| p.roots.iter().map(PathBuf::from).collect())
                .unwrap_or_default(),
            protected_system_roots: vec![state.data_dir.clone()],
            worker_label: None,
            worktree_branch,
            extra_env: BTreeMap::new(),
            custom_shell: cfg.custom_shell,
        })
        .map_err(|err| err.to_string())
}

pub fn attach_terminal_impl(
    state: &AppState,
    terminal_id: &str,
    cols: u16,
    rows: u16,
    on_event: Channel<TerminalStreamEvent>,
) -> Result<TerminalMeta, String> {
    let sink = Arc::new(TauriTerminalChannelSink::new(on_event));
    state
        .terminals
        .attach_stream(terminal_id, TerminalSize { cols, rows }, sink)
        .map_err(|err| err.to_string())
}

fn default_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| Some(PathBuf::from(r"C:\")))
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| Some(PathBuf::from("/")))
    }
}

pub fn parse_terminal_signal(action: &str) -> Result<TerminalSignal, String> {
    match action.trim().to_ascii_lowercase().as_str() {
        "sigint" | "interrupt" => Ok(TerminalSignal::Sigint),
        "eof" => Ok(TerminalSignal::Eof),
        "suspend" => Ok(TerminalSignal::Suspend),
        "terminate" | "kill" => Ok(TerminalSignal::Terminate),
        other => Err(format!("Unsupported terminal signal '{other}'")),
    }
}
