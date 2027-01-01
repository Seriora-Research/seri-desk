use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use seri_connectors::builtins::google_workspace::{GOOGLE_AUTHORIZE_URL, GOOGLE_TOKEN_URL};
use seri_connectors::{
    resolve_google_oauth_client, run_standard_oauth_pkce_flow, StandardOAuthPkceOptions,
};
use seri_storage::models::{Project, GENERAL_PROJECT_ID};
use seri_storage::secrets::SecretKey;
use seri_sync::{
    discover_vault_id_in_keys, probe_vault_folder, ComputerPairingInvite, FolderTransport,
    GoogleDriveConfig, GoogleDriveSecret, GoogleDriveTransport, InitSyncVaultResult,
    IrohPeerTransport, IrohSyncNode, S3CompatibleTransport, S3Secret, S3TransportConfig,
    SyncFolderProbe, SyncRunReport, SyncStatusView, SyncTransport, SyncTransportConfig,
    SyncTransportCredentials, SyncTransportKind, TrustedPeerRecord, WebDavSecret, WebDavTransport,
    WebDavTransportConfig, SYNC_P2P_PEERS_SETTING_KEY, SYNC_TRANSPORT_CONFIG_SETTING_KEY,
    SYNC_TRANSPORT_CRED_ID,
};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::state::AppState;

pub const SYNC_STATUS_CHANGED_EVENT: &str = "seri:sync-status-changed";
pub const SYNC_DATA_PULLED_EVENT: &str = "seri:sync-data-pulled";

const SYNC_DEBOUNCE_DELAY: Duration = Duration::from_secs(2);
const SYNC_PERIODIC_INTERVAL: Duration = Duration::from_secs(45);

#[derive(Default)]
pub struct SyncRuntime {
    notify: Arc<Notify>,
    syncing: AtomicBool,
    last_error: Mutex<Option<String>>,
    oauth_cancel: Mutex<Option<CancellationToken>>,
    pub(crate) p2p_node: tokio::sync::Mutex<Option<Arc<IrohSyncNode>>>,
}

impl SyncRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn notify_local_change(&self) {
        self.notify.notify_one();
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_last_error(&self, err: Option<String>) {
        if let Ok(mut g) = self.last_error.lock() {
            *g = err;
        }
    }

    pub fn cancel_oauth(&self) -> bool {
        if let Ok(mut g) = self.oauth_cancel.lock() {
            if let Some(tok) = g.take() {
                tok.cancel();
                return true;
            }
        }
        false
    }

    fn install_oauth_cancel(&self, cancel: CancellationToken) {
        if let Ok(mut g) = self.oauth_cancel.lock() {
            if let Some(prev) = g.replace(cancel) {
                prev.cancel();
            }
        }
    }

