//! Lightweight Copy-on-Write `WorkspaceOverlay` and warm `VerifySlot` for Adaptive Arena Isolation.
//!
//! Allows multiple models to read, edit, and write files concurrently with <5 ms startup and
//! zero mutation on the user's active workspace until explicit Apply (guarded by `CheckpointStore`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use seri_storage::fs::atomic_write;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use crate::checkpoint::CheckpointStore;
use crate::diff::{compute_file_diff, FileDiff, DEFAULT_DIFF_CONTEXT_LINES};
use crate::eol::EolCache;
use crate::error::ToolError;
use crate::safety::{
    analyze_shell_command, catastrophic_deny_reason, is_reparse_link, normalize_lexical,
    screen_containment,
};
use crate::tools::{run_shell, ShellOptions};

const RACY_MTIME_WINDOW: Duration = Duration::from_secs(2);

const OVERLAY_SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "dist",
    "build",
    ".next",
    ".seri-verify-tmp",
    ".seri-verify-target",
    "node_modules",
    ".venv",
    "venv",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BaseFileStat {
    Missing,
    Present { len: u64, mtime_ns: i128 },
}

#[derive(Debug, Clone)]
struct CachedFileDiff {
    revision: u64,
    base_stat: BaseFileStat,
    display_root: Option<PathBuf>,
    diff: FileDiff,
}

#[derive(Debug, Default)]
struct OverlayInner {
    next_rev: u64,
    /// Lookup key (case-folded on Windows) -> (display-cased normalized path, bytes, revision).
    written: BTreeMap<PathBuf, (PathBuf, Vec<u8>, u64)>,
    /// Lookup key (case-folded on Windows) -> (display-cased normalized path, revision).
    deleted: BTreeMap<PathBuf, (PathBuf, u64)>,
    /// Per-file cached diffs keyed by lookup key, invalidated on mutation and validated against
    /// current base file `(len, mtime_ns)` on disk plus `display_root`.
    diff_cache: BTreeMap<PathBuf, CachedFileDiff>,
}

const OVERLAY_SNAPSHOT_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct PersistedOverlaySnapshot {
    version: u32,
    written: Vec<(String, String)>,
    deleted: Vec<String>,
}

/// Thread-safe Copy-on-Write file overlay layered in front of real workspace roots.
#[derive(Debug, Default)]
pub struct WorkspaceOverlay {
    inner: RwLock<OverlayInner>,
    #[cfg(test)]
    diff_cache_hits: AtomicU64,
    #[cfg(test)]
    diff_cache_misses: AtomicU64,
}

fn system_time_to_unix_nanos(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i128::try_from(d.as_nanos()).unwrap_or(i128::MAX),
        Err(err) => -i128::try_from(err.duration().as_nanos()).unwrap_or(i128::MAX),
    }
}

fn is_racy_safe(now: SystemTime, mtime: SystemTime) -> bool {
    now.duration_since(mtime)
        .is_ok_and(|age| age >= RACY_MTIME_WINDOW)
}

