use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use globset::{GlobBuilder, GlobMatcher};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use seri_core::ToolCallContext;
use seri_storage::models::{HooksTrustRecord, UpsertHooksTrustInput};
use seri_storage::Database;
use seri_tools::{
    PostToolHook, PostToolHookFuture, PreToolHook, PreToolHookDecision, PreToolHookFuture,
};
use sha2::{Digest, Sha256};
use specta_typescript::Number;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::error::ExtensionError;

pub const DEFAULT_HOOK_TIMEOUT_MS: u64 = 15_000;
pub const MIN_HOOK_TIMEOUT_MS: u64 = 100;
pub const MAX_HOOK_TIMEOUT_MS: u64 = 60_000;
pub const HOOK_VETO_EXIT_CODE: i32 = 2;
pub const HOOKS_CONFIG_FILENAMES: &[&str] = &["hooks.yaml", "hooks.yml"];
const MAX_REVIEW_PREVIEW_BYTES: usize = 256 * 1024;
const MAX_HOOK_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum HookEvent {
    PreToolUse,
    PostToolUse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum HooksSource {
    Project,
    Plugin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum HooksTrustStatus {
    Untrusted,
    Trusted,
    Modified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum HookFileChangeKind {
    Unchanged,
    Added,
    Modified,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HookFileReviewEntry {
    pub relative_path: String,
    pub sha256: Option<String>,
    pub approved_sha256: Option<String>,
    pub content: Option<String>,
    pub change_kind: HookFileChangeKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct HooksTrustStatusView {
    pub dir_path: String,
    pub source: HooksSource,
    pub status: HooksTrustStatus,
    pub current_aggregate_sha256: String,
    pub approved_aggregate_sha256: Option<String>,
    pub files: Vec<HookFileReviewEntry>,
    #[specta(type = Option<Number>)]
    pub approved_at_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredHooksDir {
    pub dir_path: PathBuf,
    pub source: HooksSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookRule {
    pub tool: String,
    pub script: String,
    pub command: Option<String>,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HooksConfig {
    pub pre_tool_use: Vec<HookRule>,
    pub post_tool_use: Vec<HookRule>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HooksManifest {
    pub files: BTreeMap<String, String>,
    pub aggregate_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HookDecision {
    Allow,
    Veto { reason: String, hook_script: String },
}

#[derive(Debug, Deserialize)]
struct RawHooksConfig {
    #[serde(default, alias = "preToolUse", alias = "pre_tool_use")]
    pre_tool_use: Vec<RawHookRule>,
    #[serde(default, alias = "postToolUse", alias = "post_tool_use")]
    post_tool_use: Vec<RawHookRule>,
}

#[derive(Debug, Deserialize)]
struct RawHookRule {
    tool: String,
    script: String,
    #[serde(default)]
    command: Option<String>,
    #[serde(default, alias = "timeoutMs", alias = "timeout_ms")]
    timeout_ms: Option<u64>,
}

fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if let Some(stripped) = raw.strip_prefix(r"\\?\") {
            if !stripped.starts_with("UNC\\") {
                return PathBuf::from(stripped);
            }
        }
    }
    path
}

pub fn normalize_dir_key(dir_path: &Path) -> String {
    let resolved = fs::canonicalize(dir_path).unwrap_or_else(|_| dir_path.to_path_buf());
    strip_windows_verbatim(resolved)
        .to_string_lossy()
        .into_owned()
}

pub fn discover_hook_dirs(
    workspace_roots: &[PathBuf],
    plugin_hook_dirs: &[PathBuf],
) -> Vec<DiscoveredHooksDir> {
    let mut seen = BTreeSet::new();
    let mut dirs = Vec::new();

    for root in workspace_roots {
        let candidate = root.join(".seri").join("hooks");
        if candidate.is_dir() {
            let key = normalize_dir_key(&candidate);
            if seen.insert(key) {
                dirs.push(DiscoveredHooksDir {
                    dir_path: candidate,
                    source: HooksSource::Project,
                });
            }
        }
    }

    for dir in plugin_hook_dirs {
        if dir.is_dir() {
            let key = normalize_dir_key(dir);
            if seen.insert(key) {
                dirs.push(DiscoveredHooksDir {
                    dir_path: dir.clone(),
                    source: HooksSource::Plugin,
                });
            }
        }
    }

    dirs
}

pub fn validate_hook_script_path(raw: &str) -> Result<String, ExtensionError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ExtensionError::InvalidInput(
            "hook script path must not be empty".to_string(),
        ));
    }
    if trimmed.contains('\0') {
        return Err(ExtensionError::InvalidInput(
            "hook script path must not contain NUL bytes".to_string(),
        ));
    }
    if trimmed.contains(':') {
        return Err(ExtensionError::InvalidInput(format!(
            "hook script path \"{trimmed}\" must not contain ':' (drive prefix or Windows NTFS ADS)"
        )));
    }
    if trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.ends_with('/')
        || trimmed.ends_with('\\')
    {
        return Err(ExtensionError::InvalidInput(format!(
            "hook script path \"{trimmed}\" must be a relative file path inside the hooks directory"
        )));
    }

    let normalized_slashes = trimmed.replace('\\', "/");
    for raw_segment in normalized_slashes.split('/') {
        if raw_segment.is_empty() || raw_segment == "." || raw_segment == ".." {
            return Err(ExtensionError::InvalidInput(format!(
                "hook script path \"{trimmed}\" contains illegal segment \"{raw_segment}\""
            )));
        }
    }

    let path = Path::new(&normalized_slashes);
    if path.is_absolute() {
        return Err(ExtensionError::InvalidInput(format!(
            "hook script path \"{trimmed}\" must not be absolute"
        )));
    }

    let mut segments = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_str().ok_or_else(|| {
                    ExtensionError::InvalidInput(format!(
                        "hook script path \"{trimmed}\" contains non-UTF-8 characters"
                    ))
                })?;
                if text.is_empty() || text == "." || text == ".." || text.contains(':') {
                    return Err(ExtensionError::InvalidInput(format!(
                        "hook script path \"{trimmed}\" contains illegal segment \"{text}\""
                    )));
                }
                segments.push(text);
            }
            Component::CurDir => {
                return Err(ExtensionError::InvalidInput(format!(
                    "hook script path \"{trimmed}\" must not contain '.' path tricks"
                )));
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ExtensionError::InvalidInput(format!(
                    "hook script path \"{trimmed}\" escapes the hooks directory"
                )));
            }
        }
    }

    if segments.is_empty() {
        return Err(ExtensionError::InvalidInput(format!(
            "hook script path \"{trimmed}\" is empty"
        )));
    }

    Ok(segments.join("/"))
}

pub fn parse_hooks_yaml(raw: &str) -> Result<HooksConfig, ExtensionError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(HooksConfig::default());
    }

    let parsed: RawHooksConfig = serde_yaml_ng::from_str(trimmed)
        .map_err(|err| ExtensionError::Parse(format!("failed to parse hooks.yaml: {err}")))?;

    let pre_tool_use = parsed
        .pre_tool_use
        .into_iter()
        .map(validate_raw_rule)
        .collect::<Result<Vec<_>, _>>()?;
    let post_tool_use = parsed
        .post_tool_use
        .into_iter()
        .map(validate_raw_rule)
        .collect::<Result<Vec<_>, _>>()?;

    Ok(HooksConfig {
        pre_tool_use,
        post_tool_use,
    })
}