    fn clear_oauth_cancel(&self) {
        if let Ok(mut g) = self.oauth_cancel.lock() {
            *g = None;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureSyncFolderInput {
    pub folder_path: String,
    #[serde(default)]
    pub device_name: Option<String>,
    #[serde(default)]
    pub recovery_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureSyncS3Input {
    pub endpoint: String,
    pub bucket: String,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub prefix: Option<String>,
    pub access_key_id: String,
    pub secret_access_key: String,
    #[serde(default)]
    pub device_name: Option<String>,
    #[serde(default)]
    pub recovery_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureSyncWebDavInput {
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub prefix: Option<String>,
    #[serde(default)]
    pub device_name: Option<String>,
    #[serde(default)]
    pub recovery_code: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureSyncGoogleDriveInput {
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub device_name: Option<String>,
    #[serde(default)]
    pub recovery_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ConfigureSyncResult {
    pub status: SyncStatusView,
    pub created_recovery_code: Option<String>,
    pub report: SyncRunReport,
}

pub fn default_device_name() -> String {
    for key in ["COMPUTERNAME", "HOSTNAME", "HOST"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return trimmed.chars().take(64).collect();
            }
        }
    }
    "This computer".to_string()
}

pub fn load_sync_transport_config(state: &AppState) -> SyncTransportConfig {
    state
        .db
        .get_setting(SYNC_TRANSPORT_CONFIG_SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<SyncTransportConfig>(v).ok())
        .unwrap_or_default()
}

pub fn load_trusted_p2p_peers(state: &AppState) -> Vec<TrustedPeerRecord> {
    state
        .db
        .get_setting(SYNC_P2P_PEERS_SETTING_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_value::<Vec<TrustedPeerRecord>>(v).ok())
        .unwrap_or_default()
}

fn save_trusted_p2p_peers(state: &AppState, peers: &[TrustedPeerRecord]) -> Result<(), String> {
    let val = serde_json::to_value(peers).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(SYNC_P2P_PEERS_SETTING_KEY, &val)
        .map_err(|err| err.to_string())
}

pub async fn ensure_p2p_node(
    state: &AppState,
    use_n0_preset: bool,
) -> Result<Arc<IrohSyncNode>, String> {
    let mut guard = state.sync_runtime.p2p_node.lock().await;
    if let Some(existing) = guard.as_ref() {
        return Ok(Arc::clone(existing));
    }
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    let initial_peers = load_trusted_p2p_peers(state);
    let node = IrohSyncNode::start(
        state.data_dir.join("sync-mirror"),
        &state.secrets,
        dev.device_name,
        initial_peers,
        use_n0_preset,
    )
    .await
    .map_err(|err| err.to_string())?;

    let state_cb = state.clone();
    node.set_mesh_handler(crate::mesh::AppMeshRequestHandler::new(state.clone()));
    node.set_on_peer_added(Arc::new(move |peer| {
        let mut peers = load_trusted_p2p_peers(&state_cb);
        peers.retain(|p| p.node_id != peer.node_id);
        peers.push(peer);
        let _ = save_trusted_p2p_peers(&state_cb, &peers);
        if matches!(
            load_sync_transport_config(&state_cb),
            SyncTransportConfig::None | SyncTransportConfig::IrohPeer { .. }
        ) {
            let cfg = SyncTransportConfig::IrohPeer {
                peer_count: u32::try_from(peers.len()).unwrap_or(u32::MAX),
            };
            if let Ok(val) = serde_json::to_value(&cfg) {
                let _ = state_cb
                    .db
                    .set_setting(SYNC_TRANSPORT_CONFIG_SETTING_KEY, &val);
            }
        }
        if let Ok(status) = get_sync_status_impl(&state_cb) {
            state_cb.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
        }
        state_cb.sync_runtime.notify_local_change();
    }));

    *guard = Some(Arc::clone(&node));
    Ok(node)
}

pub async fn shutdown_p2p_node(state: &AppState) {
    let existing = {
        let mut guard = state.sync_runtime.p2p_node.lock().await;
        guard.take()
    };
    if let Some(node) = existing {
        node.shutdown().await;
    }
}

pub async fn start_p2p_if_configured(state: &AppState) {
    let cfg = load_sync_transport_config(state);
    let has_peers = !load_trusted_p2p_peers(state).is_empty();
    if matches!(cfg, SyncTransportConfig::IrohPeer { .. }) || has_peers {
        if let Err(err) = ensure_p2p_node(state, true).await {
            eprintln!("[seri-sync] P2P startup error: {err}");
        }
    }
}

fn save_sync_transport_config(
    state: &AppState,
    config: &SyncTransportConfig,
    creds: Option<&SyncTransportCredentials>,
) -> Result<(), String> {
    let val = serde_json::to_value(config).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(SYNC_TRANSPORT_CONFIG_SETTING_KEY, &val)
        .map_err(|err| err.to_string())?;
    let key =
        SecretKey::sync_transport_cred(SYNC_TRANSPORT_CRED_ID).map_err(|err| err.to_string())?;
    match creds {
        Some(secret) => {
            let json = serde_json::to_string(secret).map_err(|err| err.to_string())?;
            state
                .secrets
                .set(&key, &json)
                .map_err(|err| err.to_string())?;
        }
        None => {
            let _ = state.secrets.delete(&key);
        }
    }
    Ok(())
}

fn load_sync_transport_credentials(
    state: &AppState,
) -> Result<Option<SyncTransportCredentials>, String> {
    let key =
        SecretKey::sync_transport_cred(SYNC_TRANSPORT_CRED_ID).map_err(|err| err.to_string())?;
    let Some(raw) = state.secrets.get(&key).map_err(|err| err.to_string())? else {
        return Ok(None);
    };
    let parsed = serde_json::from_str::<SyncTransportCredentials>(&raw)
        .map_err(|err| format!("Stored sync credentials are invalid: {err}"))?;
    Ok(Some(parsed))
}

pub async fn build_active_transport(
    state: &AppState,
) -> Result<Option<Box<dyn SyncTransport>>, String> {
    let cfg = load_sync_transport_config(state);
    match cfg {
        SyncTransportConfig::None => Ok(None),
        SyncTransportConfig::IrohPeer { .. } => {
            let node = ensure_p2p_node(state, true).await?;
            Ok(Some(Box::new(IrohPeerTransport::new(node))))
        }
        SyncTransportConfig::Folder { path } => {
            let t = FolderTransport::new(PathBuf::from(path)).map_err(|err| err.to_string())?;
            Ok(Some(Box::new(t)))
        }
        SyncTransportConfig::S3 {
            endpoint,
            bucket,
            region,
            prefix,
        } => {
            let secret = match load_sync_transport_credentials(state)? {
                Some(SyncTransportCredentials::S3(s)) => s,
                _ => {
                    return Err(
                        "S3 sync credentials are missing from the OS Keychain. Reconnect S3 in Settings -> Devices."
                            .to_string(),
                    );
                }
            };
            let t = S3CompatibleTransport::new(
                state.provider_client.http_client().clone(),
                S3TransportConfig {
                    endpoint,
                    bucket,
                    region,
                    prefix,
                },
                secret,
            )
            .map_err(|err| err.to_string())?;
            Ok(Some(Box::new(t)))
        }
        SyncTransportConfig::WebDav {
            base_url,
            username,
            prefix,
        } => {
            let secret = match load_sync_transport_credentials(state)? {
                Some(SyncTransportCredentials::WebDav(s)) => s,
                _ => WebDavSecret {
                    password: String::new(),
                },
            };
            let t = WebDavTransport::new(
                state.provider_client.http_client().clone(),
                WebDavTransportConfig {
                    base_url,
                    username,
                    prefix,
                },
                secret,
            )
            .map_err(|err| err.to_string())?;
            Ok(Some(Box::new(t)))
        }
        SyncTransportConfig::GoogleDrive {
            account_email,
            api_base_override,
        } => {
            let secret = match load_sync_transport_credentials(state)? {
                Some(SyncTransportCredentials::GoogleDrive(s)) => s,
                _ => {
                    return Err(
                        "Google Drive sign-in expired. Reconnect Google Drive in Settings -> Devices."
                            .to_string(),
                    );
                }
            };
            let t = GoogleDriveTransport::new(
                state.provider_client.http_client().clone(),
                GoogleDriveConfig {
                    account_email,
                    api_base_override,
                },
                secret,
                Arc::clone(&state.secrets),
            )
            .map_err(|err| err.to_string())?;
            Ok(Some(Box::new(t)))
        }
    }
}

pub fn get_sync_status_impl(state: &AppState) -> Result<SyncStatusView, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    let cfg = load_sync_transport_config(state);
    let transport_kind = cfg.kind();
    let configured = dev.vault_id.is_some() && transport_kind != SyncTransportKind::None;
    Ok(SyncStatusView {
        configured,
        device_id: dev.device_id,
        device_name: dev.device_name,
        vault_id: dev.vault_id,
        transport_kind,
        transport_label: cfg.display_label(),
        last_sync_at_ms: dev.last_sync_at_ms,
        last_error: state.sync_runtime.last_error(),
    })
}

pub fn probe_sync_folder_impl(folder_path: &str) -> Result<SyncFolderProbe, String> {
    probe_vault_folder(Path::new(folder_path.trim())).map_err(|err| err.to_string())
}

pub fn initialize_sync_vault_impl(
    state: &AppState,
    device_name: Option<&str>,
) -> Result<InitSyncVaultResult, String> {
    let fallback = default_device_name();
    let effective_name = device_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback);
    let result = state
        .sync
        .initialize_vault(effective_name)
        .map_err(|err| err.to_string())?;
    if let Ok(status) = get_sync_status_impl(state) {
        state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    }
    Ok(result)
}

pub fn join_sync_vault_impl(
    state: &AppState,
    vault_id: &str,
    recovery_code: &str,
    device_name: Option<&str>,
) -> Result<SyncStatusView, String> {
    let fallback = default_device_name();
    let effective_name = device_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback);
    state
        .sync
        .join_vault(vault_id, recovery_code, effective_name)
        .map_err(|err| err.to_string())?;
    let status = get_sync_status_impl(state)?;
    state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    Ok(status)
}

pub fn get_sync_recovery_code_impl(state: &AppState) -> Result<String, String> {
    state
        .sync
        .export_recovery_code()
        .map_err(|err| err.to_string())
}

async fn connect_transport_and_sync(
    state: &AppState,
    transport: Box<dyn SyncTransport>,
    config: SyncTransportConfig,
    creds: Option<SyncTransportCredentials>,
    device_name: Option<&str>,
    recovery_code: Option<&str>,
) -> Result<ConfigureSyncResult, String> {
    transport
        .health_check()
        .await
        .map_err(|err| err.to_string())?;

    let existing_keys = transport
        .list_prefix("vault/".to_string())
        .await
        .map_err(|err| err.to_string())?;
    let remote_vault_id = discover_vault_id_in_keys(&existing_keys);

    let fallback = default_device_name();
    let effective_name = device_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&fallback);
    let local_state = state
        .db
        .ensure_sync_device_state(effective_name)
        .map_err(|err| err.to_string())?;
    let trimmed_code = recovery_code.map(str::trim).filter(|s| !s.is_empty());

    let mut created_recovery_code: Option<String> = None;

    match (remote_vault_id, local_state.vault_id.clone(), trimmed_code) {
        (Some(remote_vid), Some(local_vid), None) if remote_vid == local_vid => {
            // Already paired with this exact vault on this computer.
        }
        (Some(remote_vid), _, Some(code)) => {
            state
                .sync
                .join_vault(&remote_vid, code, effective_name)
                .map_err(|err| err.to_string())?;
        }
        (Some(remote_vid), _, None) => {
            return Err(format!(
                "EXISTING_VAULT:{remote_vid}:This storage already contains an encrypted Seri vault. Enter your recovery key to connect this computer."
            ));
        }
        (None, Some(_local_vid), None) => {
            // Reuse existing local vault and seed this new storage backend.
        }
        (None, _, Some(_code)) => {
            return Err(
                "No existing Seri sync vault was found in this location yet. Leave the recovery key blank to start a new vault here, or choose the folder used by your first computer."
                    .to_string(),
            );
        }
        (None, None, None) => {
            let init = state
                .sync
                .initialize_vault(effective_name)
                .map_err(|err| err.to_string())?;
            created_recovery_code = Some(init.recovery_code);
        }
    }

    save_sync_transport_config(state, &config, creds.as_ref())?;

    let report = match state.sync.sync_once(transport.as_ref()).await {
        Ok(rep) => {
            state.sync_runtime.set_last_error(None);
            rep
        }
        Err(err) => {
            let msg = err.to_string();
            state.sync_runtime.set_last_error(Some(msg.clone()));
            if let Ok(status) = get_sync_status_impl(state) {
                state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
            }
            return Err(msg);
        }
    };

    let status = get_sync_status_impl(state)?;
    state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    if report.pulled_segments > 0 {
        state.emit_ui_event(SYNC_DATA_PULLED_EVENT, &report);
    }
    state.sync_runtime.notify_local_change();

    Ok(ConfigureSyncResult {
        status,
        created_recovery_code,
        report,
    })
}

pub async fn configure_sync_folder_impl(
    state: &AppState,
    input: ConfigureSyncFolderInput,
) -> Result<ConfigureSyncResult, String> {
    let raw = input.folder_path.trim();
    if raw.is_empty() {
        return Err("Please choose a folder to sync with.".to_string());
    }
    let path = PathBuf::from(raw);
    let transport = FolderTransport::new(path.clone()).map_err(|err| err.to_string())?;
    let clean_path = std::fs::canonicalize(&path)
        .ok()
        .map(|p| {
            let s = p.to_string_lossy().to_string();
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
        })
        .unwrap_or_else(|| raw.to_string());
    connect_transport_and_sync(
        state,
        Box::new(transport),
        SyncTransportConfig::Folder { path: clean_path },
        None,
        input.device_name.as_deref(),
        input.recovery_code.as_deref(),
    )
    .await
}

pub async fn configure_sync_s3_impl(
    state: &AppState,
    input: ConfigureSyncS3Input,
) -> Result<ConfigureSyncResult, String> {
    let cfg = S3TransportConfig {
        endpoint: input.endpoint.trim().to_string(),
        bucket: input.bucket.trim().to_string(),
        region: input
            .region
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("auto")
            .to_string(),
        prefix: input.prefix.unwrap_or_default().trim().to_string(),
    };
    let secret = S3Secret {
        access_key_id: input.access_key_id.trim().to_string(),
        secret_access_key: input.secret_access_key.trim().to_string(),
    };
    let transport = S3CompatibleTransport::new(
        state.provider_client.http_client().clone(),
        cfg.clone(),
        secret.clone(),
    )
    .map_err(|err| err.to_string())?;

    connect_transport_and_sync(
        state,
        Box::new(transport),
        SyncTransportConfig::S3 {
            endpoint: cfg.endpoint,
            bucket: cfg.bucket,
            region: cfg.region,
            prefix: cfg.prefix,
        },
        Some(SyncTransportCredentials::S3(secret)),
        input.device_name.as_deref(),
        input.recovery_code.as_deref(),
    )
    .await
}

pub async fn configure_sync_webdav_impl(
    state: &AppState,
    input: ConfigureSyncWebDavInput,
) -> Result<ConfigureSyncResult, String> {
    let cfg = WebDavTransportConfig {
        base_url: input.base_url.trim().to_string(),
        username: input.username.trim().to_string(),
        prefix: input.prefix.unwrap_or_default().trim().to_string(),
    };
    let secret = WebDavSecret {
        password: input.password,
    };
    let transport = WebDavTransport::new(
        state.provider_client.http_client().clone(),
        cfg.clone(),
        secret.clone(),
    )
    .map_err(|err| err.to_string())?;

    connect_transport_and_sync(
        state,
        Box::new(transport),
        SyncTransportConfig::WebDav {
            base_url: cfg.base_url,
            username: cfg.username,
            prefix: cfg.prefix,
        },
        Some(SyncTransportCredentials::WebDav(secret)),
        input.device_name.as_deref(),
        input.recovery_code.as_deref(),
    )
    .await
}

pub async fn configure_sync_google_drive_impl<F>(
    state: &AppState,
    input: ConfigureSyncGoogleDriveInput,
    on_open_url: F,
) -> Result<ConfigureSyncResult, String>
where
    F: Fn(&str) + Send + Sync + 'static,
{
    let (client_id, client_secret) =
        resolve_google_oauth_client(input.client_id.as_deref(), input.client_secret.as_deref());
    let client_id = client_id.ok_or_else(|| {
        "Google Drive sign-in needs a Google OAuth Client ID on custom builds (or use Synced folder with Google Drive Desktop in one click)."
            .to_string()
    })?;

    let cancel = CancellationToken::new();
    state.sync_runtime.install_oauth_cancel(cancel.clone());

    let mut opts = StandardOAuthPkceOptions::new(
        GOOGLE_AUTHORIZE_URL,
        GOOGLE_TOKEN_URL,
        client_id.clone(),
        vec![
            "openid".to_string(),
            "email".to_string(),
            "https://www.googleapis.com/auth/drive.appdata".to_string(),
        ],
    );
    opts.client_secret = client_secret.clone();
    opts.extra_auth_params = vec![
        ("access_type".to_string(), "offline".to_string()),
        ("prompt".to_string(), "consent".to_string()),
    ];

    let grant = run_standard_oauth_pkce_flow(
        opts,
        move |url| {
            on_open_url(url);
            Ok(())
        },
        cancel,
    )
    .await
    .map_err(|err| err.to_string());
    state.sync_runtime.clear_oauth_cancel();
    let grant = grant?;

    let account_email =
        fetch_google_email(state.provider_client.http_client(), &grant.access_token).await;

    let secret = GoogleDriveSecret {
        access_token: grant.access_token,
        refresh_token: grant.refresh_token,
        expires_at_ms: grant.expires_at_ms,
        client_id: Some(client_id),
        client_secret,
        token_url: Some(GOOGLE_TOKEN_URL.to_string()),
    };
    let drive_cfg = GoogleDriveConfig {
        account_email: account_email.clone(),
        api_base_override: None,
    };
    let transport = GoogleDriveTransport::new(
        state.provider_client.http_client().clone(),
        drive_cfg,
        secret.clone(),
        Arc::clone(&state.secrets),
    )
    .map_err(|err| err.to_string())?;

    connect_transport_and_sync(
        state,
        Box::new(transport),
        SyncTransportConfig::GoogleDrive {
            account_email,
            api_base_override: None,
        },
        Some(SyncTransportCredentials::GoogleDrive(secret)),
        input.device_name.as_deref(),
        input.recovery_code.as_deref(),
    )
    .await
}

async fn fetch_google_email(client: &reqwest::Client, access_token: &str) -> Option<String> {
    let resp = client
        .get("https://openidconnect.googleapis.com/v1/userinfo")
        .bearer_auth(access_token)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    body.get("email")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn disable_sync_impl(state: &AppState) -> Result<SyncStatusView, String> {
    state.sync_runtime.cancel_oauth();
    save_sync_transport_config(state, &SyncTransportConfig::None, None)?;
    state.sync_runtime.set_last_error(None);
    let status = get_sync_status_impl(state)?;
    state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    Ok(status)
}

pub async fn run_sync_now_impl(state: &AppState) -> Result<SyncRunReport, String> {
    if state
        .sync_runtime
        .syncing
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Ok(SyncRunReport::default());
    }

    struct ResetGuard<'a>(&'a AtomicBool);
    impl Drop for ResetGuard<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }
    let _reset = ResetGuard(&state.sync_runtime.syncing);

    let Some(transport) = build_active_transport(state).await? else {
        return Err("Sync is not turned on yet.".to_string());
    };

    let result = state.sync.sync_once(transport.as_ref()).await;
    match result {
        Ok(report) => {
            state.sync_runtime.set_last_error(None);
            if let Ok(status) = get_sync_status_impl(state) {
                state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
            }
            if report.pulled_segments > 0 {
                state.emit_ui_event(SYNC_DATA_PULLED_EVENT, &report);
            }
            Ok(report)
        }
        Err(err) => {
            let msg = err.to_string();
            state.sync_runtime.set_last_error(Some(msg.clone()));
            if let Ok(status) = get_sync_status_impl(state) {
                state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
            }
            Err(msg)
        }
    }
}

