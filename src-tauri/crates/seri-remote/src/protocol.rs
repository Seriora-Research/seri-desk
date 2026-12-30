use serde::{Deserialize, Serialize};
use serde_json::Value;
use seri_storage::models::PairedDeviceRecord;

use crate::auth::{PendingRemoteDevice, RemotePairingChallenge};
use crate::config::RemoteHostConfig;

pub const REMOTE_STATUS_CHANGED_EVENT: &str = "seri:remote-status-changed";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHostStatus {
    pub config: RemoteHostConfig,
    pub running: bool,
    pub bound_addr: Option<String>,
    pub connect_urls: Vec<String>,
    pub active_connections: u32,
    pub online_device_ids: Vec<String>,
    pub paired_devices: Vec<PairedDeviceRecord>,
    pub pending_pairings: Vec<PendingRemoteDevice>,
    pub active_pairing: Option<RemotePairingChallenge>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostHealthResponse {
    pub ok: bool,
    pub host_name: String,
    pub version: String,
    pub protocol_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequestBody {
    pub pair_token: String,
    pub device_name: String,
    pub platform: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequestResponse {
    pub request_id: String,
    pub confirmation_code: String,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairPollBody {
    pub request_id: String,
    pub pair_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum PairPollResponse {
    Pending,
    Approved {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "deviceName")]
        device_name: String,
        #[serde(rename = "deviceToken")]
        device_token: String,
        #[serde(rename = "hostName")]
        host_name: String,
    },
    Rejected,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcRequest {
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RpcResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum WsClientFrame {
    Auth {
        token: String,
    },
    Ping,
    StreamStart {
        id: String,
        method: String,
        #[serde(default)]
        params: Value,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum WsServerFrame {
    AuthOk {
        #[serde(rename = "deviceId")]
        device_id: String,
        #[serde(rename = "deviceName")]
        device_name: String,
        #[serde(rename = "hostName")]
        host_name: String,
    },
    AuthError {
        message: String,
    },
    Pong,
    Event {
        event: String,
        payload: Value,
    },
    StreamEvent {
        id: String,
        event: Value,
    },
    StreamEnd {
        id: String,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct ArtifactResponse {
    pub mime: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct StaticAsset {
    pub mime: String,
    pub bytes: Vec<u8>,
}
