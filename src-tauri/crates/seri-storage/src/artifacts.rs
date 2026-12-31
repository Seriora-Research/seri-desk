use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::db::{now_ms, Database};
use crate::error::StorageError;
use crate::fs::atomic_write;
use crate::models::ArtifactRecord;

const MAX_SESSION_ID_LEN: usize = 128;
const SHA256_HEX_LEN: usize = 64;
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ArtifactStore {
    root: PathBuf,
}

impl ArtifactStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn store_bytes(
        &self,
        db: &Database,
        session_id: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Result<ArtifactRecord, StorageError> {
        validate_session_id(session_id)?;
        let (normalized_mime, ext) = normalize_mime_and_extension(mime)?;

        if !db.session_exists(session_id)? {
            return Err(StorageError::NotFound(format!("session '{session_id}'")));
        }

        let sha256 = compute_sha256_hex(bytes);
        let rel_path = format!("{session_id}/{sha256}.{ext}");

        fs::create_dir_all(&self.root)?;

        if let Some(existing) = db.get_artifact(session_id, &sha256)? {
            let target_path = self.join_validated_rel_path(&existing.rel_path)?;
            if !target_path.exists() {
                atomic_write(&target_path, bytes)?;
            }
            return Ok(existing);
        }

        let full_path = self.join_validated_rel_path(&rel_path)?;
        atomic_write(&full_path, bytes)?;
        self.verify_existing_within_root(&full_path)?;

        let byte_len = i64::try_from(bytes.len()).map_err(|_| {
            StorageError::InvalidInput("artifact size exceeds i64::MAX".to_string())
        })?;

        let record = ArtifactRecord {
            id: Uuid::new_v4().to_string(),
            session_id: session_id.to_string(),
            sha256,
            mime: normalized_mime,
            bytes: byte_len,
            rel_path,
            created_at_ms: now_ms(),
        };

        db.insert_or_get_artifact(&record)
    }

    pub fn read_artifact(
        &self,
        db: &Database,
        session_id: &str,
        sha256: &str,
    ) -> Result<(String, Vec<u8>), StorageError> {
        validate_session_id(session_id)?;
        validate_sha256(sha256)?;

        let record = db
            .get_artifact(session_id, sha256)?
            .ok_or_else(|| StorageError::NotFound(format!("artifact '{session_id}/{sha256}'")))?;

        let full_path = self.join_validated_rel_path(&record.rel_path)?;
        let canonical = match self.verify_existing_within_root(&full_path) {
            Ok(path) => path,
            Err(StorageError::Io(err)) if err.kind() == io::ErrorKind::NotFound => {
                return Err(StorageError::NotFound(format!(
                    "artifact file '{session_id}/{sha256}'"
                )));
            }
            Err(err) => return Err(err),
        };

        let bytes = fs::read(&canonical).map_err(|err| {
            if err.kind() == io::ErrorKind::NotFound {
                StorageError::NotFound(format!("artifact file '{session_id}/{sha256}'"))
            } else {
                StorageError::Io(err)
            }
        })?;

        Ok((record.mime, bytes))
    }

    pub fn copy_session_artifacts(
        &self,
        db: &Database,
        source_session_id: &str,
        target_session_id: &str,
    ) -> Result<usize, StorageError> {
        validate_session_id(source_session_id)?;
        validate_session_id(target_session_id)?;

        let target_records = db.list_session_artifacts(target_session_id)?;
        if target_records.is_empty() {
            return Ok(0);
        }

        fs::create_dir_all(&self.root)?;
        let mut copied = 0usize;

        for target in &target_records {
            let (_mime, bytes) = self.read_artifact(db, source_session_id, &target.sha256)?;
            let dest_path = self.join_validated_rel_path(&target.rel_path)?;
            atomic_write(&dest_path, &bytes)?;
            self.verify_existing_within_root(&dest_path)?;
            copied += 1;
        }

        Ok(copied)
    }

    pub fn delete_session_artifacts(&self, session_id: &str) -> Result<(), StorageError> {
        validate_session_id(session_id)?;
        if !self.root.exists() {
            return Ok(());
        }

        let session_dir = self.root.join(session_id);
        let metadata = match fs::symlink_metadata(&session_dir) {
            Ok(meta) => meta,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(err) => return Err(StorageError::Io(err)),
        };

        if metadata.file_type().is_symlink() {
            return Err(StorageError::InvalidArtifactPath(
                "refusing to delete symlinked artifact directory".to_string(),
            ));
        }

        let canonical_root = fs::canonicalize(&self.root)?;
        let canonical_dir = fs::canonicalize(&session_dir)?;
        if !canonical_dir.starts_with(&canonical_root) || canonical_dir == canonical_root {
            return Err(StorageError::InvalidArtifactPath(
                "artifact directory escapes store root".to_string(),
            ));
        }

        fs::remove_dir_all(&canonical_dir)?;
        Ok(())
    }

    pub fn gc_orphan_artifacts(&self, db: &Database) -> Result<usize, StorageError> {
        if !self.root.exists() {
            return Ok(0);
        }

        let referenced = db.list_all_artifact_rel_paths()?;
        let protected_shas = db.list_protected_sync_blob_shas().unwrap_or_default();
        let mut removed = 0usize;

        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;

            if !file_type.is_dir() {
                fs::remove_file(&path)?;
                removed += 1;
                continue;
            }

            let session_dir_name = entry.file_name().to_string_lossy().into_owned();
            for child in fs::read_dir(&path)? {
                let child = child?;
                let child_path = child.path();
                let child_type = child.file_type()?;

                if child_type.is_dir() {
                    fs::remove_dir_all(&child_path)?;
                    removed += 1;
                    continue;
                }

                let child_name = child.file_name().to_string_lossy().into_owned();
                let rel_path = format!("{session_dir_name}/{child_name}");
                let sha_stem = child_name
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !referenced.contains(&rel_path) && !protected_shas.contains(&sha_stem) {
                    fs::remove_file(&child_path)?;
                    removed += 1;
                }
            }

            if fs::read_dir(&path)?.next().is_none() {
                fs::remove_dir(&path)?;
            }
        }

        Ok(removed)
    }

    fn join_validated_rel_path(&self, rel_path: &str) -> Result<PathBuf, StorageError> {
        if rel_path.is_empty() || rel_path.contains('\\') || rel_path.contains('\0') {
            return Err(StorageError::InvalidArtifactPath(
                "artifact relative path contains forbidden characters".to_string(),
            ));
        }

        let rel = Path::new(rel_path);
        let mut joined = self.root.clone();
        let mut normal_components = 0usize;

        for component in rel.components() {
            match component {
                Component::Normal(segment) => {
                    normal_components += 1;
                    joined.push(segment);
                }
                _ => {
                    return Err(StorageError::InvalidArtifactPath(
                        "artifact relative path must not traverse directories".to_string(),
                    ));
                }
            }
        }

        if normal_components != 2 {
            return Err(StorageError::InvalidArtifactPath(
                "artifact relative path must be '<session_id>/<file>'".to_string(),
            ));
        }

        Ok(joined)
    }

    fn verify_existing_within_root(&self, path: &Path) -> Result<PathBuf, StorageError> {
        let canonical_root = fs::canonicalize(&self.root)?;
        let canonical_target = fs::canonicalize(path)?;
        if !canonical_target.starts_with(&canonical_root) || canonical_target == canonical_root {
            return Err(StorageError::InvalidArtifactPath(
                "artifact path escapes store root".to_string(),
            ));
        }
        Ok(canonical_target)
    }
}

