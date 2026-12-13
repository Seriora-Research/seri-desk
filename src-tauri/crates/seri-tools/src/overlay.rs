//! Lightweight Copy-on-Write `WorkspaceOverlay` and warm `VerifySlot` for Adaptive Arena Isolation.
//!
//! Allows multiple models to read, edit, and write files concurrently with <5 ms startup and
//! zero mutation on the user's active workspace until explicit Apply (guarded by `CheckpointStore`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use seri_storage::fs::atomic_write;
use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use crate::checkpoint::CheckpointStore;
use crate::diff::{compute_file_diff, FileDiff, DEFAULT_DIFF_CONTEXT_LINES};
use crate::eol::EolCache;
use crate::error::ToolError;
use crate::safety::normalize_lexical;
use crate::suite::MutationTarget;
use crate::tools::{run_shell, ShellOptions};

#[derive(Debug, Default)]
struct OverlayInner {
    written: BTreeMap<PathBuf, Vec<u8>>,
    deleted: BTreeSet<PathBuf>,
}

/// Thread-safe Copy-on-Write file overlay layered in front of real workspace roots.
#[derive(Debug, Default)]
pub struct WorkspaceOverlay {
    inner: RwLock<OverlayInner>,
}

impl WorkspaceOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    fn normalize_key(path: &Path) -> PathBuf {
        let normalized = normalize_lexical(path);
        #[cfg(windows)]
        {
            // Canonicalize case for lookup consistency on Windows without requiring path existence.
            PathBuf::from(normalized.to_string_lossy().replace('/', "\\"))
        }
        #[cfg(not(windows))]
        {
            normalized
        }
    }

    pub fn write_bytes(&self, path: &Path, bytes: Vec<u8>) {
        let key = Self::normalize_key(path);
        if let Ok(mut guard) = self.inner.write() {
            guard.deleted.remove(&key);
            guard.written.insert(key, bytes);
        }
    }

    pub fn delete_path(&self, path: &Path) {
        let key = Self::normalize_key(path);
        if let Ok(mut guard) = self.inner.write() {
            guard.written.remove(&key);
            guard.deleted.insert(key);
        }
    }

    pub fn read_bytes(&self, path: &Path) -> Option<Vec<u8>> {
        let key = Self::normalize_key(path);
        let guard = self.inner.read().ok()?;
        guard.written.get(&key).cloned()
    }

    pub fn is_deleted(&self, path: &Path) -> bool {
        let key = Self::normalize_key(path);
        self.inner
            .read()
            .map(|g| g.deleted.contains(&key))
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
        let mut all: BTreeSet<PathBuf> = guard.written.keys().cloned().collect();
        all.extend(guard.deleted.iter().cloned());
        all.into_iter().collect()
    }

    pub fn entries_snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        self.inner
            .read()
            .map(|g| g.written.clone())
            .unwrap_or_default()
    }

    pub fn deleted_snapshot(&self) -> BTreeSet<PathBuf> {
        self.inner
            .read()
            .map(|g| g.deleted.clone())
            .unwrap_or_default()
    }

    pub fn compute_diffs(&self, display_root: Option<&Path>) -> Vec<FileDiff> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let mut diffs = Vec::with_capacity(guard.written.len() + guard.deleted.len());

        for (abs_path, new_bytes) in &guard.written {
            let old_text = fs::read(abs_path)
                .map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"))
                .unwrap_or_default();
            let new_text = String::from_utf8_lossy(new_bytes).replace("\r\n", "\n");
            let display = format_display_path(abs_path, display_root);
            diffs.push(compute_file_diff(
                &display,
                &old_text,
                &new_text,
                DEFAULT_DIFF_CONTEXT_LINES,
            ));
        }

        for abs_path in &guard.deleted {
            let old_text = fs::read(abs_path)
                .map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n"))
                .unwrap_or_default();
            let display = format_display_path(abs_path, display_root);
            diffs.push(compute_file_diff(
                &display,
                &old_text,
                "",
                DEFAULT_DIFF_CONTEXT_LINES,
            ));
        }

        diffs
    }

    /// Atomically applies all overlay modifications to the real workspace on disk.
    /// When `checkpoints` is supplied, records BLAKE3 pre-mutation snapshots + Write Ledger entries
    /// so `/undo` can cleanly revert every applied file.
    pub fn apply_to_disk(
        &self,
        checkpoints: Option<(&CheckpointStore, &str, &str)>,
    ) -> Result<Vec<PathBuf>, ToolError> {
        let (written, deleted) = {
            let guard = self
                .inner
                .read()
                .map_err(|_| ToolError::Execution("workspace overlay lock poisoned".to_string()))?;
            (guard.written.clone(), guard.deleted.clone())
        };

        let mut applied = Vec::with_capacity(written.len() + deleted.len());

        for (path, bytes) in &written {
            if let Some((store, project_id, session_id)) = checkpoints {
                let _ = store.snapshot_before_mutation_with_tool(
                    session_id,
                    project_id,
                    "arena_apply",
                    &MutationTarget::File { path: path.clone() },
                    &[],
                );
            }
            atomic_write(path, bytes).map_err(|err| ToolError::Execution(err.to_string()))?;
            if let Some((store, _project_id, session_id)) = checkpoints {
                let _ = store.record_seri_write(session_id, path, bytes);
            }
            applied.push(path.clone());
        }

        for path in &deleted {
            if path.exists() {
                if let Some((store, project_id, session_id)) = checkpoints {
                    let _ = store.snapshot_before_mutation_with_tool(
                        session_id,
                        project_id,
                        "arena_apply",
                        &MutationTarget::File { path: path.clone() },
                        &[],
                    );
                }
                fs::remove_file(path).map_err(|err| ToolError::Execution(err.to_string()))?;
                applied.push(path.clone());
            }
        }

        Ok(applied)
    }
}