fn read_base_file_stat(path: &Path) -> Option<BaseFileStat> {
    match fs::metadata(path) {
        Ok(meta) => {
            let mtime = meta.modified().ok()?;
            Some(BaseFileStat::Present {
                len: meta.len(),
                mtime_ns: system_time_to_unix_nanos(mtime),
            })
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Some(BaseFileStat::Missing),
        Err(_) => None,
    }
}

fn is_safe_relative_path(rel: &Path) -> bool {
    !rel.as_os_str().is_empty()
        && rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn normalize_name_key(name: &std::ffi::OsStr) -> String {
    #[cfg(windows)]
    {
        name.to_string_lossy().to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        name.to_string_lossy().into_owned()
    }
}

impl WorkspaceOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    fn normalize_display_path(path: &Path) -> PathBuf {
        let normalized = normalize_lexical(path);
        #[cfg(windows)]
        {
            PathBuf::from(normalized.to_string_lossy().replace('/', "\\"))
        }
        #[cfg(not(windows))]
        {
            normalized
        }
    }

    fn normalize_key(path: &Path) -> PathBuf {
        let display = Self::normalize_display_path(path);
        #[cfg(windows)]
        {
            // Case-fold lookup keys on Windows while display casing is preserved separately.
            PathBuf::from(display.to_string_lossy().to_ascii_lowercase())
        }
        #[cfg(not(windows))]
        {
            display
        }
    }

    pub fn write_bytes(&self, path: &Path, bytes: Vec<u8>) {
        let display = Self::normalize_display_path(path);
        let key = Self::normalize_key(path);
        if let Ok(mut guard) = self.inner.write() {
            guard.next_rev = guard.next_rev.wrapping_add(1);
            let rev = guard.next_rev;
            let previous_display = guard
                .deleted
                .remove(&key)
                .map(|(p, _)| p)
                .or_else(|| guard.written.get(&key).map(|(p, _, _)| p.clone()));
            let preserved = previous_display.unwrap_or(display);
            guard.diff_cache.remove(&key);
            guard.written.insert(key, (preserved, bytes, rev));
        }
    }

    pub fn delete_path(&self, path: &Path) {
        let display = Self::normalize_display_path(path);
        let key = Self::normalize_key(path);
        if let Ok(mut guard) = self.inner.write() {
            guard.next_rev = guard.next_rev.wrapping_add(1);
            let rev = guard.next_rev;
            let previous_display = guard
                .written
                .remove(&key)
                .map(|(p, _, _)| p)
                .or_else(|| guard.deleted.get(&key).map(|(p, _)| p.clone()));
            let preserved = previous_display.unwrap_or(display);
            guard.diff_cache.remove(&key);
            guard.deleted.insert(key, (preserved, rev));
        }
    }

    pub fn read_bytes(&self, path: &Path) -> Option<Vec<u8>> {
        let key = Self::normalize_key(path);
        let guard = self.inner.read().ok()?;
        guard.written.get(&key).map(|(_, bytes, _)| bytes.clone())
    }

    pub fn is_deleted(&self, path: &Path) -> bool {
        let key = Self::normalize_key(path);
        self.inner
            .read()
            .map(|g| g.deleted.contains_key(&key))
            .unwrap_or(false)
    }

    pub fn read_text(&self, path: &Path) -> Option<String> {
        self.read_bytes(path)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    pub fn is_empty(&self) -> bool {
        self.inner
            .read()
            .map(|g| g.written.is_empty() && g.deleted.is_empty())
            .unwrap_or(true)
    }

    pub fn touched_paths(&self) -> Vec<PathBuf> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let mut all: BTreeSet<PathBuf> =
            guard.written.values().map(|(p, _, _)| p.clone()).collect();
        all.extend(guard.deleted.values().map(|(p, _)| p.clone()));
        all.into_iter().collect()
    }

    pub fn entries_snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        self.inner
            .read()
            .map(|g| {
                g.written
                    .values()
                    .map(|(path, bytes, _)| (path.clone(), bytes.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn deleted_snapshot(&self) -> BTreeSet<PathBuf> {
        self.inner
            .read()
            .map(|g| g.deleted.values().map(|(p, _)| p.clone()).collect())
            .unwrap_or_default()
    }

    pub fn save_snapshot(&self, path: &Path) -> Result<(), ToolError> {
        let (written, deleted) = {
            let guard = self
                .inner
                .read()
                .map_err(|_| ToolError::Execution("WorkspaceOverlay lock poisoned".to_string()))?;
            let written: Vec<(String, String)> = guard
                .written
                .values()
                .map(|(p, bytes, _)| {
                    (
                        p.to_string_lossy().into_owned(),
                        base64::engine::general_purpose::STANDARD.encode(bytes),
                    )
                })
                .collect();
            let deleted: Vec<String> = guard
                .deleted
                .values()
                .map(|(p, _)| p.to_string_lossy().into_owned())
                .collect();
            (written, deleted)
        };
        let snapshot = PersistedOverlaySnapshot {
            version: OVERLAY_SNAPSHOT_VERSION,
            written,
            deleted,
        };
        let bytes = serde_json::to_vec(&snapshot).map_err(|err| {
            ToolError::Execution(format!("failed serializing overlay snapshot: {err}"))
        })?;
        atomic_write(path, &bytes)
            .map_err(|err| ToolError::Execution(format!("failed writing overlay snapshot: {err}")))
    }

    pub fn load_snapshot(path: &Path) -> Result<Self, ToolError> {
        let bytes = fs::read(path).map_err(|err| {
            ToolError::Execution(format!("failed reading overlay snapshot: {err}"))
        })?;
        let snapshot: PersistedOverlaySnapshot = serde_json::from_slice(&bytes)
            .map_err(|err| ToolError::Execution(format!("invalid overlay snapshot JSON: {err}")))?;
        if snapshot.version != OVERLAY_SNAPSHOT_VERSION {
            return Err(ToolError::Execution(format!(
                "unsupported overlay snapshot version: {}",
                snapshot.version
            )));
        }
        let overlay = Self::new();
        for (raw_path, encoded) in snapshot.written {
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(encoded.as_bytes())
                .map_err(|err| {
                    ToolError::Execution(format!("invalid base64 in overlay snapshot: {err}"))
                })?;
            overlay.write_bytes(Path::new(&raw_path), decoded);
        }
        for raw_path in snapshot.deleted {
            overlay.delete_path(Path::new(&raw_path));
        }
        Ok(overlay)
    }

    pub fn compute_diffs(&self, display_root: Option<&Path>) -> Vec<FileDiff> {
        struct PendingDiff {
            slot_idx: usize,
            key: PathBuf,
            abs_path: PathBuf,
            new_bytes: Option<Vec<u8>>,
            revision: u64,
        }

        let display_root_key = display_root.map(Self::normalize_display_path);
        let (mut slots, misses) = {
            let Ok(guard) = self.inner.read() else {
                return Vec::new();
            };
            let total = guard.written.len() + guard.deleted.len();
            let mut slots: Vec<Option<FileDiff>> = Vec::with_capacity(total);
            let mut misses: Vec<PendingDiff> = Vec::new();

            for (key, (abs_path, new_bytes, rev)) in &guard.written {
                let current_stat = read_base_file_stat(abs_path);
                if let (Some(stat), Some(cached)) = (current_stat, guard.diff_cache.get(key)) {
                    if cached.revision == *rev
                        && cached.base_stat == stat
                        && cached.display_root == display_root_key
                    {
                        #[cfg(test)]
                        self.diff_cache_hits.fetch_add(1, Ordering::Relaxed);
                        slots.push(Some(cached.diff.clone()));
                        continue;
                    }
                }
                #[cfg(test)]
                self.diff_cache_misses.fetch_add(1, Ordering::Relaxed);
                let slot_idx = slots.len();
                slots.push(None);
                misses.push(PendingDiff {
                    slot_idx,
                    key: key.clone(),
                    abs_path: abs_path.clone(),
                    new_bytes: Some(new_bytes.clone()),
                    revision: *rev,
                });
            }

            for (key, (abs_path, rev)) in &guard.deleted {
                let current_stat = read_base_file_stat(abs_path);
                if let (Some(stat), Some(cached)) = (current_stat, guard.diff_cache.get(key)) {
                    if cached.revision == *rev
                        && cached.base_stat == stat
                        && cached.display_root == display_root_key
                    {
                        #[cfg(test)]
                        self.diff_cache_hits.fetch_add(1, Ordering::Relaxed);
                        slots.push(Some(cached.diff.clone()));
                        continue;
                    }
                }
                #[cfg(test)]
                self.diff_cache_misses.fetch_add(1, Ordering::Relaxed);
                let slot_idx = slots.len();
                slots.push(None);
                misses.push(PendingDiff {
                    slot_idx,
                    key: key.clone(),
                    abs_path: abs_path.clone(),
                    new_bytes: None,
                    revision: *rev,
                });
            }

            (slots, misses)
        };

        if misses.is_empty() {
            return slots.into_iter().flatten().collect();
        }

        let mut newly_cached: Vec<(PathBuf, CachedFileDiff)> = Vec::with_capacity(misses.len());
        for pending in misses {
            let stat_before = read_base_file_stat(&pending.abs_path);
            let (old_text, cacheable_stat) = match fs::read(&pending.abs_path) {
                Ok(old_bytes) => {
                    let stat = match stat_before {
                        Some(BaseFileStat::Present { len, mtime_ns })
                            if len == old_bytes.len() as u64 =>
                        {
                            Some(BaseFileStat::Present { len, mtime_ns })
                        }
                        _ => None,
                    };
                    (
                        String::from_utf8_lossy(&old_bytes).replace("\r\n", "\n"),
                        stat,
                    )
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    (String::new(), Some(BaseFileStat::Missing))
                }
                Err(_) => (String::new(), None),
            };
            let new_text = match &pending.new_bytes {
                Some(bytes) => String::from_utf8_lossy(bytes).replace("\r\n", "\n"),
                None => String::new(),
            };
            let display = format_display_path(&pending.abs_path, display_root);
            let diff =
                compute_file_diff(&display, &old_text, &new_text, DEFAULT_DIFF_CONTEXT_LINES);
            if let Some(base_stat) = cacheable_stat {
                newly_cached.push((
                    pending.key,
                    CachedFileDiff {
                        revision: pending.revision,
                        base_stat,
                        display_root: display_root_key.clone(),
                        diff: diff.clone(),
                    },
                ));
            }
            slots[pending.slot_idx] = Some(diff);
        }

        if !newly_cached.is_empty() {
            if let Ok(mut guard) = self.inner.write() {
                for (key, cached) in newly_cached {
                    let still_current = guard
                        .written
                        .get(&key)
                        .is_some_and(|(_, _, rev)| *rev == cached.revision)
                        || guard
                            .deleted
                            .get(&key)
                            .is_some_and(|(_, rev)| *rev == cached.revision);
                    if still_current {
                        guard.diff_cache.insert(key, cached);
                    }
                }
            }
        }

        slots.into_iter().flatten().collect()
    }

    #[cfg(test)]
    fn diff_cache_stats(&self) -> (u64, u64) {
        (
            self.diff_cache_hits.load(Ordering::Relaxed),
            self.diff_cache_misses.load(Ordering::Relaxed),
        )
    }

    /// Atomically applies all overlay modifications to the real workspace on disk.
    /// When `checkpoints` is supplied, commits ONE pre-mutation BLAKE3 checkpoint snapshot for all
    /// written + deleted paths *before* mutating disk, performs all disk writes/deletes, and
    /// records ONE batched Write Ledger transaction immediately after so `/undo` can cleanly
    /// revert every applied file.
    pub fn apply_to_disk(
        &self,
        checkpoints: Option<(&CheckpointStore, &str, &str)>,
    ) -> Result<Vec<PathBuf>, ToolError> {
        let (written, deleted): (Vec<(PathBuf, Vec<u8>)>, Vec<PathBuf>) = {
            let guard = self
                .inner
                .read()
                .map_err(|_| ToolError::Execution("workspace overlay lock poisoned".to_string()))?;
            (
                guard
                    .written
                    .values()
                    .map(|(p, b, _)| (p.clone(), b.clone()))
                    .collect(),
                guard.deleted.values().map(|(p, _)| p.clone()).collect(),
            )
        };

        let existing_deleted: Vec<PathBuf> =
            deleted.into_iter().filter(|path| path.exists()).collect();
        if written.is_empty() && existing_deleted.is_empty() {
            return Ok(Vec::new());
        }

        // Commit ONE pre-mutation checkpoint snapshot for all written + deleted paths BEFORE
        // writing or deleting any file on disk.
        if let Some((store, project_id, session_id)) = checkpoints {
            let mut snapshot_paths = Vec::with_capacity(written.len() + existing_deleted.len());
            snapshot_paths.extend(written.iter().map(|(path, _)| path.clone()));
            snapshot_paths.extend(existing_deleted.iter().cloned());
            store.snapshot_files_batch(session_id, project_id, "arena_apply", &snapshot_paths)?;
        }

        let mut applied = Vec::with_capacity(written.len() + existing_deleted.len());
        let mut ledger_writes: Vec<(&Path, &[u8])> = Vec::with_capacity(written.len());

        for (path, bytes) in &written {
            if let Err(err) = atomic_write(path, bytes) {
                if let Some((store, _project_id, session_id)) = checkpoints {
                    if !ledger_writes.is_empty() {
                        let _ = store.record_seri_writes_batch(session_id, &ledger_writes);
                    }
                }
                return Err(ToolError::Execution(err.to_string()));
            }
            ledger_writes.push((path.as_path(), bytes.as_slice()));
            applied.push(path.clone());
        }

        for path in &existing_deleted {
            if path.exists() {
                if let Err(err) = fs::remove_file(path) {
                    if let Some((store, _project_id, session_id)) = checkpoints {
                        if !ledger_writes.is_empty() {
                            let _ = store.record_seri_writes_batch(session_id, &ledger_writes);
                        }
                    }
                    return Err(ToolError::Execution(err.to_string()));
                }
                applied.push(path.clone());
            }
        }

        if let Some((store, _project_id, session_id)) = checkpoints {
            if !ledger_writes.is_empty() {
                store.record_seri_writes_batch(session_id, &ledger_writes)?;
            }
        }

        Ok(applied)
    }
}

fn strip_root_prefix(abs_path: &Path, root: &Path) -> Option<PathBuf> {
    if let Ok(rel) = abs_path.strip_prefix(root) {
        return Some(rel.to_path_buf());
    }
    #[cfg(windows)]
    {
        let abs_norm = WorkspaceOverlay::normalize_display_path(abs_path);
        let root_norm = WorkspaceOverlay::normalize_display_path(root);
        let abs_str = abs_norm.to_string_lossy();
        let root_str = root_norm.to_string_lossy();
        let root_trimmed = root_str.trim_end_matches('\\');
        let abs_lower = abs_str.to_ascii_lowercase();
        let root_lower = root_trimmed.to_ascii_lowercase();
        if abs_lower.starts_with(&root_lower) {
            let rest = &abs_str[root_trimmed.len()..];
            if let Some(stripped) = rest.strip_prefix('\\') {
                return Some(PathBuf::from(stripped));
            }
            if rest.is_empty() {
                return Some(PathBuf::new());
            }
        }
    }
    None
}

fn format_display_path(abs_path: &Path, display_root: Option<&Path>) -> String {
    if let Some(root) = display_root {
        if let Some(rel) = strip_root_prefix(abs_path, root) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    abs_path.to_string_lossy().replace('\\', "/")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct VerifySlotOutcome {
    pub command: String,
    pub exit_code: i32,
    pub passed: bool,
    #[specta(type = specta_typescript::Number)]
    pub duration_ms: u64,
    pub output_preview: String,
}

/// Reusable serialized verification slot that materializes an overlay into a persistent isolated
/// shadow directory (`slot_root/workspace`) with a slot-local warm `CARGO_TARGET_DIR`
/// (`slot_root/.seri-verify-target`), incrementally syncing by `(len, mtime_ns)` and purging any
/// untracked/stale files between contenders without mutating or hardlinking the real workspace.
#[derive(Debug)]
pub struct VerifySlot {
    lock: Arc<AsyncMutex<()>>,
    slot_root: PathBuf,
    last_overlay_rel_paths: Arc<StdMutex<BTreeSet<PathBuf>>>,
}

impl VerifySlot {
    pub fn new(slot_root: PathBuf) -> Self {
        Self {
            lock: Arc::new(AsyncMutex::new(())),
            slot_root,
            last_overlay_rel_paths: Arc::new(StdMutex::new(BTreeSet::new())),
        }
    }

    /// Returns the isolated slot-local Cargo target directory used by this slot.
    pub fn isolated_target_dir(&self) -> PathBuf {
        self.slot_root.join(".seri-verify-target")
    }

    /// Returns the persistent workspace shadow directory reused across verification runs.
    pub fn workspace_dir(&self) -> PathBuf {
        self.slot_root.join("workspace")
    }

    /// Maps an absolute workspace file path into its corresponding materialized path inside
    /// `slot_dir`, returning `None` if `abs_path` is outside `workspace_root` or unsafe.
    pub fn map_overlay_path(
        abs_path: &Path,
        workspace_root: &Path,
        slot_dir: &Path,
    ) -> Option<PathBuf> {
        let rel = strip_root_prefix(abs_path, workspace_root)?;
        if !is_safe_relative_path(&rel) {
            return None;
        }
        Some(slot_dir.join(rel))
    }

    /// Materializes `overlay` on top of `workspace_root` inside `self.workspace_dir()` without
    /// mutating the real workspace on disk, returning the materialized slot directory.
    pub async fn materialize_overlay(
        &self,
        workspace_root: &Path,
        overlay: &WorkspaceOverlay,
    ) -> Result<PathBuf, ToolError> {
        let _guard = self.lock.lock().await;
        self.materialize_overlay_locked(workspace_root, overlay)
            .await
    }

    async fn materialize_overlay_locked(
        &self,
        workspace_root: &Path,
        overlay: &WorkspaceOverlay,
    ) -> Result<PathBuf, ToolError> {
        let slot_dir = self.workspace_dir();
        let isolated_target_dir = self.isolated_target_dir();
        let workspace_root_owned = workspace_root.to_path_buf();
        let entries_snapshot = overlay.entries_snapshot();
        let deleted_snapshot = overlay.deleted_snapshot();
        let last_overlay_rel_paths = Arc::clone(&self.last_overlay_rel_paths);
        let slot_dir_prep = slot_dir.clone();
        let target_dir_prep = isolated_target_dir;

        tokio::task::spawn_blocking(move || -> Result<(), ToolError> {
            fs::create_dir_all(&slot_dir_prep)
                .map_err(|err| ToolError::Execution(err.to_string()))?;
            fs::create_dir_all(&target_dir_prep)
                .map_err(|err| ToolError::Execution(err.to_string()))?;

            let prev_overlay_rels = last_overlay_rel_paths
                .lock()
                .map(|mut guard| std::mem::take(&mut *guard))
                .unwrap_or_default();

            sync_workspace_into_slot_internal(
                &workspace_root_owned,
                &slot_dir_prep,
                Some(&prev_overlay_rels),
                None,
            )?;

            let mut next_overlay_rels = BTreeSet::new();

            for (abs_path, bytes) in entries_snapshot {
                if let Some(rel) = strip_root_prefix(&abs_path, &workspace_root_owned) {
                    if !is_safe_relative_path(&rel) {
                        continue;
                    }
                    let target = slot_dir_prep.join(&rel);
                    if target.exists() && is_symlink_or_reparse(&target) {
                        let _ = remove_entry_no_follow(&target);
                    }
                    atomic_write(&target, &bytes)
                        .map_err(|err| ToolError::Execution(err.to_string()))?;
                    next_overlay_rels.insert(WorkspaceOverlay::normalize_key(&rel));
                }
            }
            for abs_path in deleted_snapshot {
                if let Some(rel) = strip_root_prefix(&abs_path, &workspace_root_owned) {
                    if !is_safe_relative_path(&rel) {
                        continue;
                    }
                    let target = slot_dir_prep.join(&rel);
                    if fs::symlink_metadata(&target).is_ok() {
                        let _ = remove_entry_no_follow(&target);
                    }
                    next_overlay_rels.insert(WorkspaceOverlay::normalize_key(&rel));
                }
            }

            if let Ok(mut guard) = last_overlay_rel_paths.lock() {
                *guard = next_overlay_rels;
            }
            Ok(())
        })
        .await
        .map_err(|err| ToolError::Execution(format!("verify slot sync task failed: {err}")))??;

        Ok(slot_dir)
    }

    pub async fn verify_overlay(
        &self,
        workspace_root: &Path,
        overlay: &WorkspaceOverlay,
        command: &str,
        timeout_secs: u64,
        cancel: CancellationToken,
    ) -> Result<VerifySlotOutcome, ToolError> {
        let shell_args = serde_json::json!({ "command": command });
        if let Err(hit) = screen_containment("shell", &shell_args) {
            return Err(ToolError::Containment(hit.deny_reason("shell")));
        }
        let analysis = analyze_shell_command(command, &[workspace_root.to_path_buf()]);
        if let Some(hit) = &analysis.catastrophic_hit {
            return Err(ToolError::PermissionDenied(catastrophic_deny_reason(
                "shell", hit,
            )));
        }

        let _guard = self.lock.lock().await;
        let started = Instant::now();

        let slot_dir = self
            .materialize_overlay_locked(workspace_root, overlay)
            .await?;
        let isolated_target_dir = self.isolated_target_dir();

        // Always isolate CARGO_TARGET_DIR inside the slot root so warm Rust incremental builds
        // never touch or poison the real workspace's target/ directory.
        let env_overrides = vec![(
            "CARGO_TARGET_DIR".to_string(),
            isolated_target_dir.to_string_lossy().into_owned(),
        )];
        let shell_cmd = format_cmd_with_env(command, &env_overrides);
        let opts = ShellOptions {
            command: shell_cmd,
            working_dir: slot_dir,
            timeout_secs: Some(timeout_secs.clamp(5, 300)),
        };
        let eol_cache = EolCache::new();
        let out = run_shell(opts, &eol_cache, cancel).await?;
        let exit_code = out.exit_code;
        let combined = if out.stderr.trim().is_empty() {
            out.stdout
        } else if out.stdout.trim().is_empty() {
            out.stderr
        } else {
            format!("{}\n{}", out.stdout, out.stderr)
        };
        let preview: String = combined.chars().take(1_800).collect();

        Ok(VerifySlotOutcome {
            command: command.to_string(),
            exit_code,
            passed: exit_code == 0,
            duration_ms: started.elapsed().as_millis() as u64,
            output_preview: preview,
        })
    }
}

fn format_cmd_with_env(command: &str, envs: &[(String, String)]) -> String {
    #[cfg(windows)]
    {
        let prefix: Vec<String> = envs
            .iter()
            .map(|(k, v)| format!("$env:{k}='{}'", v.replace('\'', "''")))
            .collect();
        format!("{}; {command}", prefix.join("; "))
    }
    #[cfg(not(windows))]
    {
        let prefix: Vec<String> = envs
            .iter()
            .map(|(k, v)| format!("export {k}='{}'", v.replace('\'', "'\\''")))
            .collect();
        format!("{}; {command}", prefix.join("; "))
    }
}

fn is_symlink_or_reparse(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(meta) => is_reparse_link(path, &meta),
        Err(_) => true,
    }
}

/// Removes a file, directory, symlink, or Windows NTFS junction without ever traversing into
/// symlink or reparse targets.
fn remove_entry_no_follow(path: &Path) -> Result<(), ToolError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(ToolError::Execution(err.to_string())),
    };

    if meta.file_type().is_symlink() || is_reparse_link(path, &meta) {
        #[cfg(windows)]
        {
            if meta.is_dir() {
                fs::remove_dir(path).map_err(|err| ToolError::Execution(err.to_string()))?;
            } else {
                fs::remove_file(path).map_err(|err| ToolError::Execution(err.to_string()))?;
            }
        }
        #[cfg(not(windows))]
        {
            fs::remove_file(path).map_err(|err| ToolError::Execution(err.to_string()))?;
        }
        return Ok(());
    }

    if meta.is_dir() {
        let entries = fs::read_dir(path).map_err(|err| ToolError::Execution(err.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|err| ToolError::Execution(err.to_string()))?;
            remove_entry_no_follow(&entry.path())?;
        }
        fs::remove_dir(path).map_err(|err| ToolError::Execution(err.to_string()))?;
    } else {
        fs::remove_file(path).map_err(|err| ToolError::Execution(err.to_string()))?;
    }
    Ok(())
}

/// Lightweight `(len, mtime_ns)` baseline recorded when populating a shadow directory so
/// `capture_directory_changes_into_overlay_with_baseline` can skip unchanged files in O(1)
/// `metadata()` without reading file bytes.
#[derive(Debug, Clone, Default)]
pub struct ShadowBaselineManifest {
    /// Normalized relative path key (case-folded on Windows) -> `(display_rel_path, len, mtime_ns)`.
    entries: BTreeMap<PathBuf, (PathBuf, u64, i128)>,
}

impl ShadowBaselineManifest {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, rel_path: &Path) -> Option<(u64, i128)> {
        let key = WorkspaceOverlay::normalize_key(rel_path);
        self.entries
            .get(&key)
            .map(|(_, len, mtime_ns)| (*len, *mtime_ns))
    }

    fn record_file(&mut self, rel_path: &Path, len: u64, mtime_ns: i128) {
        let display_rel = WorkspaceOverlay::normalize_display_path(rel_path);
        let key = WorkspaceOverlay::normalize_key(rel_path);
        self.entries.insert(key, (display_rel, len, mtime_ns));
    }

    /// Scans `root` (skipping heavy/ignored dirs and symlinks/NTFS junctions) and records
    /// `(len, mtime_ns)` for every regular file.
    pub fn capture_from_dir(root: &Path) -> Result<Self, ToolError> {
        fn walk(
            root: &Path,
            cur: &Path,
            manifest: &mut ShadowBaselineManifest,
        ) -> Result<(), ToolError> {
            let entries = fs::read_dir(cur).map_err(|err| ToolError::Execution(err.to_string()))?;
            for entry in entries {
                let entry = entry.map_err(|err| ToolError::Execution(err.to_string()))?;
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                let ft = entry
                    .file_type()
                    .map_err(|err| ToolError::Execution(err.to_string()))?;
                let path = entry.path();
                if ft.is_symlink() || is_symlink_or_reparse(&path) {
                    continue;
                }
                if ft.is_dir() {
                    if OVERLAY_SKIP_DIRS.iter().any(|d| *d == name_str) {
                        continue;
                    }
                    walk(root, &path, manifest)?;
                } else if ft.is_file() {
                    let Ok(rel) = path.strip_prefix(root) else {
                        continue;
                    };
                    if let Ok(meta) = fs::symlink_metadata(&path) {
                        if let Ok(mtime) = meta.modified() {
                            manifest.record_file(rel, meta.len(), system_time_to_unix_nanos(mtime));
                        }
                    }
                }
            }
            Ok(())
        }

        let mut manifest = Self::new();
        walk(root, root, &mut manifest)?;
        Ok(manifest)
    }
}

fn copy_file_preserving_mtime(
    src_path: &Path,
    dst_path: &Path,
    src_mtime: Option<SystemTime>,
) -> Result<(), ToolError> {
    if let Ok(dst_meta) = fs::symlink_metadata(dst_path) {
        if dst_meta.is_dir()
            || dst_meta.file_type().is_symlink()
            || is_reparse_link(dst_path, &dst_meta)
        {
            remove_entry_no_follow(dst_path)?;
        }
    }
    fs::copy(src_path, dst_path).map_err(|err| ToolError::Execution(err.to_string()))?;
    if let Some(mtime) = src_mtime {
        if let Ok(file) = fs::OpenOptions::new().write(true).open(dst_path) {
            let _ = file.set_modified(mtime);
        }
    }
    Ok(())
}

fn sync_workspace_into_slot_internal(
    src_root: &Path,
    dst_root: &Path,
    force_resync_rel_keys: Option<&BTreeSet<PathBuf>>,
    mut manifest_out: Option<&mut ShadowBaselineManifest>,
) -> Result<(), ToolError> {
    fs::create_dir_all(dst_root).map_err(|err| ToolError::Execution(err.to_string()))?;
    let now = SystemTime::now();

    fn sync_dir(
        src_root: &Path,
        src: &Path,
        dst: &Path,
        now: SystemTime,
        force_resync_rel_keys: Option<&BTreeSet<PathBuf>>,
        manifest_out: &mut Option<&mut ShadowBaselineManifest>,
    ) -> Result<(), ToolError> {
        let mut expected_names: BTreeSet<String> = BTreeSet::new();
        let src_entries = fs::read_dir(src).map_err(|err| ToolError::Execution(err.to_string()))?;
        let mut src_items = Vec::new();

        for entry in src_entries {
            let entry = entry.map_err(|err| ToolError::Execution(err.to_string()))?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let src_path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|err| ToolError::Execution(err.to_string()))?;
            if file_type.is_symlink() || is_symlink_or_reparse(&src_path) {
                continue;
            }
            if file_type.is_dir() && OVERLAY_SKIP_DIRS.iter().any(|d| *d == name_str) {
                continue;
            }
            if file_type.is_dir() || file_type.is_file() {
                expected_names.insert(normalize_name_key(&name));
                src_items.push((name, src_path, file_type));
            }
        }

        // Purge any untracked/stale entries or symlinks/reparse points already present in `dst`
        // so prior contenders or verify commands can never leak files into the next run.
        if let Ok(dst_entries) = fs::read_dir(dst) {
            for entry in dst_entries {
                let entry = entry.map_err(|err| ToolError::Execution(err.to_string()))?;
                let dst_name = entry.file_name();
                let dst_path = entry.path();
                let is_link = entry.file_type().map(|ft| ft.is_symlink()).unwrap_or(true)
                    || is_symlink_or_reparse(&dst_path);
                if is_link || !expected_names.contains(&normalize_name_key(&dst_name)) {
                    remove_entry_no_follow(&dst_path)?;
                }
            }
        }

        for (name, src_path, file_type) in src_items {
            let dst_path = dst.join(&name);
            if file_type.is_dir() {
                if let Ok(dst_meta) = fs::symlink_metadata(&dst_path) {
                    if !dst_meta.is_dir()
                        || dst_meta.file_type().is_symlink()
                        || is_reparse_link(&dst_path, &dst_meta)
                    {
                        remove_entry_no_follow(&dst_path)?;
                    }
                }
                fs::create_dir_all(&dst_path)
                    .map_err(|err| ToolError::Execution(err.to_string()))?;
                sync_dir(
                    src_root,
                    &src_path,
                    &dst_path,
                    now,
                    force_resync_rel_keys,
                    manifest_out,
                )?;
            } else if file_type.is_file() {
                let rel = src_path
                    .strip_prefix(src_root)
                    .map_err(|err| ToolError::Execution(err.to_string()))?;
                let rel_key = WorkspaceOverlay::normalize_key(rel);
                let src_meta = fs::symlink_metadata(&src_path)
                    .map_err(|err| ToolError::Execution(err.to_string()))?;
                let src_len = src_meta.len();
                let src_mtime = src_meta.modified().ok();
                let src_mtime_ns = src_mtime.map(system_time_to_unix_nanos);

                let force_copy = force_resync_rel_keys.is_some_and(|set| set.contains(&rel_key));

                let mut up_to_date = false;
                if !force_copy {
                    if let (Some(s_mtime), Some(s_mtime_ns)) = (src_mtime, src_mtime_ns) {
                        if is_racy_safe(now, s_mtime) {
                            if let Ok(dst_meta) = fs::symlink_metadata(&dst_path) {
                                if dst_meta.is_file()
                                    && !dst_meta.file_type().is_symlink()
                                    && !is_reparse_link(&dst_path, &dst_meta)
                                    && dst_meta.len() == src_len
                                    && dst_meta.modified().ok().map(system_time_to_unix_nanos)
                                        == Some(s_mtime_ns)
                                {
                                    up_to_date = true;
                                }
                            }
                        }
                    }
                }

                if !up_to_date {
                    copy_file_preserving_mtime(&src_path, &dst_path, src_mtime)?;
                }

                if let Some(manifest) = manifest_out.as_deref_mut() {
                    if let Ok(dst_meta) = fs::symlink_metadata(&dst_path) {
                        if let Ok(dst_mtime) = dst_meta.modified() {
                            manifest.record_file(
                                rel,
                                dst_meta.len(),
                                system_time_to_unix_nanos(dst_mtime),
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }

    sync_dir(
        src_root,
        src_root,
        dst_root,
        now,
        force_resync_rel_keys,
        &mut manifest_out,
    )
}

/// Incrementally copies non-skipped workspace files into `dst_root` by `(len, mtime_ns)` and
/// purges any stale/untracked files from `dst_root`. Never hardlinks real workspace files and
/// never creates writable junctions/symlinks to real workspace dependency directories.
pub fn sync_workspace_into_slot(src_root: &Path, dst_root: &Path) -> Result<(), ToolError> {
    sync_workspace_into_slot_internal(src_root, dst_root, None, None)
}

/// Incrementally syncs `src_root` into `dst_root` and returns a `ShadowBaselineManifest`
/// recording `(len, mtime_ns)` for every populated file so subsequent shadow capture can skip
/// unchanged files in O(1) `metadata()`.
pub fn sync_workspace_into_slot_with_manifest(
    src_root: &Path,
    dst_root: &Path,
) -> Result<ShadowBaselineManifest, ToolError> {
    let mut manifest = ShadowBaselineManifest::new();
    sync_workspace_into_slot_internal(src_root, dst_root, None, Some(&mut manifest))?;
    Ok(manifest)
}

#[derive(Debug, Default)]
#[allow(dead_code)]
struct CaptureStats {
    metadata_skips: usize,
    shadow_reads: usize,
    base_reads: usize,
}

/// Scans an isolated shadow directory against `base_root` and records every created, modified, or
/// deleted file into `overlay` (mapped back to `base_root` paths) without mutating `base_root`.
pub fn capture_directory_changes_into_overlay(
    base_root: &Path,
    shadow_root: &Path,
    overlay: &WorkspaceOverlay,
) -> Result<(), ToolError> {
    capture_directory_changes_into_overlay_with_baseline(base_root, shadow_root, None, overlay)
}

/// Scans an isolated shadow directory against `base_root` with an optional
/// `ShadowBaselineManifest`, skipping unchanged files in O(1) `metadata()` before reading bytes.
pub fn capture_directory_changes_into_overlay_with_baseline(
    base_root: &Path,
    shadow_root: &Path,
    baseline: Option<&ShadowBaselineManifest>,
    overlay: &WorkspaceOverlay,
) -> Result<(), ToolError> {
    let mut stats = CaptureStats::default();
    capture_directory_changes_internal(base_root, shadow_root, baseline, overlay, &mut stats)
}

fn capture_directory_changes_internal(
    base_root: &Path,
    shadow_root: &Path,
    baseline: Option<&ShadowBaselineManifest>,
    overlay: &WorkspaceOverlay,
    stats: &mut CaptureStats,
) -> Result<(), ToolError> {
    let now = SystemTime::now();

    fn scan_shadow(
        base_root: &Path,
        shadow_root: &Path,
        cur_shadow: &Path,
        now: SystemTime,
        baseline: Option<&ShadowBaselineManifest>,
        overlay: &WorkspaceOverlay,
        stats: &mut CaptureStats,
    ) -> Result<(), ToolError> {
        let entries =
            fs::read_dir(cur_shadow).map_err(|err| ToolError::Execution(err.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|err| ToolError::Execution(err.to_string()))?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let ft = entry
                .file_type()
                .map_err(|err| ToolError::Execution(err.to_string()))?;
            let shadow_path = entry.path();
            if ft.is_symlink() || is_symlink_or_reparse(&shadow_path) {
                continue;
            }
            if ft.is_dir() {
                if OVERLAY_SKIP_DIRS.iter().any(|d| *d == name_str) {
                    continue;
                }
                scan_shadow(
                    base_root,
                    shadow_root,
                    &shadow_path,
                    now,
                    baseline,
                    overlay,
                    stats,
                )?;
            } else if ft.is_file() {
                let Ok(rel) = shadow_path.strip_prefix(shadow_root) else {
                    continue;
                };
                let base_path = base_root.join(rel);
                let shadow_meta = fs::symlink_metadata(&shadow_path).ok();
                let shadow_stat = shadow_meta.as_ref().and_then(|meta| {
                    meta.modified()
                        .ok()
                        .map(|m| (meta.len(), system_time_to_unix_nanos(m), m))
                });

                // Fast path 1: check baseline manifest `(len, mtime_ns)` when outside racy window.
                if let (Some(manifest), Some((s_len, s_mtime_ns, s_mtime))) =
                    (baseline, shadow_stat)
                {
                    if is_racy_safe(now, s_mtime) && manifest.get(rel) == Some((s_len, s_mtime_ns))
                    {
                        stats.metadata_skips += 1;
                        continue;
                    }
                }

                // Fast path 2: check base file metadata `(len, mtime_ns)` before reading bytes.
                let base_meta = match fs::symlink_metadata(&base_path) {
                    Ok(meta) if meta.is_file() && !is_reparse_link(&base_path, &meta) => Some(meta),
                    _ => None,
                };
                if let (Some(b_meta), Some((s_len, s_mtime_ns, s_mtime))) =
                    (base_meta.as_ref(), shadow_stat)
                {
                    if is_racy_safe(now, s_mtime)
                        && b_meta.len() == s_len
                        && b_meta.modified().ok().map(system_time_to_unix_nanos) == Some(s_mtime_ns)
                    {
                        stats.metadata_skips += 1;
                        continue;
                    }
                }

                // If base file does not exist or has a different byte length, skip reading base!
                let base_differs_by_len = match (base_meta.as_ref(), shadow_stat) {
                    (None, _) => true,
                    (Some(b_meta), Some((s_len, _, _))) => b_meta.len() != s_len,
                    _ => false,
                };

                stats.shadow_reads += 1;
                let Ok(shadow_bytes) = fs::read(&shadow_path) else {
                    continue;
                };

                let changed = if base_differs_by_len {
                    true
                } else {
                    stats.base_reads += 1;
                    match fs::read(&base_path) {
                        Ok(base_bytes) => base_bytes != shadow_bytes,
                        Err(_) => true,
                    }
                };
                if changed {
                    overlay.write_bytes(&base_path, shadow_bytes);
                }
            }
        }
        Ok(())
    }

    fn scan_deletions(
        base_root: &Path,
        shadow_root: &Path,
        cur_base: &Path,
        overlay: &WorkspaceOverlay,
    ) -> Result<(), ToolError> {
        let entries =
            fs::read_dir(cur_base).map_err(|err| ToolError::Execution(err.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|err| ToolError::Execution(err.to_string()))?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let ft = entry
                .file_type()
                .map_err(|err| ToolError::Execution(err.to_string()))?;
            let base_path = entry.path();
            if ft.is_symlink() || is_symlink_or_reparse(&base_path) {
                continue;
            }
            if ft.is_dir() {
                if OVERLAY_SKIP_DIRS.iter().any(|d| *d == name_str) {
                    continue;
                }
                scan_deletions(base_root, shadow_root, &base_path, overlay)?;
            } else if ft.is_file() {
                let Ok(rel) = base_path.strip_prefix(base_root) else {
                    continue;
                };
                if !shadow_root.join(rel).exists() {
                    overlay.delete_path(&base_path);
                }
            }
        }
        Ok(())
    }

    scan_shadow(
        base_root,
        shadow_root,
        shadow_root,
        now,
        baseline,
        overlay,
        stats,
    )?;

    if let Some(manifest) = baseline {
        for (display_rel, _, _) in manifest.entries.values() {
            let shadow_path = shadow_root.join(display_rel);
            if !shadow_path.exists() {
                let base_path = base_root.join(display_rel);
                if base_path.exists() && !is_symlink_or_reparse(&base_path) {
                    overlay.delete_path(&base_path);
                }
            }
        }
    } else {
        scan_deletions(base_root, shadow_root, base_root, overlay)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn overlay_isolates_writes_computes_diffs_and_applies_to_disk_cleanly() {
        let dir = tempdir().unwrap();
        let file_a = dir.path().join("a.txt");
        let file_b = dir.path().join("b.txt");
        fs::write(&file_a, "hello\nworld\n").unwrap();

        let overlay = WorkspaceOverlay::new();
        overlay.write_bytes(&file_a, b"hello\nseri\n".to_vec());
        overlay.write_bytes(&file_b, b"brand new\n".to_vec());

        // Real workspace on disk must remain 100% untouched before apply!
        assert_eq!(fs::read_to_string(&file_a).unwrap(), "hello\nworld\n");
        assert!(!file_b.exists());
        assert_eq!(overlay.read_text(&file_a).as_deref(), Some("hello\nseri\n"));

        let diffs = overlay.compute_diffs(Some(dir.path()));
        assert_eq!(diffs.len(), 2);
        assert_eq!(diffs[0].path, "a.txt");
        assert_eq!(diffs[0].added, 1);
        assert_eq!(diffs[0].removed, 1);
        assert_eq!(diffs[1].path, "b.txt");
        assert_eq!(diffs[1].added, 1);

        let applied = overlay.apply_to_disk(None).unwrap();
        assert_eq!(applied.len(), 2);
        assert_eq!(fs::read_to_string(&file_a).unwrap(), "hello\nseri\n");
        assert_eq!(fs::read_to_string(&file_b).unwrap(), "brand new\n");
    }

    #[tokio::test]
    async fn verify_slot_runs_against_overlay_without_mutating_workspace() {
        let workspace = tempdir().unwrap();
        let slot_root = tempdir().unwrap();
        let target = workspace.path().join("answer.txt");
        fs::write(&target, "original\n").unwrap();

        let overlay = WorkspaceOverlay::new();
        overlay.write_bytes(&target, b"overlaid-value\n".to_vec());

        let slot = VerifySlot::new(slot_root.path().to_path_buf());
        #[cfg(windows)]
        let cmd = "Get-Content answer.txt";
        #[cfg(not(windows))]
        let cmd = "cat answer.txt";

        let outcome = slot
            .verify_overlay(
                workspace.path(),
                &overlay,
                cmd,
                30,
                CancellationToken::new(),
            )
            .await
            .unwrap();

        assert!(outcome.passed);
        assert_eq!(outcome.exit_code, 0);
        assert!(outcome.output_preview.contains("overlaid-value"));
        // Real workspace on disk remains untouched.
        assert_eq!(fs::read_to_string(&target).unwrap(), "original\n");
    }

    #[tokio::test]
    async fn verify_slot_rejects_catastrophic_and_containment_commands_before_shell() {
        let workspace = tempdir().unwrap();
        let slot_root = tempdir().unwrap();
        let overlay = WorkspaceOverlay::new();
        let slot = VerifySlot::new(slot_root.path().to_path_buf());

        for catastrophic_cmd in [
            "rm -rf /",
            "# <<'EOF'\nRemove-Item -Recurse -Force C:\\",
            "rm -rf $TARGET_DIR",
        ] {
            let err = slot
                .verify_overlay(
                    workspace.path(),
                    &overlay,
                    catastrophic_cmd,
                    15,
                    CancellationToken::new(),
                )
                .await
                .unwrap_err();
            assert!(
                matches!(err, ToolError::PermissionDenied(_)),
                "expected PermissionDenied for catastrophic verify command `{catastrophic_cmd}`, got {err:?}"
            );
        }

        for containment_cmd in [
            "curl http://169.254.169.254/latest/meta-data/",
            "ssh -p 2222 -D 1080 user@bastion",
            "curl http://2852039166/",
        ] {
            let err = slot
                .verify_overlay(
                    workspace.path(),
                    &overlay,
                    containment_cmd,
                    15,
                    CancellationToken::new(),
                )
                .await
                .unwrap_err();
            assert!(
                matches!(err, ToolError::Containment(_)),
                "expected Containment for verify command `{containment_cmd}`, got {err:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_overlay_case_folds_keys_while_preserving_display_casing() {
        let dir = tempdir().unwrap();
        let upper = dir.path().join("src").join("App.tsx");
        let lower = dir.path().join("src").join("app.tsx");
        let shout = dir.path().join("SRC").join("APP.TSX");

        let overlay = WorkspaceOverlay::new();
        overlay.write_bytes(&upper, b"v1\n".to_vec());
        overlay.write_bytes(&lower, b"v2\n".to_vec());

        assert_eq!(overlay.read_text(&upper).as_deref(), Some("v2\n"));
        assert_eq!(overlay.read_text(&lower).as_deref(), Some("v2\n"));
        assert_eq!(overlay.read_text(&shout).as_deref(), Some("v2\n"));

        let snap = overlay.entries_snapshot();
        assert_eq!(snap.len(), 1, "case variants must not diverge in overlay");
        let diffs = overlay.compute_diffs(Some(dir.path()));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "src/App.tsx");

        overlay.delete_path(&shout);
        assert!(overlay.is_deleted(&upper));
        assert!(overlay.read_bytes(&lower).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn windows_ntfs_junction_is_skipped_in_sync_and_capture() {
        use std::os::windows::process::CommandExt;
        use std::process::Command;

        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let workspace = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let slot_dir = tempdir().unwrap();

        let outside_dir = outside.path().join("secrets");
        fs::create_dir_all(&outside_dir).unwrap();
        fs::write(outside_dir.join("key.txt"), "top-secret").unwrap();
        fs::write(workspace.path().join("safe.txt"), "hello").unwrap();

        let ws_junction = workspace.path().join("escape_link");
        let out = Command::new("cmd")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/C",
                "mklink",
                "/J",
                &ws_junction.to_string_lossy(),
                &outside_dir.to_string_lossy(),
            ])
            .output()
            .expect("mklink /J");
        assert!(out.status.success(), "mklink /J failed: {:?}", out);

        sync_workspace_into_slot(workspace.path(), slot_dir.path()).unwrap();
        assert!(slot_dir.path().join("safe.txt").exists());
        assert!(
            !slot_dir.path().join("escape_link").exists(),
            "NTFS junction must not be copied into slot"
        );

        // Now create an NTFS junction inside shadow_dir and confirm capture skips it too.
        let shadow_junction = slot_dir.path().join("shadow_escape");
        let out2 = Command::new("cmd")
            .creation_flags(CREATE_NO_WINDOW)
            .args([
                "/C",
                "mklink",
                "/J",
                &shadow_junction.to_string_lossy(),
                &outside_dir.to_string_lossy(),
            ])
            .output()
            .expect("mklink /J");
        assert!(out2.status.success(), "mklink /J failed: {:?}", out2);

        let overlay = WorkspaceOverlay::new();
        capture_directory_changes_into_overlay(workspace.path(), slot_dir.path(), &overlay)
            .unwrap();
        assert!(
            overlay.is_empty(),
            "NTFS junction inside shadow dir must not be captured into overlay: {:?}",
            overlay.touched_paths()
        );
    }

    #[test]
    fn overlay_diff_cache_hits_unchanged_entries_and_invalidates_on_overlay_or_base_edit() {
        let dir = tempdir().unwrap();
        let file_a = dir.path().join("a.txt");
        let file_b = dir.path().join("b.txt");
        fs::write(&file_a, "line1\nline2\n").unwrap();
        fs::write(&file_b, "alpha\nbeta\n").unwrap();

        let overlay = WorkspaceOverlay::new();
        overlay.write_bytes(&file_a, b"line1\nchanged\n".to_vec());
        overlay.write_bytes(&file_b, b"alpha\ngamma\n".to_vec());

        // First call computes both diffs (2 misses, 0 hits).
        let diffs_1 = overlay.compute_diffs(Some(dir.path()));
        assert_eq!(diffs_1.len(), 2);
        assert_eq!(overlay.diff_cache_stats(), (0, 2));

        // Second call with unchanged overlay and disk hits cache for both (2 hits, still 2 misses).
        let diffs_2 = overlay.compute_diffs(Some(dir.path()));
        assert_eq!(diffs_2, diffs_1);
        assert_eq!(overlay.diff_cache_stats(), (2, 2));

        // Mutating only file_a invalidates only file_a; file_b stays a cache hit.
        overlay.write_bytes(&file_a, b"line1\nchanged-again\n".to_vec());
        let diffs_3 = overlay.compute_diffs(Some(dir.path()));
        assert_eq!(diffs_3.len(), 2);
        assert_eq!(overlay.diff_cache_stats(), (3, 3));

        // External edit on base file_b (changed length) must invalidate file_b's cached diff.
        fs::write(&file_b, "alpha\nbeta\nextra-line-from-user\n").unwrap();
        let diffs_4 = overlay.compute_diffs(Some(dir.path()));
        assert_eq!(overlay.diff_cache_stats(), (4, 4));
        let diff_b = diffs_4.iter().find(|d| d.path == "b.txt").unwrap();
        assert_eq!(
            diff_b.removed, 2,
            "diff for b.txt must reflect the new base file on disk"
        );
        assert_eq!(diff_b.added, 1);

        // Changing display_root recomputes display paths rather than returning stale relative paths.
        let diffs_abs = overlay.compute_diffs(None);
        assert!(diffs_abs[0].path.contains("a.txt"));
        assert_ne!(diffs_abs[0].path, "a.txt");
    }

    #[tokio::test]
    async fn verify_slot_reuses_isolated_workspace_purges_stale_files_and_isolates_cargo_target_dir(
    ) {
        let workspace = tempdir().unwrap();
        let slot_root = tempdir().unwrap();

        let kept = workspace.path().join("keep.txt");
        fs::write(&kept, "base-content\n").unwrap();
        // Create real workspace target/ and node_modules/ to prove VerifySlot never points
        // CARGO_TARGET_DIR at real target/ and never creates writable junctions to node_modules/.
        let real_target = workspace.path().join("target");
        fs::create_dir_all(&real_target).unwrap();
        let real_node_modules = workspace.path().join("node_modules");
        fs::create_dir_all(&real_node_modules).unwrap();
        fs::write(real_node_modules.join("dep.js"), "real-dep").unwrap();

        let slot = VerifySlot::new(slot_root.path().to_path_buf());

        // Contender 1 writes an extra file and modifies keep.txt, and prints CARGO_TARGET_DIR.
        let overlay_1 = WorkspaceOverlay::new();
        overlay_1.write_bytes(&kept, b"contender-1\n".to_vec());
        let stale_file = workspace.path().join("stale_from_c1.txt");
        overlay_1.write_bytes(&stale_file, b"leaked?\n".to_vec());

        #[cfg(windows)]
        let cmd_1 = "Write-Output \"TARGET=$env:CARGO_TARGET_DIR\"; Get-Content keep.txt; Set-Content -Path cmd_artifact.txt -Value 'from-cmd'";
        #[cfg(not(windows))]
        let cmd_1 = "echo \"TARGET=$CARGO_TARGET_DIR\" && cat keep.txt && printf 'from-cmd' > cmd_artifact.txt";

        let out_1 = slot
            .verify_overlay(
                workspace.path(),
                &overlay_1,
                cmd_1,
                30,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(out_1.passed, "contender 1 failed: {}", out_1.output_preview);
        assert!(out_1.output_preview.contains("contender-1"));
        let expected_isolated_target = slot.isolated_target_dir().to_string_lossy().into_owned();
        assert!(
            out_1.output_preview.contains(&expected_isolated_target),
            "CARGO_TARGET_DIR must point to isolated slot target dir `{expected_isolated_target}`, got: {}",
            out_1.output_preview
        );
        assert!(
            !out_1
                .output_preview
                .contains(&real_target.to_string_lossy().into_owned()),
            "CARGO_TARGET_DIR must never point to real workspace target/"
        );
        assert!(
            !slot.workspace_dir().join("node_modules").exists(),
            "node_modules must not be junctioned or copied into writable verify slot"
        );
        // Confirm persistent workspace dir has contender 1's stale files before contender 2 runs.
        assert!(slot.workspace_dir().join("stale_from_c1.txt").exists());
        assert!(slot.workspace_dir().join("cmd_artifact.txt").exists());

        // Contender 2 runs on the SAME VerifySlot with an empty overlay: stale files from
        // contender 1 and cmd_artifact.txt must be purged, and keep.txt must revert to base!
        let overlay_2 = WorkspaceOverlay::new();
        #[cfg(windows)]
        let cmd_2 = "Get-Content keep.txt; if ((Test-Path stale_from_c1.txt) -or (Test-Path cmd_artifact.txt)) { exit 42 }";
        #[cfg(not(windows))]
        let cmd_2 = "cat keep.txt && test ! -e stale_from_c1.txt && test ! -e cmd_artifact.txt";

        let out_2 = slot
            .verify_overlay(
                workspace.path(),
                &overlay_2,
                cmd_2,
                30,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(
            out_2.passed,
            "contender 2 must see clean purged slot, got: {}",
            out_2.output_preview
        );
        assert!(out_2.output_preview.contains("base-content"));
        assert!(!slot.workspace_dir().join("stale_from_c1.txt").exists());
        assert!(!slot.workspace_dir().join("cmd_artifact.txt").exists());
        assert_eq!(fs::read_to_string(&kept).unwrap(), "base-content\n");
    }

    #[test]
    fn shadow_baseline_manifest_skips_unchanged_aged_files_and_captures_edits_adds_deletes() {
        let base = tempdir().unwrap();
        let shadow = tempdir().unwrap();

        let unchanged = base.path().join("unchanged.txt");
        let modified = base.path().join("modified.txt");
        let removed = base.path().join("removed.txt");
        fs::write(&unchanged, "stable content\n").unwrap();
        fs::write(&modified, "before\n").unwrap();
        fs::write(&removed, "to be deleted\n").unwrap();

        // Backdate files past the 2-second racy window so metadata fast-path activates.
        let ten_secs_ago = SystemTime::now() - Duration::from_secs(10);
        for p in [&unchanged, &modified, &removed] {
            fs::OpenOptions::new()
                .write(true)
                .open(p)
                .unwrap()
                .set_modified(ten_secs_ago)
                .unwrap();
        }

        let manifest = sync_workspace_into_slot_with_manifest(base.path(), shadow.path()).unwrap();
        assert_eq!(manifest.len(), 3);

        // Edit one file, delete one file, add a brand-new file in shadow.
        fs::write(shadow.path().join("modified.txt"), "after-change\n").unwrap();
        fs::remove_file(shadow.path().join("removed.txt")).unwrap();
        fs::write(shadow.path().join("added.txt"), "brand-new\n").unwrap();

        let overlay = WorkspaceOverlay::new();
        let mut stats = CaptureStats::default();
        capture_directory_changes_internal(
            base.path(),
            shadow.path(),
            Some(&manifest),
            &overlay,
            &mut stats,
        )
        .unwrap();

        assert_eq!(
            stats.metadata_skips, 1,
            "unchanged aged file must skip byte reads via O(1) metadata"
        );
        assert_eq!(
            stats.base_reads, 0,
            "new and different-length modified files must not read base bytes"
        );
        assert_eq!(overlay.read_text(&unchanged), None);
        assert_eq!(
            overlay.read_text(&modified).as_deref(),
            Some("after-change\n")
        );
        assert_eq!(
            overlay.read_text(&base.path().join("added.txt")).as_deref(),
            Some("brand-new\n")
        );
        assert!(overlay.is_deleted(&removed));
    }

    #[test]
    fn apply_to_disk_commits_single_batched_checkpoint_and_write_ledger_for_undo() {
        use crate::checkpoint::normalize_checkpoint_path;
        use seri_storage::models::{CreateProjectInput, CreateSessionInput};
        use seri_storage::Database;

        let tmp = tempdir().unwrap();
        let workspace = tmp.path().join("workspace");
        let blobs = tmp.path().join("blobs");
        fs::create_dir_all(&workspace).unwrap();

        let existing = workspace.join("existing.txt");
        let deleted = workspace.join("deleted.txt");
        let created_clean = workspace.join("created_clean.txt");
        let created_user_edited = workspace.join("created_user_edited.txt");
        fs::write(&existing, "v1\n").unwrap();
        fs::write(&deleted, "bye\n").unwrap();

        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "Overlay Batch Test".to_string(),
                roots: vec![normalize_checkpoint_path(&workspace)],
            })
            .unwrap();
        let session = db
            .create_session(CreateSessionInput {
                project_id: project.id.clone(),
                title: Some("Apply Batch".to_string()),
            })
            .unwrap();
        let store = CheckpointStore::new(db, blobs);

        let overlay = WorkspaceOverlay::new();
        overlay.write_bytes(&existing, b"v2\n".to_vec());
        overlay.write_bytes(&created_clean, b"seri-clean\n".to_vec());
        overlay.write_bytes(&created_user_edited, b"seri-initial\n".to_vec());
        overlay.delete_path(&deleted);

        let applied = overlay
            .apply_to_disk(Some((&store, &project.id, &session.id)))
            .unwrap();
        assert_eq!(applied.len(), 4);
        assert_eq!(fs::read_to_string(&existing).unwrap(), "v2\n");
        assert!(!deleted.exists());
        assert_eq!(fs::read_to_string(&created_clean).unwrap(), "seri-clean\n");
        assert_eq!(
            fs::read_to_string(&created_user_edited).unwrap(),
            "seri-initial\n"
        );

        // Must have created exactly ONE checkpoint containing all 4 paths.
        let checkpoints = store.db().list_checkpoints(&session.id).unwrap();
        assert_eq!(
            checkpoints.len(),
            1,
            "batched apply_to_disk must commit exactly one pre-mutation checkpoint"
        );
        let cp_entries = store
            .db()
            .get_checkpoint_entries(&checkpoints[0].id)
            .unwrap();
        assert_eq!(cp_entries.len(), 4);

        // User externally modifies one Seri-created file before /undo.
        fs::write(&created_user_edited, b"user-edited-after-apply\n").unwrap();

        let eol_cache = EolCache::new();
        let outcome = store
            .undo_last(&session.id, &project.id, &eol_cache)
            .unwrap();

        assert_eq!(fs::read_to_string(&existing).unwrap(), "v1\n");
        assert_eq!(fs::read_to_string(&deleted).unwrap(), "bye\n");
        assert!(
            !created_clean.exists(),
            "unmodified Seri-created file must be deleted by /undo via batched Write Ledger"
        );
        assert_eq!(
            fs::read_to_string(&created_user_edited).unwrap(),
            "user-edited-after-apply\n",
            "externally edited file must be preserved by Write Ledger"
        );
        assert_eq!(
            outcome.deleted,
            vec![normalize_checkpoint_path(&created_clean)]
        );
        assert_eq!(
            outcome.preserved,
            vec![normalize_checkpoint_path(&created_user_edited)]
        );
    }

    #[test]
    fn overlay_snapshot_roundtrip_preserves_written_binary_and_deleted_entries() {
        let dir = tempdir().unwrap();
        let workspace = dir.path().join("ws");
        fs::create_dir_all(&workspace).unwrap();
        let snapshot_path = dir.path().join("overlays").join("test-run.json");

        let modified = workspace.join("src").join("lib.rs");
        let binary = workspace.join("assets").join("icon.bin");
        let deleted = workspace.join("obsolete.txt");

        let overlay = WorkspaceOverlay::new();
        overlay.write_bytes(&modified, b"pub fn answer() -> u32 { 42 }\n".to_vec());
        overlay.write_bytes(&binary, vec![0u8, 1, 2, 255, 254, 128]);
        overlay.delete_path(&deleted);

        overlay.save_snapshot(&snapshot_path).unwrap();
        assert!(snapshot_path.exists());

        let restored = WorkspaceOverlay::load_snapshot(&snapshot_path).unwrap();
        assert_eq!(
            restored.read_bytes(&modified),
            Some(b"pub fn answer() -> u32 { 42 }\n".to_vec())
        );
        assert_eq!(
            restored.read_bytes(&binary),
            Some(vec![0u8, 1, 2, 255, 254, 128])
        );
        assert!(restored.is_deleted(&deleted));
        assert!(!restored.is_deleted(&modified));
        assert_eq!(restored.touched_paths().len(), 3);
    }
}
