use thiserror::Error;

#[derive(Debug, Error)]
pub enum TerminalError {
    #[error("invalid terminal input: {0}")]
    InvalidInput(String),

    #[error("terminal not found: {0}")]
    NotFound(String),

    #[error("terminal capacity exceeded: {0}")]
    CapacityExceeded(String),

    #[error("terminal lease conflict: {0}")]
    LeaseConflict(String),

    #[error("terminal busy: {0}")]
    Busy(String),

    #[error("terminal access denied: {0}")]
    PermissionDenied(String),

    #[error("terminal is closed: {0}")]
    Closed(String),

    #[error("terminal spawn failed: {0}")]
    SpawnFailed(String),

    #[error("terminal I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("terminal operation timed out after {limit_secs}s")]
    TimedOut { limit_secs: u64 },

    #[error("terminal operation cancelled")]
    Cancelled,
}