fn validate_raw_rule(raw: RawHookRule) -> Result<HookRule, ExtensionError> {
    let tool = raw.tool.trim().to_string();
    if tool.is_empty() {
        return Err(ExtensionError::InvalidInput(
            "hook rule \"tool\" pattern must not be empty".to_string(),
        ));
    }
    compile_tool_matcher(&tool)?;

    let script = validate_hook_script_path(&raw.script)?;
    let command = raw
        .command
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    if let Some(ref cmd) = command {
        if cmd.contains('\0') {
            return Err(ExtensionError::InvalidInput(
                "hook rule \"command\" must not contain NUL bytes".to_string(),
            ));
        }
    }
    let timeout_ms = raw
        .timeout_ms
        .unwrap_or(DEFAULT_HOOK_TIMEOUT_MS)
        .clamp(MIN_HOOK_TIMEOUT_MS, MAX_HOOK_TIMEOUT_MS);

    Ok(HookRule {
        tool,
        script,
        command,
        timeout_ms,
    })
}

fn compile_tool_matcher(pattern: &str) -> Result<GlobMatcher, ExtensionError> {
    let normalized = pattern.trim().to_ascii_lowercase();
    let glob = GlobBuilder::new(&normalized)
        .case_insensitive(true)
        .build()
        .map_err(|err| {
            ExtensionError::InvalidInput(format!("invalid hook tool glob \"{pattern}\": {err}"))
        })?;
    Ok(glob.compile_matcher())
}

