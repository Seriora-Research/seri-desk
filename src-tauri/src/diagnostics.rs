use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use seri_core::{prune_old_runs, TrajectoryConfig};
use seri_extensions::{is_stdio_approved, HooksTrustManager, HooksTrustStatus, MemoryScope};
use seri_providers::{LocalHealthStatus, ProviderRegistry, CODEX_PROVIDER_ID, GROK_PROVIDER_ID};
use seri_storage::fs::atomic_write;
use seri_storage::models::{CredentialAccountKind, TrajectoryStats};
use seri_storage::redact::{redact_text, SecretKind};
use seri_storage::secrets::SecretKey;
use seri_tools::scan_orphan_worktrees;
use specta_typescript::Number;

use crate::chat::collect_active_worktree_paths_and_roots;
use crate::credentials::{
    provider_display_name, subscription_service_display_name, sync_legacy_credentials,
};
use crate::state::AppState;

const LOCAL_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(3);
const OAUTH_EXPIRING_SOON_MS: i64 = 24 * 60 * 60 * 1_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum DiagnosticStatus {
    Ok,
    Warn,
    Fail,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticCheck {
    pub id: String,
    pub title: String,
    pub status: DiagnosticStatus,
    pub summary: String,
    pub details: Vec<String>,
    pub action_hint: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageFootprint {
    #[specta(type = Number)]
    pub db_bytes: u64,
    #[specta(type = Number)]
    pub artifacts_bytes: u64,
    #[specta(type = Number)]
    pub checkpoints_bytes: u64,
    #[specta(type = Number)]
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretScanSummary {
    #[specta(type = Number)]
    pub db_messages_affected: u64,
    #[specta(type = Number)]
    pub db_recaps_affected: u64,
    #[specta(type = Number)]
    pub memory_files_affected: u64,
    #[specta(type = Number)]
    pub total_hits: u64,
    #[specta(type = BTreeMap<SecretKind, Number>)]
    pub findings_by_kind: BTreeMap<SecretKind, usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsReport {
    #[specta(type = Number)]
    pub checked_at_ms: i64,
    pub checks: Vec<DiagnosticCheck>,
    pub storage: StorageFootprint,
    pub secret_scan: SecretScanSummary,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct StorageGcReport {
    #[specta(type = Number)]
    pub deleted_blobs: u64,
    #[specta(type = Number)]
    pub deleted_artifacts: u64,
    #[specta(type = Number)]
    pub deleted_schedule_runs: u64,
    #[specta(type = Number)]
    pub reclaimed_bytes: u64,
    pub footprint_before: StorageFootprint,
    pub footprint_after: StorageFootprint,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct SecretScrubReport {
    #[specta(type = Number)]
    pub messages_scrubbed: u64,
    #[specta(type = Number)]
    pub recaps_scrubbed: u64,
    #[specta(type = Number)]
    pub memory_files_scrubbed: u64,
    #[specta(type = Number)]
    pub total_hits_cleaned: u64,
    #[specta(type = BTreeMap<SecretKind, Number>)]
    pub findings_by_kind: BTreeMap<SecretKind, usize>,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn file_size_or_zero(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

fn dir_size_recursive(dir: &Path) -> u64 {
    if !dir.exists() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            total = total.saturating_add(dir_size_recursive(&path));
        } else if meta.is_file() {
            total = total.saturating_add(meta.len());
        }
    }
    total
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

    let value = bytes as f64;
    if value >= GIB {
        format!("{:.2} GiB", value / GIB)
    } else if value >= MIB {
        format!("{:.2} MiB", value / MIB)
    } else if value >= KIB {
        format!("{:.1} KiB", value / KIB)
    } else {
        format!("{bytes} B")
    }
}

pub fn compute_storage_footprint(state: &AppState) -> StorageFootprint {
    let db_bytes = file_size_or_zero(&state.data_dir.join("seri.db"))
        .saturating_add(file_size_or_zero(&state.data_dir.join("seri.db-wal")))
        .saturating_add(file_size_or_zero(&state.data_dir.join("seri.db-shm")));
    let artifacts_bytes = dir_size_recursive(state.artifacts.root());
    let checkpoints_bytes = dir_size_recursive(state.checkpoints.blobs_dir());
    let total_bytes = db_bytes
        .saturating_add(artifacts_bytes)
        .saturating_add(checkpoints_bytes);

    StorageFootprint {
        db_bytes,
        artifacts_bytes,
        checkpoints_bytes,
        total_bytes,
    }
}

fn collect_active_memory_paths(
    state: &AppState,
    project_id: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let mut seen = BTreeSet::new();
    let mut paths = Vec::new();

    for scope in [MemoryScope::User, MemoryScope::Global] {
        if let Ok(path) = state.memories.path_for(&scope) {
            if seen.insert(path.clone()) {
                paths.push(path);
            }
        }
    }

    if let Some(pid) = project_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Ok(path) = state.memories.path_for(&MemoryScope::Project {
            project_id: pid.to_string(),
        }) {
            if seen.insert(path.clone()) {
                paths.push(path);
            }
        }
    }

    let projects = state
        .db
        .list_projects(true)
        .map_err(|err| err.to_string())?;
    for project in projects {
        if let Ok(path) = state.memories.path_for(&MemoryScope::Project {
            project_id: project.id,
        }) {
            if seen.insert(path.clone()) {
                paths.push(path);
            }
        }
    }

    Ok(paths)
}

fn scan_memory_files(paths: &[PathBuf]) -> Result<(u64, BTreeMap<SecretKind, usize>), String> {
    let mut files_affected = 0u64;
    let mut findings: BTreeMap<SecretKind, usize> = BTreeMap::new();

    for path in paths {
        if !path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(path)
            .map_err(|err| format!("failed to read memory file '{}': {err}", path.display()))?;
        let outcome = redact_text(&raw);
        if !outcome.counts.is_empty() {
            files_affected += 1;
            for (kind, count) in outcome.counts {
                *findings.entry(kind).or_insert(0) += count;
            }
        }
    }

    Ok((files_affected, findings))
}

fn scrub_memory_files(paths: &[PathBuf]) -> Result<(u64, BTreeMap<SecretKind, usize>), String> {
    let mut files_scrubbed = 0u64;
    let mut findings: BTreeMap<SecretKind, usize> = BTreeMap::new();

    for path in paths {
        if !path.is_file() {
            continue;
        }
        let raw = fs::read_to_string(path)
            .map_err(|err| format!("failed to read memory file '{}': {err}", path.display()))?;
        let outcome = redact_text(&raw);
        if !outcome.counts.is_empty() || outcome.text != raw {
            atomic_write(path, outcome.text.as_bytes()).map_err(|err| {
                format!("failed to scrub memory file '{}': {err}", path.display())
            })?;
            files_scrubbed += 1;
            for (kind, count) in outcome.counts {
                *findings.entry(kind).or_insert(0) += count;
            }
        }
    }

    Ok((files_scrubbed, findings))
}

fn check_sqlite_integrity(state: &AppState) -> DiagnosticCheck {
    match state.db.check_integrity() {
        Ok(report) if report.foreign_keys_ok && report.fts5_ok => DiagnosticCheck {
            id: "sqlite-integrity".to_string(),
            title: "SQLite Integrity".to_string(),
            status: DiagnosticStatus::Ok,
            summary: "Foreign keys and messages_fts index verified cleanly.".to_string(),
            details: vec![
                "PRAGMA foreign_key_check: 0 violations".to_string(),
                "messages_fts integrity-check: ok".to_string(),
            ],
            action_hint: None,
        },
        Ok(report) => {
            let mut details = Vec::new();
            if report.foreign_keys_ok {
                details.push("PRAGMA foreign_key_check: ok".to_string());
            } else {
                for err in report.foreign_key_errors {
                    details.push(format!("Foreign key error: {err}"));
                }
            }
            if report.fts5_ok {
                details.push("messages_fts integrity-check: ok".to_string());
            } else if let Some(err) = report.fts5_error {
                details.push(format!("FTS5 integrity error: {err}"));
            }
            DiagnosticCheck {
                id: "sqlite-integrity".to_string(),
                title: "SQLite Integrity".to_string(),
                status: DiagnosticStatus::Fail,
                summary: "Database integrity check reported errors.".to_string(),
                details,
                action_hint: Some("Back up seri.db and inspect corrupted records".to_string()),
            }
        }
        Err(err) => DiagnosticCheck {
            id: "sqlite-integrity".to_string(),
            title: "SQLite Integrity".to_string(),
            status: DiagnosticStatus::Fail,
            summary: "Failed to run SQLite integrity check.".to_string(),
            details: vec![err.to_string()],
            action_hint: None,
        },
    }
}

fn check_credentials(state: &AppState, now: i64) -> DiagnosticCheck {
    let mut keychain_errors = Vec::new();
    if let Err(err) = sync_legacy_credentials(state) {
        keychain_errors.push(err);
    }

    let registry = ProviderRegistry::with_builtins();
    let api_accounts = match state
        .db
        .list_credential_accounts(Some(CredentialAccountKind::ApiKey), None)
    {
        Ok(rows) => rows,
        Err(err) => {
            keychain_errors.push(format!("SQLite credential_accounts: {err}"));
            Vec::new()
        }
    };
    let sub_accounts = match state
        .db
        .list_credential_accounts(Some(CredentialAccountKind::OauthSub), None)
    {
        Ok(rows) => rows,
        Err(err) => {
            keychain_errors.push(format!("SQLite credential_accounts: {err}"));
            Vec::new()
        }
    };

    let mut configured_api_keys = 0usize;
    let mut labels_by_provider: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut has_warning = false;
    let mut action_hint = None;

    for account in &api_accounts {
        let provider_name = provider_display_name(&registry, &account.provider_id);
        match SecretKey::provider_api_key(&account.secret_id)
            .and_then(|key| state.secrets.get(&key))
        {
            Ok(Some(val)) if !val.trim().is_empty() => {
                configured_api_keys += 1;
                labels_by_provider
                    .entry(provider_name)
                    .or_default()
                    .push(account.label.clone());
            }
            Ok(_) => {
                has_warning = true;
                action_hint = Some("Re-add missing API key account in Settings".to_string());
                labels_by_provider
                    .entry(provider_name)
                    .or_default()
                    .push(format!("{} (missing secret)", account.label));
            }
            Err(err) => {
                keychain_errors.push(format!("{provider_name} ({}): {err}", account.label));
            }
        }
    }

    let mut details = Vec::new();
    if configured_api_keys == 0 && labels_by_provider.is_empty() {
        details.push("API keys configured: 0".to_string());
    } else {
        let grouped: Vec<String> = labels_by_provider
            .into_iter()
            .map(|(provider, labels)| format!("{provider} ({})", labels.join(", ")))
            .collect();
        details.push(format!(
            "API keys configured ({configured_api_keys}): {}",
            grouped.join("; ")
        ));
    }

    let mut connected_subscriptions = 0usize;
    let mut seen_services = BTreeSet::new();

    for account in &sub_accounts {
        seen_services.insert(account.provider_id.clone());
        let service = subscription_service_display_name(&account.provider_id);
        let default_tag = if account.is_default { " [default]" } else { "" };
        match state
            .oauth
            .subscription_status_for_slot(&account.provider_id, &account.secret_id)
        {
            Ok(status) if status.connected => {
                connected_subscriptions += 1;
                match status.expires_at_ms {
                    Some(exp) if exp <= now => {
                        has_warning = true;
                        action_hint =
                            Some("Reconnect expired subscription in Settings".to_string());
                        details.push(format!(
                            "{service} ({}){default_tag}: connected (token expired)",
                            account.label
                        ));
                    }
                    Some(exp) if exp <= now.saturating_add(OAUTH_EXPIRING_SOON_MS) => {
                        has_warning = true;
                        let hours = ((exp - now).max(0) / 3_600_000).max(1);
                        details.push(format!(
                            "{service} ({}){default_tag}: connected (expiring within {hours}h)",
                            account.label
                        ));
                    }
                    Some(_) => {
                        details.push(format!(
                            "{service} ({}){default_tag}: connected (token active)",
                            account.label
                        ));
                    }
                    None => {
                        details.push(format!(
                            "{service} ({}){default_tag}: connected",
                            account.label
                        ));
                    }
                }
            }
            Ok(_) => {
                has_warning = true;
                action_hint = Some("Reconnect disconnected subscription in Settings".to_string());
                details.push(format!(
                    "{service} ({}){default_tag}: not connected",
                    account.label
                ));
            }
            Err(err) => {
                keychain_errors.push(format!("{service} ({}): {err}", account.label));
            }
        }
    }

    for (provider_id, label) in [
        (GROK_PROVIDER_ID, "Grok subscription"),
        (CODEX_PROVIDER_ID, "ChatGPT subscription"),
    ] {
        if !seen_services.contains(provider_id) {
            details.push(format!("{label}: not connected"));
        }
    }

    if !keychain_errors.is_empty() {
        details.extend(keychain_errors);
        return DiagnosticCheck {
            id: "credentials".to_string(),
            title: "OS Keychain & Credentials".to_string(),
            status: DiagnosticStatus::Fail,
            summary: "Failed to read one or more credentials from the OS Keychain.".to_string(),
            details,
            action_hint: Some("Check OS Keychain access permissions".to_string()),
        };
    }

    let total_creds = configured_api_keys + connected_subscriptions;
    let (status, summary) = if has_warning {
        (
            DiagnosticStatus::Warn,
            format!(
                "{configured_api_keys} API key(s), {connected_subscriptions} subscription(s) — an account requires attention."
            ),
        )
    } else if total_creds == 0 {
        (
            DiagnosticStatus::Info,
            "No API keys or consumer subscriptions configured yet.".to_string(),
        )
    } else {
        (
            DiagnosticStatus::Ok,
            format!(
                "{configured_api_keys} API key(s) and {connected_subscriptions} OAuth subscription(s) ready."
            ),
        )
    };

    DiagnosticCheck {
        id: "credentials".to_string(),
        title: "OS Keychain & Credentials".to_string(),
        status,
        summary,
        details,
        action_hint,
    }
}

async fn check_local_endpoints(state: &AppState) -> DiagnosticCheck {
    let endpoints = match state.db.list_local_endpoints() {
        Ok(list) => list,
        Err(err) => {
            return DiagnosticCheck {
                id: "local-endpoints".to_string(),
                title: "Local Model Endpoints".to_string(),
                status: DiagnosticStatus::Fail,
                summary: "Failed to load local endpoints.".to_string(),
                details: vec![err.to_string()],
                action_hint: None,
            };
        }
    };

    if endpoints.is_empty() {
        return DiagnosticCheck {
            id: "local-endpoints".to_string(),
            title: "Local Model Endpoints".to_string(),
            status: DiagnosticStatus::Info,
            summary: "No local model endpoints configured.".to_string(),
            details: Vec::new(),
            action_hint: None,
        };
    }

    let enabled_count = endpoints.iter().filter(|e| e.enabled).count();
    if enabled_count == 0 {
        return DiagnosticCheck {
            id: "local-endpoints".to_string(),
            title: "Local Model Endpoints".to_string(),
            status: DiagnosticStatus::Info,
            summary: format!(
                "{} local endpoint(s) configured (all disabled).",
                endpoints.len()
            ),
            details: endpoints
                .iter()
                .map(|ep| format!("{} ({}): disabled", ep.name, ep.base_url))
                .collect(),
            action_hint: None,
        };
    }

    let discovery = tokio::time::timeout(
        LOCAL_DISCOVERY_TIMEOUT,
        state
            .local_runtime
            .discover_all(&state.db, Some(state.secrets.as_ref())),
    )
    .await;

    match discovery {
        Ok(Ok(results)) => {
            let mut online = 0usize;
            let mut offline = 0usize;
            let mut total_models = 0usize;
            let mut details = Vec::new();

            for item in results {
                if !item.endpoint.enabled {
                    details.push(format!(
                        "{} ({}): disabled",
                        item.endpoint.name, item.endpoint.base_url
                    ));
                    continue;
                }
                match item.status {
                    LocalHealthStatus::Online => {
                        online += 1;
                        total_models += item.models.len();
                        details.push(format!(
                            "{} ({}): online, {} model(s)",
                            item.endpoint.name,
                            item.endpoint.base_url,
                            item.models.len()
                        ));
                    }
                    LocalHealthStatus::Offline => {
                        offline += 1;
                        let reason = item.error.as_deref().unwrap_or("unreachable");
                        details.push(format!(
                            "{} ({}): offline ({reason})",
                            item.endpoint.name, item.endpoint.base_url
                        ));
                    }
                }
            }

            let status = if offline > 0 {
                DiagnosticStatus::Warn
            } else {
                DiagnosticStatus::Ok
            };
            let summary = format!(
                "{online}/{enabled_count} enabled endpoint(s) online ({total_models} model(s) discovered)."
            );

            DiagnosticCheck {
                id: "local-endpoints".to_string(),
                title: "Local Model Endpoints".to_string(),
                status,
                summary,
                details,
                action_hint: (offline > 0)
                    .then(|| "Verify local runtime server is running".to_string()),
            }
        }
        Ok(Err(err)) => DiagnosticCheck {
            id: "local-endpoints".to_string(),
            title: "Local Model Endpoints".to_string(),
            status: DiagnosticStatus::Warn,
            summary: "Local endpoint discovery encountered an error.".to_string(),
            details: vec![err.to_string()],
            action_hint: None,
        },
        Err(_) => DiagnosticCheck {
            id: "local-endpoints".to_string(),
            title: "Local Model Endpoints".to_string(),
            status: DiagnosticStatus::Warn,
            summary: format!(
                "Timed out probing {enabled_count} local endpoint(s) after {}s.",
                LOCAL_DISCOVERY_TIMEOUT.as_secs()
            ),
            details: endpoints
                .iter()
                .filter(|ep| ep.enabled)
                .map(|ep| format!("{} ({}): probe timed out", ep.name, ep.base_url))
                .collect(),
            action_hint: Some("Check local runtime responsiveness".to_string()),
        },
    }
}

fn check_extensions_trust(state: &AppState, project_id: Option<&str>) -> DiagnosticCheck {
    let normalized_project = project_id.map(str::trim).filter(|s| !s.is_empty());
    let plugins = match state.plugins.list_plugins(&state.db, normalized_project) {
        Ok(list) => list,
        Err(err) => {
            return DiagnosticCheck {
                id: "extensions-trust".to_string(),
                title: "Plugins, MCP & Hooks Trust".to_string(),
                status: DiagnosticStatus::Fail,
                summary: "Failed to inspect installed plugins.".to_string(),
                details: vec![err.to_string()],
                action_hint: None,
            };
        }
    };

    let enabled_plugins = plugins
        .iter()
        .filter(|p| p.project_enabled.unwrap_or(p.global_enabled))
        .count();

    let target_projects = match normalized_project {
        Some(pid) => match state.db.get_project(pid) {
            Ok(Some(proj)) => vec![proj],
            Ok(None) => Vec::new(),
            Err(err) => {
                return DiagnosticCheck {
                    id: "extensions-trust".to_string(),
                    title: "Plugins, MCP & Hooks Trust".to_string(),
                    status: DiagnosticStatus::Fail,
                    summary: "Failed to load project for trust check.".to_string(),
                    details: vec![err.to_string()],
                    action_hint: None,
                };
            }
        },
        None => state.db.list_projects(false).unwrap_or_default(),
    };

    let mut total_mcp = 0usize;
    let mut unapproved_stdio_mcp = 0usize;
    let mut trusted_hooks = 0usize;
    let mut untrusted_hooks = 0usize;
    let mut modified_hooks = 0usize;
    let mut details = Vec::new();

    details.push(format!(
        "Plugins: {enabled_plugins} enabled / {} installed",
        plugins.len()
    ));

    for project in &target_projects {
        let roots: Vec<PathBuf> = project.roots.iter().map(PathBuf::from).collect();
        let effective =
            match state
                .plugins
                .resolve_effective_extensions(&state.db, &project.id, &roots)
            {
                Ok(ext) => ext,
                Err(_) => continue,
            };

        for spec in &effective.mcp_servers {
            total_mcp += 1;
            if spec.transport.is_stdio() && !is_stdio_approved(&state.db, spec).unwrap_or(false) {
                unapproved_stdio_mcp += 1;
                details.push(format!(
                    "MCP stdio server '{}' in '{}' awaits approval",
                    spec.name, project.name
                ));
            }
        }

        if let Ok(hook_views) = HooksTrustManager::inspect_project_hooks(
            &state.db,
            &project.id,
            &roots,
            &effective.hook_dirs,
        ) {
            for view in hook_views {
                match view.status {
                    HooksTrustStatus::Trusted => {
                        trusted_hooks += 1;
                    }
                    HooksTrustStatus::Untrusted => {
                        untrusted_hooks += 1;
                        details.push(format!(
                            "Untrusted hooks directory in '{}': {}",
                            project.name, view.dir_path
                        ));
                    }
                    HooksTrustStatus::Modified => {
                        modified_hooks += 1;
                        details.push(format!(
                            "Modified hooks directory in '{}' requires re-approval: {}",
                            project.name, view.dir_path
                        ));
                    }
                }
            }
        }
    }

    details.push(format!(
        "MCP servers: {total_mcp} total ({unapproved_stdio_mcp} unapproved stdio)"
    ));
    details.push(format!(
        "Hooks directories: {trusted_hooks} trusted, {untrusted_hooks} untrusted, {modified_hooks} modified"
    ));

    let needs_attention = unapproved_stdio_mcp > 0 || untrusted_hooks > 0 || modified_hooks > 0;
    let status = if needs_attention {
        DiagnosticStatus::Warn
    } else {
        DiagnosticStatus::Ok
    };
    let summary = if needs_attention {
        format!(
            "{enabled_plugins} plugin(s), {total_mcp} MCP server(s), {} hook dir(s) awaiting trust review.",
            untrusted_hooks + modified_hooks
        )
    } else {
        format!(
            "{enabled_plugins} enabled plugin(s), {total_mcp} MCP server(s), {trusted_hooks} trusted hook dir(s)."
        )
    };

    DiagnosticCheck {
        id: "extensions-trust".to_string(),
        title: "Plugins, MCP & Hooks Trust".to_string(),
        status,
        summary,
        details,
        action_hint: needs_attention
            .then(|| "Review pending MCP or Hooks trust in Settings".to_string()),
    }
}

fn check_storage_footprint(footprint: &StorageFootprint) -> DiagnosticCheck {
    DiagnosticCheck {
        id: "storage-footprint".to_string(),
        title: "Storage Footprint".to_string(),
        status: DiagnosticStatus::Ok,
        summary: format!(
            "Total {} across SQLite, artifacts, and checkpoints.",
            format_bytes(footprint.total_bytes)
        ),
        details: vec![
            format!("seri.db (+ WAL/SHM): {}", format_bytes(footprint.db_bytes)),
            format!("artifacts/: {}", format_bytes(footprint.artifacts_bytes)),
            format!(
                "checkpoints/blobs/: {}",
                format_bytes(footprint.checkpoints_bytes)
            ),
        ],
        action_hint: Some("Run Storage GC & Compact DB".to_string()),
    }
}

fn check_residual_secrets(
    state: &AppState,
    project_id: Option<&str>,
) -> Result<(DiagnosticCheck, SecretScanSummary), String> {
    let db_scan = state.db.scan_secrets().map_err(|err| err.to_string())?;
    let memory_paths = collect_active_memory_paths(state, project_id)?;
    let (memory_files_affected, memory_findings) = scan_memory_files(&memory_paths)?;

    let mut combined_findings = db_scan.findings_by_kind.clone();
    for (kind, count) in memory_findings {
        *combined_findings.entry(kind).or_insert(0) += count;
    }

    let total_hits: u64 = combined_findings
        .values()
        .map(|c| u64::try_from(*c).unwrap_or(u64::MAX))
        .sum();

    let summary = SecretScanSummary {
        db_messages_affected: db_scan.messages_scrubbed,
        db_recaps_affected: db_scan.recaps_scrubbed,
        memory_files_affected,
        total_hits,
        findings_by_kind: combined_findings,
    };

    let check = if summary.total_hits == 0 {
        DiagnosticCheck {
            id: "secret-scan".to_string(),
            title: "Residual Secret Scan".to_string(),
            status: DiagnosticStatus::Ok,
            summary: "No residual secrets detected in SQLite or memory files.".to_string(),
            details: vec![
                "SQLite messages & recaps: clean".to_string(),
                format!("Memory files scanned ({}): clean", memory_paths.len()),
            ],
            action_hint: None,
        }
    } else {
        let mut details = vec![
            format!("SQLite messages affected: {}", summary.db_messages_affected),
            format!("SQLite recaps affected: {}", summary.db_recaps_affected),
            format!("Memory files affected: {}", summary.memory_files_affected),
        ];
        for (kind, count) in &summary.findings_by_kind {
            details.push(format!("{kind}: {count}"));
        }
        DiagnosticCheck {
            id: "secret-scan".to_string(),
            title: "Residual Secret Scan".to_string(),
            status: DiagnosticStatus::Warn,
            summary: format!(
                "Detected {} residual secret hit(s) across database and memory files.",
                summary.total_hits
            ),
            details,
            action_hint: Some("Scrub & VACUUM".to_string()),
        }
    };

    Ok((check, summary))
}

fn check_orphan_worktrees(state: &AppState) -> DiagnosticCheck {
    let (active_paths, _) = collect_active_worktree_paths_and_roots(state);
    let orphans = scan_orphan_worktrees(&state.data_dir, &active_paths);
    if orphans.is_empty() {
        DiagnosticCheck {
            id: "worktrees".to_string(),
            title: "Session Git Worktrees".to_string(),
            status: DiagnosticStatus::Ok,
            summary: format!(
                "{} active session worktree(s), 0 orphaned directories.",
                active_paths.len()
            ),
            details: Vec::new(),
            action_hint: None,
        }
    } else {
        let details = orphans
            .iter()
            .map(|o| format!("{}/{}: {}", o.project_id, o.session_id, o.path))
            .collect();
        DiagnosticCheck {
            id: "worktrees".to_string(),
            title: "Session Git Worktrees".to_string(),
            status: DiagnosticStatus::Warn,
            summary: format!(
                "Detected {} orphaned worktree director(y/ies) on disk.",
                orphans.len()
            ),
            details,
            action_hint: Some("Prune orphan worktrees".to_string()),
        }
    }
}

async fn check_acp_runtime(state: &AppState) -> DiagnosticCheck {
    let status = state.acp.status(&state.db).await;
    if !status.binary_found {
        let mut details = vec![status.install_hint.clone()];
        if let Some(err) = status.last_error {
            details.push(err);
        }
        return DiagnosticCheck {
            id: "acp-runtime".to_string(),
            title: "Google Antigravity (ACP)".to_string(),
            status: DiagnosticStatus::Info,
            summary: "Optional `agy` CLI not detected (0 ACP subprocesses running).".to_string(),
            details,
            action_hint: Some("Install `agy` or set path in Settings → Subscriptions".to_string()),
        };
    }

    let mut details = Vec::new();
    if let Some(path) = status.binary_path {
        details.push(format!("Binary: {path}"));
    }
    if let Some(ver) = status.version.as_deref() {
        details.push(format!("Version: {ver}"));
    }
    details.push(format!(
        "Process state: {} · Cached models: {}",
        if status.running {
            "running"
        } else {
            "idle (lazy)"
        },
        status.cached_model_count
    ));
    if let Some(err) = status.last_error.as_deref() {
        details.push(format!("Last error: {err}"));
    }

    let check_status = if status.last_error.is_some() {
        DiagnosticStatus::Warn
    } else {
        DiagnosticStatus::Ok
    };
    let summary = format!(
        "Detected `agy`{} ({} cached model(s)).",
        status
            .version
            .as_deref()
            .map(|v| format!(" {v}"))
            .unwrap_or_default(),
        status.cached_model_count
    );

    DiagnosticCheck {
        id: "acp-runtime".to_string(),
        title: "Google Antigravity (ACP)".to_string(),
        status: check_status,
        summary,
        details,
        action_hint: status
            .last_error
            .map(|_| "Reconnect Google Antigravity in Settings → Subscriptions".to_string()),
    }
}

async fn check_lsp_servers(state: &AppState) -> DiagnosticCheck {
    let status = state.lsp.status().await;
    let detected: Vec<_> = status.servers.iter().filter(|s| s.binary_found).collect();

    let mut details = Vec::new();
    for server in &status.servers {
        if server.binary_found {
            let ver = server
                .version
                .as_deref()
                .map(|v| format!(" ({v})"))
                .unwrap_or_default();
            let active = if server.active_instances > 0 {
                format!(" · {} running", server.active_instances)
            } else {
                String::new()
            };
            details.push(format!("{}: detected{ver}{active}", server.display_name));
        } else {
            details.push(format!(
                "{}: not installed ({})",
                server.display_name, server.install_hint
            ));
        }
    }

    if !status.enabled {
        return DiagnosticCheck {
            id: "lsp-servers".to_string(),
            title: "Code Intelligence (LSP)".to_string(),
            status: DiagnosticStatus::Info,
            summary: format!(
                "Disabled in Settings ({}/{} server(s) detected, {} active).",
                detected.len(),
                status.servers.len(),
                status.active_server_count
            ),
            details,
            action_hint: Some("Enable LSP in Settings → Code Intelligence".to_string()),
        };
    }

    let check_status = if detected.is_empty() {
        DiagnosticStatus::Info
    } else {
        DiagnosticStatus::Ok
    };
    let summary = if detected.is_empty() {
        "No local LSP servers detected (0 subprocesses running).".to_string()
    } else {
        format!(
            "{}/{} language server(s) detected · {} active process(es) (lazy).",
            detected.len(),
            status.servers.len(),
            status.active_server_count
        )
    };

    DiagnosticCheck {
        id: "lsp-servers".to_string(),
        title: "Code Intelligence (LSP)".to_string(),
        status: check_status,
        summary,
        details,
        action_hint: detected.is_empty().then(|| {
            "Install rust-analyzer, typescript-language-server, pyright, gopls, or clangd"
                .to_string()
        }),
    }
}

async fn check_browser_cdp(state: &AppState) -> DiagnosticCheck {
    let status = state.browser.status().await;
    let mut details = Vec::new();
    if let (Some(kind), Some(path)) = (status.browser_kind, status.binary_path.as_deref()) {
        details.push(format!("Browser: {} ({path})", kind.display_name()));
    } else {
        details.push(status.install_hint.clone());
    }
    details.push(format!(
        "Mode: {} · Localhost: {} · Active sessions: {}",
        if status.headless {
            "headless"
        } else {
            "visible"
        },
        if status.allow_localhost {
            "allowed"
        } else {
            "blocked"
        },
        status.active_sessions.len()
    ));

    if !status.enabled {
        return DiagnosticCheck {
            id: "browser-cdp".to_string(),
            title: "Native Browser (CDP)".to_string(),
            status: DiagnosticStatus::Info,
            summary: format!(
                "Disabled in Settings ({} active session(s)).",
                status.active_sessions.len()
            ),
            details,
            action_hint: Some("Enable Native Browser in Settings → Browser".to_string()),
        };
    }

    if !status.binary_found {
        return DiagnosticCheck {
            id: "browser-cdp".to_string(),
            title: "Native Browser (CDP)".to_string(),
            status: DiagnosticStatus::Info,
            summary: "No local Chromium browser detected (0 browser processes running)."
                .to_string(),
            details,
            action_hint: Some(
                "Install Edge, Chrome, Brave, or set path in Settings → Browser".to_string(),
            ),
        };
    }

    let browser_name = status
        .browser_kind
        .map(|k| k.display_name())
        .unwrap_or("Chromium");
    DiagnosticCheck {
        id: "browser-cdp".to_string(),
        title: "Native Browser (CDP)".to_string(),
        status: DiagnosticStatus::Ok,
        summary: format!(
            "Detected {browser_name} · {} active session(s) (ephemeral profile, lazy).",
            status.active_sessions.len()
        ),
        details,
        action_hint: None,
    }
}

fn check_native_terminal(state: &AppState) -> DiagnosticCheck {
    let cfg = crate::terminal::load_terminal_config(&state.db);
    let shells = state
        .terminals
        .list_available_shells(cfg!(windows), cfg.custom_shell.as_ref());
    let active_terminals = state.terminals.list(None);
    let alive_count = active_terminals
        .iter()
        .filter(|m| m.activity.is_alive())
        .count();
    let sandbox = seri_terminal::sandbox::detect_sandbox_capabilities();

    let mut details = vec![
        format!("Detected shells: {}", shells.len()),
        format!(
            "Active PTYs: {} running ({} retained)",
            alive_count,
            active_terminals.len()
        ),
        format!(
            "OS containment ({}): {}",
            sandbox.mechanism, sandbox.summary
        ),
    ];
    for shell in shells.iter().take(6) {
        details.push(format!(
            "Shell: {} ({}) -> {}",
            shell.label, shell.id, shell.executable
        ));
    }

    if !cfg.enabled {
        return DiagnosticCheck {
            id: "native-terminal".to_string(),
            title: "Native Integrated Terminal".to_string(),
            status: DiagnosticStatus::Info,
            summary: format!(
                "Disabled in Settings ({} detected shell(s), {} active PTY(s)).",
                shells.len(),
                alive_count
            ),
            details,
            action_hint: Some("Enable Native Terminal in Settings → Tools → Terminal".to_string()),
        };
    }

    if shells.is_empty() {
        return DiagnosticCheck {
            id: "native-terminal".to_string(),
            title: "Native Integrated Terminal".to_string(),
            status: DiagnosticStatus::Warn,
            summary: "No compatible host shell detected.".to_string(),
            details,
            action_hint: Some(
                "Configure a custom shell path in Settings → Tools → Terminal".to_string(),
            ),
        };
    }

    let default_label = cfg
        .default_shell_id
        .as_deref()
        .and_then(|id| shells.iter().find(|s| s.id == id))
        .or_else(|| shells.iter().find(|s| s.is_os_default))
        .or_else(|| shells.first())
        .map(|s| s.label.as_str())
        .unwrap_or("Host shell");

    DiagnosticCheck {
        id: "native-terminal".to_string(),
        title: "Native Integrated Terminal".to_string(),
        status: DiagnosticStatus::Ok,
        summary: format!(
            "{} shell(s) detected (default: {default_label}) · {} active PTY(s) · {}.",
            shells.len(),
            alive_count,
            sandbox.mechanism
        ),
        details,
        action_hint: None,
    }
}

pub async fn run_diagnostics_impl(
    state: &AppState,
    project_id: Option<&str>,
) -> Result<DiagnosticsReport, String> {
    let checked_at_ms = now_ms();
    let sqlite_check = check_sqlite_integrity(state);
    let credentials_check = check_credentials(state, checked_at_ms);
    let (local_check, acp_check, lsp_check, browser_check) = tokio::join!(
        check_local_endpoints(state),
        check_acp_runtime(state),
        check_lsp_servers(state),
        check_browser_cdp(state),
    );
    let terminal_check = check_native_terminal(state);
    let extensions_check = check_extensions_trust(state, project_id);
    let worktrees_check = check_orphan_worktrees(state);
    let storage = compute_storage_footprint(state);
    let storage_check = check_storage_footprint(&storage);
    let (secret_check, secret_scan) = check_residual_secrets(state, project_id)?;

    Ok(DiagnosticsReport {
        checked_at_ms,
        checks: vec![
            sqlite_check,
            credentials_check,
            local_check,
            acp_check,
            lsp_check,
            browser_check,
            terminal_check,
            extensions_check,
            worktrees_check,
            storage_check,
            secret_check,
        ],
        storage,
        secret_scan,
    })
}

pub fn run_storage_gc_impl(state: &AppState) -> Result<StorageGcReport, String> {
    let footprint_before = compute_storage_footprint(state);

    let deleted_blobs = state
        .checkpoints
        .gc_orphan_blobs()
        .map_err(|err| err.to_string())?;
    let deleted_artifacts = state
        .artifacts
        .gc_orphan_artifacts(&state.db)
        .map_err(|err| err.to_string())?;
    let deleted_schedule_runs =
        prune_old_runs(&state.db, now_ms()).map_err(|err| err.to_string())?;
    let _ = state.trajectories.prune_now(now_ms(), None);

    state
        .db
        .vacuum_and_checkpoint()
        .map_err(|err| err.to_string())?;

    let footprint_after = compute_storage_footprint(state);
    let reclaimed_bytes = footprint_before
        .total_bytes
        .saturating_sub(footprint_after.total_bytes);

    Ok(StorageGcReport {
        deleted_blobs: u64::try_from(deleted_blobs).unwrap_or(u64::MAX),
        deleted_artifacts: u64::try_from(deleted_artifacts).unwrap_or(u64::MAX),
        deleted_schedule_runs: u64::try_from(deleted_schedule_runs).unwrap_or(u64::MAX),
        reclaimed_bytes,
        footprint_before,
        footprint_after,
    })
}

pub fn run_secret_scrub_impl(state: &AppState) -> Result<SecretScrubReport, String> {
    let db_report = state.db.scrub_secrets().map_err(|err| err.to_string())?;
    let memory_paths = collect_active_memory_paths(state, None)?;
    let (memory_files_scrubbed, memory_findings) = scrub_memory_files(&memory_paths)?;

    let mut findings_by_kind = db_report.findings_by_kind;
    for (kind, count) in memory_findings {
        *findings_by_kind.entry(kind).or_insert(0) += count;
    }

    let total_hits_cleaned: u64 = findings_by_kind
        .values()
        .map(|c| u64::try_from(*c).unwrap_or(u64::MAX))
        .sum();

    Ok(SecretScrubReport {
        messages_scrubbed: db_report.messages_scrubbed,
        recaps_scrubbed: db_report.recaps_scrubbed,
        memory_files_scrubbed,
        total_hits_cleaned,
        findings_by_kind,
    })
}

pub fn get_trajectory_config_impl(state: &AppState) -> TrajectoryConfig {
    state.trajectories.config()
}

pub fn set_trajectory_config_impl(
    state: &AppState,
    config: TrajectoryConfig,
) -> Result<TrajectoryConfig, String> {
    state.trajectories.set_config(config)
}

pub fn get_trajectory_stats_impl(state: &AppState) -> Result<TrajectoryStats, String> {
    state.trajectories.flush_blocking_if_outside_runtime();
    state.db.trajectory_stats().map_err(|err| err.to_string())
}

pub fn export_trajectories_jsonl_impl(
    state: &AppState,
    project_id: Option<&str>,
) -> Result<String, String> {
    state.trajectories.flush_blocking_if_outside_runtime();
    state
        .db
        .export_trajectory_events_jsonl(project_id, None)
        .map_err(|err| err.to_string())
}

pub fn clear_trajectories_impl(state: &AppState) -> Result<u32, String> {
    state.trajectories.flush_blocking_if_outside_runtime();
    let deleted = state
        .db
        .clear_trajectory_events()
        .map_err(|err| err.to_string())?;
    Ok(u32::try_from(deleted).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rusqlite::{params, Connection};
    use seri_storage::models::{
        CheckpointEntryState, CheckpointKind, CreateSessionInput, NewCheckpointEntry,
        NewCheckpointInput, GENERAL_PROJECT_ID,
    };
    use seri_storage::secrets::MemorySecretStore;
    use tempfile::tempdir;

    use super::*;

    fn test_state() -> (tempfile::TempDir, AppState) {
        let dir = tempdir().unwrap();
        let state = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        (dir, state)
    }

    #[tokio::test]
    async fn diagnostics_passes_sqlite_fk_and_fts5_integrity_on_fresh_state() {
        let (_dir, state) = test_state();

        let report = run_diagnostics_impl(&state, Some(GENERAL_PROJECT_ID))
            .await
            .unwrap();
        assert_eq!(report.checks.len(), 11);
        assert!(report.checks.iter().any(|c| c.id == "acp-runtime"));
        assert!(report.checks.iter().any(|c| c.id == "lsp-servers"));
        assert!(report.checks.iter().any(|c| c.id == "browser-cdp"));
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "native-terminal" && c.status == DiagnosticStatus::Ok));
        assert!(report
            .checks
            .iter()
            .any(|c| c.id == "worktrees" && c.status == DiagnosticStatus::Ok));

        let sqlite = report
            .checks
            .iter()
            .find(|c| c.id == "sqlite-integrity")
            .unwrap();
        assert_eq!(sqlite.status, DiagnosticStatus::Ok);

        let secrets = report
            .checks
            .iter()
            .find(|c| c.id == "secret-scan")
            .unwrap();
        assert_eq!(secrets.status, DiagnosticStatus::Ok);
        assert_eq!(report.secret_scan.total_hits, 0);
        assert!(report.storage.db_bytes > 0);
    }

    #[tokio::test]
    async fn diagnostics_detects_and_scrubs_residual_secrets_in_sqlite_and_user_memory() {
        let (dir, state) = test_state();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("Leak test".to_string()),
            })
            .unwrap();

        let raw_ghp = "ghp_1234567890abcdefghijklmnopWXYZ";
        let raw_anthropic = "sk-ant-api03-1234567890abcdefghijklmnopqrstuvwxyzABCD";

        // Seed an unredacted row directly in SQLite (simulating legacy pre-redaction data).
        {
            let conn = Connection::open(dir.path().join("seri.db")).unwrap();
            let raw_json = serde_json::json!({
                "role": "user",
                "parts": [{ "type": "text", "text": format!("Leaked token {raw_ghp}") }]
            })
            .to_string();
            conn.execute(
                "INSERT INTO messages (session_id, seq, role, json, search_text, created_at_ms)
                 VALUES (?1, 0, 'user', ?2, ?3, 1000)",
                params![session.id, raw_json, format!("Leaked token {raw_ghp}")],
            )
            .unwrap();
        }

        // Seed an unredacted secret directly in USER.md on disk.
        let user_md = state.memories.path_for(&MemoryScope::User).unwrap();
        fs::create_dir_all(user_md.parent().unwrap()).unwrap();
        fs::write(
            &user_md,
            format!("- [2026-04-01] API key {raw_anthropic}\n"),
        )
        .unwrap();

        let before = run_diagnostics_impl(&state, Some(GENERAL_PROJECT_ID))
            .await
            .unwrap();
        let secret_check_before = before
            .checks
            .iter()
            .find(|c| c.id == "secret-scan")
            .unwrap();
        assert_eq!(secret_check_before.status, DiagnosticStatus::Warn);
        assert_eq!(
            secret_check_before.action_hint.as_deref(),
            Some("Scrub & VACUUM")
        );
        assert_eq!(before.secret_scan.db_messages_affected, 1);
        assert_eq!(before.secret_scan.memory_files_affected, 1);
        assert!(before.secret_scan.total_hits >= 2);

        let scrub = run_secret_scrub_impl(&state).unwrap();
        assert_eq!(scrub.messages_scrubbed, 1);
        assert_eq!(scrub.memory_files_scrubbed, 1);
        assert!(scrub.total_hits_cleaned >= 2);

        let user_md_after = fs::read_to_string(&user_md).unwrap();
        assert!(!user_md_after.contains(raw_anthropic));
        assert!(user_md_after.contains("[redacted:anthropic-key:"));

        let after = run_diagnostics_impl(&state, Some(GENERAL_PROJECT_ID))
            .await
            .unwrap();
        let secret_check_after = after.checks.iter().find(|c| c.id == "secret-scan").unwrap();
        assert_eq!(secret_check_after.status, DiagnosticStatus::Ok);
        assert_eq!(after.secret_scan.total_hits, 0);
        assert!(state
            .db
            .search_messages(None, raw_ghp, 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn storage_gc_removes_orphan_blobs_and_artifacts_while_preserving_referenced_ones() {
        let (_dir, state) = test_state();
        let session = state
            .db
            .create_session(CreateSessionInput {
                project_id: GENERAL_PROJECT_ID.to_string(),
                title: Some("GC test".to_string()),
            })
            .unwrap();

        // Store one referenced checkpoint blob and one orphan checkpoint blob.
        let keep_hash = state
            .checkpoints
            .store_blob(b"referenced checkpoint data")
            .unwrap();
        let orphan_hash = state
            .checkpoints
            .store_blob(b"orphan checkpoint data")
            .unwrap();
        state
            .db
            .insert_checkpoint(NewCheckpointInput {
                session_id: session.id.clone(),
                project_id: GENERAL_PROJECT_ID.to_string(),
                kind: CheckpointKind::Mutation,
                tool_name: "write_file".to_string(),
                summary: "keep blob".to_string(),
                entries: vec![NewCheckpointEntry {
                    path: "/workspace/a.txt".to_string(),
                    state: CheckpointEntryState::Present,
                    blake3_hash: Some(keep_hash.clone()),
                    bytes: Some(26),
                }],
            })
            .unwrap();

        // Store one referenced artifact and create one orphan artifact file on disk.
        let png_bytes = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x01];
        let keep_artifact = state
            .artifacts
            .store_bytes(&state.db, &session.id, "image/png", &png_bytes)
            .unwrap();
        let orphan_artifact_dir = state.artifacts.root().join("orphan-session");
        fs::create_dir_all(&orphan_artifact_dir).unwrap();
        let orphan_artifact_path = orphan_artifact_dir.join("stale.png");
        fs::write(&orphan_artifact_path, vec![0xAB; 4096]).unwrap();

        let gc = run_storage_gc_impl(&state).unwrap();
        assert_eq!(gc.deleted_blobs, 1);
        assert_eq!(gc.deleted_artifacts, 1);

        assert!(state.checkpoints.blob_path(&keep_hash).unwrap().exists());
        assert!(!state.checkpoints.blob_path(&orphan_hash).unwrap().exists());
        assert!(!orphan_artifact_path.exists());
        let (_mime, loaded) = state
            .artifacts
            .read_artifact(&state.db, &session.id, &keep_artifact.sha256)
            .unwrap();
        assert_eq!(loaded, png_bytes);
    }

    #[tokio::test]
    async fn diagnostics_reports_all_multi_account_api_keys_and_subscriptions_without_leaking_secrets(
    ) {
        let (_dir, state) = test_state();
        let secret_1 = "sk-or-v1-supersecret-diagnostic-111111";
        let secret_2 = "sk-or-v1-supersecret-diagnostic-222222";
        let secret_3 = "sk-ant-supersecret-diagnostic-333333";

        crate::credentials::add_api_key_account_impl(
            &state,
            "openrouter",
            Some("Personal"),
            secret_1,
            true,
        )
        .await
        .unwrap();
        crate::credentials::add_api_key_account_impl(
            &state,
            "openrouter",
            Some("Work"),
            secret_2,
            true,
        )
        .await
        .unwrap();
        crate::credentials::add_api_key_account_impl(
            &state,
            "anthropic",
            Some("Primary"),
            secret_3,
            true,
        )
        .await
        .unwrap();

        let future_exp = now_ms() + (72 * 60 * 60 * 1_000);
        for (provider, label, token) in [
            (CODEX_PROVIDER_ID, "ChatGPT Personal", "codex-secret-tok-1"),
            (CODEX_PROVIDER_ID, "ChatGPT Work", "codex-secret-tok-2"),
            (GROK_PROVIDER_ID, "Grok Main", "grok-secret-tok-1"),
        ] {
            let id = uuid::Uuid::new_v4().to_string();
            let secret_id = format!("{provider}.{id}");
            state
                .oauth
                .save_grant_for_slot(
                    &secret_id,
                    &seri_providers::OAuthGrant {
                        access_token: token.to_string(),
                        refresh_token: Some(format!("rt-{token}")),
                        obtained_at_ms: now_ms(),
                        expires_at_ms: Some(future_exp),
                        scope: None,
                        account_id: Some(format!("acct_{label}")),
                        plan_type: None,
                    },
                )
                .unwrap();
            state
                .db
                .create_credential_account(seri_storage::models::CreateCredentialAccountInput {
                    id: Some(id),
                    kind: CredentialAccountKind::OauthSub,
                    provider_id: provider.to_string(),
                    label: label.to_string(),
                    secret_id,
                    masked_hint: None,
                    is_default: false,
                })
                .unwrap();
        }

        let report = run_diagnostics_impl(&state, Some(GENERAL_PROJECT_ID))
            .await
            .unwrap();
        let cred_check = report
            .checks
            .iter()
            .find(|c| c.id == "credentials")
            .unwrap();
        assert_eq!(cred_check.status, DiagnosticStatus::Ok);
        assert!(cred_check
            .summary
            .contains("3 API key(s) and 3 OAuth subscription(s) ready"));

        let joined = format!(
            "{} | {}",
            cred_check.summary,
            cred_check.details.join(" | ")
        );
        assert!(joined.contains("ChatGPT (ChatGPT Personal)"));
        assert!(joined.contains("ChatGPT (ChatGPT Work)"));
        assert!(joined.contains("Grok (Grok Main)"));
        assert!(joined.contains("Personal"));
        assert!(joined.contains("Work"));
        assert!(joined.contains("Primary"));

        for secret in [
            secret_1,
            secret_2,
            secret_3,
            "codex-secret-tok-1",
            "codex-secret-tok-2",
            "grok-secret-tok-1",
        ] {
            assert!(
                !joined.contains(secret),
                "diagnostics leaked secret {secret}"
            );
        }
    }

    #[tokio::test]
    async fn lsp_config_persists_across_app_state_restart_with_zero_spawned_servers() {
        let (dir, state) = test_state();
        let initial = state.lsp.status().await;
        assert!(initial.enabled);
        assert!(initial.auto_diagnostics);
        assert_eq!(initial.active_server_count, 0);
        assert_eq!(initial.servers.len(), 5);

        let mut overrides = BTreeMap::new();
        overrides.insert(
            seri_tools::LspLanguage::Rust,
            "  /custom/bin/rust-analyzer  ".to_string(),
        );
        let updated = crate::commands::update_lsp_config_impl(
            &state,
            seri_tools::LspConfig {
                enabled: false,
                auto_diagnostics: false,
                binary_overrides: overrides,
            },
        )
        .await
        .unwrap();
        assert!(!updated.enabled);
        assert!(!updated.auto_diagnostics);
        assert_eq!(updated.active_server_count, 0);
        let rust_server = updated
            .servers
            .iter()
            .find(|s| s.language == seri_tools::LspLanguage::Rust)
            .unwrap();
        assert_eq!(
            rust_server.custom_binary_path.as_deref(),
            Some("/custom/bin/rust-analyzer")
        );

        let reloaded = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let reloaded_cfg = reloaded.lsp.config();
        assert!(!reloaded_cfg.enabled);
        assert!(!reloaded_cfg.auto_diagnostics);
        assert_eq!(
            reloaded_cfg
                .binary_overrides
                .get(&seri_tools::LspLanguage::Rust)
                .map(String::as_str),
            Some("/custom/bin/rust-analyzer")
        );
        assert_eq!(reloaded.lsp.active_server_count().await, 0);
    }

    #[tokio::test]
    async fn browser_config_persists_across_app_state_restart_with_zero_spawned_sessions() {
        let (dir, state) = test_state();
        let initial = state.browser.status().await;
        assert!(initial.enabled);
        assert!(initial.headless);
        assert!(initial.allow_localhost);
        assert_eq!(
            initial.profile_mode,
            seri_tools::BrowserProfileMode::Persistent
        );
        assert!(initial.persistent_profile_path.is_some());
        assert!(!initial.persistent_profile_has_data);
        assert!(initial.active_sessions.is_empty());

        let updated = crate::commands::update_browser_config_impl(
            &state,
            seri_tools::BrowserConfig {
                enabled: true,
                headless: false,
                allow_localhost: false,
                profile_mode: seri_tools::BrowserProfileMode::Ephemeral,
                custom_binary_path: Some("  /custom/bin/chromium  ".to_string()),
            },
        )
        .await
        .unwrap();
        assert!(!updated.headless);
        assert!(!updated.allow_localhost);
        assert_eq!(
            updated.profile_mode,
            seri_tools::BrowserProfileMode::Ephemeral
        );
        assert_eq!(
            updated.custom_binary_path.as_deref(),
            Some("/custom/bin/chromium")
        );
        assert!(updated.active_sessions.is_empty());

        let profile_dir = dir.path().join("browser-profile");
        std::fs::create_dir_all(&profile_dir).unwrap();
        std::fs::write(profile_dir.join("Cookies"), b"test").unwrap();
        assert!(state.browser.status().await.persistent_profile_has_data);
        let cleared = crate::commands::clear_browser_profile_data_impl(&state)
            .await
            .unwrap();
        assert!(!cleared.persistent_profile_has_data);
        assert!(!profile_dir.exists());

        let reloaded = AppState::init_with_secrets(
            dir.path().to_path_buf(),
            Arc::new(MemorySecretStore::new()),
        )
        .unwrap();
        let cfg = reloaded.browser.config();
        assert!(cfg.enabled);
        assert!(!cfg.headless);
        assert!(!cfg.allow_localhost);
        assert_eq!(
            cfg.custom_binary_path.as_deref(),
            Some("/custom/bin/chromium")
        );
        assert_eq!(reloaded.browser.active_session_count().await, 0);
    }
}
