use std::collections::{BTreeSet, HashMap};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use iroh::endpoint::presets;
use iroh::{
    Endpoint, EndpointAddr, EndpointId, RelayUrl, SecretKey as IrohSecretKey, TransportAddr,
};
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use seri_storage::secrets::{SecretKey, SecretStore};
use specta_typescript::Number;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::error::SyncError;
use crate::mesh::{
    MeshFetchedFile, MeshRequest, MeshRequestHandler, MeshResponse, MeshStreamFrame,
    MeshStreamSink, NodeCapabilities, MAX_MESH_FETCH_BYTES, MAX_MESH_FRAME_BYTES, SERI_MESH_ALPN,
};
use crate::transport::{BoxFuture, SyncTransport};
use crate::transports::{validate_relative_key, FolderTransport};

pub const SERI_SYNC_ALPN: &[u8] = b"seri/sync/1";
pub const SYNC_P2P_PEERS_SETTING_KEY: &str = "sync.p2p.peers";
pub const IROH_NODE_KEY_SECRET_ID: &str = "iroh-node-key";
const PAIRING_CODE_PREFIX: &str = "seri-peer://v1/";
const PAIRING_TTL_MS: i64 = 5 * 60 * 1_000;
const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;
const DIAL_TIMEOUT: Duration = Duration::from_secs(12);

pub type PeerAddedCallback = Arc<dyn Fn(TrustedPeerRecord) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct TrustedPeerRecord {
    pub node_id: String,
    pub name: String,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
    #[serde(default)]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub host_url: Option<String>,
    #[specta(type = Number)]
    pub added_at_ms: i64,
    #[serde(default)]
    #[specta(type = Option<Number>)]
    pub last_seen_ms: Option<i64>,
}

