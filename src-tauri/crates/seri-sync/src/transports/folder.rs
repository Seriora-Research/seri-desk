use std::path::{Path, PathBuf};

use seri_storage::fs::atomic_write;
use uuid::Uuid;

use crate::error::SyncError;
use crate::transport::{BoxFuture, SyncTransport};

use super::validate_relative_key;

/// Write-once encrypted object store backed by a user-chosen synced folder
/// (iCloud Drive, Google Drive Desktop, OneDrive, Dropbox, Syncthing, or NAS share).
///
/// Only immutable `.seg.enc` and `.blob.enc` files are ever created here — live SQLite
/// databases are never placed inside the synced folder.
#[derive(Debug, Clone)]
pub struct FolderTransport {
    root: PathBuf,
}

impl FolderTransport {
    pub fn new(root: PathBuf) -> Result<Self, SyncError> {
        if root.as_os_str().is_empty() {
            return Err(SyncError::InvalidInput(
                "Sync folder path cannot be empty.".to_string(),
            ));
        }
        if !root.exists() {
            std::fs::create_dir_all(&root).map_err(|err| {
                SyncError::Transport(format!(
                    "Could not access sync folder '{}': {err}",
                    root.display()
                ))
            })?;
        }
        if !root.is_dir() {
            return Err(SyncError::InvalidInput(format!(
                "Sync folder '{}' is not a directory.",
                root.display()
            )));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn resolve_path(&self, key: &str) -> Result<PathBuf, SyncError> {
        let clean = validate_relative_key(key)?;
        let mut target = self.root.clone();
        for seg in clean.split('/') {
            target.push(seg);
        }
        Ok(target)
    }
}

fn collect_relative_keys(
    base: &Path,
    dir: &Path,
    prefix: &str,
    out: &mut Vec<String>,
) -> Result<(), SyncError> {
    if !dir.exists() {
        return Ok(());
    }
    let entries = std::fs::read_dir(dir).map_err(|err| {
        SyncError::Transport(format!(
            "Failed reading sync folder '{}': {err}",
            dir.display()
        ))
    })?;
    for entry in entries {
        let entry = entry
            .map_err(|err| SyncError::Transport(format!("Failed reading sync entry: {err}")))?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|err| {
            SyncError::Transport(format!("Failed inspecting '{}': {err}", path.display()))
        })?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            collect_relative_keys(base, &path, prefix, out)?;
        } else if file_type.is_file() {
            // Skip transient temp files written by atomic_write or cloud daemons.
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                if name.starts_with('.') || name.ends_with(".tmp") {
                    continue;
                }
            }
            if let Ok(rel) = path.strip_prefix(base) {
                let normalized = rel.to_string_lossy().replace('\\', "/");
                if normalized.starts_with(prefix) {
                    out.push(normalized);
                }
            }
        }
    }
    Ok(())
}

