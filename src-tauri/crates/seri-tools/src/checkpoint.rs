use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ignore::{WalkBuilder, WalkState};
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
const RACY_GIT_WINDOW: Duration = Duration::from_secs(2);
const MAX_STAT_HASH_CACHE_ENTRIES: usize = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FileStatFingerprint {
    len: u64,
    mtime_ns: i128,
    ctime_ns: i128,
    file_id: (u64, u64),
}

#[derive(Debug, Clone)]
struct CachedStatHash {
    fingerprint: FileStatFingerprint,
    blake3_hash: String,
}

#[derive(Debug, Default)]
struct StatHashCache {
    entries: RwLock<HashMap<String, CachedStatHash>>,
    hits: AtomicU64,
    misses: AtomicU64,
}

impl StatHashCache {
    fn lookup(
        &self,
        key: &str,
        fingerprint: FileStatFingerprint,
        mtime: SystemTime,
        now: SystemTime,
    ) -> Option<String> {
        if !is_racy_safe(now, mtime) {
            self.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let Ok(guard) = self.entries.read() else {
            self.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        };
        if let Some(entry) = guard.get(key) {
            if entry.fingerprint == fingerprint {
                self.hits.fetch_add(1, Ordering::Relaxed);
                return Some(entry.blake3_hash.clone());
            }
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        None
    }

    fn insert(&self, key: String, fingerprint: FileStatFingerprint, blake3_hash: String) {
        if let Ok(mut guard) = self.entries.write() {
            if guard.len() >= MAX_STAT_HASH_CACHE_ENTRIES && !guard.contains_key(&key) {
                guard.clear();
            }
            guard.insert(
                key,
                CachedStatHash {
                    fingerprint,
                    blake3_hash,
                },
            );
        }
    }

    fn invalidate_key(&self, key: &str) {
        if let Ok(mut guard) = self.entries.write() {
            guard.remove(key);
        }
    }

    fn clear(&self) {
        if let Ok(mut guard) = self.entries.write() {
            guard.clear();
        }
    }
}

fn system_time_to_unix_nanos(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i128::try_from(d.as_nanos()).unwrap_or(i128::MAX),
        Err(err) => -i128::try_from(err.duration().as_nanos()).unwrap_or(i128::MAX),
    }
}

fn is_racy_safe(now: SystemTime, mtime: SystemTime) -> bool {
    now.duration_since(mtime)
        .is_ok_and(|age| age >= RACY_GIT_WINDOW)
}

#[cfg(windows)]
fn windows_file_fingerprint(path: &Path) -> std::io::Result<(FileStatFingerprint, SystemTime)> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };

    const WINDOWS_TICKS_PER_SEC: u64 = 10_000_000;
    const WINDOWS_EPOCH_TO_UNIX_TICKS: u64 = 116_444_736_000_000_000;

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe { GetFileInformationByHandle(handle, &mut info) };
    let err = if ok == 0 {
        Some(std::io::Error::last_os_error())
    } else {
        None
    };
    unsafe {
        CloseHandle(handle);
    }
    if let Some(err) = err {
        return Err(err);
    }

    let len = (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow);
    let last_write_ticks = (u64::from(info.ftLastWriteTime.dwHighDateTime) << 32)
        | u64::from(info.ftLastWriteTime.dwLowDateTime);
    let creation_ticks = (u64::from(info.ftCreationTime.dwHighDateTime) << 32)
        | u64::from(info.ftCreationTime.dwLowDateTime);
    let mtime = if last_write_ticks >= WINDOWS_EPOCH_TO_UNIX_TICKS {
        let diff = last_write_ticks - WINDOWS_EPOCH_TO_UNIX_TICKS;
        UNIX_EPOCH
            + Duration::new(
                diff / WINDOWS_TICKS_PER_SEC,
                ((diff % WINDOWS_TICKS_PER_SEC) * 100) as u32,
            )
    } else {
        let diff = WINDOWS_EPOCH_TO_UNIX_TICKS - last_write_ticks;
        UNIX_EPOCH
            - Duration::new(
                diff / WINDOWS_TICKS_PER_SEC,
                ((diff % WINDOWS_TICKS_PER_SEC) * 100) as u32,
            )
    };
    let mtime_ns = system_time_to_unix_nanos(mtime);
    let ctime_ns = i128::from(creation_ticks);
    let volume = u64::from(info.dwVolumeSerialNumber);
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((
        FileStatFingerprint {
            len,
            mtime_ns,
            ctime_ns,
            file_id: (volume, index),
        },
        mtime,
    ))
}

