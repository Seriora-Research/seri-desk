use thiserror::Error;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("sync is not configured: {0}")]
    NotConfigured(String),
    #[error("invalid sync input: {0}")]
    InvalidInput(String),
    #[error("cryptographic error: {0}")]
    Crypto(String),
    #[error("security policy rejected synced content: {0}")]
    SecurityRejected(String),
    #[error("transport error: {0}")]
    Transport(String),
    #[error("storage error: {0}")]
    Storage(#[from] seri_storage::StorageError),
    #[error("extension error: {0}")]
    Extension(#[from] seri_extensions::ExtensionError),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}
