use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid secret key: {0}")]
    InvalidSecretKey(String),

    #[error("keychain error: {0}")]
    Keychain(String),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}