pub fn spawn_sync_loop(state: AppState, cancel: CancellationToken) {
    tokio::spawn(async move {
        let notify = Arc::clone(&state.sync_runtime.notify);
        loop {
            let configured = !matches!(
                load_sync_transport_config(&state),
                SyncTransportConfig::None
            );
            if !configured {
                // Zero CPU / zero disk I/O while sync is turned off.
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = notify.notified() => {}
                }
                continue;
            }

            let triggered_by_change = tokio::select! {
                _ = cancel.cancelled() => break,
                _ = notify.notified() => true,
                _ = tokio::time::sleep(SYNC_PERIODIC_INTERVAL) => false,
            };

            if triggered_by_change {
                // Coalesce burst edits (e.g., multi-step tool turns) into one clean segment.
                tokio::select! {
                    _ = cancel.cancelled() => break,
                    _ = tokio::time::sleep(SYNC_DEBOUNCE_DELAY) => {}
                }
            }

            if matches!(
                load_sync_transport_config(&state),
                SyncTransportConfig::None
            ) {
                continue;
            }
            if let Err(err) = run_sync_now_impl(&state).await {
                eprintln!("[seri-sync] background sync error: {err}");
            }
        }
    });
}

pub async fn start_computer_pairing_impl(
    state: &AppState,
    use_n0_preset: bool,
) -> Result<ComputerPairingInvite, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    let (vault_id, recovery_code) = match dev.vault_id {
        Some(vid) => {
            let code = state
                .sync
                .export_recovery_code()
                .map_err(|err| err.to_string())?;
            (vid, code)
        }
        None => {
            let init = state
                .sync
                .initialize_vault(&dev.device_name)
                .map_err(|err| err.to_string())?;
            (init.vault_id, init.recovery_code)
        }
    };

    let node = ensure_p2p_node(state, use_n0_preset).await?;
    // Seed local mirror right away so the pairing computer can pull immediately on connect!
    let _ = state.sync.push(node.mirror()).await;

    let remote_status = state.remote.status();
    let host_url = if remote_status.running {
        remote_status.connect_urls.into_iter().next()
    } else {
        None
    };

    node.create_pairing_invite(&vault_id, &recovery_code, host_url)
        .map_err(|err| err.to_string())
}

