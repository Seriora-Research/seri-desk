//! Zero-knowledge E2EE local-first state sync engine for Seri Desktop.

pub mod crypto;
pub mod engine;
pub mod error;
pub mod hlc;
pub mod memory_merge;
pub mod protocol;
pub mod transport;

pub use crypto::VaultKey;
pub use engine::SyncEngine;
pub use error::SyncError;
pub use hlc::Hlc;
pub use memory_merge::merge_memory_documents;
pub use protocol::{
    InitSyncVaultResult, SyncOp, SyncRunReport, SyncSegmentEnvelope, SyncStatusView,
    SyncTransportKind, SYNC_PROTOCOL_VERSION,
};
pub use transport::{BoxFuture, MemoryTransport, SyncTransport};
