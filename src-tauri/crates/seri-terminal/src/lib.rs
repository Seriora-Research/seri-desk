//! Native cross-platform PTY, headless VT emulation, shell detection, and terminal management.

pub mod detector;
pub mod emulator;
pub mod error;
pub mod manager;
pub mod pty;
pub mod sandbox;
pub mod shell_detect;
pub mod shell_integration;
pub mod types;

pub use error::TerminalError;
pub use manager::{
    OnTaskGuardHook, OnTerminalsChanged, TerminalManager, TerminalStreamSink,
    AGENT_IDLE_SHELL_REAP_AFTER, DEFAULT_WAIT_SECS, MAX_CONCURRENT_TERMINALS_GLOBAL,
    MAX_CONCURRENT_TERMINALS_PER_SESSION, MAX_RETAINED_EXITED_TERMINALS, MAX_WAIT_SECS,
    STREAM_HIGH_WATER_BYTES, STREAM_LOW_WATER_BYTES,
};
pub use shell_detect::ShellDetector;
pub use types::*;