pub async fn cancel_computer_pairing_impl(state: &AppState) {
    let guard = state.sync_runtime.p2p_node.lock().await;
    if let Some(node) = guard.as_ref() {
        node.cancel_pairing_invite();
    }
}

pub async fn pair_with_computer_impl(
    state: &AppState,
    invite_code: &str,
    use_n0_preset: bool,
) -> Result<ConfigureSyncResult, String> {
    let node = ensure_p2p_node(state, use_n0_preset).await?;
    let remote_status = state.remote.status();
    let local_host_url = if remote_status.running {
        remote_status.connect_urls.into_iter().next()
    } else {
        None
    };
    let (payload, peer_rec) = node
        .pair_with_invite(invite_code, local_host_url)
        .await
        .map_err(|err| err.to_string())?;

    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    state
        .sync
        .join_vault(&payload.vault_id, &payload.recovery_code, &dev.device_name)
        .map_err(|err| err.to_string())?;

    let mut peers = load_trusted_p2p_peers(state);
    peers.retain(|p| p.node_id != peer_rec.node_id);
    peers.push(peer_rec);
    save_trusted_p2p_peers(state, &peers)?;

    let current_cfg = load_sync_transport_config(state);
    if matches!(
        current_cfg,
        SyncTransportConfig::None | SyncTransportConfig::IrohPeer { .. }
    ) {
        let cfg = SyncTransportConfig::IrohPeer {
            peer_count: u32::try_from(peers.len()).unwrap_or(u32::MAX),
        };
        let val = serde_json::to_value(&cfg).map_err(|err| err.to_string())?;
        state
            .db
            .set_setting(SYNC_TRANSPORT_CONFIG_SETTING_KEY, &val)
            .map_err(|err| err.to_string())?;
    }

    let transport = IrohPeerTransport::new(node);
    let report = state
        .sync
        .sync_once(&transport)
        .await
        .map_err(|err| err.to_string())?;
    state.sync_runtime.set_last_error(None);
    let status = get_sync_status_impl(state)?;
    state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    if report.pulled_segments > 0 {
        state.emit_ui_event(SYNC_DATA_PULLED_EVENT, &report);
    }
    state.sync_runtime.notify_local_change();

    Ok(ConfigureSyncResult {
        status,
        created_recovery_code: None,
        report,
    })
}

