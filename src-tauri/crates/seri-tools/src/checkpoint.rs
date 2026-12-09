use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignore::WalkBuilder;
use seri_core::ToolCallContext;
use seri_storage::models::{
    CheckpointEntryState, CheckpointKind, CheckpointRecord, NewCheckpointEntry, NewCheckpointInput,
    RestoreActionKind, RestoreOutcome, RestorePlan, RestorePlanEntry,
};
use seri_storage::Database;

use crate::eol::EolCache;
use crate::error::ToolError;
use crate::safety::fs_boundary::to_posix_string;
use crate::safety::{folds_case, normalize_lexical};
use crate::suite::{
    BeforeMutationFuture, BeforeMutationHook, MutationTarget, PostWriteFuture, PostWriteHook,
};

pub const DEFAULT_KEEP_SESSIONS: usize = seri_storage::DEFAULT_KEEP_CHECKPOINT_SESSIONS;
pub const MAX_SHELL_SNAPSHOT_FILE_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_SHELL_SNAPSHOT_FILES: usize = 5_000;

const ZSTD_COMPRESSION_LEVEL: i32 = 3;
const SUMMARY_MAX_CHARS: usize = 80;
const PRESERVE_REASON: &str = "externally created or modified outside Seri";

pub type CheckpointWarningCallback = Arc<dyn Fn(&str) + Send + Sync>;

pub fn normalize_checkpoint_path(path: &Path) -> String {
    to_posix_string(&normalize_lexical(path))
}

fn path_lookup_key(posix_path: &str) -> String {
    if folds_case() {
        posix_path.to_lowercase()
    } else {
        posix_path.to_string()
    }
}

fn is_valid_blake3_hex(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

fn truncate_summary(text: &str, max_chars: usize) -> String {
    let single_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single_line.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

enum DesiredEntry {
    Present { blake3_hash: String },
    Absent,
}

struct PlannedTarget {
    path: String,
    desired: DesiredEntry,
}

struct ComputedRestorePlan {
    plan: RestorePlan,
    restore_hashes: HashMap<String, String>,
}

struct EolClearGuard<'a>(&'a EolCache);

impl Drop for EolClearGuard<'_> {
    fn drop(&mut self) {
        self.0.clear();
    }
}

#[derive(Clone)]
pub struct CheckpointStore {
    db: Database,
    blobs_dir: PathBuf,
    on_warning: Option<CheckpointWarningCallback>,
}

impl std::fmt::Debug for CheckpointStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CheckpointStore")
            .field("blobs_dir", &self.blobs_dir)
            .finish_non_exhaustive()
    }
}

impl CheckpointStore {
    pub fn new(db: Database, blobs_dir: impl Into<PathBuf>) -> Self {
        Self {
            db,
            blobs_dir: blobs_dir.into(),
            on_warning: None,
        }
    }

    pub fn with_warning_callback(mut self, callback: CheckpointWarningCallback) -> Self {
        self.on_warning = Some(callback);
        self
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn blobs_dir(&self) -> &Path {
        &self.blobs_dir
    }

    pub fn hash_bytes(bytes: &[u8]) -> String {
        blake3::hash(bytes).to_hex().to_string()
    }

    pub fn blob_path(&self, hash: &str) -> Result<PathBuf, ToolError> {
        if !is_valid_blake3_hex(hash) {
            return Err(ToolError::InvalidInput(format!(
                "invalid BLAKE3 blob hash \"{hash}\""
            )));
        }
        let lower = hash.to_ascii_lowercase();
        Ok(self
            .blobs_dir
            .join(&lower[..2])
            .join(format!("{lower}.zst")))
    }

    pub fn store_blob(&self, bytes: &[u8]) -> Result<String, ToolError> {
        let hash = Self::hash_bytes(bytes);
        let path = self.blob_path(&hash)?;
        if path.exists() {
            return Ok(hash);
        }

        let compressed = zstd::encode_all(bytes, ZSTD_COMPRESSION_LEVEL)
            .map_err(|err| ToolError::Execution(format!("zstd compress failed: {err}")))?;
        seri_storage::fs::atomic_write(&path, &compressed).map_err(|err| {
            ToolError::Execution(format!("failed to write checkpoint blob: {err}"))
        })?;
        Ok(hash)
    }

    pub fn read_blob(&self, hash: &str) -> Result<Vec<u8>, ToolError> {
        let path = self.blob_path(hash)?;
        let compressed = fs::read(&path).map_err(|err| {
            ToolError::Execution(format!(
                "missing or unreadable checkpoint blob \"{hash}\": {err}"
            ))
        })?;
        let raw = zstd::decode_all(compressed.as_slice()).map_err(|err| {
            ToolError::Execution(format!("zstd decompress failed for blob \"{hash}\": {err}"))
        })?;
        let actual = Self::hash_bytes(&raw);
        if !actual.eq_ignore_ascii_case(hash) {
            return Err(ToolError::Execution(format!(
                "checkpoint blob integrity mismatch: expected {hash}, got {actual}"
            )));
        }
        Ok(raw)
    }

    fn warn(&self, message: &str) {
        if let Some(cb) = &self.on_warning {
            cb(message);
        }
    }

    pub fn snapshot_before_mutation(
        &self,
        session_id: &str,
        project_id: &str,
        target: &MutationTarget,
        workspace_roots: &[PathBuf],
    ) -> Result<CheckpointRecord, ToolError> {
        let default_tool = match target {
            MutationTarget::File { .. } => "write_file",
            MutationTarget::Shell { .. } => "shell",
        };
        self.snapshot_before_mutation_with_tool(
            session_id,
            project_id,
            default_tool,
            target,
            workspace_roots,
        )
    }

    pub fn snapshot_before_mutation_with_tool(
        &self,
        session_id: &str,
        project_id: &str,
        tool_name: &str,
        target: &MutationTarget,
        workspace_roots: &[PathBuf],
    ) -> Result<CheckpointRecord, ToolError> {
        let (summary, entries) = match target {
            MutationTarget::File { path } => {
                let norm = normalize_checkpoint_path(path);
                let label = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| !n.is_empty())
                    .unwrap_or(&norm);
                let summary = format!("{tool_name} {label}");
                let entries = match self.snapshot_single_file(path)? {
                    Some(entry) => vec![entry],
                    None => Vec::new(),
                };
                (summary, entries)
            }
            MutationTarget::Shell {
                command,
                working_dir,
                workspace_roots: target_roots,
            } => {
                let roots: Vec<PathBuf> = if !workspace_roots.is_empty() {
                    workspace_roots.to_vec()
                } else if !target_roots.is_empty() {
                    target_roots.clone()
                } else {
                    vec![working_dir.clone()]
                };
                let entries = self.snapshot_shell_roots(
                    &roots,
                    MAX_SHELL_SNAPSHOT_FILE_BYTES,
                    MAX_SHELL_SNAPSHOT_FILES,
                )?;
                let summary = format!("shell: {}", truncate_summary(command, SUMMARY_MAX_CHARS));
                (summary, entries)
            }
        };

        self.db
            .insert_checkpoint(NewCheckpointInput {
                session_id: session_id.to_string(),
                project_id: project_id.to_string(),
                kind: CheckpointKind::Mutation,
                tool_name: tool_name.to_string(),
                summary,
                entries,
            })
            .map_err(|err| ToolError::Execution(format!("failed to persist checkpoint: {err}")))
    }