impl TrustedPeerRecord {
    pub fn to_endpoint_addr(&self) -> Result<EndpointAddr, SyncError> {
        let id = EndpointId::from_str(self.node_id.trim())
            .map_err(|err| SyncError::InvalidInput(format!("Invalid peer Endpoint ID: {err}")))?;
        let mut addr = EndpointAddr::new(id);
        for raw in &self.direct_addrs {
            if let Ok(sock) = raw.parse::<SocketAddr>() {
                addr = addr.with_ip_addr(sock);
            }
        }
        if let Some(relay_str) = &self.relay_url {
            if let Ok(relay) = RelayUrl::from_str(relay_str) {
                addr = addr.with_relay_url(relay);
            }
        }
        Ok(addr)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerPairingPayload {
    pub vault_id: String,
    pub recovery_code: String,
    pub node_id: String,
    pub device_name: String,
    pub pairing_secret: String,
    #[serde(default)]
    pub direct_addrs: Vec<String>,
    #[serde(default)]
    pub relay_url: Option<String>,
    #[serde(default)]
    pub host_url: Option<String>,
}

impl ComputerPairingPayload {
    pub fn encode(&self) -> Result<String, SyncError> {
        let json =
            serde_json::to_vec(self).map_err(|err| SyncError::InvalidInput(err.to_string()))?;
        Ok(format!(
            "{PAIRING_CODE_PREFIX}{}",
            URL_SAFE_NO_PAD.encode(json)
        ))
    }

    pub fn decode(raw: &str) -> Result<Self, SyncError> {
        let trimmed = raw.trim();
        let encoded = trimmed.strip_prefix(PAIRING_CODE_PREFIX).ok_or_else(|| {
            SyncError::InvalidInput(
                "Invalid computer pairing code. Copy the full code starting with seri-peer://v1/."
                    .to_string(),
            )
        })?;
        let bytes = URL_SAFE_NO_PAD.decode(encoded).map_err(|_| {
            SyncError::InvalidInput("Computer pairing code could not be decoded.".to_string())
        })?;
        serde_json::from_slice::<Self>(&bytes)
            .map_err(|err| SyncError::InvalidInput(format!("Malformed pairing code: {err}")))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ComputerPairingInvite {
    pub code: String,
    pub qr_svg: String,
    pub node_id: String,
    #[specta(type = Number)]
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone)]
struct PendingComputerPairing {
    secret: String,
    expires_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum P2pRequest {
    PairHello {
        pairing_secret: String,
        device_name: String,
        #[serde(default)]
        direct_addrs: Vec<String>,
        #[serde(default)]
        relay_url: Option<String>,
        #[serde(default)]
        host_url: Option<String>,
    },
    ListPrefix {
        prefix: String,
    },
    Get {
        key: String,
    },
    PutIfAbsent {
        key: String,
        bytes_b64: String,
    },
    Ping,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum P2pResponse {
    PairAccepted {
        node_id: String,
        device_name: String,
    },
    Keys {
        keys: Vec<String>,
    },
    Data {
        bytes_b64: Option<String>,
    },
    Stored {
        created: bool,
    },
    Pong {
        device_name: String,
    },
    Error {
        message: String,
    },
    Unauthorized,
}

/// Opt-in direct P2P QUIC sync node backed by `iroh` + local encrypted mirror cache.
pub struct IrohSyncNode {
    endpoint: Endpoint,
    mirror: FolderTransport,
    device_name: String,
    trusted_peers: Arc<RwLock<HashMap<EndpointId, TrustedPeerRecord>>>,
    pending_pairing: Arc<Mutex<Option<PendingComputerPairing>>>,
    on_peer_added: Arc<RwLock<Option<PeerAddedCallback>>>,
    mesh_handler: Arc<RwLock<Option<Arc<dyn MeshRequestHandler>>>>,
    cancel: CancellationToken,
}

impl IrohSyncNode {
    pub async fn start(
        mirror_dir: PathBuf,
        secrets: &Arc<dyn SecretStore>,
        device_name: String,
        initial_peers: Vec<TrustedPeerRecord>,
        use_n0_preset: bool,
    ) -> Result<Arc<Self>, SyncError> {
        let mirror = FolderTransport::new(mirror_dir)?;
        let secret_key = load_or_create_iroh_secret_key(secrets)?;

        let builder = if use_n0_preset {
            Endpoint::builder(presets::N0)
        } else {
            Endpoint::builder(presets::Minimal)
        };

        let endpoint = builder
            .secret_key(secret_key)
            .alpns(vec![SERI_SYNC_ALPN.to_vec(), SERI_MESH_ALPN.to_vec()])
            .bind()
            .await
            .map_err(|err| SyncError::Transport(format!("Failed starting P2P endpoint: {err}")))?;

        let mut peer_map = HashMap::new();
        for peer in initial_peers {
            if let Ok(id) = EndpointId::from_str(&peer.node_id) {
                peer_map.insert(id, peer);
            }
        }

        let node = Arc::new(Self {
            endpoint,
            mirror,
            device_name,
            trusted_peers: Arc::new(RwLock::new(peer_map)),
            pending_pairing: Arc::new(Mutex::new(None)),
            on_peer_added: Arc::new(RwLock::new(None)),
            mesh_handler: Arc::new(RwLock::new(None)),
            cancel: CancellationToken::new(),
        });

        let accept_node = Arc::clone(&node);
        tokio::spawn(async move {
            accept_node.accept_loop().await;
        });

        Ok(node)
    }

    pub fn node_id(&self) -> String {
        self.endpoint.id().to_string()
    }

    pub fn endpoint_addr(&self) -> EndpointAddr {
        self.endpoint.addr()
    }

    pub fn local_addr_parts(&self) -> (Vec<String>, Option<String>) {
        let addr = self.endpoint.addr();
        let mut direct_addrs = Vec::new();
        let mut relay_url = None;
        for ta in addr.addrs {
            match ta {
                TransportAddr::Ip(sock) => {
                    let s = sock.to_string();
                    if !direct_addrs.contains(&s) {
                        direct_addrs.push(s);
                    }
                }
                TransportAddr::Relay(url) if relay_url.is_none() => {
                    relay_url = Some(url.to_string());
                }
                _ => {}
            }
        }
        (direct_addrs, relay_url)
    }

    pub fn mirror(&self) -> &FolderTransport {
        &self.mirror
    }

    pub fn set_on_peer_added(&self, cb: PeerAddedCallback) {
        if let Ok(mut guard) = self.on_peer_added.write() {
            *guard = Some(cb);
        }
    }

    pub fn set_mesh_handler(&self, handler: Arc<dyn MeshRequestHandler>) {
        if let Ok(mut guard) = self.mesh_handler.write() {
            *guard = Some(handler);
        }
    }

    fn mesh_handler(&self) -> Option<Arc<dyn MeshRequestHandler>> {
        self.mesh_handler.read().ok().and_then(|g| g.clone())
    }

    pub fn get_trusted_peer(&self, node_id: &str) -> Option<TrustedPeerRecord> {
        let id = EndpointId::from_str(node_id.trim()).ok()?;
        self.trusted_peers
            .read()
            .ok()
            .and_then(|g| g.get(&id).cloned())
    }

    pub async fn mesh_get_capabilities(
        &self,
        peer: &TrustedPeerRecord,
        project_id: Option<String>,
    ) -> Result<NodeCapabilities, SyncError> {
        let addr = peer.to_endpoint_addr()?;
        match self
            .send_mesh_rpc(addr, &MeshRequest::GetCapabilities { project_id })
            .await?
        {
            MeshResponse::Capabilities { capabilities } => Ok(capabilities),
            MeshResponse::Unauthorized => Err(SyncError::SecurityRejected(
                "Peer rejected capabilities request (not trusted).".to_string(),
            )),
            MeshResponse::Error { message } => Err(SyncError::Transport(message)),
            _ => Err(SyncError::Transport(
                "Unexpected mesh capabilities response.".to_string(),
            )),
        }
    }

    pub async fn mesh_sync_flush(&self, peer: &TrustedPeerRecord) -> Result<i64, SyncError> {
        let addr = peer.to_endpoint_addr()?;
        match self.send_mesh_rpc(addr, &MeshRequest::SyncFlush).await? {
            MeshResponse::SyncFlushed { synced_at_ms } => Ok(synced_at_ms),
            MeshResponse::Unauthorized => Err(SyncError::SecurityRejected(
                "Peer rejected sync barrier request.".to_string(),
            )),
            MeshResponse::Error { message } => Err(SyncError::Transport(message)),
            _ => Err(SyncError::Transport(
                "Unexpected mesh sync flush response.".to_string(),
            )),
        }
    }

    pub async fn mesh_call_rpc(
        &self,
        peer: &TrustedPeerRecord,
        method: String,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, SyncError> {
        let addr = peer.to_endpoint_addr()?;
        match self
            .send_mesh_rpc(addr, &MeshRequest::Rpc { method, params })
            .await?
        {
            MeshResponse::RpcResult {
                ok: true, result, ..
            } => Ok(result.unwrap_or(serde_json::Value::Null)),
            MeshResponse::RpcResult {
                ok: false, error, ..
            } => Err(SyncError::Transport(
                error.unwrap_or_else(|| "Remote mesh RPC failed.".to_string()),
            )),
            MeshResponse::Unauthorized => Err(SyncError::SecurityRejected(
                "Peer rejected RPC request (not trusted).".to_string(),
            )),
            MeshResponse::Error { message } => Err(SyncError::Transport(message)),
            _ => Err(SyncError::Transport(
                "Unexpected mesh RPC response.".to_string(),
            )),
        }
    }

    pub async fn mesh_stream_rpc(
        &self,
        peer: &TrustedPeerRecord,
        method: String,
        params: serde_json::Value,
        on_event: MeshStreamSink,
    ) -> Result<serde_json::Value, SyncError> {
        let addr = peer.to_endpoint_addr()?;
        let conn = tokio::time::timeout(DIAL_TIMEOUT, self.endpoint.connect(addr, SERI_MESH_ALPN))
            .await
            .map_err(|_| SyncError::Transport("Timed out reaching peer computer.".to_string()))?
            .map_err(|err| SyncError::Transport(format!("Peer mesh connection failed: {err}")))?;

        let (mut send, recv) = conn
            .open_bi()
            .await
            .map_err(|err| SyncError::Transport(format!("Peer mesh stream open failed: {err}")))?;

        let req = MeshRequest::StreamRpc { method, params };
        let req_bytes =
            serde_json::to_vec(&req).map_err(|err| SyncError::Transport(err.to_string()))?;
        send.write_all(&req_bytes)
            .await
            .map_err(|err| SyncError::Transport(format!("Peer mesh write failed: {err}")))?;
        send.finish()
            .map_err(|err| SyncError::Transport(format!("Peer mesh finish failed: {err}")))?;

        let mut reader = BufReader::new(recv);
        let mut line = String::new();
        let mut final_result: Option<Result<serde_json::Value, SyncError>> = None;

        loop {
            line.clear();
            let read = reader.read_line(&mut line).await.map_err(|err| {
                SyncError::Transport(format!("Peer mesh stream read failed: {err}"))
            })?;
            if read == 0 {
                break;
            }
            if line.len() > MAX_MESH_FRAME_BYTES {
                conn.close(1u32.into(), b"frame-too-large");
                return Err(SyncError::Transport(
                    "Mesh stream frame exceeded maximum size.".to_string(),
                ));
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let frame: MeshStreamFrame = serde_json::from_str(trimmed)
                .map_err(|err| SyncError::Transport(format!("Invalid mesh stream frame: {err}")))?;
            match frame {
                MeshStreamFrame::Event { payload } => {
                    on_event(payload);
                }
                MeshStreamFrame::Done { ok, result, error } => {
                    final_result = Some(if ok {
                        Ok(result.unwrap_or(serde_json::Value::Null))
                    } else {
                        Err(SyncError::Transport(error.unwrap_or_else(|| {
                            "Remote mesh stream failed.".to_string()
                        })))
                    });
                    break;
                }
            }
        }

        conn.close(0u32.into(), b"done");
        final_result.unwrap_or_else(|| {
            Err(SyncError::Transport(
                "Peer closed mesh stream before completion.".to_string(),
            ))
        })
    }

    pub async fn mesh_proxy_local_model(
        &self,
        peer: &TrustedPeerRecord,
        endpoint_id: Option<String>,
        path: String,
        body_json: serde_json::Value,
    ) -> Result<(u16, serde_json::Value), SyncError> {
        let addr = peer.to_endpoint_addr()?;
        match self
            .send_mesh_rpc(
                addr,
                &MeshRequest::ProxyLocalModel {
                    endpoint_id,
                    path,
                    body_json,
                },
            )
            .await?
        {
            MeshResponse::ProxyLocalModelResult { status, body_json } => Ok((status, body_json)),
            MeshResponse::Unauthorized => Err(SyncError::SecurityRejected(
                "Peer rejected local model proxy request.".to_string(),
            )),
            MeshResponse::Error { message } => Err(SyncError::Transport(message)),
            _ => Err(SyncError::Transport(
                "Unexpected mesh proxy response.".to_string(),
            )),
        }
    }

    pub async fn mesh_fetch_project_file(
        &self,
        peer: &TrustedPeerRecord,
        project_id: String,
        relative_path: String,
        max_bytes: Option<u32>,
    ) -> Result<MeshFetchedFile, SyncError> {
        let addr = peer.to_endpoint_addr()?;
        match self
            .send_mesh_rpc(
                addr,
                &MeshRequest::FetchProjectFile {
                    project_id,
                    relative_path,
                    max_bytes,
                },
            )
            .await?
        {
            MeshResponse::ProjectFile { file } => Ok(file),
            MeshResponse::Unauthorized => Err(SyncError::SecurityRejected(
                "Peer rejected file fetch request.".to_string(),
            )),
            MeshResponse::Error { message } => Err(SyncError::Transport(message)),
            _ => Err(SyncError::Transport(
                "Unexpected mesh file fetch response.".to_string(),
            )),
        }
    }

    async fn send_mesh_rpc(
        &self,
        addr: EndpointAddr,
        request: &MeshRequest,
    ) -> Result<MeshResponse, SyncError> {
        let conn = tokio::time::timeout(DIAL_TIMEOUT, self.endpoint.connect(addr, SERI_MESH_ALPN))
            .await
            .map_err(|_| SyncError::Transport("Timed out reaching peer computer.".to_string()))?
            .map_err(|err| SyncError::Transport(format!("Peer mesh connection failed: {err}")))?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|err| SyncError::Transport(format!("Peer mesh stream open failed: {err}")))?;

        let req_bytes =
            serde_json::to_vec(request).map_err(|err| SyncError::Transport(err.to_string()))?;
        send.write_all(&req_bytes)
            .await
            .map_err(|err| SyncError::Transport(format!("Peer mesh write failed: {err}")))?;
        send.finish()
            .map_err(|err| SyncError::Transport(format!("Peer mesh finish failed: {err}")))?;

        let resp_bytes = recv
            .read_to_end(MAX_MESH_FRAME_BYTES)
            .await
            .map_err(|err| SyncError::Transport(format!("Peer mesh read failed: {err}")))?;

        let response: MeshResponse = serde_json::from_slice(&resp_bytes)
            .map_err(|err| SyncError::Transport(format!("Invalid mesh response: {err}")))?;

        conn.close(0u32.into(), b"done");
        Ok(response)
    }

    pub fn list_trusted_peers(&self) -> Vec<TrustedPeerRecord> {
        let mut peers: Vec<TrustedPeerRecord> = self
            .trusted_peers
            .read()
            .map(|g| g.values().cloned().collect())
            .unwrap_or_default();
        peers.sort_by_key(|a| a.added_at_ms);
        peers
    }

    pub fn add_trusted_peer(&self, peer: TrustedPeerRecord) -> Result<(), SyncError> {
        let id = EndpointId::from_str(&peer.node_id)
            .map_err(|err| SyncError::InvalidInput(format!("Invalid peer ID: {err}")))?;
        if let Ok(mut guard) = self.trusted_peers.write() {
            guard.insert(id, peer);
        }
        Ok(())
    }

    pub fn remove_trusted_peer(&self, node_id: &str) -> bool {
        let Ok(id) = EndpointId::from_str(node_id.trim()) else {
            return false;
        };
        self.trusted_peers
            .write()
            .map(|mut g| g.remove(&id).is_some())
            .unwrap_or(false)
    }

    pub fn create_pairing_invite(
        &self,
        vault_id: &str,
        recovery_code: &str,
        host_url: Option<String>,
    ) -> Result<ComputerPairingInvite, SyncError> {
        let mut raw_secret = [0u8; 24];
        getrandom::fill(&mut raw_secret)
            .map_err(|err| SyncError::Crypto(format!("CSPRNG failed: {err}")))?;
        let secret = URL_SAFE_NO_PAD.encode(raw_secret);
        let expires_at_ms = now_ms() + PAIRING_TTL_MS;

        if let Ok(mut guard) = self.pending_pairing.lock() {
            *guard = Some(PendingComputerPairing {
                secret: secret.clone(),
                expires_at_ms,
            });
        }

        let (direct_addrs, relay_url) = self.local_addr_parts();
        let payload = ComputerPairingPayload {
            vault_id: vault_id.to_string(),
            recovery_code: recovery_code.to_string(),
            node_id: self.node_id(),
            device_name: self.device_name.clone(),
            pairing_secret: secret,
            direct_addrs,
            relay_url,
            host_url,
        };
        let code = payload.encode()?;
        let qr_svg = render_qr_svg(&code)?;

        Ok(ComputerPairingInvite {
            code,
            qr_svg,
            node_id: self.node_id(),
            expires_at_ms,
        })
    }

    pub fn cancel_pairing_invite(&self) {
        if let Ok(mut guard) = self.pending_pairing.lock() {
            *guard = None;
        }
    }

    pub async fn pair_with_invite(
        &self,
        invite_code: &str,
        local_host_url: Option<String>,
    ) -> Result<(ComputerPairingPayload, TrustedPeerRecord), SyncError> {
        let payload = ComputerPairingPayload::decode(invite_code)?;
        if payload.node_id == self.node_id() {
            return Err(SyncError::InvalidInput(
                "This pairing code belongs to this same computer.".to_string(),
            ));
        }

        let peer_record = TrustedPeerRecord {
            node_id: payload.node_id.clone(),
            name: payload.device_name.clone(),
            direct_addrs: payload.direct_addrs.clone(),
            relay_url: payload.relay_url.clone(),
            host_url: payload.host_url.clone(),
            added_at_ms: now_ms(),
            last_seen_ms: Some(now_ms()),
        };
        let target_addr = peer_record.to_endpoint_addr()?;
        let (my_addrs, my_relay) = self.local_addr_parts();

        let resp = self
            .send_rpc(
                target_addr,
                &P2pRequest::PairHello {
                    pairing_secret: payload.pairing_secret.clone(),
                    device_name: self.device_name.clone(),
                    direct_addrs: my_addrs,
                    relay_url: my_relay,
                    host_url: local_host_url,
                },
            )
            .await?;

        match resp {
            P2pResponse::PairAccepted { .. } => {
                self.add_trusted_peer(peer_record.clone())?;
                Ok((payload, peer_record))
            }
            P2pResponse::Unauthorized => Err(SyncError::SecurityRejected(
                "Pairing code expired or already used. Generate a fresh code on your other computer."
                    .to_string(),
            )),
            P2pResponse::Error { message } => Err(SyncError::Transport(message)),
            _ => Err(SyncError::Transport(
                "Unexpected response while pairing computers.".to_string(),
            )),
        }
    }

    pub async fn shutdown(&self) {
        self.cancel.cancel();
        self.endpoint.close().await;
    }

    async fn send_rpc(
        &self,
        addr: EndpointAddr,
        request: &P2pRequest,
    ) -> Result<P2pResponse, SyncError> {
        let conn = tokio::time::timeout(DIAL_TIMEOUT, self.endpoint.connect(addr, SERI_SYNC_ALPN))
            .await
            .map_err(|_| SyncError::Transport("Timed out reaching peer computer.".to_string()))?
            .map_err(|err| SyncError::Transport(format!("Peer connection failed: {err}")))?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|err| SyncError::Transport(format!("Peer stream open failed: {err}")))?;

        let req_bytes =
            serde_json::to_vec(request).map_err(|err| SyncError::Transport(err.to_string()))?;
        send.write_all(&req_bytes)
            .await
            .map_err(|err| SyncError::Transport(format!("Peer stream write failed: {err}")))?;
        send.finish()
            .map_err(|err| SyncError::Transport(format!("Peer stream finish failed: {err}")))?;

        let resp_bytes = recv
            .read_to_end(MAX_FRAME_BYTES)
            .await
            .map_err(|err| SyncError::Transport(format!("Peer stream read failed: {err}")))?;

        let response: P2pResponse = serde_json::from_slice(&resp_bytes)
            .map_err(|err| SyncError::Transport(format!("Invalid peer response: {err}")))?;

        conn.close(0u32.into(), b"done");
        Ok(response)
    }

    async fn accept_loop(self: Arc<Self>) {
        loop {
            let incoming = tokio::select! {
                _ = self.cancel.cancelled() => break,
                inc = self.endpoint.accept() => match inc {
                    Some(i) => i,
                    None => break,
                }
            };
            let this = Arc::clone(&self);
            tokio::spawn(async move {
                let Ok(conn) = incoming.await else {
                    return;
                };
                let remote_id = conn.remote_id();
                if conn.alpn() == SERI_MESH_ALPN {
                    this.handle_mesh_connection(conn, remote_id).await;
                    return;
                }
                while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                    let Ok(req_bytes) = recv.read_to_end(MAX_FRAME_BYTES).await else {
                        break;
                    };
                    let response = match serde_json::from_slice::<P2pRequest>(&req_bytes) {
                        Ok(req) => this.handle_request(remote_id, req).await,
                        Err(err) => P2pResponse::Error {
                            message: format!("Invalid request: {err}"),
                        },
                    };
                    if let Ok(bytes) = serde_json::to_vec(&response) {
                        let _ = send.write_all(&bytes).await;
                        let _ = send.finish();
                    }
                }
            });
        }
    }

    async fn handle_mesh_connection(
        &self,
        conn: iroh::endpoint::Connection,
        remote_id: EndpointId,
    ) {
        let trusted = self
            .trusted_peers
            .read()
            .map(|g| g.contains_key(&remote_id))
            .unwrap_or(false);

        while let Ok((mut send, mut recv)) = conn.accept_bi().await {
            let Ok(req_bytes) = recv.read_to_end(MAX_MESH_FRAME_BYTES).await else {
                break;
            };
            let request = match serde_json::from_slice::<MeshRequest>(&req_bytes) {
                Ok(req) => req,
                Err(err) => {
                    let resp = MeshResponse::Error {
                        message: format!("Invalid mesh request: {err}"),
                    };
                    if let Ok(bytes) = serde_json::to_vec(&resp) {
                        let _ = send.write_all(&bytes).await;
                        let _ = send.finish();
                    }
                    continue;
                }
            };

            if !trusted {
                match request {
                    MeshRequest::StreamRpc { .. } => {
                        let frame = MeshStreamFrame::Done {
                            ok: false,
                            result: None,
                            error: Some("Unauthorized peer.".to_string()),
                        };
                        if let Ok(mut line) = serde_json::to_vec(&frame) {
                            line.push(b'\n');
                            let _ = send.write_all(&line).await;
                            let _ = send.finish();
                        }
                    }
                    _ => {
                        if let Ok(bytes) = serde_json::to_vec(&MeshResponse::Unauthorized) {
                            let _ = send.write_all(&bytes).await;
                            let _ = send.finish();
                        }
                    }
                }
                continue;
            }

            if let Ok(mut g) = self.trusted_peers.write() {
                if let Some(peer) = g.get_mut(&remote_id) {
                    peer.last_seen_ms = Some(now_ms());
                }
            }

            let Some(handler) = self.mesh_handler() else {
                match request {
                    MeshRequest::StreamRpc { .. } => {
                        let frame = MeshStreamFrame::Done {
                            ok: false,
                            result: None,
                            error: Some("Mesh handler not initialized on peer.".to_string()),
                        };
                        if let Ok(mut line) = serde_json::to_vec(&frame) {
                            line.push(b'\n');
                            let _ = send.write_all(&line).await;
                            let _ = send.finish();
                        }
                    }
                    _ => {
                        let resp = MeshResponse::Error {
                            message: "Mesh handler not initialized on peer.".to_string(),
                        };
                        if let Ok(bytes) = serde_json::to_vec(&resp) {
                            let _ = send.write_all(&bytes).await;
                            let _ = send.finish();
                        }
                    }
                }
                continue;
            };

            match request {
                MeshRequest::StreamRpc { method, params } => {
                    let (tx, mut rx) = mpsc::unbounded_channel::<serde_json::Value>();
                    let sink: MeshStreamSink = Arc::new(move |payload| {
                        let _ = tx.send(payload);
                    });

                    let writer_handle = tokio::spawn(async move {
                        while let Some(payload) = rx.recv().await {
                            let frame = MeshStreamFrame::Event { payload };
                            if let Ok(mut line) = serde_json::to_vec(&frame) {
                                line.push(b'\n');
                                if send.write_all(&line).await.is_err() {
                                    break;
                                }
                            }
                        }
                        send
                    });

                    let outcome = handler.start_stream_rpc(method, params, sink).await;
                    // Drop sink inside handler so writer exits cleanly, then write final Done frame.
                    if let Ok(mut send) = writer_handle.await {
                        let done = match outcome {
                            Ok(result) => MeshStreamFrame::Done {
                                ok: true,
                                result: Some(result),
                                error: None,
                            },
                            Err(error) => MeshStreamFrame::Done {
                                ok: false,
                                result: None,
                                error: Some(error),
                            },
                        };
                        if let Ok(mut line) = serde_json::to_vec(&done) {
                            line.push(b'\n');
                            let _ = send.write_all(&line).await;
                        }
                        let _ = send.finish();
                    }
                }
                MeshRequest::GetCapabilities { project_id } => {
                    let resp = match handler.get_capabilities(project_id).await {
                        Ok(capabilities) => MeshResponse::Capabilities { capabilities },
                        Err(message) => MeshResponse::Error { message },
                    };
                    if let Ok(bytes) = serde_json::to_vec(&resp) {
                        let _ = send.write_all(&bytes).await;
                        let _ = send.finish();
                    }
                }
                MeshRequest::SyncFlush => {
                    let resp = match handler.sync_flush().await {
                        Ok(synced_at_ms) => MeshResponse::SyncFlushed { synced_at_ms },
                        Err(message) => MeshResponse::Error { message },
                    };
                    if let Ok(bytes) = serde_json::to_vec(&resp) {
                        let _ = send.write_all(&bytes).await;
                        let _ = send.finish();
                    }
                }
                MeshRequest::Rpc { method, params } => {
                    let resp = match handler.call_rpc(method, params).await {
                        Ok(result) => MeshResponse::RpcResult {
                            ok: true,
                            result: Some(result),
                            error: None,
                        },
                        Err(error) => MeshResponse::RpcResult {
                            ok: false,
                            result: None,
                            error: Some(error),
                        },
                    };
                    if let Ok(bytes) = serde_json::to_vec(&resp) {
                        let _ = send.write_all(&bytes).await;
                        let _ = send.finish();
                    }
                }
                MeshRequest::ProxyLocalModel {
                    endpoint_id,
                    path,
                    body_json,
                } => {
                    let resp = match handler
                        .proxy_local_model(endpoint_id, path, body_json)
                        .await
                    {
                        Ok((status, body_json)) => {
                            MeshResponse::ProxyLocalModelResult { status, body_json }
                        }
                        Err(message) => MeshResponse::Error { message },
                    };
                    if let Ok(bytes) = serde_json::to_vec(&resp) {
                        let _ = send.write_all(&bytes).await;
                        let _ = send.finish();
                    }
                }
                MeshRequest::FetchProjectFile {
                    project_id,
                    relative_path,
                    max_bytes,
                } => {
                    let clamped = max_bytes
                        .unwrap_or(MAX_MESH_FETCH_BYTES)
                        .clamp(1, MAX_MESH_FETCH_BYTES);
                    let resp = match handler
                        .fetch_project_file(project_id, relative_path, clamped)
                        .await
                    {
                        Ok(file) => MeshResponse::ProjectFile { file },
                        Err(message) => MeshResponse::Error { message },
                    };
                    if let Ok(bytes) = serde_json::to_vec(&resp) {
                        let _ = send.write_all(&bytes).await;
                        let _ = send.finish();
                    }
                }
            }
        }
    }

    async fn handle_request(&self, remote_id: EndpointId, request: P2pRequest) -> P2pResponse {
        match request {
            P2pRequest::PairHello {
                pairing_secret,
                device_name,
                direct_addrs,
                relay_url,
                host_url,
            } => {
                let accepted = {
                    let mut guard = match self.pending_pairing.lock() {
                        Ok(g) => g,
                        Err(_) => return P2pResponse::Unauthorized,
                    };
                    match guard.as_ref() {
                        Some(pending)
                            if pending.expires_at_ms > now_ms()
                                && constant_time_eq(
                                    pending.secret.as_bytes(),
                                    pairing_secret.as_bytes(),
                                ) =>
                        {
                            *guard = None; // Single-use secret consumed!
                            true
                        }
                        _ => false,
                    }
                };
                if !accepted {
                    return P2pResponse::Unauthorized;
                }
                let record = TrustedPeerRecord {
                    node_id: remote_id.to_string(),
                    name: if device_name.trim().is_empty() {
                        "Linked computer".to_string()
                    } else {
                        device_name.trim().chars().take(64).collect()
                    },
                    direct_addrs,
                    relay_url,
                    host_url,
                    added_at_ms: now_ms(),
                    last_seen_ms: Some(now_ms()),
                };
                let _ = self.add_trusted_peer(record.clone());
                if let Ok(cb_guard) = self.on_peer_added.read() {
                    if let Some(cb) = cb_guard.as_ref() {
                        cb(record);
                    }
                }
                P2pResponse::PairAccepted {
                    node_id: self.node_id(),
                    device_name: self.device_name.clone(),
                }
            }
            other => {
                let trusted = self
                    .trusted_peers
                    .read()
                    .map(|g| g.contains_key(&remote_id))
                    .unwrap_or(false);
                if !trusted {
                    return P2pResponse::Unauthorized;
                }
                if let Ok(mut g) = self.trusted_peers.write() {
                    if let Some(peer) = g.get_mut(&remote_id) {
                        peer.last_seen_ms = Some(now_ms());
                    }
                }
                match other {
                    P2pRequest::ListPrefix { prefix } => {
                        match self.mirror.list_prefix(prefix).await {
                            Ok(keys) => P2pResponse::Keys { keys },
                            Err(err) => P2pResponse::Error {
                                message: err.to_string(),
                            },
                        }
                    }
                    P2pRequest::Get { key } => {
                        if validate_relative_key(&key).is_err() {
                            return P2pResponse::Error {
                                message: "Invalid key.".to_string(),
                            };
                        }
                        match self.mirror.get(key).await {
                            Ok(opt) => P2pResponse::Data {
                                bytes_b64: opt.map(|b| URL_SAFE_NO_PAD.encode(b)),
                            },
                            Err(err) => P2pResponse::Error {
                                message: err.to_string(),
                            },
                        }
                    }
                    P2pRequest::PutIfAbsent { key, bytes_b64 } => {
                        if validate_relative_key(&key).is_err() {
                            return P2pResponse::Error {
                                message: "Invalid key.".to_string(),
                            };
                        }
                        let Ok(bytes) = URL_SAFE_NO_PAD.decode(bytes_b64) else {
                            return P2pResponse::Error {
                                message: "Invalid base64 payload.".to_string(),
                            };
                        };
                        match self.mirror.put_if_absent(key, bytes).await {
                            Ok(created) => P2pResponse::Stored { created },
                            Err(err) => P2pResponse::Error {
                                message: err.to_string(),
                            },
                        }
                    }
                    P2pRequest::Ping => P2pResponse::Pong {
                        device_name: self.device_name.clone(),
                    },
                    P2pRequest::PairHello { .. } => P2pResponse::Unauthorized,
                }
            }
        }
    }
}

/// `SyncTransport` backed by direct P2P `iroh` QUIC peers + local encrypted mirror cache.
#[derive(Clone)]
pub struct IrohPeerTransport {
    node: Arc<IrohSyncNode>,
}

impl IrohPeerTransport {
    pub fn new(node: Arc<IrohSyncNode>) -> Self {
        Self { node }
    }
}

impl SyncTransport for IrohPeerTransport {
    fn put_if_absent(&self, key: String, bytes: Vec<u8>) -> BoxFuture<Result<bool, SyncError>> {
        let node = Arc::clone(&self.node);
        Box::pin(async move {
            let created_local = node
                .mirror
                .put_if_absent(key.clone(), bytes.clone())
                .await?;
            let encoded = URL_SAFE_NO_PAD.encode(&bytes);
            let peers = node.list_trusted_peers();
            for peer in peers {
                if let Ok(addr) = peer.to_endpoint_addr() {
                    let _ = node
                        .send_rpc(
                            addr,
                            &P2pRequest::PutIfAbsent {
                                key: key.clone(),
                                bytes_b64: encoded.clone(),
                            },
                        )
                        .await;
                }
            }
            Ok(created_local)
        })
    }

    fn list_prefix(&self, prefix: String) -> BoxFuture<Result<Vec<String>, SyncError>> {
        let node = Arc::clone(&self.node);
        Box::pin(async move {
            let mut all_keys: BTreeSet<String> = node
                .mirror
                .list_prefix(prefix.clone())
                .await?
                .into_iter()
                .collect();
            let peers = node.list_trusted_peers();
            for peer in peers {
                if let Ok(addr) = peer.to_endpoint_addr() {
                    if let Ok(P2pResponse::Keys { keys }) = node
                        .send_rpc(
                            addr,
                            &P2pRequest::ListPrefix {
                                prefix: prefix.clone(),
                            },
                        )
                        .await
                    {
                        for k in keys {
                            all_keys.insert(k);
                        }
                    }
                }
            }
            Ok(all_keys.into_iter().collect())
        })
    }

    fn get(&self, key: String) -> BoxFuture<Result<Option<Vec<u8>>, SyncError>> {
        let node = Arc::clone(&self.node);
        Box::pin(async move {
            if let Some(local) = node.mirror.get(key.clone()).await? {
                return Ok(Some(local));
            }
            let peers = node.list_trusted_peers();
            for peer in peers {
                if let Ok(addr) = peer.to_endpoint_addr() {
                    if let Ok(P2pResponse::Data {
                        bytes_b64: Some(encoded),
                    }) = node
                        .send_rpc(addr, &P2pRequest::Get { key: key.clone() })
                        .await
                    {
                        if let Ok(bytes) = URL_SAFE_NO_PAD.decode(encoded) {
                            let _ = node.mirror.put_if_absent(key.clone(), bytes.clone()).await;
                            return Ok(Some(bytes));
                        }
                    }
                }
            }
            Ok(None)
        })
    }

    fn delete(&self, key: String) -> BoxFuture<Result<bool, SyncError>> {
        let node = Arc::clone(&self.node);
        Box::pin(async move { node.mirror.delete(key).await })
    }

    fn health_check(&self) -> BoxFuture<Result<(), SyncError>> {
        let node = Arc::clone(&self.node);
        Box::pin(async move { node.mirror.health_check().await })
    }
}

fn load_or_create_iroh_secret_key(
    secrets: &Arc<dyn SecretStore>,
) -> Result<IrohSecretKey, SyncError> {
    let key = SecretKey::sync_transport_cred(IROH_NODE_KEY_SECRET_ID)?;
    if let Some(raw) = secrets.get(&key)? {
        if let Ok(bytes) = URL_SAFE_NO_PAD.decode(raw.trim()) {
            if let Ok(arr) = <[u8; 32]>::try_from(bytes.as_slice()) {
                return Ok(IrohSecretKey::from_bytes(&arr));
            }
        }
    }
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|err| SyncError::Crypto(format!("CSPRNG failed: {err}")))?;
    secrets.set(&key, &URL_SAFE_NO_PAD.encode(raw))?;
    Ok(IrohSecretKey::from_bytes(&raw))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn render_qr_svg(content: &str) -> Result<String, SyncError> {
    let code = QrCode::new(content.as_bytes())
        .map_err(|err| SyncError::InvalidInput(format!("QR generation failed: {err}")))?;
    let width = code.width();
    let quiet = 2usize;
    let total = width + quiet * 2;
    let mut path = String::new();
    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == qrcode::Color::Dark {
                use std::fmt::Write;
                let _ = write!(&mut path, "M{} {}h1v1h-1z", x + quiet, y + quiet);
            }
        }
    }
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"crispEdges\" role=\"img\" aria-label=\"Computer pairing QR code\"><path fill=\"currentColor\" d=\"{path}\"/></svg>"
    ))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use seri_extensions::memory::{MemoryScope, MemoryStore};
    use seri_extensions::policy::PolicyStore;
    use seri_storage::artifacts::ArtifactStore;
    use seri_storage::models::{CreateProjectInput, CreateSessionInput};
    use seri_storage::secrets::MemorySecretStore;
    use seri_storage::Database;
    use tempfile::TempDir;

