use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConnectorError {
    #[error("connector '{0}' not found")]
    NotFound(String),

    #[error("invalid connector configuration: {0}")]
    InvalidInput(String),

    #[error("authentication failed: {0}")]
    Auth(String),

    #[error("authentication cancelled")]
    Cancelled,

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("network error: {0}")]
    Http(String),

    #[error("operation unsupported by connector: {0}")]
    Unsupported(&'static str),

    #[error("storage error: {0}")]
    Storage(#[from] seri_storage::StorageError),

    #[error("extension error: {0}")]
    Extension(#[from] seri_extensions::ExtensionError),

    #[error("provider error: {0}")]
    Provider(#[from] seri_providers::ProviderError),
}
