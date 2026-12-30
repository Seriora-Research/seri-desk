pub mod folder;
pub mod google_drive;
pub mod s3;
pub mod webdav;

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::SyncError;
use crate::protocol::SyncTransportKind;

pub use folder::FolderTransport;
pub use google_drive::{GoogleDriveConfig, GoogleDriveSecret, GoogleDriveTransport};
pub use s3::{S3CompatibleTransport, S3Secret, S3TransportConfig};
pub use webdav::{WebDavSecret, WebDavTransport, WebDavTransportConfig};

pub const SYNC_TRANSPORT_CONFIG_SETTING_KEY: &str = "sync.transport.config";
pub const SYNC_TRANSPORT_CRED_ID: &str = "primary";

/// Non-secret persisted transport configuration stored in `app_settings`.
/// Credentials (S3 secret key, WebDAV password, Google OAuth tokens) live exclusively
/// in the OS Keychain under `SecretKey::SyncTransportCred`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SyncTransportConfig {
    #[default]
    None,
    Folder {
        path: String,
    },
    GoogleDrive {
        #[serde(default)]
        account_email: Option<String>,
        #[serde(default)]
        api_base_override: Option<String>,
    },
    S3 {
        endpoint: String,
        bucket: String,
        region: String,
        #[serde(default)]
        prefix: String,
    },
    WebDav {
        base_url: String,
        #[serde(default)]
        username: String,
        #[serde(default)]
        prefix: String,
    },
    IrohPeer {
        #[serde(default)]
        peer_count: u32,
    },
}

impl SyncTransportConfig {
    pub fn kind(&self) -> SyncTransportKind {
        match self {
            Self::None => SyncTransportKind::None,
            Self::Folder { .. } => SyncTransportKind::Folder,
            Self::GoogleDrive { .. } => SyncTransportKind::GoogleDrive,
            Self::S3 { .. } => SyncTransportKind::S3,
            Self::WebDav { .. } => SyncTransportKind::WebDav,
            Self::IrohPeer { .. } => SyncTransportKind::IrohPeer,
        }
    }

    pub fn display_label(&self) -> Option<String> {
        match self {
            Self::None => None,
            Self::Folder { path } => {
                let p = Path::new(path);
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(path);
                Some(name.to_string())
            }
            Self::GoogleDrive { account_email, .. } => Some(
                account_email
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|email| format!("Google Drive ({email})"))
                    .unwrap_or_else(|| "Google Drive".to_string()),
            ),
            Self::S3 { bucket, .. } => Some(format!("S3 · {bucket}")),
            Self::WebDav { base_url, .. } => {
                let host = url::Url::parse(base_url)
                    .ok()
                    .and_then(|u| u.host_str().map(ToOwned::to_owned))
                    .unwrap_or_else(|| base_url.clone());
                Some(format!("WebDAV · {host}"))
            }
            Self::IrohPeer { peer_count } => {
                if *peer_count == 1 {
                    Some("Direct P2P (1 computer)".to_string())
                } else if *peer_count > 1 {
                    Some(format!("Direct P2P ({peer_count} computers)"))
                } else {
                    Some("Direct P2P".to_string())
                }
            }
        }
    }
}

/// Secret material persisted strictly inside OS Keychain (`SecretKey::SyncTransportCred`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum SyncTransportCredentials {
    S3(S3Secret),
    WebDav(WebDavSecret),
    GoogleDrive(GoogleDriveSecret),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncFolderProbe {
    pub path: String,
    pub folder_name: String,
    pub existing_vault_id: Option<String>,
}

/// Validates that a sync object key is strictly relative, slash-delimited, and free of traversal.
pub fn validate_relative_key(key: &str) -> Result<String, SyncError> {
    let trimmed = key.trim().trim_start_matches('/');
    if trimmed.is_empty()
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.chars().any(char::is_control)
    {
        return Err(SyncError::InvalidInput(format!(
            "Invalid sync object key '{key}'."
        )));
    }
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(SyncError::InvalidInput(format!(
                "Invalid sync object key segment in '{key}'."
            )));
        }
    }
    Ok(trimmed.to_string())
}

/// Extracts an existing `vault-<id>` prefix from listed transport keys so a second device
/// can join automatically without manually copying a Vault ID.
pub fn discover_vault_id_in_keys(keys: &[String]) -> Option<String> {
    let mut found = BTreeSet::new();
    for key in keys {
        let mut parts = key.trim_start_matches('/').split('/');
        if parts.next() == Some("vault") {
            if let Some(vid) = parts.next() {
                if !vid.trim().is_empty() {
                    found.insert(vid.to_string());
                }
            }
        }
    }
    found.into_iter().next()
}

/// Inspects a local synced folder to detect whether it already holds an encrypted Seri vault.
pub fn probe_vault_folder(path: &Path) -> Result<SyncFolderProbe, SyncError> {
    if !path.is_dir() {
        return Err(SyncError::InvalidInput(format!(
            "Selected folder '{}' does not exist.",
            path.display()
        )));
    }
    let vault_root = path.join("vault");
    let mut existing_vault_id = None;
    if vault_root.is_dir() {
        let mut candidates = BTreeSet::new();
        if let Ok(entries) = std::fs::read_dir(&vault_root) {
            for entry in entries.flatten() {
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    if let Some(name) = entry.file_name().to_str() {
                        if !name.trim().is_empty() {
                            candidates.insert(name.to_string());
                        }
                    }
                }
            }
        }
        existing_vault_id = candidates.into_iter().next();
    }

    let clean_path = std::fs::canonicalize(path)
        .ok()
        .map(|p| {
            let s = p.to_string_lossy().to_string();
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
        })
        .unwrap_or_else(|| path.to_string_lossy().to_string());
    let folder_name = Path::new(&clean_path)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&clean_path)
        .to_string();

    Ok(SyncFolderProbe {
        path: clean_path,
        folder_name,
        existing_vault_id,
    })
}