    fn snapshot_single_file(&self, path: &Path) -> Result<Option<NewCheckpointEntry>, ToolError> {
        let norm = normalize_checkpoint_path(path);
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => Ok(None),
            Ok(_) => match fs::read(path) {
                Ok(bytes) => {
                    let len = i64::try_from(bytes.len()).map_err(|_| {
                        ToolError::Execution(format!("file \"{norm}\" exceeds i64 byte length"))
                    })?;
                    let hash = self.store_blob(&bytes)?;
                    Ok(Some(NewCheckpointEntry {
                        path: norm,
                        state: CheckpointEntryState::Present,
                        blake3_hash: Some(hash),
                        bytes: Some(len),
                    }))
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    Ok(Some(NewCheckpointEntry {
                        path: norm,
                        state: CheckpointEntryState::Absent,
                        blake3_hash: None,
                        bytes: None,
                    }))
                }
                Err(err) => Err(err.into()),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                Ok(Some(NewCheckpointEntry {
                    path: norm,
                    state: CheckpointEntryState::Absent,
                    blake3_hash: None,
                    bytes: None,
                }))
            }
            Err(err) => Err(err.into()),
        }
    }

    fn snapshot_shell_roots(
        &self,
        roots: &[PathBuf],
        max_file_bytes: u64,
        max_files: usize,
    ) -> Result<Vec<NewCheckpointEntry>, ToolError> {
        let mut entries = Vec::new();
        let mut seen_keys = HashSet::new();
        let mut capped = false;

        'roots: for root in roots {
            if !root.exists() {
                continue;
            }

            let walker = WalkBuilder::new(root)
                .hidden(false)
                .follow_links(false)
                .git_ignore(true)
                .git_global(true)
                .git_exclude(true)
                .ignore(true)
                .require_git(false)
                .filter_entry(|entry| entry.file_name() != ".git")
                .build();

            for item in walker {
                let Ok(entry) = item else {
                    continue;
                };
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }

                let file_path = entry.path();
                let norm = normalize_checkpoint_path(file_path);
                let key = path_lookup_key(&norm);
                if !seen_keys.insert(key) {
                    continue;
                }

                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.len() > max_file_bytes {
                    self.warn(&format!(
                        "Skipping checkpoint snapshot of \"{norm}\" ({} bytes exceeds {} byte limit)",
                        meta.len(),
                        max_file_bytes
                    ));
                    continue;
                }

                if entries.len() >= max_files {
                    capped = true;
                    break 'roots;
                }

                let bytes = match fs::read(file_path) {
                    Ok(bytes) => bytes,
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(err) => return Err(err.into()),
                };
                let len = i64::try_from(bytes.len()).map_err(|_| {
                    ToolError::Execution(format!("file \"{norm}\" exceeds i64 byte length"))
                })?;
                let hash = self.store_blob(&bytes)?;
                entries.push(NewCheckpointEntry {
                    path: norm,
                    state: CheckpointEntryState::Present,
                    blake3_hash: Some(hash),
                    bytes: Some(len),
                });
            }
        }

        if capped {
            self.warn(&format!(
                "Shell checkpoint reached the {max_files}-file cap; additional workspace files were not snapshotted"
            ));
        }

        Ok(entries)
    }

    pub fn record_seri_write(
        &self,
        session_id: &str,
        path: &Path,
        bytes: &[u8],
    ) -> Result<String, ToolError> {
        let hash = Self::hash_bytes(bytes);
        let norm = normalize_checkpoint_path(path);
        self.db
            .record_write_ledger(session_id, &norm, &hash)
            .map_err(|err| ToolError::Execution(format!("failed to record write ledger: {err}")))?;
        Ok(hash)
    }

    fn compute_restore_plan(
        &self,
        session_id: &str,
        target_checkpoint_id: &str,
    ) -> Result<ComputedRestorePlan, ToolError> {
        let target = self
            .db
            .get_checkpoint(target_checkpoint_id)
            .map_err(|err| ToolError::Execution(format!("failed to load checkpoint: {err}")))?
            .ok_or_else(|| {
                ToolError::InvalidInput(format!("checkpoint \"{target_checkpoint_id}\" not found"))
            })?;
        if target.session_id != session_id {
            return Err(ToolError::InvalidInput(format!(
                "checkpoint \"{target_checkpoint_id}\" does not belong to session \"{session_id}\""
            )));
        }

        let checkpoints = self
            .db
            .list_checkpoints(session_id)
            .map_err(|err| ToolError::Execution(format!("failed to list checkpoints: {err}")))?;

        let mut desired_by_key: BTreeMap<String, PlannedTarget> = BTreeMap::new();
        for cp in checkpoints
            .into_iter()
            .filter(|cp| cp.seq >= target.seq && cp.kind != CheckpointKind::Barrier)
        {
            let cp_entries = self.db.get_checkpoint_entries(&cp.id).map_err(|err| {
                ToolError::Execution(format!("failed to load checkpoint entries: {err}"))
            })?;
            for entry in cp_entries {
                let key = path_lookup_key(&entry.path);
                if desired_by_key.contains_key(&key) {
                    continue;
                }
                let desired = match entry.state {
                    CheckpointEntryState::Present => {
                        let hash = entry.blake3_hash.ok_or_else(|| {
                            ToolError::Execution(format!(
                                "checkpoint entry \"{}\" missing blake3_hash",
                                entry.path
                            ))
                        })?;
                        DesiredEntry::Present { blake3_hash: hash }
                    }
                    CheckpointEntryState::Absent => DesiredEntry::Absent,
                };
                desired_by_key.insert(
                    key,
                    PlannedTarget {
                        path: entry.path,
                        desired,
                    },
                );
            }
        }

        let ledger_paths = self
            .db
            .list_ledger_paths_after(session_id, target.seq)
            .map_err(|err| ToolError::Execution(format!("failed to query write ledger: {err}")))?;
        for path in ledger_paths {
            let key = path_lookup_key(&path);
            desired_by_key.entry(key).or_insert(PlannedTarget {
                path,
                desired: DesiredEntry::Absent,
            });
        }

        let mut entries = Vec::new();
        let mut restore_hashes = HashMap::new();

        for planned in desired_by_key.into_values() {
            let disk_path = Path::new(&planned.path);
            match planned.desired {
                DesiredEntry::Present { blake3_hash } => match fs::read(disk_path) {
                    Ok(current_bytes) => {
                        if Self::hash_bytes(&current_bytes).eq_ignore_ascii_case(&blake3_hash) {
                            continue;
                        }
                        restore_hashes.insert(planned.path.clone(), blake3_hash);
                        entries.push(RestorePlanEntry {
                            path: planned.path,
                            action: RestoreActionKind::Restore,
                            reason: "restore modified file".to_string(),
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                        restore_hashes.insert(planned.path.clone(), blake3_hash);
                        entries.push(RestorePlanEntry {
                            path: planned.path,
                            action: RestoreActionKind::Restore,
                            reason: "restore deleted file".to_string(),
                        });
                    }
                    Err(err) => return Err(err.into()),
                },
                DesiredEntry::Absent => match fs::read(disk_path) {
                    Ok(current_bytes) => {
                        let current_hash = Self::hash_bytes(&current_bytes);
                        let in_ledger = self
                            .db
                            .is_hash_in_write_ledger(session_id, &planned.path, &current_hash)
                            .map_err(|err| {
                                ToolError::Execution(format!("write ledger lookup failed: {err}"))
                            })?;
                        if in_ledger {
                            entries.push(RestorePlanEntry {
                                path: planned.path,
                                action: RestoreActionKind::Delete,
                                reason: "delete file created by Seri after checkpoint".to_string(),
                            });
                        } else {
                            entries.push(RestorePlanEntry {
                                path: planned.path,
                                action: RestoreActionKind::Preserve,
                                reason: PRESERVE_REASON.to_string(),
                            });
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(err) => return Err(err.into()),
                },
            }
        }

        entries.sort_by(|a, b| a.path.cmp(&b.path));

        Ok(ComputedRestorePlan {
            plan: RestorePlan {
                target_checkpoint_id: target_checkpoint_id.to_string(),
                entries,
            },
            restore_hashes,
        })
    }

    pub fn preview_restore(
        &self,
        session_id: &str,
        target_checkpoint_id: &str,
    ) -> Result<RestorePlan, ToolError> {
        Ok(self
            .compute_restore_plan(session_id, target_checkpoint_id)?
            .plan)
    }

    pub fn restore_checkpoint(
        &self,
        session_id: &str,
        project_id: &str,
        target_checkpoint_id: &str,
        eol_cache: &EolCache,
    ) -> Result<RestoreOutcome, ToolError> {
        self.restore_checkpoint_with_before_apply(
            session_id,
            project_id,
            target_checkpoint_id,
            eol_cache,
            |_| {},
        )
    }

    fn restore_checkpoint_with_before_apply<F>(
        &self,
        session_id: &str,
        project_id: &str,
        target_checkpoint_id: &str,
        eol_cache: &EolCache,
        before_apply: F,
    ) -> Result<RestoreOutcome, ToolError>
    where
        F: FnOnce(&RestorePlan),
    {
        let computed = self.compute_restore_plan(session_id, target_checkpoint_id)?;

        // Read and verify all target blobs up front before mutating any file on disk.
        let mut blobs_to_restore: HashMap<String, Vec<u8>> =
            HashMap::with_capacity(computed.restore_hashes.len());
        for (path, hash) in &computed.restore_hashes {
            let raw = self.read_blob(hash)?;
            blobs_to_restore.insert(path.clone(), raw);
        }

        let mut pre_undo_entries = Vec::with_capacity(computed.plan.entries.len());
        for entry in &computed.plan.entries {
            if let Some(snapshot) = self.snapshot_single_file(Path::new(&entry.path))? {
                pre_undo_entries.push(snapshot);
            }
        }

        let pre_undo = self
            .db
            .insert_checkpoint(NewCheckpointInput {
                session_id: session_id.to_string(),
                project_id: project_id.to_string(),
                kind: CheckpointKind::PreUndo,
                tool_name: "restore".to_string(),
                summary: format!("pre-undo before restoring {target_checkpoint_id}"),
                entries: pre_undo_entries,
            })
            .map_err(|err| {
                ToolError::Execution(format!("failed to create pre-undo checkpoint: {err}"))
            })?;

        before_apply(&computed.plan);

        let _eol_guard = EolClearGuard(eol_cache);
        let mut restored = Vec::new();
        let mut deleted = Vec::new();
        let mut preserved = Vec::new();

        for entry in &computed.plan.entries {
            let disk_path = Path::new(&entry.path);
            match entry.action {
                RestoreActionKind::Restore => {
                    let bytes = blobs_to_restore.get(&entry.path).ok_or_else(|| {
                        ToolError::Execution(format!(
                            "missing preloaded blob for restore target \"{}\"",
                            entry.path
                        ))
                    })?;
                    seri_storage::fs::atomic_write(disk_path, bytes).map_err(|err| {
                        ToolError::Execution(format!("failed to restore \"{}\": {err}", entry.path))
                    })?;
                    restored.push(entry.path.clone());
                }
                RestoreActionKind::Delete => match fs::read(disk_path) {
                    Ok(recheck_bytes) => {
                        let recheck_hash = Self::hash_bytes(&recheck_bytes);
                        let still_in_ledger = self
                            .db
                            .is_hash_in_write_ledger(session_id, &entry.path, &recheck_hash)
                            .map_err(|err| {
                                ToolError::Execution(format!(
                                    "write ledger recheck failed for \"{}\": {err}",
                                    entry.path
                                ))
                            })?;
                        if still_in_ledger {
                            fs::remove_file(disk_path)?;
                            deleted.push(entry.path.clone());
                        } else {
                            preserved.push(entry.path.clone());
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err.into()),
                },
                RestoreActionKind::Preserve => {
                    preserved.push(entry.path.clone());
                }
            }
        }

        Ok(RestoreOutcome {
            pre_undo_checkpoint_id: pre_undo.id,
            restored,
            deleted,
            preserved,
        })
    }

    pub fn undo_last(
        &self,
        session_id: &str,
        project_id: &str,
        eol_cache: &EolCache,
    ) -> Result<RestoreOutcome, ToolError> {
        let checkpoints = self
            .db
            .list_checkpoints(session_id)
            .map_err(|err| ToolError::Execution(format!("failed to list checkpoints: {err}")))?;
        let target = checkpoints
            .into_iter()
            .rev()
            .find(|cp| cp.kind == CheckpointKind::Mutation)
            .ok_or_else(|| {
                ToolError::InvalidInput(format!(
                    "no mutation checkpoints found for session \"{session_id}\""
                ))
            })?;
        self.restore_checkpoint(session_id, project_id, &target.id, eol_cache)
    }

    pub fn prune_old_checkpoints(
        &self,
        project_id: &str,
        keep_sessions: usize,
    ) -> Result<usize, ToolError> {
        self.db
            .prune_old_checkpoints(project_id, keep_sessions)
            .map_err(|err| ToolError::Execution(format!("failed to prune checkpoints: {err}")))
    }

    pub fn gc_orphan_blobs(&self) -> Result<usize, ToolError> {
        let referenced = self.db.list_referenced_checkpoint_blobs().map_err(|err| {
            ToolError::Execution(format!("failed to list referenced blobs: {err}"))
        })?;

        if !self.blobs_dir.exists() {
            return Ok(0);
        }

        let mut deleted = 0usize;
        for shard_entry in fs::read_dir(&self.blobs_dir)? {
            let shard_entry = shard_entry?;
            let shard_path = shard_entry.path();
            if !shard_entry.file_type()?.is_dir() {
                continue;
            }
            let shard_name = shard_entry.file_name();
            let Some(shard_str) = shard_name.to_str() else {
                continue;
            };
            if shard_str.len() != 2 || !shard_str.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }

            let mut remaining_entries = 0usize;
            for blob_entry in fs::read_dir(&shard_path)? {
                let blob_entry = blob_entry?;
                let blob_path = blob_entry.path();
                let name = blob_entry.file_name();
                let Some(name_str) = name.to_str() else {
                    remaining_entries += 1;
                    continue;
                };
                let Some(hash) = name_str.strip_suffix(".zst") else {
                    remaining_entries += 1;
                    continue;
                };
                if !is_valid_blake3_hex(hash) {
                    remaining_entries += 1;
                    continue;
                }
                if !referenced.contains(hash) {
                    fs::remove_file(&blob_path)?;
                    deleted += 1;
                } else {
                    remaining_entries += 1;
                }
            }

            if remaining_entries == 0 {
                let _ = fs::remove_dir(&shard_path);
            }
        }

        Ok(deleted)
    }
}

impl BeforeMutationHook for CheckpointStore {
    fn before_mutation<'a>(
        &'a self,
        ctx: &'a ToolCallContext,
        tool_name: &'a str,
        target: MutationTarget,
    ) -> BeforeMutationFuture<'a> {
        let store = self.clone();
        let session_id = ctx.session_id.clone();
        let project_id = ctx.project_id.clone();
        let workspace_roots = ctx.workspace_roots.clone();
        let tool_name = tool_name.to_string();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                store
                    .snapshot_before_mutation_with_tool(
                        &session_id,
                        &project_id,
                        &tool_name,
                        &target,
                        &workspace_roots,
                    )
                    .map(|_| ())
            })
            .await
            .map_err(|err| {
                ToolError::Execution(format!("checkpoint snapshot task failed: {err}"))
            })?
        })
    }
}