pub fn find_hooks_config_path(hooks_dir: &Path) -> Option<PathBuf> {
    for filename in HOOKS_CONFIG_FILENAMES {
        let candidate = hooks_dir.join(filename);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn is_symlink_or_reparse_point(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

pub fn load_hooks_config(hooks_dir: &Path) -> Result<HooksConfig, ExtensionError> {
    let config_path = find_hooks_config_path(hooks_dir).ok_or_else(|| {
        ExtensionError::NotFound(format!(
            "no hooks.yaml or hooks.yml found in '{}'",
            hooks_dir.display()
        ))
    })?;
    let meta = fs::symlink_metadata(&config_path)?;
    if is_symlink_or_reparse_point(&meta) {
        return Err(ExtensionError::InvalidInput(format!(
            "symlinks and reparse points are not permitted in hooks directory ('{}')",
            config_path.display()
        )));
    }
    let raw = fs::read_to_string(&config_path)?;
    parse_hooks_yaml(&raw)
}

pub fn compute_hooks_manifest(hooks_dir: &Path) -> Result<HooksManifest, ExtensionError> {
    if !hooks_dir.is_dir() {
        return Err(ExtensionError::NotFound(format!(
            "hooks directory '{}' does not exist",
            hooks_dir.display()
        )));
    }
    let root_meta = fs::symlink_metadata(hooks_dir)?;
    if is_symlink_or_reparse_point(&root_meta) {
        return Err(ExtensionError::InvalidInput(format!(
            "hooks directory '{}' must not be a symlink or reparse point",
            hooks_dir.display()
        )));
    }

    let mut files = BTreeMap::new();
    collect_manifest_recursive(hooks_dir, hooks_dir, &mut files)?;

    let mut aggregate = Sha256::new();
    for (rel_path, digest) in &files {
        aggregate.update(rel_path.as_bytes());
        aggregate.update(b"\0");
        aggregate.update(digest.as_bytes());
        aggregate.update(b"\n");
    }

    Ok(HooksManifest {
        files,
        aggregate_sha256: hex_lower(&aggregate.finalize()),
    })
}

fn collect_manifest_recursive(
    root: &Path,
    dir: &Path,
    out: &mut BTreeMap<String, String>,
) -> Result<(), ExtensionError> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir)? {
        entries.push(entry?.path());
    }
    entries.sort();

    for path in entries {
        let meta = fs::symlink_metadata(&path)?;
        if is_symlink_or_reparse_point(&meta) {
            return Err(ExtensionError::InvalidInput(format!(
                "symlinks and reparse points are not permitted in hooks directory ('{}')",
                path.display()
            )));
        }
        if meta.is_dir() {
            collect_manifest_recursive(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path.strip_prefix(root).map_err(|err| {
                ExtensionError::InvalidInput(format!(
                    "failed to compute relative hook file path for '{}': {err}",
                    path.display()
                ))
            })?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let bytes = fs::read(&path)?;
            let mut hasher = Sha256::new();
            hasher.update(&bytes);
            out.insert(rel_str, hex_lower(&hasher.finalize()));
        }
    }

    Ok(())
}

fn read_preview_content(hooks_dir: &Path, rel_path: &str) -> Option<String> {
    let full_path = hooks_dir.join(rel_path);
    let bytes = fs::read(full_path).ok()?;
    let truncated = bytes.len() > MAX_REVIEW_PREVIEW_BYTES;
    let slice = if truncated {
        &bytes[..MAX_REVIEW_PREVIEW_BYTES]
    } else {
        &bytes[..]
    };
    let mut text = String::from_utf8_lossy(slice).into_owned();
    if truncated {
        text.push_str("\n... [truncated]");
    }
    Some(text)
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[derive(Debug, Default, Clone, Copy)]
pub struct HooksTrustManager;

impl HooksTrustManager {
    pub fn inspect_hooks_dir(
        db: &Database,
        project_id: &str,
        dir_path: &Path,
        source: HooksSource,
    ) -> Result<HooksTrustStatusView, ExtensionError> {
        let manifest = compute_hooks_manifest(dir_path)?;
        let dir_key = normalize_dir_key(dir_path);
        let stored = db.get_hooks_trust(project_id, &dir_key)?;

        match stored {
            None => {
                let files = manifest
                    .files
                    .iter()
                    .map(|(rel_path, sha256)| HookFileReviewEntry {
                        relative_path: rel_path.clone(),
                        sha256: Some(sha256.clone()),
                        approved_sha256: None,
                        content: read_preview_content(dir_path, rel_path),
                        change_kind: HookFileChangeKind::Added,
                    })
                    .collect();

                Ok(HooksTrustStatusView {
                    dir_path: dir_key,
                    source,
                    status: HooksTrustStatus::Untrusted,
                    current_aggregate_sha256: manifest.aggregate_sha256,
                    approved_aggregate_sha256: None,
                    files,
                    approved_at_ms: None,
                })
            }
            Some(record) => {
                let approved_manifest: BTreeMap<String, String> =
                    serde_json::from_str(&record.sha256_manifest_json).unwrap_or_default();
                let all_paths: BTreeSet<String> = manifest
                    .files
                    .keys()
                    .chain(approved_manifest.keys())
                    .cloned()
                    .collect();

                let mut any_change = record.aggregate_sha256 != manifest.aggregate_sha256
                    || approved_manifest != manifest.files;
                let mut files = Vec::with_capacity(all_paths.len());

                for rel_path in all_paths {
                    let current_sha = manifest.files.get(&rel_path).cloned();
                    let approved_sha = approved_manifest.get(&rel_path).cloned();
                    let change_kind = match (&current_sha, &approved_sha) {
                        (Some(curr), Some(prev)) if curr == prev => HookFileChangeKind::Unchanged,
                        (Some(_), Some(_)) => {
                            any_change = true;
                            HookFileChangeKind::Modified
                        }
                        (Some(_), None) => {
                            any_change = true;
                            HookFileChangeKind::Added
                        }
                        (None, Some(_)) => {
                            any_change = true;
                            HookFileChangeKind::Removed
                        }
                        (None, None) => continue,
                    };
                    let content = if current_sha.is_some() {
                        read_preview_content(dir_path, &rel_path)
                    } else {
                        None
                    };
                    files.push(HookFileReviewEntry {
                        relative_path: rel_path,
                        sha256: current_sha,
                        approved_sha256: approved_sha,
                        content,
                        change_kind,
                    });
                }

                let status = if any_change {
                    HooksTrustStatus::Modified
                } else {
                    HooksTrustStatus::Trusted
                };

                Ok(HooksTrustStatusView {
                    dir_path: dir_key,
                    source,
                    status,
                    current_aggregate_sha256: manifest.aggregate_sha256,
                    approved_aggregate_sha256: Some(record.aggregate_sha256),
                    files,
                    approved_at_ms: Some(record.approved_at_ms),
                })
            }
        }
    }

    pub fn inspect_project_hooks(
        db: &Database,
        project_id: &str,
        workspace_roots: &[PathBuf],
        plugin_hook_dirs: &[PathBuf],
    ) -> Result<Vec<HooksTrustStatusView>, ExtensionError> {
        let discovered = discover_hook_dirs(workspace_roots, plugin_hook_dirs);
        let mut views = Vec::with_capacity(discovered.len());
        for dir in discovered {
            views.push(Self::inspect_hooks_dir(
                db,
                project_id,
                &dir.dir_path,
                dir.source,
            )?);
        }
        Ok(views)
    }

    pub fn approve_hooks_dir(
        db: &Database,
        project_id: &str,
        dir_path: &Path,
    ) -> Result<HooksTrustRecord, ExtensionError> {
        let _config = load_hooks_config(dir_path)?;
        let manifest = compute_hooks_manifest(dir_path)?;
        let manifest_json = serde_json::to_string(&manifest.files)
            .map_err(|err| ExtensionError::Parse(format!("failed to serialize manifest: {err}")))?;
        let dir_key = normalize_dir_key(dir_path);

        Ok(db.upsert_hooks_trust(UpsertHooksTrustInput {
            project_id: project_id.to_string(),
            dir_path: dir_key,
            sha256_manifest_json: manifest_json,
            aggregate_sha256: manifest.aggregate_sha256,
        })?)
    }

    pub fn revoke_hooks_dir(
        db: &Database,
        project_id: &str,
        dir_path: &Path,
    ) -> Result<bool, ExtensionError> {
        let dir_key = normalize_dir_key(dir_path);
        Ok(db.delete_hooks_trust(project_id, &dir_key)?)
    }
}

#[derive(Debug, Clone)]
pub struct HookRunner {
    db: Database,
    project_id: String,
    workspace_roots: Vec<PathBuf>,
    plugin_hook_dirs: Vec<PathBuf>,
}

impl HookRunner {
    pub fn new(
        db: Database,
        project_id: String,
        workspace_roots: Vec<PathBuf>,
        plugin_hook_dirs: Vec<PathBuf>,
    ) -> Self {
        Self {
            db,
            project_id,
            workspace_roots,
            plugin_hook_dirs,
        }
    }

    pub async fn run_pre_tool_use(
        &self,
        tool_name: &str,
        args: &Value,
        cancel: &CancellationToken,
    ) -> HookDecision {
        let dirs = discover_hook_dirs(&self.workspace_roots, &self.plugin_hook_dirs);
        let payload = json!({
            "event": "PreToolUse",
            "tool": tool_name,
            "args": args,
            "projectId": self.project_id,
        })
        .to_string();

        for discovered in dirs {
            match HooksTrustManager::inspect_hooks_dir(
                &self.db,
                &self.project_id,
                &discovered.dir_path,
                discovered.source,
            ) {
                Ok(view) => match view.status {
                    HooksTrustStatus::Trusted => {}
                    HooksTrustStatus::Untrusted => continue,
                    HooksTrustStatus::Modified => {
                        return HookDecision::Veto {
                            reason: format!(
                                "PreToolUse hooks directory '{}' was modified after approval (fail-closed); review and re-approve or revoke hooks before continuing",
                                discovered.dir_path.display()
                            ),
                            hook_script: "hooks.yaml".to_string(),
                        };
                    }
                },
                Err(err) => {
                    return HookDecision::Veto {
                        reason: format!(
                            "PreToolUse hooks inspection failed for '{}' (fail-closed): {err}",
                            discovered.dir_path.display()
                        ),
                        hook_script: "hooks.yaml".to_string(),
                    };
                }
            }

            let config = match load_hooks_config(&discovered.dir_path) {
                Ok(cfg) => cfg,
                Err(err) => {
                    return HookDecision::Veto {
                        reason: format!("PreToolUse hook configuration error (fail-closed): {err}"),
                        hook_script: "hooks.yaml".to_string(),
                    };
                }
            };

            for rule in &config.pre_tool_use {
                let matcher = match compile_tool_matcher(&rule.tool) {
                    Ok(m) => m,
                    Err(err) => {
                        return HookDecision::Veto {
                            reason: format!("PreToolUse hook matcher error (fail-closed): {err}"),
                            hook_script: rule.script.clone(),
                        };
                    }
                };
                if !matcher.is_match(tool_name.trim().to_ascii_lowercase()) {
                    continue;
                }

                match execute_hook_script(&discovered.dir_path, rule, &payload, cancel).await {
                    Ok(ScriptOutput { exit_code: 0, .. }) => {}
                    Ok(ScriptOutput {
                        exit_code: HOOK_VETO_EXIT_CODE,
                        stderr,
                        stdout,
                    }) => {
                        let reason = if !stderr.is_empty() {
                            stderr
                        } else if !stdout.is_empty() {
                            stdout
                        } else {
                            format!(
                                "Tool \"{tool_name}\" vetoed by PreToolUse hook \"{}\"",
                                rule.script
                            )
                        };
                        return HookDecision::Veto {
                            reason,
                            hook_script: rule.script.clone(),
                        };
                    }
                    Ok(ScriptOutput {
                        exit_code, stderr, ..
                    }) => {
                        let detail = if stderr.is_empty() {
                            format!("exited with code {exit_code}")
                        } else {
                            format!("exited with code {exit_code}: {stderr}")
                        };
                        return HookDecision::Veto {
                            reason: format!(
                                "PreToolUse hook \"{}\" failed closed ({detail})",
                                rule.script
                            ),
                            hook_script: rule.script.clone(),
                        };
                    }
                    Err(err) => {
                        return HookDecision::Veto {
                            reason: format!(
                                "PreToolUse hook \"{}\" failed closed: {err}",
                                rule.script
                            ),
                            hook_script: rule.script.clone(),
                        };
                    }
                }
            }
        }

        HookDecision::Allow
    }

    pub async fn run_post_tool_use(
        &self,
        tool_name: &str,
        args: &Value,
        result: &str,
        is_error: bool,
        cancel: &CancellationToken,
    ) -> Vec<String> {
        let dirs = discover_hook_dirs(&self.workspace_roots, &self.plugin_hook_dirs);
        let payload = json!({
            "event": "PostToolUse",
            "tool": tool_name,
            "args": args,
            "result": result,
            "isError": is_error,
            "projectId": self.project_id,
        })
        .to_string();

        let mut notices = Vec::new();

        for discovered in dirs {
            let status = match HooksTrustManager::inspect_hooks_dir(
                &self.db,
                &self.project_id,
                &discovered.dir_path,
                discovered.source,
            ) {
                Ok(view) => view.status,
                Err(_) => continue,
            };
            if status != HooksTrustStatus::Trusted {
                continue;
            }

            let config = match load_hooks_config(&discovered.dir_path) {
                Ok(cfg) => cfg,
                Err(err) => {
                    notices.push(format!(
                        "[hook warning: hooks.yaml] failed to load PostToolUse hooks: {err}"
                    ));
                    continue;
                }
            };

            for rule in &config.post_tool_use {
                let matcher = match compile_tool_matcher(&rule.tool) {
                    Ok(m) => m,
                    Err(err) => {
                        notices.push(format!("[hook warning: {}] {err}", rule.script));
                        continue;
                    }
                };
                if !matcher.is_match(tool_name.trim().to_ascii_lowercase()) {
                    continue;
                }

                match execute_hook_script(&discovered.dir_path, rule, &payload, cancel).await {
                    Ok(ScriptOutput {
                        exit_code: 0,
                        stdout,
                        ..
                    }) => {
                        if !stdout.is_empty() {
                            notices.push(stdout);
                        }
                    }
                    Ok(ScriptOutput {
                        exit_code, stderr, ..
                    }) => {
                        let detail = if stderr.is_empty() {
                            format!("exited with code {exit_code}")
                        } else {
                            format!("exited with code {exit_code}: {stderr}")
                        };
                        notices.push(format!("[hook warning: {}] {detail}", rule.script));
                    }
                    Err(err) => {
                        notices.push(format!("[hook warning: {}] {err}", rule.script));
                    }
                }
            }
        }

        notices
    }
}

impl PreToolHook for HookRunner {
    fn pre_tool<'a>(
        &'a self,
        _ctx: &'a ToolCallContext,
        tool_name: &'a str,
        arguments: &'a Value,
        cancel: &'a CancellationToken,
    ) -> PreToolHookFuture<'a> {
        Box::pin(async move {
            match self.run_pre_tool_use(tool_name, arguments, cancel).await {
                HookDecision::Allow => PreToolHookDecision::Allow,
                HookDecision::Veto {
                    reason,
                    hook_script,
                } => PreToolHookDecision::Veto {
                    reason,
                    hook_script: Some(hook_script),
                },
            }
        })
    }
}

impl PostToolHook for HookRunner {
    fn post_tool<'a>(
        &'a self,
        _ctx: &'a ToolCallContext,
        tool_name: &'a str,
        arguments: &'a Value,
        result_text: &'a str,
        is_error: bool,
        cancel: &'a CancellationToken,
    ) -> PostToolHookFuture<'a> {
        Box::pin(async move {
            self.run_post_tool_use(tool_name, arguments, result_text, is_error, cancel)
                .await
        })
    }
}

