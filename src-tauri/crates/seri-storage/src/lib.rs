//! Persistence, secret redaction, binary artifacts, atomic I/O, and OS keychain storage for Seri.

pub mod artifacts;
pub mod db;
pub mod error;
pub mod fs;
pub mod models;
pub mod redact;
pub mod secrets;

pub use artifacts::{validate_and_sniff_image, ArtifactStore, MAX_IMAGE_BYTES};
pub use db::{render_session_markdown, Database, DEFAULT_KEEP_CHECKPOINT_SESSIONS};
pub use error::StorageError;
