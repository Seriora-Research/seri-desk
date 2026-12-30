use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use seri_core::ChildEnvMode;

use crate::error::TerminalError;
use crate::sandbox::OsSandboxPolicy;
use crate::types::{TerminalSignal, TerminalSize};

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;

#[derive(Debug, Clone)]
pub struct PtySpawnSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    pub size: TerminalSize,
    pub env_mode: ChildEnvMode,
    pub extra_env: BTreeMap<String, String>,
    pub restrict_ui: bool,
    pub sandbox: Option<OsSandboxPolicy>,
}

/// Snapshot of OS-level process & line-discipline state for a live PTY.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OsForegroundInfo {
    pub shell_pid: u32,
    pub foreground_pid: Option<u32>,
    pub foreground_process: Option<String>,
    /// Cumulative kernel + user CPU time of the active foreground child in microseconds.
    pub foreground_cpu_us: Option<u64>,
    /// `Some(true)` when OS line discipline reports echo disabled (password / secret prompt).
    pub echo_disabled: Option<bool>,
    /// Live OS working directory of the root shell PID when available.
    pub live_cwd: Option<PathBuf>,
}

/// Blocking reader handle moved to the dedicated per-terminal OS reader thread.
pub trait PtyReader: Send + 'static {
    /// Reads the next chunk into `buf`. Returns `Ok(0)` on clean EOF/broken pipe.
    fn read_chunk(&mut self, buf: &mut [u8]) -> std::io::Result<usize>;
}

/// Control & writer handle kept by `TerminalManager` (thread-safe via internal locking).
pub trait PtyController: Send + Sync + 'static {
    fn root_pid(&self) -> u32;
    fn write_bytes(&self, bytes: &[u8]) -> Result<(), TerminalError>;
    fn resize(&self, size: TerminalSize) -> Result<(), TerminalError>;
    fn send_signal(&self, signal: TerminalSignal) -> Result<(), TerminalError>;
    fn inspect_foreground(&self) -> OsForegroundInfo;
    fn try_exit_code(&self) -> Option<i32>;
    /// Begins deadlock-safe teardown while the reader thread is still draining output.
    fn terminate_and_close(&self, closing_flag: &AtomicBool);
}

pub struct SpawnedPty {
    pub reader: Box<dyn PtyReader>,
    pub controller: Arc<dyn PtyController>,
}

pub fn spawn_native_pty(spec: &PtySpawnSpec) -> Result<SpawnedPty, TerminalError> {
    #[cfg(windows)]
    {
        windows::spawn_conpty(spec)
    }
    #[cfg(unix)]
    {
        unix::spawn_unix_pty(spec)
    }
}