pub fn list_trusted_p2p_peers_impl(state: &AppState) -> Vec<TrustedPeerRecord> {
    load_trusted_p2p_peers(state)
}

pub async fn remove_trusted_p2p_peer_impl(state: &AppState, node_id: &str) -> Result<bool, String> {
    let mut peers = load_trusted_p2p_peers(state);
    let before = peers.len();
    peers.retain(|p| p.node_id != node_id.trim());
    let removed = peers.len() != before;
    save_trusted_p2p_peers(state, &peers)?;
    {
        let guard = state.sync_runtime.p2p_node.lock().await;
        if let Some(node) = guard.as_ref() {
            node.remove_trusted_peer(node_id);
        }
    }
    if matches!(
        load_sync_transport_config(state),
        SyncTransportConfig::IrohPeer { .. }
    ) {
        let next_cfg = if peers.is_empty() {
            SyncTransportConfig::None
        } else {
            SyncTransportConfig::IrohPeer {
                peer_count: u32::try_from(peers.len()).unwrap_or(u32::MAX),
            }
        };
        let val = serde_json::to_value(&next_cfg).map_err(|err| err.to_string())?;
        state
            .db
            .set_setting(SYNC_TRANSPORT_CONFIG_SETTING_KEY, &val)
            .map_err(|err| err.to_string())?;
    }
    if let Ok(status) = get_sync_status_impl(state) {
        state.emit_ui_event(SYNC_STATUS_CHANGED_EVENT, &status);
    }
    Ok(removed)
}

