use thiserror::Error;

#[derive(Debug, Error)]
pub enum ToolError {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),

    #[error("permission denied: {0}")]
    PermissionDenied(String),

    #[error("catastrophic operation blocked: {0}")]
    Catastrophic(String),

    #[error("containment violation blocked: {0}")]
    Containment(String),

    #[error("path outside authorized workspace roots: {0}")]
    OutsideWorkspace(String),

    #[error("invalid tool input: {0}")]
    InvalidInput(String),

    #[error("tool execution cancelled")]
    Cancelled,

    #[error("tool execution timed out after {limit_secs}s")]
    TimedOut { limit_secs: u64 },

    #[error("tool execution failed: {0}")]
    Execution(String),
}