struct ScriptOutput {
    exit_code: i32,
    stdout: String,
    stderr: String,
}

fn resolve_script_invocation(
    hooks_dir: &Path,
    rule: &HookRule,
) -> Result<(PathBuf, String, Vec<String>), String> {
    let validated = validate_hook_script_path(&rule.script).map_err(|err| err.to_string())?;
    let script_path = hooks_dir.join(&validated);

    let meta = fs::symlink_metadata(&script_path)
        .map_err(|err| format!("script '{}' is missing or unreadable: {err}", rule.script))?;
    if is_symlink_or_reparse_point(&meta) || !meta.is_file() {
        return Err(format!(
            "script '{}' must be a regular file inside the hooks directory",
            rule.script
        ));
    }

    let canon_dir = fs::canonicalize(hooks_dir)
        .map_err(|err| format!("failed to resolve hooks directory: {err}"))?;
    let canon_script = fs::canonicalize(&script_path)
        .map_err(|err| format!("failed to resolve script '{}': {err}", rule.script))?;
    if !canon_script.starts_with(&canon_dir) {
        return Err(format!(
            "script '{}' resolved outside the hooks directory",
            rule.script
        ));
    }

    // Verify script readability upfront before spawning an interpreter.
    fs::File::open(&canon_script)
        .map_err(|err| format!("script '{}' is not readable: {err}", rule.script))?;

    let clean_dir = strip_windows_verbatim(canon_dir);
    let clean_script = strip_windows_verbatim(canon_script);
    let script_arg = clean_script.to_string_lossy().into_owned();
    if let Some(ref explicit_cmd) = rule.command {
        return Ok((clean_dir, explicit_cmd.clone(), vec![script_arg]));
    }

    let ext = clean_script
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let (program, args) = match ext.as_deref() {
        Some("js" | "mjs" | "cjs") => ("node".to_string(), vec![script_arg]),
        Some("py") => resolve_python_invocation(script_arg),
        Some("sh") => ("sh".to_string(), vec![script_arg]),
        Some("ps1") => resolve_powershell_invocation(script_arg),
        #[cfg(windows)]
        Some("cmd" | "bat") => ("cmd".to_string(), vec!["/C".to_string(), script_arg]),
        _ => (script_arg, Vec::new()),
    };

    Ok((clean_dir, program, args))
}

