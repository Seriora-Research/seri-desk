//! Zero-knowledge E2EE local-first state sync engine for Seri Desktop.

pub mod crypto;
pub mod engine;
pub mod error;
pub mod hlc;
pub mod memory_merge;
pub mod mesh;
pub mod p2p;
pub mod protocol;
pub mod transport;
pub mod transports;

pub use crypto::VaultKey;
pub use engine::SyncEngine;
pub use error::SyncError;
pub use hlc::Hlc;
pub use memory_merge::merge_memory_documents;
pub use mesh::{
    MeshBoxFuture, MeshFetchedFile, MeshNodeRole, MeshOsKind, MeshRequest, MeshRequestHandler,
    MeshResponse, MeshStreamFrame, MeshStreamSink, NodeCapabilities, NodeProjectGitState,
    MAX_MESH_FETCH_BYTES, MAX_MESH_FRAME_BYTES, SERI_MESH_ALPN,
};
pub use p2p::{
    ComputerPairingInvite, ComputerPairingPayload, IrohPeerTransport, IrohSyncNode,
    TrustedPeerRecord, IROH_NODE_KEY_SECRET_ID, SERI_SYNC_ALPN, SYNC_P2P_PEERS_SETTING_KEY,
};
pub use protocol::{
    InitSyncVaultResult, SyncOp, SyncRunReport, SyncSegmentEnvelope, SyncStatusView,
    SyncTransportKind, SYNC_PROTOCOL_VERSION,
};
pub use transport::{BoxFuture, MemoryTransport, SyncTransport};
pub use transports::{
    discover_vault_id_in_keys, probe_vault_folder, FolderTransport, GoogleDriveConfig,
    GoogleDriveSecret, GoogleDriveTransport, S3CompatibleTransport, S3Secret, S3TransportConfig,
    SyncFolderProbe, SyncTransportConfig, SyncTransportCredentials, WebDavSecret, WebDavTransport,
    WebDavTransportConfig, SYNC_TRANSPORT_CONFIG_SETTING_KEY, SYNC_TRANSPORT_CRED_ID,
};
