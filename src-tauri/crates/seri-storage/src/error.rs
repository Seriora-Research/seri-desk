use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("migration error: {0}")]
    Migration(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("protected resource: {0}")]
    ProtectedResource(String),

    #[error("invalid artifact path: {0}")]
    InvalidArtifactPath(String),

    #[error("invalid secret key: {0}")]
    InvalidSecretKey(String),

    #[error("keychain error: {0}")]
    Keychain(String),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}