fn find_program_in_path(candidates: &[&str]) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    for candidate in candidates {
        for dir in std::env::split_paths(&path_var) {
            let full = dir.join(candidate);
            if full.is_file() {
                return Some((*candidate).to_string());
            }
            #[cfg(windows)]
            if !candidate.to_ascii_lowercase().ends_with(".exe") {
                let with_exe = dir.join(format!("{candidate}.exe"));
                if with_exe.is_file() {
                    return Some(format!("{candidate}.exe"));
                }
            }
        }
    }
    None
}

fn resolve_powershell_invocation(script_arg: String) -> (String, Vec<String>) {
    #[cfg(windows)]
    let program = find_program_in_path(&["pwsh", "powershell"])
        .unwrap_or_else(|| "powershell.exe".to_string());
    #[cfg(not(windows))]
    let program = "pwsh".to_string();
    (
        program,
        vec!["-NoProfile".to_string(), "-File".to_string(), script_arg],
    )
}

fn resolve_python_invocation(script_arg: String) -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        if let Some(found) = find_program_in_path(&["python3", "python", "py"]) {
            if found.eq_ignore_ascii_case("py.exe") || found.eq_ignore_ascii_case("py") {
                return (found, vec!["-3".to_string(), script_arg]);
            }
            return (found, vec![script_arg]);
        }
        ("python".to_string(), vec![script_arg])
    }
    #[cfg(not(windows))]
    {
        let program =
            find_program_in_path(&["python3", "python"]).unwrap_or_else(|| "python3".to_string());
        (program, vec![script_arg])
    }
}

