use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use specta_typescript::Number;

pub const DEFAULT_TERMINAL_COLS: u16 = 120;
pub const DEFAULT_TERMINAL_ROWS: u16 = 36;
pub const MIN_TERMINAL_COLS: u16 = 20;
pub const MIN_TERMINAL_ROWS: u16 = 6;
pub const MAX_TERMINAL_COLS: u16 = 250;
pub const MAX_TERMINAL_ROWS: u16 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSize {
    pub cols: u16,
    pub rows: u16,
}

impl Default for TerminalSize {
    fn default() -> Self {
        Self {
            cols: DEFAULT_TERMINAL_COLS,
            rows: DEFAULT_TERMINAL_ROWS,
        }
    }
}

impl TerminalSize {
    pub fn clamped(self) -> Self {
        Self {
            cols: self.cols.clamp(MIN_TERMINAL_COLS, MAX_TERMINAL_COLS),
            rows: self.rows.clamp(MIN_TERMINAL_ROWS, MAX_TERMINAL_ROWS),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ShellFamily {
    PowerShell,
    Bash,
    Zsh,
    Fish,
    Cmd,
    Wsl,
    PosixSh,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ShellProfile {
    pub id: String,
    pub label: String,
    pub family: ShellFamily,
    pub executable: String,
    #[serde(default)]
    pub default_args: Vec<String>,
    pub is_os_default: bool,
    pub supports_osc133: bool,
    pub supports_clean_mode: bool,
    pub agent_eligible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalKind {
    /// Persistent interactive shell (user or agent).
    Shell,
    /// Dedicated long-running process/task (dev server, build, watcher; unifies background tasks).
    Task,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalScope {
    Session,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalHandoffReason {
    SecretPrompt,
    InteractiveAuth,
    TuiInteraction,
    ManualStep,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum TerminalLeaseState {
    AgentOwned {
        session_id: String,
        turn_id: Option<String>,
        active_call_id: Option<String>,
        #[specta(type = Number)]
        lease_epoch: u64,
    },
    UserOwned {
        allow_agent_observe: bool,
        #[specta(type = Number)]
        lease_epoch: u64,
    },
    SharedObserve {
        owner_session_id: String,
        #[specta(type = Number)]
        lease_epoch: u64,
    },
    PausedForInput {
        session_id: String,
        interrupt_id: String,
        reason: TerminalHandoffReason,
        secret_blind: bool,
        #[specta(type = Number)]
        lease_epoch: u64,
    },
    Orphaned {
        last_session_id: Option<String>,
        #[specta(type = Number)]
        lease_epoch: u64,
    },
}

impl TerminalLeaseState {
    pub fn epoch(&self) -> u64 {
        match self {
            Self::AgentOwned { lease_epoch, .. }
            | Self::UserOwned { lease_epoch, .. }
            | Self::SharedObserve { lease_epoch, .. }
            | Self::PausedForInput { lease_epoch, .. }
            | Self::Orphaned { lease_epoch, .. } => *lease_epoch,
        }
    }

    pub fn is_user_writable(&self) -> bool {
        matches!(self, Self::UserOwned { .. } | Self::PausedForInput { .. })
    }

    pub fn is_secret_blind(&self) -> bool {
        matches!(
            self,
            Self::PausedForInput {
                secret_blind: true,
                ..
            }
        )
    }

    pub fn allows_agent_read(&self, session_id: &str) -> bool {
        match self {
            Self::AgentOwned {
                session_id: owner, ..
            }
            | Self::SharedObserve {
                owner_session_id: owner,
                ..
            }
            | Self::PausedForInput {
                session_id: owner, ..
            } => owner == session_id,
            Self::UserOwned {
                allow_agent_observe,
                ..
            } => *allow_agent_observe,
            Self::Orphaned { .. } => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum TerminalActivityState {
    Starting,
    PromptReady,
    Running {
        foreground_process: Option<String>,
    },
    AwaitingInput {
        prompt_tail: String,
        sensitive: bool,
    },
    AltScreenTui {
        foreground_process: Option<String>,
    },
    Exited {
        exit_code: i32,
    },
    Stopped,
}

impl TerminalActivityState {
    pub fn is_alive(&self) -> bool {
        !matches!(self, Self::Exited { .. } | Self::Stopped)
    }

    pub fn is_running_command(&self) -> bool {
        matches!(
            self,
            Self::Running { .. } | Self::AwaitingInput { .. } | Self::AltScreenTui { .. }
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalSignal {
    Sigint,
    Eof,
    Suspend,
    Terminate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalMeta {
    pub id: String,
    pub project_id: String,
    pub session_id: Option<String>,
    pub subagent_run_id: Option<String>,
    pub scope: TerminalScope,
    pub kind: TerminalKind,
    pub label: String,
    pub title: String,
    pub shell_id: String,
    pub shell_label: String,
    pub shell_family: ShellFamily,
    pub initial_cwd: String,
    pub current_cwd: String,
    pub command: Option<String>,
    pub worker_label: Option<String>,
    pub worktree_branch: Option<String>,
    pub size: TerminalSize,
    pub lease: TerminalLeaseState,
    pub activity: TerminalActivityState,
    pub alt_screen: bool,
    pub exit_code: Option<i32>,
    #[specta(type = Number)]
    pub started_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
    #[specta(type = Number)]
    pub last_activity_at_ms: i64,
    #[specta(type = Number)]
    pub output_bytes: u64,
    pub unread_lines: u32,
    pub tail_preview: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TerminalStreamEvent {
    Snapshot {
        #[specta(type = Number)]
        seq: u64,
        ansi: String,
        cols: u16,
        rows: u16,
        #[specta(type = Number)]
        dropped_bytes: u64,
    },
    DeltaUtf8 {
        #[specta(type = Number)]
        seq: u64,
        data: String,
        byte_len: u32,
    },
    DeltaB64 {
        #[specta(type = Number)]
        seq: u64,
        data_b64: String,
        byte_len: u32,
    },
    Closed {
        exit_code: Option<i32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalReadView {
    Auto,
    Delta,
    Screen,
    Scrollback,
    Raw,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalReadRequest {
    pub view: TerminalReadView,
    pub command_id: Option<String>,
    pub offset_from_end: u32,
    pub limit_lines: u32,
    pub advance_cursor: bool,
}

impl Default for TerminalReadRequest {
    fn default() -> Self {
        Self {
            view: TerminalReadView::Auto,
            command_id: None,
            offset_from_end: 0,
            limit_lines: 120,
            advance_cursor: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalCommandZone {
    pub command_id: String,
    pub command_text: Option<String>,
    pub cwd: String,
    #[specta(type = Number)]
    pub start_seq: u64,
    #[specta(type = Option<Number>)]
    pub end_seq: Option<u64>,
    pub exit_code: Option<i32>,
    #[specta(type = Number)]
    pub started_at_ms: i64,
    #[specta(type = Option<Number>)]
    pub finished_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalReadSnapshot {
    pub terminal_id: String,
    pub view: TerminalReadView,
    pub activity: TerminalActivityState,
    pub size: TerminalSize,
    pub cursor_row: u16,
    pub cursor_col: u16,
    pub alt_screen: bool,
    pub current_cwd: String,
    pub content: String,
    pub truncated: bool,
    pub concealed_cells_stripped: u32,
    #[specta(type = Number)]
    pub cursor_seq: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalWaitTrigger {
    PromptReady,
    Exited,
    PatternMatched,
    PortOpen,
    Idle,
    AwaitingInput,
    AltScreen,
    UserSteering,
    TimedOut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalWaitRequest {
    pub until_prompt: bool,
    pub until_exit: bool,
    pub until_pattern: Option<String>,
    pub until_port_open: Option<u16>,
    pub until_idle_ms: Option<u64>,
    pub timeout_secs: Option<u64>,
}

impl Default for TerminalWaitRequest {
    fn default() -> Self {
        Self {
            until_prompt: false,
            until_exit: false,
            until_pattern: None,
            until_port_open: None,
            until_idle_ms: None,
            timeout_secs: Some(30),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TerminalWaitOutcome {
    pub trigger: TerminalWaitTrigger,
    pub activity: TerminalActivityState,
    pub exit_code: Option<i32>,
    pub matched_line: Option<String>,
    pub snapshot: TerminalReadSnapshot,
}

#[derive(Debug, Clone)]
pub struct CreateTerminalRequest {
    pub project_id: String,
    pub session_id: Option<String>,
    pub subagent_run_id: Option<String>,
    pub scope: TerminalScope,
    pub kind: TerminalKind,
    pub label: Option<String>,
    pub working_dir: PathBuf,
    pub shell_id: Option<String>,
    pub command: Option<String>,
    pub size: TerminalSize,
    pub user_owned: bool,
    pub load_user_profile: bool,
    pub allow_wsl_for_agent: bool,
    pub worker_label: Option<String>,
    pub worktree_branch: Option<String>,
    pub extra_env: BTreeMap<String, String>,
    pub custom_shell: Option<CustomShellConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CustomShellConfig {
    pub label: Option<String>,
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
}