pub fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        return Some("image/png");
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    None
}

pub fn validate_and_sniff_image(bytes: &[u8]) -> Result<&'static str, StorageError> {
    if bytes.is_empty() {
        return Err(StorageError::InvalidInput(
            "image payload must not be empty".to_string(),
        ));
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(StorageError::InvalidInput(format!(
            "image exceeds maximum allowed size of {} bytes (got {} bytes)",
            MAX_IMAGE_BYTES,
            bytes.len()
        )));
    }
    sniff_image_mime(bytes).ok_or_else(|| {
        StorageError::InvalidInput(
            "unsupported or unrecognized image format; expected PNG, JPEG, GIF, or WebP"
                .to_string(),
        )
    })
}

pub fn validate_session_id(session_id: &str) -> Result<(), StorageError> {
    if session_id.is_empty() || session_id.len() > MAX_SESSION_ID_LEN {
        return Err(StorageError::InvalidArtifactPath(
            "session_id must be between 1 and 128 characters".to_string(),
        ));
    }
    if !session_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err(StorageError::InvalidArtifactPath(
            "session_id may only contain [a-zA-Z0-9_-]".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_sha256(sha256: &str) -> Result<(), StorageError> {
    if sha256.len() != SHA256_HEX_LEN
        || !sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(StorageError::InvalidArtifactPath(
            "sha256 must be 64 lowercase hexadecimal characters".to_string(),
        ));
    }
    Ok(())
}

fn normalize_mime_and_extension(raw_mime: &str) -> Result<(String, &'static str), StorageError> {
    let essence = raw_mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let Some((top, sub)) = essence.split_once('/') else {
        return Err(StorageError::InvalidInput(format!(
            "invalid MIME type '{raw_mime}'"
        )));
    };

    if top.is_empty() || sub.is_empty() || !is_valid_mime_token(top) || !is_valid_mime_token(sub) {
        return Err(StorageError::InvalidInput(format!(
            "invalid MIME type '{raw_mime}'"
        )));
    }

    let ext = match essence.as_str() {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        "text/markdown" => "md",
        "text/html" => "html",
        "application/json" => "json",
        _ => "bin",
    };

    Ok((essence, ext))
}

fn is_valid_mime_token(token: &str) -> bool {
    token
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-'))
}

fn compute_sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(SHA256_HEX_LEN);
    for byte in digest {
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CreateProjectInput, CreateSessionInput, GENERAL_PROJECT_ID};
    use tempfile::tempdir;

    #[test]
    fn store_deduplicates_and_reads_content_addressed_artifacts() {
        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = ArtifactStore::new(dir.path().join("artifacts"));

        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Images".to_string()),
            })
            .unwrap();

        let payload = b"\x89PNG\r\n\x1a\nfake-png-bytes";
        let first = store
            .store_bytes(&db, &session.id, "image/png; charset=binary", payload)
            .unwrap();
        let second = store
            .store_bytes(&db, &session.id, "image/png", payload)
            .unwrap();

        assert_eq!(first.id, second.id);
        assert_eq!(first.sha256, second.sha256);
        assert_eq!(first.mime, "image/png");
        assert_eq!(first.bytes, payload.len() as i64);
        assert_eq!(
            first.rel_path,
            format!("{}/{}.png", session.id, first.sha256)
        );

        let (mime, read_back) = store
            .read_artifact(&db, &session.id, &first.sha256)
            .unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(read_back, payload);
    }

    #[test]
    fn rejects_traversal_invalid_hashes_invalid_mime_and_unknown_sessions() {
        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = ArtifactStore::new(dir.path().join("artifacts"));
        let valid_sha = "a".repeat(64);

        for bad_session in ["", "..", "../escape", "a/b", "a\\b", "has.dot", "a b"] {
            assert!(
                matches!(
                    store.read_artifact(&db, bad_session, &valid_sha),
                    Err(StorageError::InvalidArtifactPath(_))
                ),
                "expected InvalidArtifactPath for session '{bad_session}'"
            );
            assert!(
                matches!(
                    store.store_bytes(&db, bad_session, "image/png", b"x"),
                    Err(StorageError::InvalidArtifactPath(_))
                ),
                "expected InvalidArtifactPath on store for session '{bad_session}'"
            );
            assert!(
                matches!(
                    store.delete_session_artifacts(bad_session),
                    Err(StorageError::InvalidArtifactPath(_))
                ),
                "expected InvalidArtifactPath on delete for session '{bad_session}'"
            );
        }

        let session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: None,
            })
            .unwrap();

        for bad_sha in [
            "",
            "short",
            &"A".repeat(64),
            &format!("{}g", "a".repeat(63)),
            "../../../../etc/passwd",
        ] {
            assert!(
                matches!(
                    store.read_artifact(&db, &session.id, bad_sha),
                    Err(StorageError::InvalidArtifactPath(_))
                ),
                "expected InvalidArtifactPath for sha '{bad_sha}'"
            );
        }

        assert!(matches!(
            store.store_bytes(&db, &session.id, "not-a-mime", b"x"),
            Err(StorageError::InvalidInput(_))
        ));
        assert!(matches!(
            store.store_bytes(&db, "missing-session", "image/png", b"x"),
            Err(StorageError::NotFound(_))
        ));
        assert!(matches!(
            store.read_artifact(&db, &session.id, &valid_sha),
            Err(StorageError::NotFound(_))
        ));
    }

    #[test]
    fn cascade_delete_and_gc_clean_orphans_without_touching_live_artifacts() {
        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = ArtifactStore::new(dir.path().join("artifacts"));

        let project = db
            .create_project(CreateProjectInput {
                name: "Media".to_string(),
                roots: vec!["/media".to_string()],
            })
            .unwrap();
        let live_session = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Keep".to_string()),
            })
            .unwrap();
        let proj_session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Remove".to_string()),
            })
            .unwrap();

        let live_art = store
            .store_bytes(&db, &live_session.id, "text/plain", b"keep me")
            .unwrap();
        let doomed_art = store
            .store_bytes(&db, &proj_session.id, "image/webp", b"delete me")
            .unwrap();

        // Deleting project returns its sessions; deleting their artifact dirs cleans disk.
        let deleted_sessions = db.delete_project(&project.id).unwrap();
        assert_eq!(deleted_sessions, vec![proj_session.id.clone()]);
        for sid in &deleted_sessions {
            store.delete_session_artifacts(sid).unwrap();
        }
        assert!(!store.root().join(&proj_session.id).exists());
        assert!(matches!(
            store.read_artifact(&db, &proj_session.id, &doomed_art.sha256),
            Err(StorageError::NotFound(_))
        ));

        // Create orphan files: one in a dead session dir, one unreferenced file in live session dir, one stray root file.
        let dead_dir = store.root().join("dead-session");
        fs::create_dir_all(&dead_dir).unwrap();
        fs::write(dead_dir.join("orphan.bin"), b"orphan").unwrap();
        fs::write(
            store.root().join(&live_session.id).join("stray.bin"),
            b"stray",
        )
        .unwrap();
        fs::write(store.root().join("root-stray.txt"), b"root").unwrap();

        let removed = store.gc_orphan_artifacts(&db).unwrap();
        assert_eq!(removed, 3);
        assert!(!dead_dir.exists());
        assert!(!store
            .root()
            .join(&live_session.id)
            .join("stray.bin")
            .exists());
        assert!(!store.root().join("root-stray.txt").exists());

        let (mime, bytes) = store
            .read_artifact(&db, &live_session.id, &live_art.sha256)
            .unwrap();
        assert_eq!(mime, "text/plain");
        assert_eq!(bytes, b"keep me");
    }

    #[test]
    fn validate_and_sniff_image_detects_supported_formats_and_rejects_oversize_or_invalid() {
        assert_eq!(
            validate_and_sniff_image(b"\x89PNG\r\n\x1a\nrest").unwrap(),
            "image/png"
        );
        assert_eq!(
            validate_and_sniff_image(b"\xFF\xD8\xFF\xE0jpeg-data").unwrap(),
            "image/jpeg"
        );
        assert_eq!(
            validate_and_sniff_image(b"GIF89a\x01\x00").unwrap(),
            "image/gif"
        );
        assert_eq!(
            validate_and_sniff_image(b"GIF87a\x01\x00").unwrap(),
            "image/gif"
        );
        assert_eq!(
            validate_and_sniff_image(b"RIFF\x24\x00\x00\x00WEBPVP8 ").unwrap(),
            "image/webp"
        );

        let mut max_ok = vec![0u8; MAX_IMAGE_BYTES];
        max_ok[..4].copy_from_slice(&[0x89, 0x50, 0x4E, 0x47]);
        assert_eq!(validate_and_sniff_image(&max_ok).unwrap(), "image/png");

        let mut too_big = vec![0u8; MAX_IMAGE_BYTES + 1];
        too_big[..4].copy_from_slice(&[0x89, 0x50, 0x4E, 0x47]);
        assert!(matches!(
            validate_and_sniff_image(&too_big),
            Err(StorageError::InvalidInput(_))
        ));

        for invalid in [
            b"".as_slice(),
            b"plain text",
            b"<svg></svg>",
            b"RIFF\x00\x00\x00\x00WAVE",
            b"RIFF\x00\x00",
            b"\x89PN",
        ] {
            assert!(matches!(
                validate_and_sniff_image(invalid),
                Err(StorageError::InvalidInput(_))
            ));
        }
    }

    #[test]
    fn copy_session_artifacts_decouples_forked_session_from_parent_deletion() {
        let dir = tempdir().unwrap();
        let db = Database::open_in_memory().unwrap();
        let store = ArtifactStore::new(dir.path().join("artifacts"));

        let parent = db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Parent".to_string()),
            })
            .unwrap();

        let img_a = b"\x89PNG\r\n\x1a\nfirst-image";
        let img_b = b"\xFF\xD8\xFF\xE0second-image";
        let art_a = store
            .store_bytes(&db, &parent.id, "image/png", img_a)
            .unwrap();
        let art_b = store
            .store_bytes(&db, &parent.id, "image/jpeg", img_b)
            .unwrap();

        db.replace_session_messages(
            &parent.id,
            &[
                crate::models::StoredMessage {
                    seq: 0,
                    role: "user".to_string(),
                    json: serde_json::json!({
                        "role": "user",
                        "parts": [
                            {"type": "text", "text": "See image A"},
                            {"type": "artifact", "sha256": art_a.sha256, "mime": art_a.mime, "bytes": art_a.bytes}
                        ]
                    }),
                    search_text: "See image A".to_string(),
                    created_at_ms: 100,
                },
                crate::models::StoredMessage {
                    seq: 1,
                    role: "assistant".to_string(),
                    json: serde_json::json!({
                        "role": "assistant",
                        "parts": [{"type": "text", "text": "Got A"}]
                    }),
                    search_text: "Got A".to_string(),
                    created_at_ms: 101,
                },
                crate::models::StoredMessage {
                    seq: 2,
                    role: "user".to_string(),
                    json: serde_json::json!({
                        "role": "user",
                        "parts": [
                            {"type": "text", "text": "See image B"},
                            {"type": "artifact", "sha256": art_b.sha256, "mime": art_b.mime, "bytes": art_b.bytes}
                        ]
                    }),
                    search_text: "See image B".to_string(),
                    created_at_ms: 102,
                },
            ],
            &std::collections::HashSet::new(),
        )
        .unwrap();

        let child = db.fork_session(&parent.id, 1, None).unwrap();
        let copied = store
            .copy_session_artifacts(&db, &parent.id, &child.id)
            .unwrap();
        assert_eq!(copied, 1);

        assert!(db.delete_session(&parent.id).unwrap());
        store.delete_session_artifacts(&parent.id).unwrap();

        let (mime, bytes) = store.read_artifact(&db, &child.id, &art_a.sha256).unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(bytes, img_a);
        assert!(matches!(
            store.read_artifact(&db, &child.id, &art_b.sha256),
            Err(StorageError::NotFound(_))
        ));
    }
}
