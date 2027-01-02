use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use argon2::Argon2;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::error::StorageError;
use crate::fs::atomic_write;

pub const DEFAULT_KEYCHAIN_SERVICE: &str = "com.seriora.seri";

const MAX_SECRET_ID_LEN: usize = 128;
const SHORT_SECRET_MASK: &str = "••••";
const MASK_THRESHOLD_CHARS: usize = 12;
const MASK_VISIBLE_EDGE_CHARS: usize = 4;
const CHUNK_MANIFEST_PREFIX: &str = "__seri_chunked_v1__:";
// Windows Credential Manager caps password blobs at 2,560 bytes of UTF-16LE (1,280 UTF-16 code
// units). Keep inline entries and individual chunks comfortably below that ceiling.
const MAX_INLINE_UTF16_UNITS: usize = 1024;
const MAX_CHUNK_UTF16_UNITS: usize = 1000;
const MAX_CHUNKS_PER_SECRET: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SecretId(String);

impl SecretId {
    pub fn new(id: impl Into<String>) -> Result<Self, StorageError> {
        let id = id.into();
        validate_secret_id(&id)?;
        Ok(Self(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for SecretId {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for SecretId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

fn validate_secret_id(id: &str) -> Result<(), StorageError> {
    if id.is_empty() {
        return Err(StorageError::InvalidSecretKey(
            "secret identifier must not be empty".to_string(),
        ));
    }
    if id.len() > MAX_SECRET_ID_LEN {
        return Err(StorageError::InvalidSecretKey(format!(
            "secret identifier exceeds {MAX_SECRET_ID_LEN} characters"
        )));
    }
    if id == "." || id == ".." {
        return Err(StorageError::InvalidSecretKey(
            "secret identifier must not be '.' or '..'".to_string(),
        ));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(StorageError::InvalidSecretKey(
            "secret identifier may only contain [a-zA-Z0-9._-]".to_string(),
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SecretKey {
    ProviderApiKey(SecretId),
    SubscriptionToken(SecretId),
    McpOAuthToken(SecretId),
    ToolApiKey(SecretId),
    ConnectorCredential(SecretId),
    SyncVaultKey(SecretId),
    SyncTransportCred(SecretId),
    SshDaemonToken(SecretId),
}

impl SecretKey {
    pub fn provider_api_key(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::ProviderApiKey(SecretId::new(id)?))
    }

    pub fn subscription_token(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::SubscriptionToken(SecretId::new(id)?))
    }

    pub fn mcp_oauth_token(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::McpOAuthToken(SecretId::new(id)?))
    }

    pub fn tool_api_key(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::ToolApiKey(SecretId::new(id)?))
    }

    pub fn connector_credential(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::ConnectorCredential(SecretId::new(id)?))
    }

    pub fn sync_vault_key(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::SyncVaultKey(SecretId::new(id)?))
    }

    pub fn sync_transport_cred(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::SyncTransportCred(SecretId::new(id)?))
    }

    pub fn ssh_daemon_token(id: impl Into<String>) -> Result<Self, StorageError> {
        Ok(Self::SshDaemonToken(SecretId::new(id)?))
    }

    pub fn id(&self) -> &str {
        match self {
            Self::ProviderApiKey(id)
            | Self::SubscriptionToken(id)
            | Self::McpOAuthToken(id)
            | Self::ToolApiKey(id)
            | Self::ConnectorCredential(id)
            | Self::SyncVaultKey(id)
            | Self::SyncTransportCred(id)
            | Self::SshDaemonToken(id) => id.as_str(),
        }
    }

    pub fn storage_key(&self) -> String {
        match self {
            Self::ProviderApiKey(id) => format!("provider:{}:api_key", id.as_str()),
            Self::SubscriptionToken(id) => format!("sub:{}", id.as_str()),
            Self::McpOAuthToken(id) => format!("mcp:{}", id.as_str()),
            Self::ToolApiKey(id) => format!("tool:{}:api_key", id.as_str()),
            Self::ConnectorCredential(id) => format!("connector:{}", id.as_str()),
            Self::SyncVaultKey(id) => format!("sync:vault:{}", id.as_str()),
            Self::SyncTransportCred(id) => format!("sync:transport:{}", id.as_str()),
            Self::SshDaemonToken(id) => format!("ssh:daemon:{}", id.as_str()),
        }
    }
}

impl fmt::Display for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.storage_key())
    }
}