    use super::*;
    use crate::engine::SyncEngine;

    #[tokio::test]
    async fn iroh_two_endpoints_pair_sync_and_reject_unauthorized_peers() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let dir_c = TempDir::new().unwrap();

        let secrets_a: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let secrets_b: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let secrets_c: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());

        let db_a = Database::open(&dir_a.path().join("seri.db")).unwrap();
        let engine_a = SyncEngine::new(
            db_a.clone(),
            ArtifactStore::new(dir_a.path().join("artifacts")),
            MemoryStore::from_memories_dir(dir_a.path().join("memories")),
            PolicyStore::from_policies_dir(dir_a.path().join("policies")),
            dir_a.path().join("skills"),
            Arc::clone(&secrets_a),
        );

        let db_b = Database::open(&dir_b.path().join("seri.db")).unwrap();
        let mem_b = MemoryStore::from_memories_dir(dir_b.path().join("memories"));
        let engine_b = SyncEngine::new(
            db_b.clone(),
            ArtifactStore::new(dir_b.path().join("artifacts")),
            mem_b.clone(),
            PolicyStore::from_policies_dir(dir_b.path().join("policies")),
            dir_b.path().join("skills"),
            Arc::clone(&secrets_b),
        );

        let init = engine_a.initialize_vault("Home PC").unwrap();
        let proj = db_a
            .create_project(CreateProjectInput {
                name: "P2P Workspace".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let sess = db_a
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("Zero Cloud Sync".to_string()),
            })
            .unwrap();
        db_a.append_session_message(
            &sess.id,
            "user",
            &json!({"role":"user","parts":[{"type":"text","text":"Direct QUIC sync works"}]}),
            "Direct QUIC sync works",
            1_000,
        )
        .unwrap();
        MemoryStore::from_memories_dir(dir_a.path().join("memories"))
            .write_scope_direct(&MemoryScope::User, "# User\n- Direct P2P fan\n")
            .unwrap();

        // Start two local-only iroh endpoints (no external relays needed for CI).
        let node_a = IrohSyncNode::start(
            dir_a.path().join("sync-mirror"),
            &secrets_a,
            "Home PC".to_string(),
            Vec::new(),
            false,
        )
        .await
        .unwrap();
        let node_b = IrohSyncNode::start(
            dir_b.path().join("sync-mirror"),
            &secrets_b,
            "MacBook".to_string(),
            Vec::new(),
            false,
        )
        .await
        .unwrap();
        let node_untrusted = IrohSyncNode::start(
            dir_c.path().join("sync-mirror"),
            &secrets_c,
            "Stranger".to_string(),
            Vec::new(),
            false,
        )
        .await
        .unwrap();

        // 1-step pairing: PC generates invite, MacBook pairs over QUIC.
        let invite = node_a
            .create_pairing_invite(&init.vault_id, &init.recovery_code, None)
            .unwrap();
        assert!(invite.code.starts_with(PAIRING_CODE_PREFIX));
        assert!(invite.qr_svg.contains("<svg"));

        let (payload, _peer_rec) = node_b.pair_with_invite(&invite.code, None).await.unwrap();
        assert_eq!(payload.vault_id, init.vault_id);
        engine_b
            .join_vault(&payload.vault_id, &payload.recovery_code, "MacBook")
            .unwrap();

        // Mutual trust established!
        assert_eq!(node_a.list_trusted_peers().len(), 1);
        assert_eq!(node_b.list_trusted_peers().len(), 1);

        // Unauthorized third computer must be rejected even if it knows PC's EndpointAddr!
        let unauth_resp = node_untrusted
            .send_rpc(
                node_a.endpoint_addr(),
                &P2pRequest::ListPrefix {
                    prefix: "vault/".to_string(),
                },
            )
            .await
            .unwrap();
        assert!(matches!(unauth_resp, P2pResponse::Unauthorized));

        // PC pushes -> MacBook pulls directly over iroh QUIC with zero cloud storage!
        let transport_a = IrohPeerTransport::new(Arc::clone(&node_a));
        let transport_b = IrohPeerTransport::new(Arc::clone(&node_b));

        let pushed = engine_a.push(&transport_a).await.unwrap();
        assert!(pushed.pushed_segment);

        let pulled = engine_b.pull(&transport_b).await.unwrap();
        assert_eq!(pulled.pulled_segments, 1);

        let proj_b = db_b.get_project(&proj.id).unwrap().unwrap();
        assert_eq!(proj_b.name, "P2P Workspace");
        let msgs_b = db_b
            .list_portable_session_messages(&sess.id, "dev-b")
            .unwrap();
        assert_eq!(msgs_b.len(), 1);
        assert!(msgs_b[0].search_text.contains("Direct QUIC sync works"));
        assert!(mem_b
            .read_scope(&MemoryScope::User)
            .unwrap()
            .content
            .contains("Direct P2P fan"));

        node_a.shutdown().await;
        node_b.shutdown().await;
        node_untrusted.shutdown().await;
    }

    #[tokio::test]
    async fn iroh_mesh_capabilities_stream_and_untrusted_rejection() {
        use crate::mesh::{MeshBoxFuture, MeshNodeRole, MeshOsKind, NodeCapabilities};
        use seri_storage::secrets::MemorySecretStore;
        use std::sync::Mutex as StdMutex;
        use tempfile::TempDir;

        struct FakeMeshHandler;

        impl MeshRequestHandler for FakeMeshHandler {
            fn get_capabilities(
                &self,
                _project_id: Option<String>,
            ) -> MeshBoxFuture<Result<NodeCapabilities, String>> {
                Box::pin(async {
                    Ok(NodeCapabilities {
                        device_id: "dev-mac-mini".to_string(),
                        node_id: None,
                        device_name: "Mac Mini 24/7".to_string(),
                        os: MeshOsKind::MacOs,
                        role: MeshNodeRole::AlwaysOnHost,
                        online: true,
                        on_ac_power: Some(true),
                        battery_pct: None,
                        gpu_summary: Some("Apple M4".to_string()),
                        local_models: vec!["qwen3:32b".to_string()],
                        project_git_states: Vec::new(),
                        updated_at_ms: 1234,
                    })
                })
            }

            fn sync_flush(&self) -> MeshBoxFuture<Result<i64, String>> {
                Box::pin(async { Ok(99_000) })
            }

            fn call_rpc(
                &self,
                method: String,
                _params: serde_json::Value,
            ) -> MeshBoxFuture<Result<serde_json::Value, String>> {
                Box::pin(async move { Ok(serde_json::json!({ "echoed": method })) })
            }

            fn start_stream_rpc(
                &self,
                method: String,
                _params: serde_json::Value,
                on_event: MeshStreamSink,
            ) -> MeshBoxFuture<Result<serde_json::Value, String>> {
                Box::pin(async move {
                    on_event(serde_json::json!({ "type": "delta", "text": "hello " }));
                    on_event(serde_json::json!({ "type": "delta", "text": "mesh" }));
                    Ok(serde_json::json!({ "doneMethod": method }))
                })
            }

            fn proxy_local_model(
                &self,
                _endpoint_id: Option<String>,
                path: String,
                _body_json: serde_json::Value,
            ) -> MeshBoxFuture<Result<(u16, serde_json::Value), String>> {
                Box::pin(async move { Ok((200, serde_json::json!({ "proxiedPath": path }))) })
            }

            fn fetch_project_file(
                &self,
                _project_id: String,
                relative_path: String,
                _max_bytes: u32,
            ) -> MeshBoxFuture<Result<MeshFetchedFile, String>> {
                Box::pin(async move {
                    Ok(MeshFetchedFile {
                        filename: relative_path,
                        mime: "text/plain".to_string(),
                        bytes_b64: URL_SAFE_NO_PAD.encode(b"hello"),
                        sha256: "abc".to_string(),
                        bytes: 5,
                    })
                })
            }
        }

        let dir_host = TempDir::new().unwrap();
        let dir_client = TempDir::new().unwrap();
        let dir_stranger = TempDir::new().unwrap();
        let secrets_host: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let secrets_client: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());
        let secrets_stranger: Arc<dyn SecretStore> = Arc::new(MemorySecretStore::new());

        let host = IrohSyncNode::start(
            dir_host.path().join("mirror"),
            &secrets_host,
            "Mac Mini 24/7".to_string(),
            Vec::new(),
            false,
        )
        .await
        .unwrap();
        host.set_mesh_handler(Arc::new(FakeMeshHandler));

        let client = IrohSyncNode::start(
            dir_client.path().join("mirror"),
            &secrets_client,
            "Laptop".to_string(),
            Vec::new(),
            false,
        )
        .await
        .unwrap();

        let stranger = IrohSyncNode::start(
            dir_stranger.path().join("mirror"),
            &secrets_stranger,
            "Stranger".to_string(),
            Vec::new(),
            false,
        )
        .await
        .unwrap();

        let invite = host
            .create_pairing_invite("vault-mesh", "recovery-code", None)
            .unwrap();
        let (_payload, peer_rec) = client.pair_with_invite(&invite.code, None).await.unwrap();

        let caps = client.mesh_get_capabilities(&peer_rec, None).await.unwrap();
        assert_eq!(caps.device_id, "dev-mac-mini");
        assert_eq!(caps.local_models, vec!["qwen3:32b".to_string()]);

        let flushed = client.mesh_sync_flush(&peer_rec).await.unwrap();
        assert_eq!(flushed, 99_000);

        let received = Arc::new(StdMutex::new(Vec::<serde_json::Value>::new()));
        let recv_clone = Arc::clone(&received);
        let done = client
            .mesh_stream_rpc(
                &peer_rec,
                "send_chat_message".to_string(),
                serde_json::json!({}),
                Arc::new(move |ev| {
                    recv_clone.lock().unwrap().push(ev);
                }),
            )
            .await
            .unwrap();
        assert_eq!(done["doneMethod"], "send_chat_message");
        assert_eq!(received.lock().unwrap().len(), 2);

        let (status, body) = client
            .mesh_proxy_local_model(
                &peer_rec,
                None,
                "/v1/models".to_string(),
                serde_json::json!({}),
            )
            .await
            .unwrap();
        assert_eq!(status, 200);
        assert_eq!(body["proxiedPath"], "/v1/models");

        let fetched = client
            .mesh_fetch_project_file(&peer_rec, "p1".to_string(), "README.md".to_string(), None)
            .await
            .unwrap();
        assert_eq!(fetched.filename, "README.md");

        // Untrusted node must be rejected over SERI_MESH_ALPN!
        let unauth_peer = TrustedPeerRecord {
            node_id: host.node_id(),
            name: "Mac Mini".to_string(),
            direct_addrs: host.local_addr_parts().0,
            relay_url: host.local_addr_parts().1,
            host_url: None,
            added_at_ms: 0,
            last_seen_ms: None,
        };
        let err = stranger
            .mesh_get_capabilities(&unauth_peer, None)
            .await
            .unwrap_err();
        assert!(matches!(err, SyncError::SecurityRejected(_)));

        host.shutdown().await;
        client.shutdown().await;
        stranger.shutdown().await;
    }
}
