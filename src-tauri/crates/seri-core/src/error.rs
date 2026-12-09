use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("provider error: {0}")]
    Provider(#[from] seri_providers::ProviderError),

    #[error("storage error: {0}")]
    Storage(#[from] seri_storage::StorageError),

    #[error("turn cancelled")]
    Cancelled,

    #[error("turn timed out after {limit_secs}s")]
    TimedOut { limit_secs: u64 },

    #[error("compaction error: {0}")]
    Compaction(String),

    #[error("invalid state: {0}")]
    InvalidState(String),

    #[error("scheduler error: {0}")]
    Scheduler(String),
}