pub trait SecretStore: Send + Sync {
    fn get(&self, key: &SecretKey) -> Result<Option<String>, StorageError>;
    fn set(&self, key: &SecretKey, value: &str) -> Result<(), StorageError>;
    fn delete(&self, key: &SecretKey) -> Result<(), StorageError>;
    fn has(&self, key: &SecretKey) -> Result<bool, StorageError> {
        Ok(self.get(key)?.is_some())
    }
}

trait RawKeychainBackend {
    fn get_raw(&self, account: &str) -> Result<Option<String>, StorageError>;
    fn set_raw(&self, account: &str, value: &str) -> Result<(), StorageError>;
    fn delete_raw(&self, account: &str) -> Result<(), StorageError>;
}

fn chunk_account_key(base_key: &str, index: usize) -> String {
    format!("{base_key}#c{index}")
}

fn parse_chunk_manifest(raw: &str) -> Option<usize> {
    let rest = raw.strip_prefix(CHUNK_MANIFEST_PREFIX)?;
    let count = rest.parse::<usize>().ok()?;
    (1..=MAX_CHUNKS_PER_SECRET)
        .contains(&count)
        .then_some(count)
}

fn split_utf16_bounded(value: &str, max_units: usize) -> Vec<&str> {
    if value.is_empty() {
        return vec![""];
    }

    let mut chunks = Vec::new();
    let mut chunk_start = 0;
    let mut units = 0;

    for (idx, ch) in value.char_indices() {
        let ch_units = ch.len_utf16();
        if units + ch_units > max_units && idx > chunk_start {
            chunks.push(&value[chunk_start..idx]);
            chunk_start = idx;
            units = 0;
        }
        units += ch_units;
    }

    if chunk_start < value.len() {
        chunks.push(&value[chunk_start..]);
    }
    chunks
}

fn chunked_get<B: RawKeychainBackend>(
    backend: &B,
    base_key: &str,
) -> Result<Option<String>, StorageError> {
    let Some(primary) = backend.get_raw(base_key)? else {
        return Ok(None);
    };

    let Some(chunk_count) = parse_chunk_manifest(&primary) else {
        return Ok(Some(primary));
    };

    let mut assembled = String::new();
    for index in 0..chunk_count {
        let chunk_key = chunk_account_key(base_key, index);
        let chunk = backend.get_raw(&chunk_key)?.ok_or_else(|| {
            StorageError::Keychain(format!(
                "missing chunk {index}/{chunk_count} for secret '{base_key}'"
            ))
        })?;
        assembled.push_str(&chunk);
    }

    Ok(Some(assembled))
}

fn chunked_set<B: RawKeychainBackend>(
    backend: &B,
    base_key: &str,
    value: &str,
) -> Result<(), StorageError> {
    let prev_chunks = backend
        .get_raw(base_key)?
        .as_deref()
        .and_then(parse_chunk_manifest)
        .unwrap_or(0);

    let needs_chunking = value.starts_with(CHUNK_MANIFEST_PREFIX)
        || value.encode_utf16().count() > MAX_INLINE_UTF16_UNITS;

    if !needs_chunking {
        backend.set_raw(base_key, value)?;
        for index in 0..prev_chunks {
            let _ = backend.delete_raw(&chunk_account_key(base_key, index));
        }
        return Ok(());
    }

    let chunks = split_utf16_bounded(value, MAX_CHUNK_UTF16_UNITS);
    if chunks.len() > MAX_CHUNKS_PER_SECRET {
        return Err(StorageError::Keychain(format!(
            "secret '{base_key}' exceeds maximum chunked capacity"
        )));
    }

    for (index, chunk) in chunks.iter().enumerate() {
        backend.set_raw(&chunk_account_key(base_key, index), chunk)?;
    }

    let manifest = format!("{CHUNK_MANIFEST_PREFIX}{}", chunks.len());
    backend.set_raw(base_key, &manifest)?;

    for index in chunks.len()..prev_chunks {
        let _ = backend.delete_raw(&chunk_account_key(base_key, index));
    }

    Ok(())
}

fn chunked_delete<B: RawKeychainBackend>(backend: &B, base_key: &str) -> Result<(), StorageError> {
    let prev_chunks = backend
        .get_raw(base_key)?
        .as_deref()
        .and_then(parse_chunk_manifest)
        .unwrap_or(0);

    for index in 0..prev_chunks {
        backend.delete_raw(&chunk_account_key(base_key, index))?;
    }

    backend.delete_raw(base_key)
}

