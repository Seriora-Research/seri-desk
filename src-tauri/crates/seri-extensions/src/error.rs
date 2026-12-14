use std::path::PathBuf;

use thiserror::Error;

use crate::injection_scan::InjectionHit;

#[derive(Debug, Error)]
pub enum ExtensionError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("storage error: {0}")]
    Storage(#[from] seri_storage::StorageError),

    #[error("blocked by injection scan ({}): {}", .0.category, .0.reason)]
    InjectionBlocked(#[from] InjectionHit),

    #[error(
        "TOCTOU conflict on '{}': file changed on disk since staging or preview",
        target_path.display()
    )]
    ToctouConflict {
        target_path: PathBuf,
        expected_sha256: Option<String>,
        actual_sha256: Option<String>,
    },

    #[error("{scope} exceeds character cap ({actual_chars} > {max_chars} chars)")]
    CapExceeded {
        scope: String,
        actual_chars: usize,
        max_chars: usize,
    },

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("parse error: {0}")]
    Parse(String),

    #[error("provider error: {0}")]
    Provider(#[from] seri_providers::ProviderError),

    #[error("MCP error: {0}")]
    Mcp(String),

    #[error("trust approval required: {0}")]
    TrustRequired(String),
}