pub fn bind_project_local_roots_impl(
    state: &AppState,
    project_id: &str,
    roots: Vec<String>,
) -> Result<Project, String> {
    let clean_project_id = project_id.trim();
    if clean_project_id.is_empty() {
        return Err("Project ID cannot be empty.".to_string());
    }
    if clean_project_id == GENERAL_PROJECT_ID {
        return Err("The General workspace cannot be bound to local folders.".to_string());
    }
    let existing = state
        .db
        .get_project(clean_project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{clean_project_id}' not found."))?;
    let _ = existing;

    let mut validated: Vec<String> = Vec::with_capacity(roots.len());
    for raw in roots {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = Path::new(trimmed);
        if !path.is_dir() {
            return Err(format!(
                "Selected folder '{}' does not exist on this computer.",
                trimmed
            ));
        }
        let normalized = std::fs::canonicalize(path)
            .ok()
            .map(|p| {
                let s = p.to_string_lossy().to_string();
                s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
            })
            .unwrap_or_else(|| trimmed.to_string());
        if !validated.contains(&normalized) {
            validated.push(normalized);
        }
    }

    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    state
        .db
        .set_device_project_roots(clean_project_id, &dev.device_id, &validated)
        .map_err(|err| err.to_string())?;
    state
        .db
        .get_project(clean_project_id)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| format!("Project '{clean_project_id}' not found."))
}