#[derive(Clone)]
pub struct OsKeychainStore {
    service: String,
    cache: Arc<RwLock<HashMap<String, Option<String>>>>,
}

impl fmt::Debug for OsKeychainStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cached_entries = self.cache.read().map(|map| map.len()).unwrap_or(0);
        f.debug_struct("OsKeychainStore")
            .field("service", &self.service)
            .field("cached_entries", &cached_entries)
            .finish()
    }
}

impl Default for OsKeychainStore {
    fn default() -> Self {
        Self::new()
    }
}

impl OsKeychainStore {
    pub fn new() -> Self {
        Self {
            service: DEFAULT_KEYCHAIN_SERVICE.to_string(),
            cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
            cache: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    fn entry_for_account(&self, account: &str) -> Result<keyring::Entry, StorageError> {
        keyring::Entry::new(&self.service, account)
            .map_err(|err| StorageError::Keychain(err.to_string()))
    }
}

impl RawKeychainBackend for OsKeychainStore {
    fn get_raw(&self, account: &str) -> Result<Option<String>, StorageError> {
        if let Ok(guard) = self.cache.read() {
            if let Some(cached) = guard.get(account) {
                return Ok(cached.clone());
            }
        }
        let entry = self.entry_for_account(account)?;
        let result = match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(StorageError::Keychain(err.to_string())),
        }?;
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(account.to_string(), result.clone());
        }
        Ok(result)
    }

    fn set_raw(&self, account: &str, value: &str) -> Result<(), StorageError> {
        let entry = self.entry_for_account(account)?;
        entry
            .set_password(value)
            .map_err(|err| StorageError::Keychain(err.to_string()))?;
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(account.to_string(), Some(value.to_string()));
        }
        Ok(())
    }

    fn delete_raw(&self, account: &str) -> Result<(), StorageError> {
        let entry = self.entry_for_account(account)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {
                if let Ok(mut guard) = self.cache.write() {
                    guard.insert(account.to_string(), None);
                }
                Ok(())
            }
            Err(err) => Err(StorageError::Keychain(err.to_string())),
        }
    }
}

impl SecretStore for OsKeychainStore {
    fn get(&self, key: &SecretKey) -> Result<Option<String>, StorageError> {
        chunked_get(self, &key.storage_key())
    }

    fn set(&self, key: &SecretKey, value: &str) -> Result<(), StorageError> {
        chunked_set(self, &key.storage_key(), value)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), StorageError> {
        chunked_delete(self, &key.storage_key())
    }
}

#[derive(Default)]
pub struct MemorySecretStore {
    entries: RwLock<HashMap<String, String>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.entries.read().map(|map| map.len()).unwrap_or(0);
        f.debug_struct("MemorySecretStore")
            .field("entries", &count)
            .finish()
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, key: &SecretKey) -> Result<Option<String>, StorageError> {
        let guard = self
            .entries
            .read()
            .map_err(|_| StorageError::Keychain("memory secret store lock poisoned".to_string()))?;
        Ok(guard.get(&key.storage_key()).cloned())
    }

    fn set(&self, key: &SecretKey, value: &str) -> Result<(), StorageError> {
        let mut guard = self
            .entries
            .write()
            .map_err(|_| StorageError::Keychain("memory secret store lock poisoned".to_string()))?;
        guard.insert(key.storage_key(), value.to_string());
        Ok(())
    }

    fn delete(&self, key: &SecretKey) -> Result<(), StorageError> {
        let mut guard = self
            .entries
            .write()
            .map_err(|_| StorageError::Keychain("memory secret store lock poisoned".to_string()))?;
        guard.remove(&key.storage_key());
        Ok(())
    }

    fn has(&self, key: &SecretKey) -> Result<bool, StorageError> {
        let guard = self
            .entries
            .read()
            .map_err(|_| StorageError::Keychain("memory secret store lock poisoned".to_string()))?;
        Ok(guard.contains_key(&key.storage_key()))
    }
}

pub fn mask_secret(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= MASK_THRESHOLD_CHARS {
        return SHORT_SECRET_MASK.to_string();
    }
    let prefix: String = chars[..MASK_VISIBLE_EDGE_CHARS].iter().collect();
    let suffix: String = chars[chars.len() - MASK_VISIBLE_EDGE_CHARS..]
        .iter()
        .collect();
    format!("{prefix}...{suffix}")
}

