use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::error::ToolError;

pub const WORKTREE_BRANCH_PREFIX: &str = "seri/session-";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreatedWorktree {
    pub repo_root: PathBuf,
    pub worktree_path: PathBuf,
    pub branch: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeFileChange {
    pub status: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeStatusView {
    pub branch: String,
    pub worktree_path: String,
    pub repo_root: String,
    pub exists: bool,
    pub changed_files: Vec<WorktreeFileChange>,
    pub insertions: u32,
    pub deletions: u32,
    pub ahead_commits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeApplyOutcome {
    pub applied: bool,
    pub branch: String,
    pub summary: String,
    pub conflict_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OrphanWorktreeEntry {
    pub path: String,
    pub project_id: String,
    pub session_id: String,
}

fn run_git(cwd: &Path, args: &[&str]) -> Result<String, ToolError> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(cwd).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|err| {
        ToolError::Execution(format!("failed to spawn git ({}): {err}", args.join(" ")))
    })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let detail = if !stderr.is_empty() { stderr } else { stdout };
        return Err(ToolError::Execution(format!(
            "git {} failed: {}",
            args.join(" "),
            if detail.is_empty() {
                format!("exit status {}", output.status)
            } else {
                detail
            }
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn sanitize_path_segment(raw: &str, label: &str) -> Result<String, ToolError> {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return Err(ToolError::Execution(format!(
            "invalid {label} segment for worktree path"
        )));
    }
    Ok(cleaned)
}

pub fn session_worktree_branch(session_id: &str) -> String {
    let short: String = session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let suffix = if short.is_empty() {
        "session".to_string()
    } else {
        short
    };
    format!("{WORKTREE_BRANCH_PREFIX}{suffix}")
}

pub fn session_worktree_dir(
    data_dir: &Path,
    project_id: &str,
    session_id: &str,
) -> Result<PathBuf, ToolError> {
    let proj = sanitize_path_segment(project_id, "project_id")?;
    let sess = sanitize_path_segment(session_id, "session_id")?;
    Ok(data_dir.join("worktrees").join(proj).join(sess))
}

/// Strictly validates that `root` belongs to a real git repository with a valid `HEAD` commit.
pub fn resolve_git_toplevel(root: &Path) -> Result<PathBuf, ToolError> {
    if !root.exists() {
        return Err(ToolError::Execution(format!(
            "workspace folder '{}' does not exist",
            root.display()
        )));
    }
    let toplevel = run_git(root, &["rev-parse", "--show-toplevel"])?
        .trim()
        .to_string();
    if toplevel.is_empty() {
        return Err(ToolError::Execution(format!(
            "'{}' is not inside a git repository",
            root.display()
        )));
    }
    let toplevel_path = PathBuf::from(toplevel);
    run_git(&toplevel_path, &["rev-parse", "--verify", "HEAD"]).map_err(|_| {
        ToolError::Execution(
            "git repository has no HEAD commit yet; make an initial commit before using worktree isolation"
                .to_string(),
        )
    })?;
    Ok(toplevel_path)
}

/// Fail-closed creation of an isolated git worktree under `<SERI_DATA_DIR>/worktrees/<project>/<session>`.
pub fn create_session_worktree(
    repo_root: &Path,
    data_dir: &Path,
    project_id: &str,
    session_id: &str,
) -> Result<CreatedWorktree, ToolError> {
    let toplevel = resolve_git_toplevel(repo_root)?;
    let worktree_path = session_worktree_dir(data_dir, project_id, session_id)?;
    let branch = session_worktree_branch(session_id);

    if worktree_path.exists() {
        return Err(ToolError::Execution(format!(
            "worktree target '{}' already exists",
            worktree_path.display()
        )));
    }
    if let Some(parent) = worktree_path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            ToolError::Execution(format!(
                "failed to create worktree parent directory '{}': {err}",
                parent.display()
            ))
        })?;
    }

    let wt_str = worktree_path.to_string_lossy().to_string();
    run_git(
        &toplevel,
        &["worktree", "add", "-b", &branch, &wt_str, "HEAD"],
    )?;

    Ok(CreatedWorktree {
        repo_root: toplevel,
        worktree_path,
        branch,
    })
}

pub fn inspect_worktree_status(
    repo_root: &Path,
    worktree_path: &Path,
    branch: &str,
) -> Result<WorktreeStatusView, ToolError> {
    let exists = worktree_path.exists();
    if !exists {
        return Ok(WorktreeStatusView {
            branch: branch.to_string(),
            worktree_path: worktree_path.to_string_lossy().to_string(),
            repo_root: repo_root.to_string_lossy().to_string(),
            exists: false,
            changed_files: Vec::new(),
            insertions: 0,
            deletions: 0,
            ahead_commits: 0,
        });
    }

    let porcelain = run_git(worktree_path, &["status", "--porcelain=v1", "-z", "-uall"])?;
    let mut changed_files = Vec::new();
    let mut untracked_insertions = 0u32;
    let mut entries = porcelain.split('\0').peekable();
    while let Some(entry) = entries.next() {
        if entry.len() < 4 {
            continue;
        }
        let xy = &entry[..2];
        let status = xy.trim().to_string();
        let rel_path = entry[3..].to_string();
        // In `-z` porcelain output, renames (`R`) and copies (`C`) are followed by the original path entry.
        if xy.starts_with('R') || xy.starts_with('C') || xy.ends_with('R') || xy.ends_with('C') {
            let _ = entries.next();
        }
        if status == "??" {
            let full = worktree_path.join(&rel_path);
            if let Ok(text) = fs::read_to_string(&full) {
                let line_count = u32::try_from(text.lines().count()).unwrap_or(u32::MAX);
                untracked_insertions = untracked_insertions.saturating_add(line_count);
            }
        }
        changed_files.push(WorktreeFileChange {
            status: if status.is_empty() {
                "M".to_string()
            } else {
                status
            },
            path: rel_path,
        });
    }

    let mut insertions = untracked_insertions;
    let mut deletions = 0u32;
    if let Ok(numstat) = run_git(worktree_path, &["diff", "--numstat", "HEAD"]) {
        for line in numstat.lines() {
            let mut cols = line.split('\t');
            let ins = cols.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
            let del = cols.next().and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
            insertions = insertions.saturating_add(ins);
            deletions = deletions.saturating_add(del);
        }
    }

    let ahead_commits = run_git(
        repo_root,
        &["rev-list", "--count", &format!("HEAD..{branch}")],
    )
    .ok()
    .and_then(|out| out.trim().parse::<u32>().ok())
    .unwrap_or(0);

    Ok(WorktreeStatusView {
        branch: branch.to_string(),
        worktree_path: worktree_path.to_string_lossy().to_string(),
        repo_root: repo_root.to_string_lossy().to_string(),
        exists: true,
        changed_files,
        insertions,
        deletions,
        ahead_commits,
    })
}

/// Applies worktree changes back onto the base repository HEAD cleanly.
/// Fail-closed if base working tree has uncommitted edits or if merge conflicts occur.
pub fn apply_worktree_to_base(
    repo_root: &Path,
    worktree_path: &Path,
    branch: &str,
) -> Result<WorktreeApplyOutcome, ToolError> {
    if !worktree_path.exists() {
        return Err(ToolError::Execution(format!(
            "worktree '{}' no longer exists on disk",
            worktree_path.display()
        )));
    }
    let toplevel = resolve_git_toplevel(repo_root)?;

    // Fail-closed if base repo has uncommitted modifications that merge could clobber.
    let base_porcelain = run_git(&toplevel, &["status", "--porcelain=v1"])?;
    if !base_porcelain.trim().is_empty() {
        return Err(ToolError::Execution(
            "Base repository has uncommitted changes. Commit or stash them before applying a session worktree."
                .to_string(),
        ));
    }

    // Commit any pending edits inside the isolated worktree branch first.
    let wt_porcelain = run_git(worktree_path, &["status", "--porcelain=v1"])?;
    if !wt_porcelain.trim().is_empty() {
        run_git(worktree_path, &["add", "-A"])?;
        run_git(
            worktree_path,
            &[
                "-c",
                "user.name=Seri Desktop",
                "-c",
                "user.email=seri@local",
                "commit",
                "-m",
                &format!("seri: apply worktree {branch}"),
            ],
        )?;
    }

    let ahead: u32 = run_git(
        &toplevel,
        &["rev-list", "--count", &format!("HEAD..{branch}")],
    )?
    .trim()
    .parse()
    .unwrap_or(0);
    if ahead == 0 {
        return Ok(WorktreeApplyOutcome {
            applied: true,
            branch: branch.to_string(),
            summary: "Worktree has no new changes to apply.".to_string(),
            conflict_files: Vec::new(),
        });
    }

    let merge_res = run_git(
        &toplevel,
        &[
            "-c",
            "user.name=Seri Desktop",
            "-c",
            "user.email=seri@local",
            "merge",
            "--no-ff",
            "--no-edit",
            branch,
        ],
    );
    match merge_res {
        Ok(_) => Ok(WorktreeApplyOutcome {
            applied: true,
            branch: branch.to_string(),
            summary: format!("Merged {ahead} commit(s) from {branch} cleanly."),
            conflict_files: Vec::new(),
        }),
        Err(err) => {
            let conflicts = run_git(&toplevel, &["diff", "--name-only", "--diff-filter=U"])
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            let _ = run_git(&toplevel, &["merge", "--abort"]);
            if conflicts.is_empty() {
                Err(err)
            } else {
                Ok(WorktreeApplyOutcome {
                    applied: false,
                    branch: branch.to_string(),
                    summary: format!(
                        "Merge aborted due to {} conflicting file(s); base repository was left untouched.",
                        conflicts.len()
                    ),
                    conflict_files: conflicts,
                })
            }
        }
    }
}

/// Guaranteed cleanup of a session worktree, pruning git metadata and deleting its `seri/session-*` branch.
pub fn discard_session_worktree(
    repo_root: Option<&Path>,
    worktree_path: &Path,
    branch: Option<&str>,
) -> Result<(), ToolError> {
    if let Some(root) = repo_root.filter(|r| r.exists()) {
        if let Ok(toplevel) = resolve_git_toplevel(root) {
            let wt_str = worktree_path.to_string_lossy().to_string();
            let _ = run_git(&toplevel, &["worktree", "remove", "--force", &wt_str]);
            let _ = run_git(&toplevel, &["worktree", "prune"]);
            if let Some(branch_name) = branch.filter(|b| b.starts_with(WORKTREE_BRANCH_PREFIX)) {
                let _ = run_git(&toplevel, &["branch", "-D", branch_name]);
            }
        }
    }

    if worktree_path.exists() {
        fs::remove_dir_all(worktree_path).map_err(|err| {
            ToolError::Execution(format!(
                "failed to remove worktree directory '{}': {err}",
                worktree_path.display()
            ))
        })?;
    }

    // Clean empty project folder if nothing remains.
    if let Some(parent) = worktree_path.parent() {
        let is_empty = fs::read_dir(parent)
            .map(|mut it| it.next().is_none())
            .unwrap_or(false);
        if is_empty {
            let _ = fs::remove_dir(parent);
        }
    }

    Ok(())
}

pub fn scan_orphan_worktrees(
    data_dir: &Path,
    active_worktree_paths: &HashSet<PathBuf>,
) -> Vec<OrphanWorktreeEntry> {
    let root = data_dir.join("worktrees");
    if !root.exists() {
        return Vec::new();
    }

    let normalized_active: HashSet<PathBuf> = active_worktree_paths
        .iter()
        .map(|p| fs::canonicalize(p).unwrap_or_else(|_| p.clone()))
        .collect();

    let mut orphans = Vec::new();
    let Ok(project_dirs) = fs::read_dir(&root) else {
        return orphans;
    };
    for proj_entry in project_dirs.flatten() {
        let proj_path = proj_entry.path();
        if !proj_path.is_dir() {
            continue;
        }
        let project_id = proj_entry.file_name().to_string_lossy().to_string();
        let Ok(session_dirs) = fs::read_dir(&proj_path) else {
            continue;
        };
        for sess_entry in session_dirs.flatten() {
            let sess_path = sess_entry.path();
            if !sess_path.is_dir() {
                continue;
            }
            let canonical = fs::canonicalize(&sess_path).unwrap_or_else(|_| sess_path.clone());
            if !normalized_active.contains(&canonical)
                && !active_worktree_paths.contains(&sess_path)
            {
                orphans.push(OrphanWorktreeEntry {
                    path: sess_path.to_string_lossy().to_string(),
                    project_id: project_id.clone(),
                    session_id: sess_entry.file_name().to_string_lossy().to_string(),
                });
            }
        }
    }
    orphans.sort_by(|a, b| a.path.cmp(&b.path));
    orphans
}

pub fn prune_orphan_worktrees(
    data_dir: &Path,
    active_worktree_paths: &HashSet<PathBuf>,
    repo_roots: &[PathBuf],
) -> usize {
    let orphans = scan_orphan_worktrees(data_dir, active_worktree_paths);
    let mut removed = 0usize;
    for orphan in orphans {
        let path = PathBuf::from(&orphan.path);
        if fs::remove_dir_all(&path).is_ok() {
            removed += 1;
            if let Some(parent) = path.parent() {
                let is_empty = fs::read_dir(parent)
                    .map(|mut it| it.next().is_none())
                    .unwrap_or(false);
                if is_empty {
                    let _ = fs::remove_dir(parent);
                }
            }
        }
    }
    for root in repo_roots {
        if let Ok(toplevel) = resolve_git_toplevel(root) {
            let _ = run_git(&toplevel, &["worktree", "prune"]);
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn init_git_repo(dir: &Path) {
        run_git(dir, &["init"]).unwrap();
        fs::write(dir.join("README.md"), "hello base\n").unwrap();
        run_git(dir, &["add", "README.md"]).unwrap();
        run_git(
            dir,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@local",
                "commit",
                "-m",
                "initial",
            ],
        )
        .unwrap();
    }

    #[test]
    fn create_worktree_fails_closed_on_non_git_directory() {
        let non_git = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        let err = create_session_worktree(non_git.path(), data_dir.path(), "proj-1", "sess-1234")
            .expect_err("non-git directory must fail closed");
        assert!(err.to_string().contains("git"));
        assert!(!data_dir.path().join("worktrees").exists());
    }

    #[test]
    fn worktree_isolates_edits_applies_cleanly_and_discards_with_zero_ghosts() {
        let repo = tempdir().unwrap();
        let data_dir = tempdir().unwrap();
        init_git_repo(repo.path());

        let created =
            create_session_worktree(repo.path(), data_dir.path(), "proj-1", "abcdef12-3456")
                .unwrap();
        assert_eq!(created.branch, "seri/session-abcdef12");
        assert!(created.worktree_path.exists());

        // Edit inside worktree without touching base repository.
        fs::write(
            created.worktree_path.join("README.md"),
            "hello base\nhello worktree\n",
        )
        .unwrap();
        fs::write(created.worktree_path.join("notes.txt"), "isolated file\n").unwrap();
        assert_eq!(
            fs::read_to_string(repo.path().join("README.md")).unwrap(),
            "hello base\n"
        );
        assert!(!repo.path().join("notes.txt").exists());

        let status =
            inspect_worktree_status(&created.repo_root, &created.worktree_path, &created.branch)
                .unwrap();
        assert!(status.exists);
        assert_eq!(status.changed_files.len(), 2);
        assert!(status.insertions >= 2);

        // Apply worktree cleanly back onto base repository.
        let outcome =
            apply_worktree_to_base(&created.repo_root, &created.worktree_path, &created.branch)
                .unwrap();
        assert!(outcome.applied);
        assert!(outcome.conflict_files.is_empty());
        assert_eq!(
            fs::read_to_string(repo.path().join("notes.txt"))
                .unwrap()
                .replace("\r\n", "\n"),
            "isolated file\n"
        );

        // Discard worktree and confirm zero ghost worktrees or orphan directories remain.
        discard_session_worktree(
            Some(&created.repo_root),
            &created.worktree_path,
            Some(&created.branch),
        )
        .unwrap();
        assert!(!created.worktree_path.exists());
        let wt_list = run_git(&created.repo_root, &["worktree", "list"]).unwrap();
        assert!(!wt_list.contains("seri/session-abcdef12"));
        assert!(scan_orphan_worktrees(data_dir.path(), &HashSet::new()).is_empty());
    }

    #[test]
    fn orphan_scanner_detects_and_prunes_untracked_worktree_dirs() {
        let data_dir = tempdir().unwrap();
        let active = data_dir
            .path()
            .join("worktrees")
            .join("proj-a")
            .join("sess-active");
        let orphan = data_dir
            .path()
            .join("worktrees")
            .join("proj-a")
            .join("sess-orphan");
        fs::create_dir_all(&active).unwrap();
        fs::create_dir_all(&orphan).unwrap();

        let active_set: HashSet<PathBuf> = [active.clone()].into_iter().collect();
        let found = scan_orphan_worktrees(data_dir.path(), &active_set);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].session_id, "sess-orphan");

        let pruned = prune_orphan_worktrees(data_dir.path(), &active_set, &[]);
        assert_eq!(pruned, 1);
        assert!(active.exists());
        assert!(!orphan.exists());
    }
}