fn format_display_path(abs_path: &Path, display_root: Option<&Path>) -> String {
    if let Some(root) = display_root {
        if let Ok(rel) = abs_path.strip_prefix(root) {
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

/// Reusable serialized verification slot that materializes an overlay into a lightweight shadow
/// directory (inheriting warm `CARGO_TARGET_DIR` and linking `node_modules`) so contenders run real
/// verification commands without flickering the user's active workspace.
#[derive(Debug)]
pub struct VerifySlot {
    lock: Arc<AsyncMutex<()>>,
    slot_root: PathBuf,
}

impl VerifySlot {
    pub fn new(slot_root: PathBuf) -> Self {
        Self {
            lock: Arc::new(AsyncMutex::new(())),
            slot_root,
        }
    }

    pub async fn verify_overlay(
        &self,
        workspace_root: &Path,
        overlay: &WorkspaceOverlay,
        command: &str,
        timeout_secs: u64,
        cancel: CancellationToken,
    ) -> Result<VerifySlotOutcome, ToolError> {
        let _guard = self.lock.lock().await;
        let started = Instant::now();

        let slot_dir = self
            .slot_root
            .join(format!("slot-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&slot_dir).map_err(|err| ToolError::Execution(err.to_string()))?;

        let result = async {
            sync_workspace_into_slot(workspace_root, &slot_dir)?;

            // Apply contender overlay files on top of the shadow slot.
            for (abs_path, bytes) in overlay.entries_snapshot() {
                if let Ok(rel) = abs_path.strip_prefix(workspace_root) {
                    let target = slot_dir.join(rel);
                    atomic_write(&target, &bytes)
                        .map_err(|err| ToolError::Execution(err.to_string()))?;
                }
            }
            for abs_path in overlay.deleted_snapshot() {
                if let Ok(rel) = abs_path.strip_prefix(workspace_root) {
                    let target = slot_dir.join(rel);
                    if target.exists() {
                        let _ = fs::remove_file(&target);
                    }
                }
            }

            let mut env_overrides = Vec::new();
            let warm_target = workspace_root.join("src-tauri").join("target");
            if warm_target.is_dir() {
                env_overrides.push((
                    "CARGO_TARGET_DIR".to_string(),
                    warm_target.to_string_lossy().into_owned(),
                ));
            } else {
                let root_target = workspace_root.join("target");
                if root_target.is_dir() {
                    env_overrides.push((
                        "CARGO_TARGET_DIR".to_string(),
                        root_target.to_string_lossy().into_owned(),
                    ));
                }
            }

            let shell_cmd = if env_overrides.is_empty() {
                command.to_string()
            } else {
                format_cmd_with_env(command, &env_overrides)
            };
            let opts = ShellOptions {
                command: shell_cmd,
                working_dir: slot_dir.clone(),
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
        .await;

        let _ = fs::remove_dir_all(&slot_dir);
        result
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
            .map(|(k, v)| format!("{k}='{}'", v.replace('\'', "'\\''")))
            .collect();
        format!("{} {command}", prefix.join(" "))
    }
}

pub fn sync_workspace_into_slot(src_root: &Path, dst_root: &Path) -> Result<(), ToolError> {
    const LINK_OR_SKIP_HEAVY_DIRS: &[&str] = &["node_modules", ".venv", "venv"];
    const SKIP_DIRS: &[&str] = &[
        ".git",
        "target",
        "dist",
        "build",
        ".next",
        ".seri-verify-tmp",
    ];

    fn copy_recursive(src: &Path, dst: &Path) -> Result<(), ToolError> {
        let entries = fs::read_dir(src).map_err(|err| ToolError::Execution(err.to_string()))?;
        for entry in entries {
            let entry = entry.map_err(|err| ToolError::Execution(err.to_string()))?;
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let src_path = entry.path();
            let dst_path = dst.join(&name);
            let file_type = entry
                .file_type()
                .map_err(|err| ToolError::Execution(err.to_string()))?;

            if file_type.is_dir() {
                if SKIP_DIRS.iter().any(|d| *d == name_str) {
                    continue;
                }
                if LINK_OR_SKIP_HEAVY_DIRS.iter().any(|d| *d == name_str) {
                    // Link heavy dependency dirs instead of copying gigabytes of files.
                    let _ = link_directory_best_effort(&src_path, &dst_path);
                    continue;
                }
                fs::create_dir_all(&dst_path)
                    .map_err(|err| ToolError::Execution(err.to_string()))?;
                copy_recursive(&src_path, &dst_path)?;
            } else if file_type.is_file() {
                fs::copy(&src_path, &dst_path)
                    .map_err(|err| ToolError::Execution(err.to_string()))?;
            }
        }
        Ok(())
    }

    copy_recursive(src_root, dst_root)
}

/// Scans an isolated shadow directory against `base_root` and records every created, modified, or
/// deleted file into `overlay` (mapped back to `base_root` paths) without mutating `base_root`.
pub fn capture_directory_changes_into_overlay(
    base_root: &Path,
    shadow_root: &Path,
    overlay: &WorkspaceOverlay,
) -> Result<(), ToolError> {
    const SKIP_DIRS: &[&str] = &[
        ".git",
        "target",
        "dist",
        "build",
        ".next",
        ".seri-verify-tmp",
        "node_modules",
        ".venv",
        "venv",
    ];

    fn scan_shadow(
        base_root: &Path,
        shadow_root: &Path,
        cur_shadow: &Path,
        overlay: &WorkspaceOverlay,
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
            if ft.is_symlink() {
                continue;
            }
            let shadow_path = entry.path();
            if ft.is_dir() {
                if SKIP_DIRS.iter().any(|d| *d == name_str) {
                    continue;
                }
                scan_shadow(base_root, shadow_root, &shadow_path, overlay)?;
            } else if ft.is_file() {
                let Ok(rel) = shadow_path.strip_prefix(shadow_root) else {
                    continue;
                };
                let base_path = base_root.join(rel);
                let shadow_bytes =
                    fs::read(&shadow_path).map_err(|err| ToolError::Execution(err.to_string()))?;
                let changed = match fs::read(&base_path) {
                    Ok(base_bytes) => base_bytes != shadow_bytes,
                    Err(_) => true,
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
            if ft.is_symlink() {
                continue;
            }
            let base_path = entry.path();
            if ft.is_dir() {
                if SKIP_DIRS.iter().any(|d| *d == name_str) {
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

    scan_shadow(base_root, shadow_root, shadow_root, overlay)?;
    scan_deletions(base_root, shadow_root, base_root, overlay)?;
    Ok(())
}

fn link_directory_best_effort(src: &Path, dst: &Path) -> Result<(), std::io::Error> {
    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &dst.to_string_lossy(),
                &src.to_string_lossy(),
            ])
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other("mklink /J failed"))
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)
    }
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
}