const VAULT_FILE_MAGIC: &[u8; 4] = b"SRVS";
const VAULT_FILE_VERSION: u8 = 1;
const VAULT_FILE_AAD: &[u8] = b"seri-secret-vault-v1";
const VAULT_SALT_LEN: usize = 16;
const VAULT_NONCE_LEN: usize = 24;
const VAULT_HEADER_LEN: usize = 4 + 1 + VAULT_SALT_LEN + VAULT_NONCE_LEN;

pub const SERI_VAULT_PASSPHRASE_ENV: &str = "SERI_VAULT_PASSPHRASE";
pub const SERI_VAULT_PASSPHRASE_FILE_ENV: &str = "SERI_VAULT_PASSPHRASE_FILE";
pub const SYSTEMD_VAULT_CRED_NAME: &str = "seri-vault-passphrase";

/// Resolves a headless vault passphrase from `SERI_VAULT_PASSPHRASE`, `SERI_VAULT_PASSPHRASE_FILE`,
/// or `systemd-creds` (`$CREDENTIALS_DIRECTORY/seri-vault-passphrase`).
pub fn load_headless_vault_passphrase() -> Result<Option<String>, StorageError> {
    if let Ok(val) = std::env::var(SERI_VAULT_PASSPHRASE_ENV) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Ok(Some(trimmed.to_string()));
        }
    }
    if let Ok(file_path) = std::env::var(SERI_VAULT_PASSPHRASE_FILE_ENV) {
        let trimmed = file_path.trim();
        if !trimmed.is_empty() {
            let content = std::fs::read_to_string(trimmed).map_err(|err| {
                StorageError::Keychain(format!(
                    "Failed reading {SERI_VAULT_PASSPHRASE_FILE_ENV} '{trimmed}': {err}"
                ))
            })?;
            let pass = content.trim();
            if pass.is_empty() {
                return Err(StorageError::Keychain(format!(
                    "Passphrase file '{trimmed}' is empty."
                )));
            }
            return Ok(Some(pass.to_string()));
        }
    }
    if let Ok(cred_dir) = std::env::var("CREDENTIALS_DIRECTORY") {
        let candidate = PathBuf::from(cred_dir.trim()).join(SYSTEMD_VAULT_CRED_NAME);
        if candidate.is_file() {
            let content = std::fs::read_to_string(&candidate).map_err(|err| {
                StorageError::Keychain(format!(
                    "Failed reading systemd credential '{}': {err}",
                    candidate.display()
                ))
            })?;
            let pass = content.trim();
            if !pass.is_empty() {
                return Ok(Some(pass.to_string()));
            }
        }
    }
    Ok(None)
}

/// Passphrase-encrypted on-disk `SecretStore` for headless Linux servers and containers
/// without a desktop Keychain / D-Bus Secret Service.
///
/// Uses Argon2id KDF + XChaCha20-Poly1305 authenticated encryption with atomic writes
/// and `0o600` permissions on Unix. Never writes plaintext secrets to disk.
pub struct EncryptedFileSecretStore {
    path: PathBuf,
    salt: [u8; VAULT_SALT_LEN],
    key: [u8; 32],
    entries: Mutex<BTreeMap<String, String>>,
}

impl fmt::Debug for EncryptedFileSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.entries.lock().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("EncryptedFileSecretStore")
            .field("path", &self.path)
            .field("entry_count", &count)
            .finish()
    }
}

