use thiserror::Error;

#[derive(Debug, Error)]
pub enum RemoteError {
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    #[error("forbidden: {0}")]
    Forbidden(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("failed to bind remote host: {0}")]
    Bind(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("storage error: {0}")]
    Storage(#[from] seri_storage::StorageError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}
