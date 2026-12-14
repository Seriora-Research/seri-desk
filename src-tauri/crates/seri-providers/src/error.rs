use std::fmt;

use thiserror::Error;

use crate::oauth::SubscriptionFailureKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StallPhase {
    FirstByte,
    Idle,
}

impl fmt::Display for StallPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FirstByte => write!(f, "first-byte"),
            Self::Idle => write!(f, "idle"),
        }
    }
}

#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("unknown provider '{0}'")]
    UnknownProvider(String),

    #[error("missing credential for provider '{provider_id}' (model '{model_id}')")]
    MissingCredential {
        provider_id: String,
        model_id: String,
    },

    #[error("subscription failed for provider '{provider_id}' ({kind}): {message}")]
    SubscriptionFailed {
        provider_id: String,
        kind: SubscriptionFailureKind,
        message: String,
    },

    #[error("invalid route: {0}")]
    InvalidRoute(String),

    #[error("catalog error: {0}")]
    Catalog(String),

    #[error("authentication failed (HTTP {status}): {message}")]
    Auth { status: u16, message: String },

    #[error("insufficient credits: {message}")]
    InsufficientCredits {
        affordable_output_tokens: Option<u32>,
        message: String,
    },

    #[error("context overflow: {0}")]
    ContextOverflow(String),

    #[error("provider HTTP error (HTTP {status}): {message}")]
    HttpStatus { status: u16, message: String },

    #[error("http error: {0}")]
    Http(String),

    #[error("protocol error: {0}")]
    Protocol(String),

    #[error("stream stalled during {phase} after {elapsed_ms}ms")]
    Stalled { phase: StallPhase, elapsed_ms: u64 },

    #[error("request cancelled")]
    Cancelled,

    #[error("storage error: {0}")]
    Storage(#[from] seri_storage::StorageError),
}