impl SyncTransport for FolderTransport {
    fn put_if_absent(&self, key: String, bytes: Vec<u8>) -> BoxFuture<Result<bool, SyncError>> {
        let transport = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let target = transport.resolve_path(&key)?;
                if target.exists() {
                    return Ok(false);
                }
                atomic_write(&target, &bytes).map_err(|err| {
                    SyncError::Transport(format!(
                        "Failed writing encrypted sync file '{}': {err}",
                        target.display()
                    ))
                })?;
                Ok(true)
            })
            .await
            .map_err(|err| SyncError::Transport(format!("Sync folder task failed: {err}")))?
        })
    }

    fn list_prefix(&self, prefix: String) -> BoxFuture<Result<Vec<String>, SyncError>> {
        let transport = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let clean_prefix = prefix.trim_start_matches('/').to_string();
                let mut walk_root = transport.root.clone();
                // Narrow directory traversal to the deepest complete directory segment in prefix.
                let dir_part = match clean_prefix.rfind('/') {
                    Some(idx) => &clean_prefix[..idx],
                    None => "",
                };
                if !dir_part.is_empty() {
                    let valid_dir = validate_relative_key(dir_part)?;
                    for seg in valid_dir.split('/') {
                        walk_root.push(seg);
                    }
                }
                let mut results = Vec::new();
                collect_relative_keys(&transport.root, &walk_root, &clean_prefix, &mut results)?;
                results.sort();
                Ok(results)
            })
            .await
            .map_err(|err| SyncError::Transport(format!("Sync folder list failed: {err}")))?
        })
    }

    fn get(&self, key: String) -> BoxFuture<Result<Option<Vec<u8>>, SyncError>> {
        let transport = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let target = transport.resolve_path(&key)?;
                match std::fs::read(&target) {
                    Ok(bytes) => Ok(Some(bytes)),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
                    Err(err) => Err(SyncError::Transport(format!(
                        "Failed reading encrypted sync file '{}': {err}",
                        target.display()
                    ))),
                }
            })
            .await
            .map_err(|err| SyncError::Transport(format!("Sync folder read failed: {err}")))?
        })
    }

    fn delete(&self, key: String) -> BoxFuture<Result<bool, SyncError>> {
        let transport = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let target = transport.resolve_path(&key)?;
                match std::fs::remove_file(&target) {
                    Ok(()) => Ok(true),
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
                    Err(err) => Err(SyncError::Transport(format!(
                        "Failed deleting sync file '{}': {err}",
                        target.display()
                    ))),
                }
            })
            .await
            .map_err(|err| SyncError::Transport(format!("Sync folder delete failed: {err}")))?
        })
    }

    fn health_check(&self) -> BoxFuture<Result<(), SyncError>> {
        let transport = self.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                if !transport.root.is_dir() {
                    return Err(SyncError::Transport(format!(
                        "Sync folder '{}' is unavailable.",
                        transport.root.display()
                    )));
                }
                let probe = transport
                    .root
                    .join(format!(".seri-health-{}.tmp", Uuid::new_v4().simple()));
                std::fs::write(&probe, b"ok").map_err(|err| {
                    SyncError::Transport(format!(
                        "Sync folder '{}' is not writable: {err}",
                        transport.root.display()
                    ))
                })?;
                let _ = std::fs::remove_file(&probe);
                Ok(())
            })
            .await
            .map_err(|err| {
                SyncError::Transport(format!("Sync folder health check failed: {err}"))
            })?
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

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
    use crate::transports::probe_vault_folder;

    #[tokio::test]
    async fn two_real_instances_roundtrip_through_folder_transport() {
        let shared_cloud = TempDir::new().unwrap();
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();

        let db_a = Database::open(&dir_a.path().join("seri.db")).unwrap();
        let artifacts_a = ArtifactStore::new(dir_a.path().join("artifacts"));
        let memories_a = MemoryStore::from_memories_dir(dir_a.path().join("memories"));
        let policies_a = PolicyStore::from_policies_dir(dir_a.path().join("policies"));
        let engine_a = SyncEngine::new(
            db_a.clone(),
            artifacts_a.clone(),
            memories_a.clone(),
            policies_a.clone(),
            dir_a.path().join("skills"),
            Arc::new(MemorySecretStore::new()),
        );

        let db_b = Database::open(&dir_b.path().join("seri.db")).unwrap();
        let artifacts_b = ArtifactStore::new(dir_b.path().join("artifacts"));
        let memories_b = MemoryStore::from_memories_dir(dir_b.path().join("memories"));
        let policies_b = PolicyStore::from_policies_dir(dir_b.path().join("policies"));
        let engine_b = SyncEngine::new(
            db_b.clone(),
            artifacts_b.clone(),
            memories_b.clone(),
            policies_b.clone(),
            dir_b.path().join("skills"),
            Arc::new(MemorySecretStore::new()),
        );

        let init = engine_a.initialize_vault("Desktop PC").unwrap();
        let proj = db_a
            .create_project(CreateProjectInput {
                name: "Seri Desk".to_string(),
                roots: vec![dir_a.path().to_string_lossy().to_string()],
            })
            .unwrap();
        let sess = db_a
            .create_session(CreateSessionInput {
                project_id: proj.id.clone(),
                title: Some("Sync check".to_string()),
            })
            .unwrap();
        db_a.append_session_message(
            &sess.id,
            "user",
            &json!({"role":"user","parts":[{"type":"text","text":"Synced through iCloud folder"}]}),
            "Synced through iCloud folder",
            1_000,
        )
        .unwrap();
        memories_a
            .write_scope_direct(&MemoryScope::User, "# User\n- Prefers dark UI\n")
            .unwrap();

        let transport_a = FolderTransport::new(shared_cloud.path().to_path_buf()).unwrap();
        transport_a.health_check().await.unwrap();
        let pushed = engine_a.push(&transport_a).await.unwrap();
        assert!(pushed.pushed_segment);

        // Device B probes the synced folder -> auto-detects the Vault ID!
        let probe = probe_vault_folder(shared_cloud.path()).unwrap();
        assert_eq!(
            probe.existing_vault_id.as_deref(),
            Some(init.vault_id.as_str())
        );

        // Join using auto-detected vault ID + recovery code, then pull.
        engine_b
            .join_vault(
                probe.existing_vault_id.as_deref().unwrap(),
                &init.recovery_code,
                "MacBook Air",
            )
            .unwrap();
        let transport_b = FolderTransport::new(shared_cloud.path().to_path_buf()).unwrap();
        let pulled = engine_b.pull(&transport_b).await.unwrap();
        assert_eq!(pulled.pulled_segments, 1);

        let proj_b = db_b.get_project(&proj.id).unwrap().unwrap();
        assert_eq!(proj_b.name, "Seri Desk");
        assert!(
            proj_b.roots.is_empty(),
            "OS-specific roots from Desktop must NOT leak onto MacBook"
        );
        let msgs_b = db_b
            .list_portable_session_messages(&sess.id, "dev-b")
            .unwrap();
        assert_eq!(msgs_b.len(), 1);
        assert!(msgs_b[0]
            .search_text
            .contains("Synced through iCloud folder"));
        assert!(memories_b
            .read_scope(&MemoryScope::User)
            .unwrap()
            .content
            .contains("Prefers dark UI"));
    }

    #[tokio::test]
    async fn folder_transport_blocks_path_traversal() {
        let dir = TempDir::new().unwrap();
        let t = FolderTransport::new(dir.path().to_path_buf()).unwrap();
        assert!(t
            .put_if_absent("../escape.bin".to_string(), vec![1])
            .await
            .is_err());
        assert!(t.get("vault/../../etc/passwd".to_string()).await.is_err());
    }
}
