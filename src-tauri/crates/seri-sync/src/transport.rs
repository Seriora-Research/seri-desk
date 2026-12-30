use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use crate::error::SyncError;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

pub trait SyncTransport: Send + Sync + 'static {
    fn put_if_absent(&self, key: String, bytes: Vec<u8>) -> BoxFuture<Result<bool, SyncError>>;
    fn list_prefix(&self, prefix: String) -> BoxFuture<Result<Vec<String>, SyncError>>;
    fn get(&self, key: String) -> BoxFuture<Result<Option<Vec<u8>>, SyncError>>;
    fn delete(&self, key: String) -> BoxFuture<Result<bool, SyncError>>;
    fn health_check(&self) -> BoxFuture<Result<(), SyncError>>;
}

/// Deterministic in-memory blind object store for multi-device convergence testing.
#[derive(Clone, Default)]
pub struct MemoryTransport {
    objects: Arc<RwLock<BTreeMap<String, Vec<u8>>>>,
}

impl MemoryTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn object_keys(&self) -> Vec<String> {
        self.objects
            .read()
            .map(|g| g.keys().cloned().collect())
            .unwrap_or_default()
    }
}

impl SyncTransport for MemoryTransport {
    fn put_if_absent(&self, key: String, bytes: Vec<u8>) -> BoxFuture<Result<bool, SyncError>> {
        let store = Arc::clone(&self.objects);
        Box::pin(async move {
            let mut guard = store
                .write()
                .map_err(|_| SyncError::Transport("memory transport lock poisoned".to_string()))?;
            if guard.contains_key(&key) {
                return Ok(false);
            }
            guard.insert(key, bytes);
            Ok(true)
        })
    }

    fn list_prefix(&self, prefix: String) -> BoxFuture<Result<Vec<String>, SyncError>> {
        let store = Arc::clone(&self.objects);
        Box::pin(async move {
            let guard = store
                .read()
                .map_err(|_| SyncError::Transport("memory transport lock poisoned".to_string()))?;
            Ok(guard
                .keys()
                .filter(|k| k.starts_with(&prefix))
                .cloned()
                .collect())
        })
    }

    fn get(&self, key: String) -> BoxFuture<Result<Option<Vec<u8>>, SyncError>> {
        let store = Arc::clone(&self.objects);
        Box::pin(async move {
            let guard = store
                .read()
                .map_err(|_| SyncError::Transport("memory transport lock poisoned".to_string()))?;
            Ok(guard.get(&key).cloned())
        })
    }

    fn delete(&self, key: String) -> BoxFuture<Result<bool, SyncError>> {
        let store = Arc::clone(&self.objects);
        Box::pin(async move {
            let mut guard = store
                .write()
                .map_err(|_| SyncError::Transport("memory transport lock poisoned".to_string()))?;
            Ok(guard.remove(&key).is_some())
        })
    }

    fn health_check(&self) -> BoxFuture<Result<(), SyncError>> {
        Box::pin(async { Ok(()) })
    }
}