impl PostWriteHook for CheckpointStore {
    fn after_write<'a>(
        &'a self,
        ctx: &'a ToolCallContext,
        _tool_name: &'a str,
        path: &'a Path,
        bytes: &'a [u8],
    ) -> PostWriteFuture<'a> {
        let store = self.clone();
        let session_id = ctx.session_id.clone();
        let path = path.to_path_buf();
        let hash = Self::hash_bytes(bytes);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let norm = normalize_checkpoint_path(&path);
                store
                    .db
                    .record_write_ledger(&session_id, &norm, &hash)
                    .map_err(|err| {
                        ToolError::Execution(format!("failed to record write ledger: {err}"))
                    })
            })
            .await
            .map_err(|err| ToolError::Execution(format!("write ledger task failed: {err}")))?
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;
    use seri_core::{InterruptGate, ToolExecutor};
    use seri_storage::models::{CreateProjectInput, CreateSessionInput};
    use tempfile::TempDir;
    use tokio_util::sync::CancellationToken;

    use super::*;
    use crate::eol::EolKind;
    use crate::policy::{PermissionMode, PermissionPolicy};
    use crate::suite::ToolSuite;

    struct TestEnv {
        _tmp: TempDir,
        workspace: PathBuf,
        store: CheckpointStore,
        project_id: String,
        session_id: String,
        warnings: Arc<Mutex<Vec<String>>>,
    }

    impl TestEnv {
        fn new() -> Self {
            let tmp = TempDir::new().unwrap();
            let workspace = tmp.path().join("workspace");
            let blobs_dir = tmp.path().join("checkpoints").join("blobs");
            fs::create_dir_all(&workspace).unwrap();

            let db = Database::open_in_memory().unwrap();
            let project = db
                .create_project(CreateProjectInput {
                    name: "Test Repo".to_string(),
                    roots: vec![normalize_checkpoint_path(&workspace)],
                })
                .unwrap();
            let session = db
                .create_session(CreateSessionInput {
                    project_id: project.id.clone(),
                    title: Some("Checkpoint Test".to_string()),
                })
                .unwrap();

            let warnings = Arc::new(Mutex::new(Vec::new()));
            let warnings_cb = warnings.clone();
            let store =
                CheckpointStore::new(db, blobs_dir).with_warning_callback(Arc::new(move |msg| {
                    warnings_cb.lock().unwrap().push(msg.to_string());
                }));

            Self {
                _tmp: tmp,
                workspace,
                store,
                project_id: project.id,
                session_id: session.id,
                warnings,
            }
        }
    }

    #[test]
    fn single_file_snapshot_handles_present_absent_and_idempotent_dedup_blobs() {
        let env = TestEnv::new();
        let existing = env.workspace.join("notes.txt");
        let missing = env.workspace.join("new_file.txt");
        fs::write(&existing, b"initial content\n").unwrap();

        let cp_present = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File {
                    path: existing.clone(),
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        let present_entries = env
            .store
            .db()
            .get_checkpoint_entries(&cp_present.id)
            .unwrap();
        assert_eq!(present_entries.len(), 1);
        assert_eq!(present_entries[0].state, CheckpointEntryState::Present);
        let hash = present_entries[0].blake3_hash.as_deref().unwrap();
        let blob_path = env.store.blob_path(hash).unwrap();
        assert!(blob_path.exists());
        assert_eq!(env.store.read_blob(hash).unwrap(), b"initial content\n");

        // Second snapshot of identical content is idempotent and deduplicates the blob.
        let mtime_before = fs::metadata(&blob_path).unwrap().modified().unwrap();
        let cp_dup = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File {
                    path: existing.clone(),
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        let dup_entries = env.store.db().get_checkpoint_entries(&cp_dup.id).unwrap();
        assert_eq!(dup_entries[0].blake3_hash.as_deref(), Some(hash));
        assert_eq!(
            fs::metadata(&blob_path).unwrap().modified().unwrap(),
            mtime_before
        );

        let cp_absent = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File { path: missing },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        let absent_entries = env
            .store
            .db()
            .get_checkpoint_entries(&cp_absent.id)
            .unwrap();
        assert_eq!(absent_entries.len(), 1);
        assert_eq!(absent_entries[0].state, CheckpointEntryState::Absent);
        assert_eq!(absent_entries[0].blake3_hash, None);
        assert_eq!(absent_entries[0].bytes, None);
    }

    #[test]
    fn shell_snapshot_respects_gitignore_skips_oversized_and_enforces_file_cap() {
        let env = TestEnv::new();
        // No .git directory — .gitignore must still be respected.
        fs::write(env.workspace.join(".gitignore"), "ignored.log\nbuild/\n").unwrap();
        fs::write(env.workspace.join("keep.rs"), "fn main() {}\n").unwrap();
        fs::write(env.workspace.join("ignored.log"), "secret logs\n").unwrap();
        fs::create_dir_all(env.workspace.join("build")).unwrap();
        fs::write(env.workspace.join("build").join("out.bin"), "compiled\n").unwrap();

        // > 10 MiB file should be skipped with a warning.
        let huge = env.workspace.join("huge.bin");
        fs::write(
            &huge,
            vec![0u8; (MAX_SHELL_SNAPSHOT_FILE_BYTES as usize) + 1],
        )
        .unwrap();

        let cp = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::Shell {
                    command: "rm -f keep.rs".to_string(),
                    working_dir: env.workspace.clone(),
                    workspace_roots: vec![env.workspace.clone()],
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();

        let entries = env.store.db().get_checkpoint_entries(&cp.id).unwrap();
        let names: Vec<String> = entries
            .iter()
            .map(|e| {
                Path::new(&e.path)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(names.contains(&"keep.rs".to_string()));
        assert!(names.contains(&".gitignore".to_string()));
        assert!(!names.contains(&"ignored.log".to_string()));
        assert!(!names.contains(&"out.bin".to_string()));
        assert!(!names.contains(&"huge.bin".to_string()));

        let warnings = env.warnings.lock().unwrap().clone();
        assert!(
            warnings.iter().any(|w| w.contains("huge.bin")),
            "expected oversize warning, got {warnings:?}"
        );

        // Verify the file count cap helper.
        for i in 0..5 {
            fs::write(env.workspace.join(format!("extra_{i}.txt")), "x").unwrap();
        }
        let capped = env
            .store
            .snapshot_shell_roots(
                std::slice::from_ref(&env.workspace),
                MAX_SHELL_SNAPSHOT_FILE_BYTES,
                3,
            )
            .unwrap();
        assert_eq!(capped.len(), 3);
        let warnings_after = env.warnings.lock().unwrap().clone();
        assert!(warnings_after.iter().any(|w| w.contains("3-file cap")));
    }

    #[test]
    fn write_ledger_double_check_preserves_user_and_externally_modified_files_and_deletes_unmodified_seri_files(
    ) {
        let env = TestEnv::new();
        let seri_clean = env.workspace.join("seri_clean.txt");
        let seri_then_edited = env.workspace.join("seri_edited.txt");
        let toctou_file = env.workspace.join("toctou.txt");
        let user_created = env.workspace.join("user_only.txt");

        // Checkpoint before creating seri_clean.txt.
        let cp1 = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File {
                    path: seri_clean.clone(),
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        fs::write(&seri_clean, b"created by seri").unwrap();
        env.store
            .record_seri_write(&env.session_id, &seri_clean, b"created by seri")
            .unwrap();

        // Checkpoint before creating seri_edited.txt, then user modifies it externally.
        env.store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File {
                    path: seri_then_edited.clone(),
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        fs::write(&seri_then_edited, b"seri original").unwrap();
        env.store
            .record_seri_write(&env.session_id, &seri_then_edited, b"seri original")
            .unwrap();
        fs::write(&seri_then_edited, b"user modified outside seri").unwrap();

        // Checkpoint before creating toctou.txt (will be externally edited between plan and unlink).
        env.store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File {
                    path: toctou_file.clone(),
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        fs::write(&toctou_file, b"seri toctou").unwrap();
        env.store
            .record_seri_write(&env.session_id, &toctou_file, b"seri toctou")
            .unwrap();

        // User-created file never written by Seri at all.
        fs::write(&user_created, b"handcrafted by user").unwrap();

        // Preview plan should mark seri_clean & toctou as Delete, seri_edited as Preserve.
        let plan = env.store.preview_restore(&env.session_id, &cp1.id).unwrap();
        let by_path: HashMap<&str, RestoreActionKind> = plan
            .entries
            .iter()
            .map(|e| (e.path.as_str(), e.action))
            .collect();
        let clean_norm = normalize_checkpoint_path(&seri_clean);
        let edited_norm = normalize_checkpoint_path(&seri_then_edited);
        let toctou_norm = normalize_checkpoint_path(&toctou_file);
        assert_eq!(
            by_path.get(clean_norm.as_str()),
            Some(&RestoreActionKind::Delete)
        );
        assert_eq!(
            by_path.get(edited_norm.as_str()),
            Some(&RestoreActionKind::Preserve)
        );
        assert_eq!(
            by_path.get(toctou_norm.as_str()),
            Some(&RestoreActionKind::Delete)
        );

        let eol_cache = EolCache::new();
        let outcome = env
            .store
            .restore_checkpoint_with_before_apply(
                &env.session_id,
                &env.project_id,
                &cp1.id,
                &eol_cache,
                |_| {
                    // Simulate external user edit right after planning and before unlink.
                    fs::write(&toctou_file, b"saved by user during restore").unwrap();
                },
            )
            .unwrap();

        assert_eq!(outcome.deleted, vec![clean_norm]);
        assert!(!seri_clean.exists(), "unmodified Seri file must be deleted");

        assert!(
            outcome.preserved.contains(&edited_norm),
            "externally edited file must be preserved"
        );
        assert!(
            outcome.preserved.contains(&toctou_norm),
            "file modified between plan and unlink must be preserved by second BLAKE3 check"
        );
        assert_eq!(
            fs::read(&seri_then_edited).unwrap(),
            b"user modified outside seri"
        );
        assert_eq!(
            fs::read(&toctou_file).unwrap(),
            b"saved by user during restore"
        );
        assert_eq!(fs::read(&user_created).unwrap(), b"handcrafted by user");
    }

    #[test]
    fn pre_undo_checkpoint_enables_lossless_undo_of_undo_and_invalidates_eol_cache() {
        let env = TestEnv::new();
        let file = env.workspace.join("app.rs");
        fs::write(&file, "fn main() { println!(\"v1\"); }\r\n").unwrap();

        let eol_cache = EolCache::new();
        eol_cache.set(&file, EolKind::CrLf, None);
        let epoch_before = eol_cache.epoch();

        let cp1 = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File { path: file.clone() },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        fs::write(&file, "fn main() { println!(\"v2\"); }\r\n").unwrap();
        env.store
            .record_seri_write(
                &env.session_id,
                &file,
                b"fn main() { println!(\"v2\"); }\r\n",
            )
            .unwrap();

        // Undo last mutation -> restores v1, creates pre-undo checkpoint holding v2, clears EolCache.
        let undo_outcome = env
            .store
            .undo_last(&env.session_id, &env.project_id, &eol_cache)
            .unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "fn main() { println!(\"v1\"); }\r\n"
        );
        assert_eq!(
            undo_outcome.restored,
            vec![normalize_checkpoint_path(&file)]
        );
        assert_eq!(eol_cache.get(&file), None);
        assert!(eol_cache.epoch() > epoch_before);

        let pre_undo_record = env
            .store
            .db()
            .get_checkpoint(&undo_outcome.pre_undo_checkpoint_id)
            .unwrap()
            .unwrap();
        assert_eq!(pre_undo_record.kind, CheckpointKind::PreUndo);

        // Undo-of-undo -> restoring the pre-undo checkpoint brings back v2 losslessly!
        let redo_outcome = env
            .store
            .restore_checkpoint(
                &env.session_id,
                &env.project_id,
                &undo_outcome.pre_undo_checkpoint_id,
                &eol_cache,
            )
            .unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "fn main() { println!(\"v2\"); }\r\n"
        );
        assert_eq!(
            redo_outcome.restored,
            vec![normalize_checkpoint_path(&file)]
        );

        // Restoring cp1 again still works cleanly.
        env.store
            .restore_checkpoint(&env.session_id, &env.project_id, &cp1.id, &eol_cache)
            .unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "fn main() { println!(\"v1\"); }\r\n"
        );
    }

    #[test]
    fn orphan_blob_gc_removes_unreferenced_blobs_after_pruning_without_touching_live_blobs() {
        let env = TestEnv::new();
        let file = env.workspace.join("data.txt");
        fs::write(&file, b"live session content").unwrap();

        let cp_live = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File { path: file.clone() },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        let live_hash = env.store.db().get_checkpoint_entries(&cp_live.id).unwrap()[0]
            .blake3_hash
            .clone()
            .unwrap();

        let old_session = env
            .store
            .db()
            .create_session(CreateSessionInput {
                project_id: env.project_id.clone(),
                title: Some("Old".to_string()),
            })
            .unwrap();
        fs::write(&file, b"old session content").unwrap();
        let cp_old = env
            .store
            .snapshot_before_mutation(
                &old_session.id,
                &env.project_id,
                &MutationTarget::File { path: file },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();
        let old_hash = env.store.db().get_checkpoint_entries(&cp_old.id).unwrap()[0]
            .blake3_hash
            .clone()
            .unwrap();

        let orphan_hash = env.store.store_blob(b"unreferenced orphan blob").unwrap();

        env.store.db().delete_session(&old_session.id).unwrap();

        let removed = env.store.gc_orphan_blobs().unwrap();
        assert_eq!(removed, 2);
        assert!(env.store.blob_path(&live_hash).unwrap().exists());
        assert!(!env.store.blob_path(&old_hash).unwrap().exists());
        assert!(!env.store.blob_path(&orphan_hash).unwrap().exists());

        let pruned = env.store.prune_old_checkpoints(&env.project_id, 0).unwrap();
        assert_eq!(pruned, 1);
        let removed_remaining = env.store.gc_orphan_blobs().unwrap();
        assert_eq!(removed_remaining, 1);
        assert!(!env.store.blob_path(&live_hash).unwrap().exists());
    }

    #[tokio::test]
    async fn tool_suite_automatically_snapshots_before_mutation_and_records_write_ledger() {
        let env = TestEnv::new();
        let store = Arc::new(env.store.clone());

        let policy = PermissionPolicy {
            mode: PermissionMode::Auto,
            ..PermissionPolicy::default()
        };
        let suite = ToolSuite::new(vec![env.workspace.clone()], policy, InterruptGate::new())
            .unwrap()
            .with_checkpoint_store(store.clone());

        let ctx = ToolCallContext {
            project_id: env.project_id.clone(),
            session_id: env.session_id.clone(),
            workspace_roots: vec![env.workspace.clone()],
            tool_call_id: "tc-1".to_string(),
        };
        let cancel = CancellationToken::new();

        // 1. write_file creates hello.txt -> checkpoint #1 (absent) + ledger records content hash.
        let write_out = suite
            .execute(
                "write_file",
                &json!({ "path": "hello.txt", "content": "hello world\n" }),
                ctx.clone(),
                cancel.clone(),
            )
            .await;
        assert!(matches!(
            write_out,
            seri_core::ToolExecutionOutcome::Ok { .. }
        ));

        // 2. edit modifies hello.txt -> checkpoint #2 (present: "hello world\n") + ledger records new hash.
        let edit_out = suite
            .execute(
                "edit",
                &json!({ "path": "hello.txt", "old_string": "world", "new_string": "seri" }),
                ctx,
                cancel,
            )
            .await;
        assert!(matches!(
            edit_out,
            seri_core::ToolExecutionOutcome::Ok { .. }
        ));

        let target_file = env.workspace.join("hello.txt");
        assert_eq!(fs::read_to_string(&target_file).unwrap(), "hello seri\n");

        let checkpoints = store.db().list_checkpoints(&env.session_id).unwrap();
        assert_eq!(checkpoints.len(), 2);
        assert_eq!(checkpoints[0].tool_name, "write_file");
        assert_eq!(checkpoints[1].tool_name, "edit");

        // Undo last (checkpoint #2) -> restores "hello world\n".
        store
            .undo_last(&env.session_id, &env.project_id, suite.eol_cache())
            .unwrap();
        assert_eq!(fs::read_to_string(&target_file).unwrap(), "hello world\n");

        // Restore checkpoint #1 -> deletes hello.txt because "hello world\n" is in write_ledger!
        let restore_c1 = store
            .restore_checkpoint(
                &env.session_id,
                &env.project_id,
                &checkpoints[0].id,
                suite.eol_cache(),
            )
            .unwrap();
        assert_eq!(
            restore_c1.deleted,
            vec![normalize_checkpoint_path(&target_file)]
        );
        assert!(!target_file.exists());
    }

    #[test]
    fn shell_snapshot_restores_deleted_and_modified_files_without_touching_untracked_user_files() {
        let env = TestEnv::new();
        let kept = env.workspace.join("kept.txt");
        let deleted_by_shell = env.workspace.join("nested").join("gone.txt");
        fs::create_dir_all(deleted_by_shell.parent().unwrap()).unwrap();
        fs::write(&kept, b"original kept").unwrap();
        fs::write(&deleted_by_shell, b"original gone").unwrap();

        let cp = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::Shell {
                    command: "rm -rf nested && echo changed > kept.txt".to_string(),
                    working_dir: env.workspace.clone(),
                    workspace_roots: vec![env.workspace.clone()],
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();

        // Simulate shell mutation deleting nested/gone.txt, modifying kept.txt, and adding a user file.
        fs::remove_dir_all(env.workspace.join("nested")).unwrap();
        fs::write(&kept, b"mutated by shell").unwrap();
        let untracked = env.workspace.join("untracked_output.txt");
        fs::write(&untracked, b"user or shell output").unwrap();

        let eol_cache = EolCache::new();
        let outcome = env
            .store
            .restore_checkpoint(&env.session_id, &env.project_id, &cp.id, &eol_cache)
            .unwrap();

        assert_eq!(outcome.restored.len(), 2);
        assert!(outcome.deleted.is_empty());
        assert_eq!(fs::read(&kept).unwrap(), b"original kept");
        assert_eq!(fs::read(&deleted_by_shell).unwrap(), b"original gone");
        assert_eq!(fs::read(&untracked).unwrap(), b"user or shell output");
    }
}