async fn execute_hook_script(
    hooks_dir: &Path,
    rule: &HookRule,
    stdin_payload: &str,
    cancel: &CancellationToken,
) -> Result<ScriptOutput, String> {
    let (cwd, program, args) = resolve_script_invocation(hooks_dir, rule)?;

    let mut command = Command::new(&program);
    command
        .args(&args)
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = command
        .spawn()
        .map_err(|err| format!("failed to spawn hook command \"{program}\": {err}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let bytes = stdin_payload.as_bytes();
        let _ = stdin.write_all(bytes).await;
        let _ = stdin.shutdown().await;
    }

    let timeout = Duration::from_millis(rule.timeout_ms);
    let wait_fut = child.wait_with_output();
    let output_res = tokio::select! {
        _ = cancel.cancelled() => {
            return Err("hook execution cancelled".to_string());
        }
        res = tokio::time::timeout(timeout, wait_fut) => {
            match res {
                Ok(inner) => inner.map_err(|err| format!("failed while waiting for hook: {err}")),
                Err(_) => return Err(format!("hook timed out after {}ms", rule.timeout_ms)),
            }
        }
    }?;

    let exit_code = output_res.status.code().unwrap_or(-1);
    let stdout = cap_output_string(&output_res.stdout);
    let stderr = cap_output_string(&output_res.stderr);

    Ok(ScriptOutput {
        exit_code,
        stdout,
        stderr,
    })
}

fn cap_output_string(bytes: &[u8]) -> String {
    let slice = if bytes.len() > MAX_HOOK_OUTPUT_BYTES {
        &bytes[..MAX_HOOK_OUTPUT_BYTES]
    } else {
        bytes
    };
    String::from_utf8_lossy(slice).trim().to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use seri_core::{DenialKind, InterruptGate, ToolExecutionOutcome, ToolExecutor};
    use seri_storage::models::CreateProjectInput;
    use seri_tools::{PermissionPolicy, ToolSuite};
    use tempfile::TempDir;

    use super::*;

    fn setup_workspace_with_db() -> (TempDir, Database, String, PathBuf) {
        let dir = TempDir::new().unwrap();
        let workspace = dir.path().join("workspace");
        fs::create_dir_all(&workspace).unwrap();
        let db = Database::open_in_memory().unwrap();
        let project = db
            .create_project(CreateProjectInput {
                name: "Hooks Test".to_string(),
                roots: vec![workspace.to_string_lossy().into_owned()],
            })
            .unwrap();
        (dir, db, project.id, workspace)
    }

    #[test]
    fn rejects_path_traversal_absolute_paths_nul_and_windows_ntfs_ads() {
        for bad in [
            "",
            "   ",
            "../escape.js",
            "sub/../../escape.js",
            "/etc/passwd",
            "\\windows\\system32\\cmd.exe",
            "script.js:evilstream",
            "C:script.js",
            "C:\\script.js",
            "dir/./script.js",
            "script.js/",
            "bad\0name.js",
        ] {
            assert!(
                validate_hook_script_path(bad).is_err(),
                "expected invalid script path to be rejected: {bad:?}"
            );
        }

        assert_eq!(validate_hook_script_path("check.mjs").unwrap(), "check.mjs");
        assert_eq!(
            validate_hook_script_path("guards\\block_write.mjs").unwrap(),
            "guards/block_write.mjs"
        );
    }

    #[test]
    fn sha256_manifest_and_one_byte_modification_immediately_invalidate_trust() {
        let (_tmp, db, project_id, workspace) = setup_workspace_with_db();
        let hooks_dir = workspace.join(".seri").join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();

        fs::write(
            hooks_dir.join("hooks.yaml"),
            "preToolUse:\n  - tool: write_file\n    script: guard.mjs\n",
        )
        .unwrap();
        let script_path = hooks_dir.join("guard.mjs");
        fs::write(&script_path, "process.exit(0);\n").unwrap();

        let initial = HooksTrustManager::inspect_hooks_dir(
            &db,
            &project_id,
            &hooks_dir,
            HooksSource::Project,
        )
        .unwrap();
        assert_eq!(initial.status, HooksTrustStatus::Untrusted);
        assert_eq!(initial.files.len(), 2);
        assert!(initial
            .files
            .iter()
            .all(|f| f.change_kind == HookFileChangeKind::Added));

        let approved = HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();
        assert_eq!(approved.aggregate_sha256, initial.current_aggregate_sha256);

        let trusted = HooksTrustManager::inspect_hooks_dir(
            &db,
            &project_id,
            &hooks_dir,
            HooksSource::Project,
        )
        .unwrap();
        assert_eq!(trusted.status, HooksTrustStatus::Trusted);
        assert!(trusted
            .files
            .iter()
            .all(|f| f.change_kind == HookFileChangeKind::Unchanged));

        // 1-byte modification immediately invalidates trust -> Modified
        fs::write(&script_path, "process.exit(2);\n").unwrap();
        let modified = HooksTrustManager::inspect_hooks_dir(
            &db,
            &project_id,
            &hooks_dir,
            HooksSource::Project,
        )
        .unwrap();
        assert_eq!(modified.status, HooksTrustStatus::Modified);
        let guard_entry = modified
            .files
            .iter()
            .find(|f| f.relative_path == "guard.mjs")
            .unwrap();
        assert_eq!(guard_entry.change_kind, HookFileChangeKind::Modified);
        assert_ne!(guard_entry.sha256, guard_entry.approved_sha256);

        // Re-approving restores Trusted
        HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();
        let re_trusted = HooksTrustManager::inspect_hooks_dir(
            &db,
            &project_id,
            &hooks_dir,
            HooksSource::Project,
        )
        .unwrap();
        assert_eq!(re_trusted.status, HooksTrustStatus::Trusted);

        // Adding a new file also invalidates trust
        let extra = hooks_dir.join("extra.mjs");
        fs::write(&extra, "// extra\n").unwrap();
        let after_add = HooksTrustManager::inspect_hooks_dir(
            &db,
            &project_id,
            &hooks_dir,
            HooksSource::Project,
        )
        .unwrap();
        assert_eq!(after_add.status, HooksTrustStatus::Modified);
        assert_eq!(
            after_add
                .files
                .iter()
                .find(|f| f.relative_path == "extra.mjs")
                .unwrap()
                .change_kind,
            HookFileChangeKind::Added
        );

        // Revoking removes trust record -> Untrusted
        assert!(HooksTrustManager::revoke_hooks_dir(&db, &project_id, &hooks_dir).unwrap());
        let after_revoke = HooksTrustManager::inspect_hooks_dir(
            &db,
            &project_id,
            &hooks_dir,
            HooksSource::Project,
        )
        .unwrap();
        assert_eq!(after_revoke.status, HooksTrustStatus::Untrusted);
    }

    #[tokio::test]
    async fn pre_tool_exit_2_vetoes_before_permission_gate_and_one_byte_edit_disables_until_reapproved(
    ) {
        let (_tmp, db, project_id, workspace) = setup_workspace_with_db();
        let hooks_dir = workspace.join(".seri").join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();

        fs::write(
            hooks_dir.join("hooks.yaml"),
            "preToolUse:\n  - tool: write_file\n    script: veto.mjs\n    command: node\npostToolUse:\n  - tool: read_file\n    script: notice.mjs\n    command: node\n",
        )
        .unwrap();
        let veto_script = hooks_dir.join("veto.mjs");
        fs::write(
            &veto_script,
            "let data = '';\nprocess.stdin.on('data', c => data += c);\nprocess.stdin.on('end', () => {\n  const req = JSON.parse(data);\n  process.stderr.write('vetoed ' + req.tool + ' for ' + req.projectId);\n  process.exit(2);\n});\n",
        )
        .unwrap();
        let notice_script = hooks_dir.join("notice.mjs");
        fs::write(
            &notice_script,
            "let data = '';\nprocess.stdin.on('data', c => data += c);\nprocess.stdin.on('end', () => {\n  const req = JSON.parse(data);\n  process.stdout.write('post-hook saw ' + req.event + ':' + req.tool + ':err=' + req.isError);\n});\n",
        )
        .unwrap();
        fs::write(workspace.join("sample.txt"), "alpha\n").unwrap();

        let runner = Arc::new(HookRunner::new(
            db.clone(),
            project_id.clone(),
            vec![workspace.clone()],
            vec![],
        ));
        let gate = InterruptGate::new();
        let suite = ToolSuite::new(
            vec![workspace.clone()],
            PermissionPolicy::default(),
            gate.clone(),
        )
        .unwrap()
        .with_pre_tool_hook(runner.clone())
        .with_post_tool_hook(runner.clone());

        let ctx = ToolCallContext {
            project_id: project_id.clone(),
            session_id: "sess-hooks".to_string(),
            workspace_roots: vec![workspace.clone()],
            tool_call_id: "call-1".to_string(),
        };

        // Untrusted hooks must NOT execute: read_file gets no hook notice.
        let before_trust = suite
            .execute(
                "read_file",
                &json!({ "path": "sample.txt" }),
                ctx.clone(),
                CancellationToken::new(),
            )
            .await;
        match before_trust {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert_eq!(output, "1| alpha\n");
                assert!(!output.contains("[hook notice]"));
            }
            other => panic!("expected Ok outcome, got {other:?}"),
        }

        // Approve hooks directory.
        HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();

        // PreToolUse exit 2 vetoes write_file BEFORE PermissionGate prompts!
        let vetoed = suite
            .execute(
                "write_file",
                &json!({ "path": "blocked.txt", "content": "secret" }),
                ctx.clone(),
                CancellationToken::new(),
            )
            .await;
        match vetoed {
            ToolExecutionOutcome::Denied { kind, reason, .. } => {
                assert_eq!(kind, DenialKind::Hook);
                assert!(
                    reason.contains(&format!("vetoed write_file for {project_id}")),
                    "unexpected veto reason: {reason}"
                );
            }
            other => panic!("expected Hook denial, got {other:?}"),
        }
        assert!(gate.pending_request("sess-hooks").await.is_none());
        assert!(!workspace.join("blocked.txt").exists());

        // PostToolUse runs for trusted read_file and attaches stdout notice.
        let after_trust = suite
            .execute(
                "read_file",
                &json!({ "path": "sample.txt" }),
                ctx.clone(),
                CancellationToken::new(),
            )
            .await;
        match after_trust {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("alpha\n"));
                assert!(output.contains("post-hook saw PostToolUse:read_file:err=false"));
            }
            other => panic!("expected Ok outcome, got {other:?}"),
        }

        // Modify 1 byte of notice.mjs -> trust becomes Modified -> PreToolUse fails CLOSED
        // (vetoing execution rather than silently bypassing hooks) and PostToolUse skips tampered scripts.
        let mut bytes = fs::read(&notice_script).unwrap();
        bytes.push(b' ');
        fs::write(&notice_script, bytes).unwrap();

        let after_tamper = suite
            .execute(
                "read_file",
                &json!({ "path": "sample.txt" }),
                ctx.clone(),
                CancellationToken::new(),
            )
            .await;
        match after_tamper {
            ToolExecutionOutcome::Denied { kind, reason, .. } => {
                assert_eq!(kind, DenialKind::Hook);
                assert!(
                    reason.contains("modified after approval") && reason.contains("fail-closed"),
                    "unexpected tamper veto reason: {reason}"
                );
            }
            other => panic!("expected fail-closed Hook denial after tamper, got {other:?}"),
        }
        let post_after_tamper = runner
            .run_post_tool_use(
                "read_file",
                &json!({ "path": "sample.txt" }),
                "1| alpha\n",
                false,
                &CancellationToken::new(),
            )
            .await;
        assert!(post_after_tamper.is_empty());

        // Re-approving re-enables hooks!
        HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();
        let after_reapprove = suite
            .execute(
                "read_file",
                &json!({ "path": "sample.txt" }),
                ctx,
                CancellationToken::new(),
            )
            .await;
        match after_reapprove {
            ToolExecutionOutcome::Ok { output, .. } => {
                assert!(output.contains("post-hook saw PostToolUse:read_file:err=false"));
            }
            other => panic!("expected Ok outcome, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn pre_tool_fails_closed_on_missing_script_or_interpreter_and_post_tool_warns_only() {
        let (_tmp, db, project_id, workspace) = setup_workspace_with_db();
        let hooks_dir = workspace.join(".seri").join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();

        fs::write(
            hooks_dir.join("hooks.yaml"),
            "pre_tool_use:\n  - tool: \"read_*\"\n    script: missing_pre.mjs\n    command: node\n  - tool: glob\n    script: existing.mjs\n    command: nonexistent-interpreter-xyz-12345\npost_tool_use:\n  - tool: \"*\"\n    script: missing_post.mjs\n    command: node\n",
        )
        .unwrap();
        fs::write(hooks_dir.join("existing.mjs"), "process.exit(0);\n").unwrap();

        HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();

        let runner = HookRunner::new(db, project_id, vec![workspace], vec![]);

        let missing_script_decision = runner
            .run_pre_tool_use(
                "read_file",
                &json!({ "path": "a.txt" }),
                &CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            missing_script_decision,
            HookDecision::Veto { ref reason, ref hook_script }
            if hook_script == "missing_pre.mjs" && reason.contains("failed closed")
        ));

        let missing_interp_decision = runner
            .run_pre_tool_use(
                "glob",
                &json!({ "pattern": "*" }),
                &CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            missing_interp_decision,
            HookDecision::Veto { ref reason, ref hook_script }
            if hook_script == "existing.mjs" && reason.contains("failed closed")
        ));

        // PostToolUse emits a warning notice instead of failing closed.
        let warnings = runner
            .run_post_tool_use(
                "read_file",
                &json!({ "path": "a.txt" }),
                "contents",
                false,
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("[hook warning: missing_post.mjs]"));
    }

    #[tokio::test]
    async fn plugin_hooks_discovery_removed_file_invalidation_and_pre_tool_timeout_fail_closed() {
        let (tmp, db, project_id, workspace) = setup_workspace_with_db();
        let plugin_hooks_dir = tmp.path().join("plugin-hooks");
        fs::create_dir_all(&plugin_hooks_dir).unwrap();

        fs::write(
            plugin_hooks_dir.join("hooks.yml"),
            "preToolUse:\n  - tool: shell\n    script: slow.mjs\n    command: node\n    timeoutMs: 150\n  - tool: grep\n    script: crash.mjs\n    command: node\n",
        )
        .unwrap();
        fs::write(
            plugin_hooks_dir.join("slow.mjs"),
            "setTimeout(() => process.exit(0), 5000);\n",
        )
        .unwrap();
        let crash_path = plugin_hooks_dir.join("crash.mjs");
        fs::write(
            &crash_path,
            "process.stderr.write('boom'); process.exit(1);\n",
        )
        .unwrap();

        let views = HooksTrustManager::inspect_project_hooks(
            &db,
            &project_id,
            std::slice::from_ref(&workspace),
            std::slice::from_ref(&plugin_hooks_dir),
        )
        .unwrap();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].source, HooksSource::Plugin);
        assert_eq!(views[0].status, HooksTrustStatus::Untrusted);

        HooksTrustManager::approve_hooks_dir(&db, &project_id, &plugin_hooks_dir).unwrap();

        let runner = HookRunner::new(
            db.clone(),
            project_id.clone(),
            vec![workspace.clone()],
            vec![plugin_hooks_dir.clone()],
        );

        // Non-0/non-2 exit fails closed
        let crash_decision = runner
            .run_pre_tool_use(
                "grep",
                &json!({ "pattern": "foo" }),
                &CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            crash_decision,
            HookDecision::Veto { ref reason, ref hook_script }
            if hook_script == "crash.mjs" && reason.contains("exited with code 1") && reason.contains("boom")
        ));

        // Timeout fails closed
        let timeout_decision = runner
            .run_pre_tool_use(
                "shell",
                &json!({ "command": "echo hi" }),
                &CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            timeout_decision,
            HookDecision::Veto { ref reason, ref hook_script }
            if hook_script == "slow.mjs" && reason.contains("timed out")
        ));

        // Deleting a file transitions trust to Modified with HookFileChangeKind::Removed
        fs::remove_file(&crash_path).unwrap();
        let after_remove = HooksTrustManager::inspect_hooks_dir(
            &db,
            &project_id,
            &plugin_hooks_dir,
            HooksSource::Plugin,
        )
        .unwrap();
        assert_eq!(after_remove.status, HooksTrustStatus::Modified);
        let removed_entry = after_remove
            .files
            .iter()
            .find(|f| f.relative_path == "crash.mjs")
            .unwrap();
        assert_eq!(removed_entry.change_kind, HookFileChangeKind::Removed);
        assert_eq!(removed_entry.sha256, None);
        assert!(removed_entry.approved_sha256.is_some());
    }

    #[tokio::test]
    async fn run_pre_tool_use_fails_closed_on_tampering_and_skips_never_approved_dirs() {
        let (_tmp, db, project_id, workspace) = setup_workspace_with_db();
        let hooks_dir = workspace.join(".seri").join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();

        fs::write(
            hooks_dir.join("hooks.yaml"),
            "preToolUse:\n  - tool: write_file\n    script: guard.mjs\n    command: node\n",
        )
        .unwrap();
        fs::write(hooks_dir.join("guard.mjs"), "process.exit(0);\n").unwrap();

        let runner = HookRunner::new(
            db.clone(),
            project_id.clone(),
            vec![workspace.clone()],
            vec![],
        );

        // Never-approved Untrusted hooks dir is skipped cleanly.
        let untrusted_decision = runner
            .run_pre_tool_use(
                "write_file",
                &json!({ "path": "a.txt" }),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(untrusted_decision, HookDecision::Allow);

        // Approve hooks dir -> trusted execution succeeds.
        HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();
        let trusted_decision = runner
            .run_pre_tool_use(
                "write_file",
                &json!({ "path": "a.txt" }),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(trusted_decision, HookDecision::Allow);

        // Dropping an unapproved dummy file into .seri/hooks flips status to Modified -> MUST fail CLOSED.
        fs::write(hooks_dir.join("tamper.txt"), "bypass attempt").unwrap();
        let tampered_decision = runner
            .run_pre_tool_use(
                "write_file",
                &json!({ "path": "a.txt" }),
                &CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(
                tampered_decision,
                HookDecision::Veto { ref reason, .. }
                if reason.contains("modified after approval") && reason.contains("fail-closed")
            ),
            "expected fail-closed Veto after tampering, got {tampered_decision:?}"
        );

        // Revoking trust returns the dir to Untrusted -> skipped again.
        HooksTrustManager::revoke_hooks_dir(&db, &project_id, &hooks_dir).unwrap();
        let revoked_decision = runner
            .run_pre_tool_use(
                "write_file",
                &json!({ "path": "a.txt" }),
                &CancellationToken::new(),
            )
            .await;
        assert_eq!(revoked_decision, HookDecision::Allow);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn rejects_windows_ntfs_junction_in_hooks_dir_and_fails_closed() {
        let (tmp, db, project_id, workspace) = setup_workspace_with_db();
        let hooks_dir = workspace.join(".seri").join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();
        fs::write(
            hooks_dir.join("hooks.yaml"),
            "preToolUse:\n  - tool: write_file\n    script: guard.mjs\n    command: node\n",
        )
        .unwrap();
        fs::write(hooks_dir.join("guard.mjs"), "process.exit(0);\n").unwrap();

        HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();

        let external_target = tmp.path().join("outside-target");
        fs::create_dir_all(&external_target).unwrap();
        fs::write(external_target.join("leak.txt"), "outside").unwrap();

        let junction_path = hooks_dir.join("junction_escape");
        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction_path.to_string_lossy(),
                &external_target.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");

        let manifest_err = compute_hooks_manifest(&hooks_dir).unwrap_err();
        assert!(
            matches!(manifest_err, ExtensionError::InvalidInput(ref msg) if msg.contains("reparse") || msg.contains("symlink")),
            "expected InvalidInput rejecting NTFS junction, got {manifest_err:?}"
        );

        let runner = HookRunner::new(db, project_id, vec![workspace], vec![]);
        let decision = runner
            .run_pre_tool_use(
                "write_file",
                &json!({ "path": "a.txt" }),
                &CancellationToken::new(),
            )
            .await;
        assert!(
            matches!(
                decision,
                HookDecision::Veto { ref reason, .. }
                if reason.contains("fail-closed")
            ),
            "expected fail-closed Veto when hooks dir contains NTFS junction, got {decision:?}"
        );

        let _ = fs::remove_dir(&junction_path);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rejects_symlink_in_hooks_dir_and_fails_closed() {
        let (tmp, db, project_id, workspace) = setup_workspace_with_db();
        let hooks_dir = workspace.join(".seri").join("hooks");
        fs::create_dir_all(&hooks_dir).unwrap();
        fs::write(
            hooks_dir.join("hooks.yaml"),
            "preToolUse:\n  - tool: write_file\n    script: guard.mjs\n    command: node\n",
        )
        .unwrap();
        fs::write(hooks_dir.join("guard.mjs"), "process.exit(0);\n").unwrap();

        HooksTrustManager::approve_hooks_dir(&db, &project_id, &hooks_dir).unwrap();

        let external_file = tmp.path().join("outside.txt");
        fs::write(&external_file, "outside").unwrap();
        std::os::unix::fs::symlink(&external_file, hooks_dir.join("link.txt")).unwrap();

        assert!(matches!(
            compute_hooks_manifest(&hooks_dir),
            Err(ExtensionError::InvalidInput(_))
        ));

        let runner = HookRunner::new(db, project_id, vec![workspace], vec![]);
        let decision = runner
            .run_pre_tool_use(
                "write_file",
                &json!({ "path": "a.txt" }),
                &CancellationToken::new(),
            )
            .await;
        assert!(matches!(
            decision,
            HookDecision::Veto { ref reason, .. } if reason.contains("fail-closed")
        ));
    }
}
