use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta_typescript::Number;

pub const SERI_MESH_ALPN: &[u8] = b"seri/mesh/1";
pub const MAX_MESH_FRAME_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_MESH_FETCH_BYTES: u32 = 8 * 1024 * 1024;

pub type MeshBoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;
pub type MeshStreamSink = Arc<dyn Fn(Value) + Send + Sync>;

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum MeshOsKind {
    Windows,
    MacOs,
    #[default]
    Linux,
}

impl MeshOsKind {
    pub const fn current() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            Self::Linux
        }
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum MeshNodeRole {
    AlwaysOnHost,
    #[default]
    Workstation,
    Laptop,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NodeProjectGitState {
    pub project_id: String,
    pub has_local_root: bool,
    pub is_git_repo: bool,
    #[serde(default)]
    pub current_branch: Option<String>,
    #[serde(default)]
    pub local_branches: Vec<String>,
    #[serde(default)]
    pub remote_branches: Vec<String>,
    #[serde(default)]
    pub has_remote: bool,
    #[serde(default)]
    pub github_connected: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct NodeCapabilities {
    pub device_id: String,
    #[serde(default)]
    pub node_id: Option<String>,
    pub device_name: String,
    pub os: MeshOsKind,
    pub role: MeshNodeRole,
    pub online: bool,
    #[serde(default)]
    pub on_ac_power: Option<bool>,
    #[serde(default)]
    pub battery_pct: Option<u8>,
    #[serde(default)]
    pub gpu_summary: Option<String>,
    #[serde(default)]
    pub local_models: Vec<String>,
    #[serde(default)]
    pub project_git_states: Vec<NodeProjectGitState>,
    #[specta(type = Number)]
    pub updated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MeshFetchedFile {
    pub filename: String,
    pub mime: String,
    pub bytes_b64: String,
    pub sha256: String,
    pub bytes: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum MeshRequest {
    GetCapabilities {
        #[serde(default)]
        project_id: Option<String>,
    },
    SyncFlush,
    Rpc {
        method: String,
        #[serde(default)]
        params: Value,
    },
    StreamRpc {
        method: String,
        #[serde(default)]
        params: Value,
    },
    ProxyLocalModel {
        #[serde(default)]
        endpoint_id: Option<String>,
        path: String,
        body_json: Value,
    },
    FetchProjectFile {
        project_id: String,
        relative_path: String,
        #[serde(default)]
        max_bytes: Option<u32>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum MeshResponse {
    Capabilities {
        capabilities: NodeCapabilities,
    },
    SyncFlushed {
        synced_at_ms: i64,
    },
    RpcResult {
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    ProxyLocalModelResult {
        status: u16,
        body_json: Value,
    },
    ProjectFile {
        file: MeshFetchedFile,
    },
    Error {
        message: String,
    },
    Unauthorized,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum MeshStreamFrame {
    Event {
        payload: Value,
    },
    Done {
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

pub trait MeshRequestHandler: Send + Sync + 'static {
    fn get_capabilities(
        &self,
        project_id: Option<String>,
    ) -> MeshBoxFuture<Result<NodeCapabilities, String>>;

    fn sync_flush(&self) -> MeshBoxFuture<Result<i64, String>>;

    fn call_rpc(&self, method: String, params: Value) -> MeshBoxFuture<Result<Value, String>>;

    fn start_stream_rpc(
        &self,
        method: String,
        params: Value,
        on_event: MeshStreamSink,
    ) -> MeshBoxFuture<Result<Value, String>>;

    fn proxy_local_model(
        &self,
        endpoint_id: Option<String>,
        path: String,
        body_json: Value,
    ) -> MeshBoxFuture<Result<(u16, Value), String>>;

    fn fetch_project_file(
        &self,
        project_id: String,
        relative_path: String,
        max_bytes: u32,
    ) -> MeshBoxFuture<Result<MeshFetchedFile, String>>;
}