fn extract_file_fingerprint(
    path: &Path,
    meta: &fs::Metadata,
) -> Option<(FileStatFingerprint, SystemTime)> {
    #[cfg(windows)]
    {
        let _ = meta;
        windows_file_fingerprint(path).ok()
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        let mtime = meta.modified().ok()?;
        let mtime_ns = system_time_to_unix_nanos(mtime);
        let len = meta.len();
        let ctime_ns = i128::from(meta.ctime()) * 1_000_000_000 + i128::from(meta.ctime_nsec());
        let file_id = (meta.dev(), meta.ino());
        Some((
            FileStatFingerprint {
                len,
                mtime_ns,
                ctime_ns,
                file_id,
            },
            mtime,
        ))
    }

    #[cfg(not(any(unix, windows)))]
    {
        let _ = (path, meta);
        None
    }
}

fn stat_file_fingerprint(
    path: &Path,
) -> std::io::Result<Option<(FileStatFingerprint, SystemTime)>> {
    #[cfg(windows)]
    {
        match windows_file_fingerprint(path) {
            Ok(fp) => Ok(Some(fp)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    #[cfg(not(windows))]
    {
        let meta = match fs::metadata(path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err),
        };
        Ok(extract_file_fingerprint(path, &meta))
    }
}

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
    stat_hash_cache: Arc<StatHashCache>,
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
            stat_hash_cache: Arc::new(StatHashCache::default()),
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
                working_dir: _,
                workspace_roots: target_roots,
            } => {
                let roots: Vec<PathBuf> = if !workspace_roots.is_empty() {
                    workspace_roots.to_vec()
                } else {
                    target_roots.clone()
                };
                let entries = if roots.is_empty() {
                    Vec::new()
                } else {
                    self.snapshot_shell_roots(
                        &roots,
                        MAX_SHELL_SNAPSHOT_FILE_BYTES,
                        MAX_SHELL_SNAPSHOT_FILES,
                    )?
                };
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

    /// Snapshots multiple files into one atomic checkpoint transaction before mutating disk.
    pub fn snapshot_files_batch(
        &self,
        session_id: &str,
        project_id: &str,
        tool_name: &str,
        paths: &[PathBuf],
    ) -> Result<CheckpointRecord, ToolError> {
        let mut seen_keys = HashSet::with_capacity(paths.len());
        let mut entries = Vec::with_capacity(paths.len());
        let mut first_label: Option<String> = None;

        for path in paths {
            let norm = normalize_checkpoint_path(path);
            let key = path_lookup_key(&norm);
            if !seen_keys.insert(key) {
                continue;
            }
            if first_label.is_none() {
                let label = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| !n.is_empty())
                    .unwrap_or(&norm);
                first_label = Some(label.to_string());
            }
            if let Some(entry) = self.snapshot_single_file(path)? {
                entries.push(entry);
            }
        }

        let summary = match (entries.len(), first_label) {
            (1, Some(label)) => format!("{tool_name} {label}"),
            (n, _) => format!("{tool_name} ({n} files)"),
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

    fn hash_file_for_shell_snapshot(
        &self,
        file_path: &Path,
        norm: &str,
        key: &str,
        meta: &fs::Metadata,
    ) -> Result<Option<(String, i64)>, ToolError> {
        let now = SystemTime::now();
        let stat = extract_file_fingerprint(file_path, meta);
        if let Some((fp, mtime)) = stat {
            if let Some(cached_hash) = self.stat_hash_cache.lookup(key, fp, mtime, now) {
                let len = i64::try_from(fp.len).map_err(|_| {
                    ToolError::Execution(format!("file \"{norm}\" exceeds i64 byte length"))
                })?;
                return Ok(Some((cached_hash, len)));
            }
        }

        let bytes = match fs::read(file_path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) if is_skippable_shell_snapshot_read_error(&err) => {
                self.warn(&format!(
                    "Skipping checkpoint snapshot of \"{norm}\" (unreadable or locked by another process: {err})"
                ));
                return Ok(None);
            }
            Err(err) => return Err(err.into()),
        };
        let len = i64::try_from(bytes.len()).map_err(|_| {
            ToolError::Execution(format!("file \"{norm}\" exceeds i64 byte length"))
        })?;
        let hash = self.store_blob(&bytes)?;
        if let Some((fp, mtime)) = stat {
            if is_racy_safe(now, mtime)
                && fp.len == bytes.len() as u64
                && self.blob_path(&hash)?.exists()
            {
                self.stat_hash_cache
                    .insert(key.to_string(), fp, hash.clone());
            }
        }
        Ok(Some((hash, len)))
    }

    fn snapshot_shell_roots(
        &self,
        roots: &[PathBuf],
        max_file_bytes: u64,
        max_files: usize,
    ) -> Result<Vec<NewCheckpointEntry>, ToolError> {
        struct ShellSnapshotShared {
            seen_keys: Mutex<HashSet<String>>,
            accepted_count: AtomicUsize,
            capped: AtomicBool,
            first_err: Mutex<Option<ToolError>>,
            entries: Mutex<Vec<NewCheckpointEntry>>,
        }

        let shared = Arc::new(ShellSnapshotShared {
            seen_keys: Mutex::new(HashSet::new()),
            accepted_count: AtomicUsize::new(0),
            capped: AtomicBool::new(false),
            first_err: Mutex::new(None),
            entries: Mutex::new(Vec::new()),
        });

        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 8))
            .unwrap_or(4);

        for root in roots {
            if !root.exists() {
                continue;
            }
            if shared.capped.load(Ordering::SeqCst) {
                break;
            }
            if shared
                .first_err
                .lock()
                .map(|g| g.is_some())
                .unwrap_or(false)
            {
                break;
            }

            let walker = WalkBuilder::new(root)
                .hidden(false)
                .follow_links(false)
                .git_ignore(true)
                .git_global(true)
                .git_exclude(true)
                .ignore(true)
                .require_git(false)
                .threads(threads)
                .filter_entry(|entry| entry.file_name() != ".git")
                .build_parallel();

            walker.run(|| {
                let store = self.clone();
                let shared = Arc::clone(&shared);
                Box::new(move |item| {
                    if shared.capped.load(Ordering::Relaxed)
                        || shared
                            .first_err
                            .lock()
                            .map(|g| g.is_some())
                            .unwrap_or(false)
                    {
                        return WalkState::Quit;
                    }

                    let Ok(entry) = item else {
                        return WalkState::Continue;
                    };
                    if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                        return WalkState::Continue;
                    }

                    let file_path = entry.path();
                    let norm = normalize_checkpoint_path(file_path);
                    let key = path_lookup_key(&norm);
                    {
                        let Ok(mut seen) = shared.seen_keys.lock() else {
                            return WalkState::Quit;
                        };
                        if !seen.insert(key.clone()) {
                            return WalkState::Continue;
                        }
                    }

                    let Ok(meta) = entry.metadata() else {
                        return WalkState::Continue;
                    };
                    if meta.len() > max_file_bytes {
                        store.warn(&format!(
                            "Skipping checkpoint snapshot of \"{norm}\" ({} bytes exceeds {} byte limit)",
                            meta.len(),
                            max_file_bytes
                        ));
                        return WalkState::Continue;
                    }

                    let mut reserved = false;
                    let mut cur = shared.accepted_count.load(Ordering::SeqCst);
                    while cur < max_files {
                        match shared.accepted_count.compare_exchange_weak(
                            cur,
                            cur + 1,
                            Ordering::SeqCst,
                            Ordering::SeqCst,
                        ) {
                            Ok(_) => {
                                reserved = true;
                                break;
                            }
                            Err(actual) => cur = actual,
                        }
                    }
                    if !reserved {
                        shared.capped.store(true, Ordering::SeqCst);
                        return WalkState::Quit;
                    }

                    match store.hash_file_for_shell_snapshot(file_path, &norm, &key, &meta) {
                        Ok(Some((hash, len))) => {
                            if let Ok(mut entries) = shared.entries.lock() {
                                entries.push(NewCheckpointEntry {
                                    path: norm,
                                    state: CheckpointEntryState::Present,
                                    blake3_hash: Some(hash),
                                    bytes: Some(len),
                                });
                            }
                            WalkState::Continue
                        }
                        Ok(None) => {
                            shared.accepted_count.fetch_sub(1, Ordering::SeqCst);
                            WalkState::Continue
                        }
                        Err(err) => {
                            if let Ok(mut slot) = shared.first_err.lock() {
                                if slot.is_none() {
                                    *slot = Some(err);
                                }
                            }
                            WalkState::Quit
                        }
                    }
                })
            });
        }

        if let Ok(mut err_guard) = shared.first_err.lock() {
            if let Some(err) = err_guard.take() {
                return Err(err);
            }
        }

        if shared.capped.load(Ordering::SeqCst) {
            self.warn(&format!(
                "Shell checkpoint reached the {max_files}-file cap; additional workspace files were not snapshotted"
            ));
        }

        let mut entries = shared
            .entries
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default();
        entries.sort_by(|a, b| a.path.cmp(&b.path));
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
        self.stat_hash_cache.invalidate_key(&path_lookup_key(&norm));
        self.db
            .record_write_ledger(session_id, &norm, &hash)
            .map_err(|err| ToolError::Execution(format!("failed to record write ledger: {err}")))?;
        Ok(hash)
    }

    /// Records multiple Seri-written files in the Write Ledger in one atomic SQLite transaction.
    pub fn record_seri_writes_batch(
        &self,
        session_id: &str,
        writes: &[(&Path, &[u8])],
    ) -> Result<Vec<String>, ToolError> {
        if writes.is_empty() {
            return Ok(Vec::new());
        }
        let mut db_entries = Vec::with_capacity(writes.len());
        let mut hashes = Vec::with_capacity(writes.len());
        for (path, bytes) in writes {
            let hash = Self::hash_bytes(bytes);
            let norm = normalize_checkpoint_path(path);
            self.stat_hash_cache.invalidate_key(&path_lookup_key(&norm));
            db_entries.push((norm, hash.clone()));
            hashes.push(hash);
        }
        self.db
            .record_write_ledger_batch(session_id, &db_entries)
            .map_err(|err| {
                ToolError::Execution(format!("failed to record write ledger batch: {err}"))
            })?;
        Ok(hashes)
    }

    fn hash_file_cached(&self, disk_path: &Path, key: &str) -> Result<Option<String>, ToolError> {
        let stat = match stat_file_fingerprint(disk_path) {
            Ok(Some(stat)) => Some(stat),
            Ok(None) => return Ok(None),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => None,
        };
        let now = SystemTime::now();
        if let Some((fp, mtime)) = stat {
            if let Some(cached_hash) = self.stat_hash_cache.lookup(key, fp, mtime, now) {
                return Ok(Some(cached_hash));
            }
        }

        let bytes = match fs::read(disk_path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err.into()),
        };
        let hash = Self::hash_bytes(&bytes);
        if let Some((fp, mtime)) = stat {
            if is_racy_safe(now, mtime)
                && fp.len == bytes.len() as u64
                && self.blob_path(&hash).is_ok_and(|p| p.exists())
            {
                self.stat_hash_cache
                    .insert(key.to_string(), fp, hash.clone());
            }
        }
        Ok(Some(hash))
    }

    fn hash_file_live(disk_path: &Path) -> Result<Option<String>, ToolError> {
        match fs::read(disk_path) {
            Ok(bytes) => Ok(Some(Self::hash_bytes(&bytes))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    fn compute_restore_plan(
        &self,
        session_id: &str,
        target_checkpoint_id: &str,
        allow_stat_cache: bool,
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

        let cp_entries = self
            .db
            .get_checkpoint_entries_from_seq(session_id, target.seq)
            .map_err(|err| {
                ToolError::Execution(format!("failed to load checkpoint entries: {err}"))
            })?;

        let mut desired_by_key: BTreeMap<String, PlannedTarget> = BTreeMap::new();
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
        let mut ledger_hashes: Option<HashSet<(String, String)>> = None;

        for (key, planned) in desired_by_key {
            let disk_path = Path::new(&planned.path);
            match planned.desired {
                DesiredEntry::Present { blake3_hash } => {
                    let current = if allow_stat_cache {
                        self.hash_file_cached(disk_path, &key)?
                    } else {
                        Self::hash_file_live(disk_path)?
                    };
                    match current {
                        Some(current_hash) => {
                            if current_hash.eq_ignore_ascii_case(&blake3_hash) {
                                continue;
                            }
                            restore_hashes.insert(planned.path.clone(), blake3_hash);
                            entries.push(RestorePlanEntry {
                                path: planned.path,
                                action: RestoreActionKind::Restore,
                                reason: "restore modified file".to_string(),
                            });
                        }
                        None => {
                            restore_hashes.insert(planned.path.clone(), blake3_hash);
                            entries.push(RestorePlanEntry {
                                path: planned.path,
                                action: RestoreActionKind::Restore,
                                reason: "restore deleted file".to_string(),
                            });
                        }
                    }
                }
                // Write Ledger deletion checks always live-hash disk, never trusting StatHashCache.
                DesiredEntry::Absent => match Self::hash_file_live(disk_path)? {
                    Some(current_hash) => {
                        let hashes = match ledger_hashes.as_ref() {
                            Some(set) => set,
                            None => {
                                let loaded = self
                                    .db
                                    .list_write_ledger_hashes_for_session(session_id)
                                    .map_err(|err| {
                                        ToolError::Execution(format!(
                                            "write ledger lookup failed: {err}"
                                        ))
                                    })?;
                                ledger_hashes.insert(loaded)
                            }
                        };
                        let in_ledger = hashes.contains(&(key, current_hash));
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
                    None => continue,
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
            .compute_restore_plan(session_id, target_checkpoint_id, true)?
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
        let computed = self.compute_restore_plan(session_id, target_checkpoint_id, false)?;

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
                    self.stat_hash_cache
                        .invalidate_key(&path_lookup_key(&entry.path));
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
                            self.stat_hash_cache
                                .invalidate_key(&path_lookup_key(&entry.path));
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

        if deleted > 0 {
            self.stat_hash_cache.clear();
        }

        Ok(deleted)
    }

    #[cfg(test)]
    fn stat_hash_cache_stats(&self) -> (u64, u64, usize) {
        let len = self
            .stat_hash_cache
            .entries
            .read()
            .map(|g| g.len())
            .unwrap_or(0);
        (
            self.stat_hash_cache.hits.load(Ordering::Relaxed),
            self.stat_hash_cache.misses.load(Ordering::Relaxed),
            len,
        )
    }
}

fn is_skippable_shell_snapshot_read_error(err: &std::io::Error) -> bool {
    if matches!(
        err.kind(),
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
    ) {
        return true;
    }
    #[cfg(windows)]
    {
        if matches!(err.raw_os_error(), Some(32) | Some(33)) {
            return true;
        }
    }
    false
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
                    .stat_hash_cache
                    .invalidate_key(&path_lookup_key(&norm));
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

    #[test]
    fn stat_hash_cache_enforces_racy_git_two_second_rule_and_hits_for_aged_files() {
        let env = TestEnv::new();
        let fresh_file = env.workspace.join("fresh.txt");
        let aged_file = env.workspace.join("aged.txt");
        fs::write(&fresh_file, b"fresh v1").unwrap();
        fs::write(&aged_file, b"aged v1\n").unwrap();

        // Backdate aged.txt by 10 seconds so it is strictly outside the 2-second racy-git window.
        let ten_secs_ago = SystemTime::now() - Duration::from_secs(10);
        fs::OpenOptions::new()
            .write(true)
            .open(&aged_file)
            .unwrap()
            .set_modified(ten_secs_ago)
            .unwrap();

        // Pass 1: both miss; only aged.txt is eligible to be inserted into StatHashCache.
        let entries_1 = env
            .store
            .snapshot_shell_roots(
                std::slice::from_ref(&env.workspace),
                MAX_SHELL_SNAPSHOT_FILE_BYTES,
                MAX_SHELL_SNAPSHOT_FILES,
            )
            .unwrap();
        assert_eq!(entries_1.len(), 2);
        let (hits_1, misses_1, len_1) = env.store.stat_hash_cache_stats();
        assert_eq!(hits_1, 0);
        assert_eq!(misses_1, 2);
        assert_eq!(
            len_1, 1,
            "fresh file within 2s racy window must not be cached"
        );

        // Overwrite fresh.txt with same length right away (racy-tick scenario) and re-snapshot.
        fs::write(&fresh_file, b"fresh v2").unwrap();
        let entries_2 = env
            .store
            .snapshot_shell_roots(
                std::slice::from_ref(&env.workspace),
                MAX_SHELL_SNAPSHOT_FILE_BYTES,
                MAX_SHELL_SNAPSHOT_FILES,
            )
            .unwrap();
        let (hits_2, misses_2, _) = env.store.stat_hash_cache_stats();
        assert_eq!(hits_2, 1, "aged.txt must hit StatHashCache on second scan");
        assert_eq!(
            misses_2, 3,
            "fresh.txt within 2s window must miss and re-hash from disk"
        );

        let fresh_norm = normalize_checkpoint_path(&fresh_file);
        let fresh_entry = entries_2.iter().find(|e| e.path == fresh_norm).unwrap();
        assert_eq!(
            fresh_entry.blake3_hash.as_deref(),
            Some(CheckpointStore::hash_bytes(b"fresh v2").as_str())
        );

        // Modifying aged.txt externally must invalidate its cache entry.
        fs::write(&aged_file, b"aged v2 changed\n").unwrap();
        let entries_3 = env
            .store
            .snapshot_shell_roots(
                std::slice::from_ref(&env.workspace),
                MAX_SHELL_SNAPSHOT_FILE_BYTES,
                MAX_SHELL_SNAPSHOT_FILES,
            )
            .unwrap();
        let aged_norm = normalize_checkpoint_path(&aged_file);
        let aged_entry = entries_3.iter().find(|e| e.path == aged_norm).unwrap();
        assert_eq!(
            aged_entry.blake3_hash.as_deref(),
            Some(CheckpointStore::hash_bytes(b"aged v2 changed\n").as_str())
        );
    }

    #[test]
    fn undo_write_ledger_verification_always_live_hashes_disk_and_ignores_stat_hash_cache() {
        let env = TestEnv::new();
        let target = env.workspace.join("ledger_guard.txt");

        let cp = env
            .store
            .snapshot_before_mutation(
                &env.session_id,
                &env.project_id,
                &MutationTarget::File {
                    path: target.clone(),
                },
                std::slice::from_ref(&env.workspace),
            )
            .unwrap();

        let seri_bytes = b"seri created!!";
        fs::write(&target, seri_bytes).unwrap();
        let seri_hash = env
            .store
            .record_seri_write(&env.session_id, &target, seri_bytes)
            .unwrap();

        // Simulate user modifying the file with same length and an aged mtime, AND deliberately
        // poison StatHashCache with the old Seri hash matching the current file's stat fingerprint.
        let user_bytes = b"user edited!!!";
        assert_eq!(user_bytes.len(), seri_bytes.len());
        fs::write(&target, user_bytes).unwrap();
        let ten_secs_ago = SystemTime::now() - Duration::from_secs(10);
        fs::OpenOptions::new()
            .write(true)
            .open(&target)
            .unwrap()
            .set_modified(ten_secs_ago)
            .unwrap();

        let meta = fs::metadata(&target).unwrap();
        let (fp, _) = extract_file_fingerprint(&target, &meta).unwrap();
        let norm = normalize_checkpoint_path(&target);
        env.store
            .stat_hash_cache
            .insert(path_lookup_key(&norm), fp, seri_hash);

        let (hits_before, _, _) = env.store.stat_hash_cache_stats();
        let eol_cache = EolCache::new();
        let outcome = env
            .store
            .restore_checkpoint(&env.session_id, &env.project_id, &cp.id, &eol_cache)
            .unwrap();
        let (hits_after, _, _) = env.store.stat_hash_cache_stats();

        assert_eq!(
            hits_after, hits_before,
            "/undo must never consult StatHashCache"
        );
        assert!(
            outcome.deleted.is_empty(),
            "user-modified file must not be deleted even if StatHashCache has a stale Seri hash"
        );
        assert!(outcome.preserved.contains(&norm));
        assert_eq!(fs::read(&target).unwrap(), user_bytes);
    }

    #[test]
    fn shell_snapshot_without_workspace_roots_skips_unmounted_working_dir_walk() {
        let env = TestEnv::new();
        let unmounted_home_file = env.workspace.join("private_home_file.txt");
        fs::write(&unmounted_home_file, b"do not crawl unmounted home").unwrap();

        let cp = env
            .store
            .snapshot_before_mutation_with_tool(
                &env.session_id,
                &env.project_id,
                "terminal_exec",
                &MutationTarget::Shell {
                    command: "echo ok".to_string(),
                    working_dir: env.workspace.clone(),
                    workspace_roots: Vec::new(),
                },
                &[],
            )
            .unwrap();

        assert_eq!(cp.tool_name, "terminal_exec");
        let entries = env.store.db().get_checkpoint_entries(&cp.id).unwrap();
        assert!(
            entries.is_empty(),
            "General workspace shell snapshot without mounted roots must not crawl working_dir, got {entries:?}"
        );
    }

    #[test]
    fn shell_snapshot_skips_locked_or_unreadable_file_with_warning() {
        assert!(is_skippable_shell_snapshot_read_error(
            &std::io::Error::new(std::io::ErrorKind::PermissionDenied, "permission denied")
        ));

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;

            let env = TestEnv::new();
            let readable = env.workspace.join("readable.txt");
            fs::write(&readable, b"safe content").unwrap();

            let locked = env.workspace.join("locked.dat");
            fs::write(&locked, b"locked content").unwrap();
            let _exclusive_handle = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(&locked)
                .unwrap();

            let entries = env
                .store
                .snapshot_shell_roots(
                    std::slice::from_ref(&env.workspace),
                    MAX_SHELL_SNAPSHOT_FILE_BYTES,
                    MAX_SHELL_SNAPSHOT_FILES,
                )
                .unwrap();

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
            assert!(names.contains(&"readable.txt".to_string()));
            assert!(!names.contains(&"locked.dat".to_string()));
            let warnings = env.warnings.lock().unwrap().clone();
            assert!(
                warnings.iter().any(|w| w.contains("locked.dat")),
                "expected skip warning for locked file, got {warnings:?}"
            );
        }
    }
}