pub fn claim_schedule_ownership_impl(state: &AppState, schedule_id: &str) -> Result<bool, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    let changed = state
        .db
        .set_schedule_owner_device(schedule_id, Some(&dev.device_id))
        .map_err(|err| err.to_string())?;
    if changed {
        state.sync_runtime.notify_local_change();
    }
    Ok(changed)
}

pub fn claim_connector_ownership_impl(state: &AppState, account_id: &str) -> Result<bool, String> {
    let dev = state
        .db
        .ensure_sync_device_state(&default_device_name())
        .map_err(|err| err.to_string())?;
    let changed = state
        .db
        .set_connector_owner_device(account_id, Some(&dev.device_id))
        .map_err(|err| err.to_string())?;
    if changed {
        state.sync_runtime.notify_local_change();
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use seri_storage::models::{CreateProjectInput, CreateSessionInput};
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::TempDir;

    use super::*;

    #[tokio::test]
    async fn configure_folder_sync_end_to_end_across_two_app_states() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let shared = TempDir::new().unwrap();
        let repo_b = TempDir::new().unwrap();

        let state_a = AppState::init_with_secrets(
            dir_a.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let proj = state_a
            .db
            .create_project(CreateProjectInput {
                name: "Roadmap".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let sess = state_a
            .db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("Q4 Plan".to_string()),
            })
            .unwrap();
        state_a
            .db
            .append_session_message(
                &sess.id,
                "user",
                &json!({"role":"user","parts":[{"type":"text","text":"Ship multi-device sync"}]}),
                "Ship multi-device sync",
                1_500,
            )
            .unwrap();

        // Computer A enables folder sync in 1 click -> creates vault & pushes.
        let res_a = configure_sync_folder_impl(
            &state_a,
            ConfigureSyncFolderInput {
                folder_path: shared.path().to_string_lossy().to_string(),
                device_name: Some("Studio PC".to_string()),
                recovery_code: None,
            },
        )
        .await
        .unwrap();
        assert!(res_a.status.configured);
        assert_eq!(res_a.status.transport_kind, SyncTransportKind::Folder);
        let code = res_a.created_recovery_code.expect("expected recovery code");
        assert!(res_a.report.pushed_segment);

        // Computer B probes the same folder -> sees existing vault automatically.
        let probe = probe_sync_folder_impl(&shared.path().to_string_lossy()).unwrap();
        assert_eq!(probe.existing_vault_id, res_a.status.vault_id);

        let state_b = AppState::init_with_secrets(
            dir_b.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();

        // Without recovery code, joining an existing folder returns clear EXISTING_VAULT error.
        let err = configure_sync_folder_impl(
            &state_b,
            ConfigureSyncFolderInput {
                folder_path: shared.path().to_string_lossy().to_string(),
                device_name: Some("MacBook".to_string()),
                recovery_code: None,
            },
        )
        .await
        .unwrap_err();
        assert!(err.starts_with("EXISTING_VAULT:"));

        // With recovery code, Computer B joins + pulls all projects & chats in one step!
        let res_b = configure_sync_folder_impl(
            &state_b,
            ConfigureSyncFolderInput {
                folder_path: shared.path().to_string_lossy().to_string(),
                device_name: Some("MacBook".to_string()),
                recovery_code: Some(code),
            },
        )
        .await
        .unwrap();
        assert!(res_b.status.configured);
        assert_eq!(res_b.report.pulled_segments, 1);

        let proj_b = state_b.db.get_project(&proj.id).unwrap().unwrap();
        assert_eq!(proj_b.name, "Roadmap");
        assert!(proj_b.roots.is_empty());

        // Bind local folder on Computer B cleanly.
        let bound = bind_project_local_roots_impl(
            &state_b,
            &proj.id,
            vec![repo_b.path().to_string_lossy().to_string()],
        )
        .unwrap();
        assert_eq!(bound.roots.len(), 1);

        // Disable sync cleanly.
        let off = disable_sync_impl(&state_b).unwrap();
        assert!(!off.configured);
        assert_eq!(off.transport_kind, SyncTransportKind::None);
    }

    #[tokio::test]
    async fn pair_two_computers_over_iroh_and_sync_end_to_end() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();

        let state_a = AppState::init_with_secrets(
            dir_a.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let state_b = AppState::init_with_secrets(
            dir_b.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();

        let proj = state_a
            .db
            .create_project(CreateProjectInput {
                name: "Laptop Sync".to_string(),
                roots: Vec::new(),
            })
            .unwrap();
        let sess = state_a
            .db
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("P2P Session".to_string()),
            })
            .unwrap();
        state_a
            .db
            .append_session_message(
                &sess.id,
                "user",
                &json!({"role":"user","parts":[{"type":"text","text":"Synced directly over iroh"}]}),
                "Synced directly over iroh",
                2_000,
            )
            .unwrap();

        // Computer A creates a 1-step pairing invite (using local-only Minimal preset for offline CI).
        let invite = start_computer_pairing_impl(&state_a, false).await.unwrap();
        assert!(invite.code.starts_with("seri-peer://v1/"));
        assert!(invite.qr_svg.contains("<svg"));

        // Computer B pastes the single pairing code -> pairs, joins vault, and pulls immediately!
        let res_b = pair_with_computer_impl(&state_b, &invite.code, false)
            .await
            .unwrap();
        assert!(res_b.status.configured);
        assert_eq!(res_b.status.transport_kind, SyncTransportKind::IrohPeer);
        assert_eq!(res_b.report.pulled_segments, 1);

        let proj_b = state_b.db.get_project(&proj.id).unwrap().unwrap();
        assert_eq!(proj_b.name, "Laptop Sync");
        assert_eq!(list_trusted_p2p_peers_impl(&state_b).len(), 1);
        assert_eq!(list_trusted_p2p_peers_impl(&state_a).len(), 1);

        let peer_id = list_trusted_p2p_peers_impl(&state_b)[0].node_id.clone();
        assert!(remove_trusted_p2p_peer_impl(&state_b, &peer_id)
            .await
            .unwrap());
        assert!(list_trusted_p2p_peers_impl(&state_b).is_empty());

        shutdown_p2p_node(&state_a).await;
        shutdown_p2p_node(&state_b).await;
    }
}