impl EncryptedFileSecretStore {
    pub fn open(path: impl Into<PathBuf>, passphrase: &str) -> Result<Self, StorageError> {
        let path = path.into();
        let trimmed = passphrase.trim();
        if trimmed.len() < 8 {
            return Err(StorageError::Keychain(
                "Vault passphrase must be at least 8 characters long.".to_string(),
            ));
        }

        if path.is_file() {
            let raw = std::fs::read(&path).map_err(|err| {
                StorageError::Keychain(format!(
                    "Failed reading encrypted secret vault '{}': {err}",
                    path.display()
                ))
            })?;
            if raw.len() < VAULT_HEADER_LEN || &raw[0..4] != VAULT_FILE_MAGIC {
                return Err(StorageError::Keychain(
                    "Encrypted secret vault header is invalid or corrupted.".to_string(),
                ));
            }
            if raw[4] != VAULT_FILE_VERSION {
                return Err(StorageError::Keychain(format!(
                    "Unsupported encrypted secret vault version {}.",
                    raw[4]
                )));
            }
            let mut salt = [0u8; VAULT_SALT_LEN];
            salt.copy_from_slice(&raw[5..5 + VAULT_SALT_LEN]);
            let mut nonce_bytes = [0u8; VAULT_NONCE_LEN];
            nonce_bytes.copy_from_slice(&raw[5 + VAULT_SALT_LEN..VAULT_HEADER_LEN]);
            let ciphertext = &raw[VAULT_HEADER_LEN..];

            let key = derive_vault_file_key(trimmed, &salt)?;
            let cipher = XChaCha20Poly1305::new((&key).into());
            let plaintext = cipher
                .decrypt(
                    XNonce::from_slice(&nonce_bytes),
                    Payload {
                        msg: ciphertext,
                        aad: VAULT_FILE_AAD,
                    },
                )
                .map_err(|_| {
                    StorageError::Keychain(
                        "Wrong passphrase or tampered encrypted secret vault.".to_string(),
                    )
                })?;
            let entries: BTreeMap<String, String> =
                serde_json::from_slice(&plaintext).map_err(|err| {
                    StorageError::Keychain(format!(
                        "Encrypted secret vault payload is invalid: {err}"
                    ))
                })?;
            return Ok(Self {
                path,
                salt,
                key,
                entries: Mutex::new(entries),
            });
        }

        let mut salt = [0u8; VAULT_SALT_LEN];
        getrandom::fill(&mut salt).map_err(|err| {
            StorageError::Keychain(format!("CSPRNG failed creating secret vault salt: {err}"))
        })?;
        let key = derive_vault_file_key(trimmed, &salt)?;
        let store = Self {
            path,
            salt,
            key,
            entries: Mutex::new(BTreeMap::new()),
        };
        store.flush_locked(&BTreeMap::new())?;
        Ok(store)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn flush_locked(&self, entries: &BTreeMap<String, String>) -> Result<(), StorageError> {
        let plaintext = serde_json::to_vec(entries).map_err(|err| {
            StorageError::Keychain(format!("Secret vault serialize error: {err}"))
        })?;
        let mut nonce_bytes = [0u8; VAULT_NONCE_LEN];
        getrandom::fill(&mut nonce_bytes).map_err(|err| {
            StorageError::Keychain(format!("CSPRNG failed generating vault nonce: {err}"))
        })?;
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let ciphertext = cipher
            .encrypt(
                XNonce::from_slice(&nonce_bytes),
                Payload {
                    msg: &plaintext,
                    aad: VAULT_FILE_AAD,
                },
            )
            .map_err(|_| StorageError::Keychain("Secret vault encryption failed.".to_string()))?;

        let mut out = Vec::with_capacity(VAULT_HEADER_LEN + ciphertext.len());
        out.extend_from_slice(VAULT_FILE_MAGIC);
        out.push(VAULT_FILE_VERSION);
        out.extend_from_slice(&self.salt);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);

        atomic_write(&self.path, &out)?;
        restrict_file_permissions(&self.path);
        Ok(())
    }
}

impl SecretStore for EncryptedFileSecretStore {
    fn get(&self, key: &SecretKey) -> Result<Option<String>, StorageError> {
        let guard = self
            .entries
            .lock()
            .map_err(|_| StorageError::Keychain("secret vault lock poisoned".to_string()))?;
        Ok(guard.get(&key.storage_key()).cloned())
    }

    fn set(&self, key: &SecretKey, value: &str) -> Result<(), StorageError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| StorageError::Keychain("secret vault lock poisoned".to_string()))?;
        guard.insert(key.storage_key(), value.to_string());
        self.flush_locked(&guard)
    }

    fn delete(&self, key: &SecretKey) -> Result<(), StorageError> {
        let mut guard = self
            .entries
            .lock()
            .map_err(|_| StorageError::Keychain("secret vault lock poisoned".to_string()))?;
        if guard.remove(&key.storage_key()).is_some() {
            self.flush_locked(&guard)?;
        }
        Ok(())
    }
}

fn derive_vault_file_key(
    passphrase: &str,
    salt: &[u8; VAULT_SALT_LEN],
) -> Result<[u8; 32], StorageError> {
    let mut key = [0u8; 32];
    Argon2::default()
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|err| StorageError::Keychain(format!("Argon2id key derivation failed: {err}")))?;
    Ok(key)
}

