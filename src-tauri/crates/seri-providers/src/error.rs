use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("unknown provider '{0}'")]
    UnknownProvider(String),

    #[error("missing credential for provider '{provider_id}' (model '{model_id}')")]
    MissingCredential {
        provider_id: String,
        model_id: String,
    },

    #[error("subscription failed for provider '{provider_id}': {message}")]
    SubscriptionFailed {
        provider_id: String,
        message: String,
    },

    #[error("invalid route: {0}")]
    InvalidRoute(String),

    #[error("catalog error: {0}")]
    Catalog(String),

    #[error("http error: {0}")]
    Http(String),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("stream stalled: {0}")]
    Stalled(String),

    #[error("request cancelled")]
    Cancelled,

    #[error("storage error: {0}")]
    Storage(#[from] seri_storage::StorageError),
}
