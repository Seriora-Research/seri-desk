//! Opt-in authenticated Companion Host and Mobile PWA transport for Seri Desktop.

pub mod auth;
pub mod config;
pub mod dlp;
pub mod error;
pub mod guard;
pub mod preview;
pub mod protocol;
pub mod server;

pub use auth::{
    constant_time_eq, generate_device_token, hash_device_token, render_qr_svg, PairingPollOutcome,
    PendingRemoteDevice, RemotePairingChallenge, RemotePairingManager, PAIRING_TTL_MS,
};
pub use config::{
    default_host_name, detect_connect_urls, normalize_public_base_url, RemoteBindMode,
    RemoteHostConfig, UpdateRemoteConfigInput, DEFAULT_REMOTE_PORT, REMOTE_HOST_CONFIG_SETTING_KEY,
};
pub use dlp::sanitize_remote_json;
pub use error::RemoteError;
pub use guard::{
    enforce_remote_rpc_policy, is_method_allowed_remotely, ALLOWED_REMOTE_RPC_METHODS,
};
pub use preview::{
    evaluate_webauthn_eligibility, validate_loopback_preview_target, CreatePreviewTunnelInput,
    PreviewTunnelManager, PreviewTunnelView, WebAuthnStatusView, DEFAULT_PREVIEW_TTL_SECS,
    MAX_PREVIEW_TTL_SECS,
};
pub use protocol::{
    ArtifactResponse, HostHealthResponse, PairPollBody, PairPollResponse, PairRequestBody,
    PairRequestResponse, RemoteHostStatus, RpcRequest, RpcResponse, StaticAsset, WsClientFrame,
    WsServerFrame, REMOTE_STATUS_CHANGED_EVENT,
};
pub use server::{BoxFuture, RemoteAccessManager, RemoteHostBridge, StreamEventSink};