#[cfg(unix)]
fn restrict_file_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_file_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_key_generates_deterministic_storage_keys() {
        let provider = SecretKey::provider_api_key("openai").unwrap();
        let sub = SecretKey::subscription_token("xai").unwrap();
        let mcp = SecretKey::mcp_oauth_token("github_mcp-1.0").unwrap();
        let tool = SecretKey::tool_api_key("web_search_tavily").unwrap();

        assert_eq!(provider.storage_key(), "provider:openai:api_key");
        assert_eq!(sub.storage_key(), "sub:xai");
        assert_eq!(mcp.storage_key(), "mcp:github_mcp-1.0");
        assert_eq!(tool.storage_key(), "tool:web_search_tavily:api_key");
        assert_eq!(provider.id(), "openai");
        assert_eq!(tool.id(), "web_search_tavily");
        assert_eq!(provider.to_string(), "provider:openai:api_key");
    }

    #[test]
    fn secret_key_rejects_empty_oversized_and_illegal_ids() {
        let max_valid = "a".repeat(MAX_SECRET_ID_LEN);
        assert!(SecretKey::provider_api_key(max_valid).is_ok());

        let invalid_cases = [
            "".to_string(),
            "a".repeat(MAX_SECRET_ID_LEN + 1),
            ".".to_string(),
            "..".to_string(),
            "bad:id".to_string(),
            "bad/id".to_string(),
            "bad\\id".to_string(),
            "bad id".to_string(),
            "bad\nid".to_string(),
            "café".to_string(),
        ];

        for invalid in invalid_cases {
            let err = SecretKey::provider_api_key(&invalid).unwrap_err();
            assert!(
                matches!(err, StorageError::InvalidSecretKey(_)),
                "expected InvalidSecretKey for {invalid:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn memory_secret_store_crud_and_idempotent_delete() {
        let store = MemorySecretStore::new();
        let key = SecretKey::provider_api_key("anthropic").unwrap();

        assert!(!store.has(&key).unwrap());
        assert_eq!(store.get(&key).unwrap(), None);

        store.set(&key, "sk-ant-test-secret").unwrap();
        assert!(store.has(&key).unwrap());
        assert_eq!(
            store.get(&key).unwrap().as_deref(),
            Some("sk-ant-test-secret")
        );

        let debug_repr = format!("{store:?}");
        assert!(!debug_repr.contains("sk-ant-test-secret"));

        store.set(&key, "sk-ant-rotated").unwrap();
        assert_eq!(store.get(&key).unwrap().as_deref(), Some("sk-ant-rotated"));

        store.delete(&key).unwrap();
        assert!(!store.has(&key).unwrap());
        assert_eq!(store.get(&key).unwrap(), None);

        store.delete(&key).unwrap();
    }

    #[test]
    fn mask_secret_handles_short_boundary_long_and_multibyte_utf8() {
        assert_eq!(mask_secret(""), "••••");
        assert_eq!(mask_secret("short"), "••••");
        assert_eq!(mask_secret("123456789012"), "••••");
        assert_eq!(mask_secret("1234567890123"), "1234...0123");
        assert_eq!(mask_secret("sk-ant-api03-abcdef123456"), "sk-a...3456");

        assert_eq!(mask_secret("αβγδεζηθικλμ"), "••••");
        assert_eq!(mask_secret("αβγδεζηθικλμν"), "αβγδ...κλμν");
        assert_eq!(mask_secret("🔑🔐🔒🔓🗝️abcdef1234"), "🔑🔐🔒🔓...1234");
    }

    #[test]
    fn os_keychain_store_smoke_roundtrip_or_graceful_headless_skip() {
        struct CleanupGuard<'a> {
            store: &'a OsKeychainStore,
            key: &'a SecretKey,
        }
        impl Drop for CleanupGuard<'_> {
            fn drop(&mut self) {
                let _ = self.store.delete(self.key);
            }
        }

        let mut rand_bytes = [0u8; 4];
        getrandom::fill(&mut rand_bytes).unwrap();
        let id = format!(
            "seri-smoke-{}-{:02x}{:02x}{:02x}{:02x}",
            std::process::id(),
            rand_bytes[0],
            rand_bytes[1],
            rand_bytes[2],
            rand_bytes[3]
        );
        let key = SecretKey::provider_api_key(id).unwrap();
        let store = OsKeychainStore::with_service("com.seriora.seri.test");
        let _guard = CleanupGuard {
            store: &store,
            key: &key,
        };

        if let Err(StorageError::Keychain(_)) = store.set(&key, "smoke-test-value-1234") {
            // Headless CI (e.g. Linux without unlocked Secret Service daemon): skip cleanly.
            return;
        }

        assert!(store.has(&key).unwrap());
        assert_eq!(
            store.get(&key).unwrap().as_deref(),
            Some("smoke-test-value-1234")
        );

        // Realistic ChatGPT OAuth grant JSON exceeding Windows Credential Manager's 2,560-byte
        // UTF-16 limit (1,280 ASCII chars) must roundtrip cleanly via transparent chunking.
        let large_oauth_json = format!(
            "{{\"accessToken\":\"eyJhbGciOiJSUzI1NiJ9.{}.sig\",\"refreshToken\":\"rt_{}\",\"planType\":\"plus\"}}",
            "A".repeat(3200),
            "B".repeat(600)
        );
        store.set(&key, &large_oauth_json).unwrap();
        assert_eq!(
            store.get(&key).unwrap().as_deref(),
            Some(large_oauth_json.as_str())
        );

        store.delete(&key).unwrap();
        store.delete(&key).unwrap();
        assert!(!store.has(&key).unwrap());
        assert_eq!(store.get(&key).unwrap(), None);
    }

    #[test]
    fn chunked_storage_handles_windows_utf16_limit_growth_shrink_and_cleanup() {
        struct WindowsCappedBackend {
            map: RwLock<HashMap<String, String>>,
        }

        impl WindowsCappedBackend {
            fn new() -> Self {
                Self {
                    map: RwLock::new(HashMap::new()),
                }
            }

            fn len(&self) -> usize {
                self.map.read().unwrap().len()
            }
        }

        impl RawKeychainBackend for WindowsCappedBackend {
            fn get_raw(&self, account: &str) -> Result<Option<String>, StorageError> {
                Ok(self.map.read().unwrap().get(account).cloned())
            }

            fn set_raw(&self, account: &str, value: &str) -> Result<(), StorageError> {
                // Mirror Windows CRED_MAX_CREDENTIAL_BLOB_SIZE (2,560 UTF-16LE bytes = 1,280 units).
                let utf16_bytes = value.encode_utf16().count() * 2;
                if utf16_bytes > 2560 {
                    return Err(StorageError::Keychain(format!(
                        "Attribute 'password encoded as UTF-16' is longer than platform limit of 2560 chars (got {utf16_bytes})"
                    )));
                }
                self.map
                    .write()
                    .unwrap()
                    .insert(account.to_string(), value.to_string());
                Ok(())
            }

            fn delete_raw(&self, account: &str) -> Result<(), StorageError> {
                self.map.write().unwrap().remove(account);
                Ok(())
            }
        }

        let backend = WindowsCappedBackend::new();
        let base_key = "sub:openai.acc_test_1";

        // 1. Short secret stored inline (single entry, backwards-compatible).
        chunked_set(&backend, base_key, "short-secret").unwrap();
        assert_eq!(backend.len(), 1);
        assert_eq!(
            chunked_get(&backend, base_key).unwrap().as_deref(),
            Some("short-secret")
        );

        // 2. Large OAuth grant JSON (~4,500 chars > Windows 2,560 UTF-16 byte cap).
        let large_grant = format!(
            "{{\"accessToken\":\"{}\",\"refreshToken\":\"{}\"}}",
            "x".repeat(3800),
            "y".repeat(700)
        );
        chunked_set(&backend, base_key, &large_grant).unwrap();
        assert!(backend.len() > 2);
        assert_eq!(
            chunked_get(&backend, base_key).unwrap().as_deref(),
            Some(large_grant.as_str())
        );

        // 3. Overwriting with a smaller chunked payload cleans up excess trailing chunks.
        let medium_grant = "m".repeat(1600);
        chunked_set(&backend, base_key, &medium_grant).unwrap();
        assert_eq!(backend.len(), 3); // manifest + 2 chunks
        assert_eq!(
            chunked_get(&backend, base_key).unwrap().as_deref(),
            Some(medium_grant.as_str())
        );

        // 4. Shrinking back to inline removes all chunks cleanly.
        chunked_set(&backend, base_key, "tiny").unwrap();
        assert_eq!(backend.len(), 1);
        assert_eq!(
            chunked_get(&backend, base_key).unwrap().as_deref(),
            Some("tiny")
        );

        // 5. Multibyte UTF-8 / surrogate pairs (emoji = 2 UTF-16 units) stay within UTF-16 bounds.
        let emoji_secret = "🔑".repeat(900); // 1,800 UTF-16 units > inline cap
        chunked_set(&backend, base_key, &emoji_secret).unwrap();
        assert_eq!(
            chunked_get(&backend, base_key).unwrap().as_deref(),
            Some(emoji_secret.as_str())
        );

        // 6. Literal value colliding with manifest prefix is safely chunked and roundtripped.
        let colliding = format!("{CHUNK_MANIFEST_PREFIX}99");
        chunked_set(&backend, base_key, &colliding).unwrap();
        assert_eq!(
            chunked_get(&backend, base_key).unwrap().as_deref(),
            Some(colliding.as_str())
        );

        // 7. Delete removes manifest AND all chunks leaving zero orphan entries.
        chunked_delete(&backend, base_key).unwrap();
        assert_eq!(backend.len(), 0);
        assert_eq!(chunked_get(&backend, base_key).unwrap(), None);
    }

    #[test]
    fn os_keychain_store_debug_never_leaks_cached_secrets() {
        let store = OsKeychainStore::with_service("com.seriora.seri.debug-test");
        {
            let mut guard = store.cache.write().unwrap();
            guard.insert(
                "provider:anthropic:api_key".to_string(),
                Some("sk-ant-api03-supersecretvalue9999".to_string()),
            );
            guard.insert(
                "sub:openai.acc_1".to_string(),
                Some("{\"accessToken\":\"eyJhbGciOiJSUzI1NiJ9.secretpayload.sig\"}".to_string()),
            );
        }

        let debug_repr = format!("{store:?}");
        assert!(debug_repr.contains("OsKeychainStore"));
        assert!(debug_repr.contains("com.seriora.seri.debug-test"));
        assert!(debug_repr.contains("cached_entries: 2"));
        assert!(!debug_repr.contains("sk-ant-api03"));
        assert!(!debug_repr.contains("supersecretvalue9999"));
        assert!(!debug_repr.contains("eyJhbGciOiJSUzI1NiJ9"));
        assert!(!debug_repr.contains("secretpayload"));
        assert!(!debug_repr.contains("provider:anthropic"));
    }

    #[test]
    fn encrypted_file_secret_store_roundtrips_rejects_wrong_passphrase_and_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let vault_path = dir.path().join("secrets.vault.enc");
        let key = SecretKey::provider_api_key("openai").unwrap();

        {
            let store = EncryptedFileSecretStore::open(&vault_path, "correct-horse-battery-staple")
                .unwrap();
            store.set(&key, "sk-proj-headless-secret-999").unwrap();
            assert_eq!(
                store.get(&key).unwrap().as_deref(),
                Some("sk-proj-headless-secret-999")
            );
            let debug_repr = format!("{store:?}");
            assert!(!debug_repr.contains("sk-proj-headless-secret-999"));
            assert!(!debug_repr.contains("correct-horse"));
        }

        // Raw file on disk must never contain plaintext secret.
        let raw_bytes = std::fs::read(&vault_path).unwrap();
        let raw_lossy = String::from_utf8_lossy(&raw_bytes);
        assert!(!raw_lossy.contains("sk-proj-headless-secret-999"));

        // Reopen with right passphrase -> secret restored.
        let reopened =
            EncryptedFileSecretStore::open(&vault_path, "correct-horse-battery-staple").unwrap();
        assert_eq!(
            reopened.get(&key).unwrap().as_deref(),
            Some("sk-proj-headless-secret-999")
        );

        // Wrong passphrase -> rejected.
        assert!(EncryptedFileSecretStore::open(&vault_path, "wrong-passphrase-123").is_err());

        // Short passphrase -> rejected.
        assert!(EncryptedFileSecretStore::open(dir.path().join("short.enc"), "123").is_err());

        // Tampering ciphertext -> rejected.
        let mut tampered = raw_bytes;
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        std::fs::write(&vault_path, &tampered).unwrap();
        assert!(
            EncryptedFileSecretStore::open(&vault_path, "correct-horse-battery-staple").is_err()
        );
    }
}
