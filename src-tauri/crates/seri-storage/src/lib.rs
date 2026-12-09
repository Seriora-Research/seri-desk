//! Persistence, secret redaction, binary artifacts, atomic I/O, and OS keychain storage for Seri.

pub mod error;
pub mod fs;

pub use error::StorageError;
