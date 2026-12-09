use std::collections::HashMap;
use std::fmt;
use std::sync::RwLock;

use crate::error::StorageError;

pub const DEFAULT_KEYCHAIN_SERVICE: &str = "com.seriora.seri";

const MAX_SECRET_ID_LEN: usize = 128;
const SHORT_SECRET_MASK: &str = "••••";
const MASK_THRESHOLD_CHARS: usize = 12;
const MASK_VISIBLE_EDGE_CHARS: usize = 4;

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

    pub fn id(&self) -> &str {
        match self {
            Self::ProviderApiKey(id)
            | Self::SubscriptionToken(id)
            | Self::McpOAuthToken(id)
            | Self::ToolApiKey(id) => id.as_str(),
        }
    }

    pub fn storage_key(&self) -> String {
        match self {
            Self::ProviderApiKey(id) => format!("provider:{}:api_key", id.as_str()),
            Self::SubscriptionToken(id) => format!("sub:{}", id.as_str()),
            Self::McpOAuthToken(id) => format!("mcp:{}", id.as_str()),
            Self::ToolApiKey(id) => format!("tool:{}:api_key", id.as_str()),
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

#[derive(Debug, Clone)]
pub struct OsKeychainStore {
    service: String,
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
        }
    }

    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, key: &SecretKey) -> Result<keyring::Entry, StorageError> {
        keyring::Entry::new(&self.service, &key.storage_key())
            .map_err(|err| StorageError::Keychain(err.to_string()))
    }
}

impl SecretStore for OsKeychainStore {
    fn get(&self, key: &SecretKey) -> Result<Option<String>, StorageError> {
        let entry = self.entry(key)?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(StorageError::Keychain(err.to_string())),
        }
    }

    fn set(&self, key: &SecretKey, value: &str) -> Result<(), StorageError> {
        let entry = self.entry(key)?;
        entry
            .set_password(value)
            .map_err(|err| StorageError::Keychain(err.to_string()))
    }

    fn delete(&self, key: &SecretKey) -> Result<(), StorageError> {
        let entry = self.entry(key)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(StorageError::Keychain(err.to_string())),
        }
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

        store.delete(&key).unwrap();
        store.delete(&key).unwrap();
        assert!(!store.has(&key).unwrap());
        assert_eq!(store.get(&key).unwrap(), None);
    }
}
