use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::Mutex as AsyncMutex;
use tokio_util::sync::CancellationToken;

use crate::error::ToolError;
use crate::lsp::client::{FileDiskStamp, LspClient, DEFAULT_LSP_REQUEST_TIMEOUT};
use crate::lsp::types::{
    LspConfig, LspDiagnostic, LspLanguage, LspLocation, LspServerStatusView, LspStatusOverview,
    DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS,
};

const LSP_IDLE_REAPER_TIMEOUT_MS: u64 = 10 * 60 * 1_000;
const LSP_IDLE_REAPER_POLL: Duration = Duration::from_secs(30);
const LSP_VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const LSP_PROBE_CACHE_TTL: Duration = Duration::from_secs(60);

struct ManagedLspInstance {
    client: LspClient,
    last_used_ms: AtomicU64,
}

impl ManagedLspInstance {
    fn touch(&self) {
        self.last_used_ms.store(now_ms_u64(), Ordering::SeqCst);
    }

    fn idle_ms(&self) -> u64 {
        now_ms_u64().saturating_sub(self.last_used_ms.load(Ordering::SeqCst))
    }
}

struct CachedBinaryLookup {
    resolved: Option<PathBuf>,
    checked_at: Instant,
}

struct CachedVersionProbe {
    binary_path: Option<PathBuf>,
    version: Option<String>,
    checked_at: Instant,
}

type LspInstanceKey = (PathBuf, LspLanguage);
type BinaryCacheKey = (LspLanguage, Option<String>);
type SpawnLockMap = HashMap<LspInstanceKey, Arc<AsyncMutex<()>>>;

struct LspManagerInner {
    config: RwLock<LspConfig>,
    instances: AsyncMutex<HashMap<LspInstanceKey, Arc<ManagedLspInstance>>>,
    spawn_locks: StdMutex<SpawnLockMap>,
    binary_cache: StdMutex<HashMap<BinaryCacheKey, CachedBinaryLookup>>,
    version_cache: StdMutex<HashMap<BinaryCacheKey, CachedVersionProbe>>,
    reaper_started: AtomicBool,
}

#[derive(Clone)]
pub struct LspManager {
    inner: Arc<LspManagerInner>,
}

impl Default for LspManager {
    fn default() -> Self {
        Self::new(LspConfig::default())
    }
}

impl LspManager {
    pub fn new(config: LspConfig) -> Self {
        Self {
            inner: Arc::new(LspManagerInner {
                config: RwLock::new(config),
                instances: AsyncMutex::new(HashMap::new()),
                spawn_locks: StdMutex::new(HashMap::new()),
                binary_cache: StdMutex::new(HashMap::new()),
                version_cache: StdMutex::new(HashMap::new()),
                reaper_started: AtomicBool::new(false),
            }),
        }
    }

    pub fn config(&self) -> LspConfig {
        self.inner
            .config
            .read()
            .expect("lsp config read lock")
            .clone()
    }

    pub async fn set_config(&self, next: LspConfig) {
        let prev = {
            let mut guard = self.inner.config.write().expect("lsp config write lock");
            let prev = guard.clone();
            *guard = next.clone();
            prev
        };

        self.invalidate_probe_caches();

        if !next.enabled {
            self.shutdown_all().await;
            return;
        }

        // Shutdown only servers whose binary override changed.
        let mut to_shutdown = Vec::new();
        {
            let mut map = self.inner.instances.lock().await;
            let keys: Vec<_> = map
                .keys()
                .filter(|(_, lang)| {
                    prev.binary_overrides.get(lang) != next.binary_overrides.get(lang)
                })
                .cloned()
                .collect();
            for key in keys {
                if let Some(entry) = map.remove(&key) {
                    to_shutdown.push(entry);
                }
            }
        }
        for entry in to_shutdown {
            entry.client.shutdown();
        }
    }

    fn invalidate_probe_caches(&self) {
        if let Ok(mut cache) = self.inner.binary_cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = self.inner.version_cache.lock() {
            cache.clear();
        }
    }

    fn spawn_lock_for(&self, key: &(PathBuf, LspLanguage)) -> Arc<AsyncMutex<()>> {
        let mut locks = self.inner.spawn_locks.lock().expect("lsp spawn_locks lock");
        Arc::clone(
            locks
                .entry(key.clone())
                .or_insert_with(|| Arc::new(AsyncMutex::new(()))),
        )
    }

    pub(crate) fn resolve_binary_cached(
        &self,
        language: LspLanguage,
        custom_override: Option<&str>,
    ) -> Option<PathBuf> {
        self.resolve_binary_cached_with(language, custom_override, resolve_binary_for_language)
    }

    pub(crate) fn resolve_binary_cached_with<F>(
        &self,
        language: LspLanguage,
        custom_override: Option<&str>,
        resolver: F,
    ) -> Option<PathBuf>
    where
        F: FnOnce(LspLanguage, Option<&str>) -> Option<PathBuf>,
    {
        let normalized_custom = normalized_override(custom_override);
        let key = (language, normalized_custom.clone());

        if let Ok(cache) = self.inner.binary_cache.lock() {
            if let Some(entry) = cache.get(&key) {
                if entry.checked_at.elapsed() < LSP_PROBE_CACHE_TTL {
                    return entry.resolved.clone();
                }
            }
        }

        let resolved = resolver(language, normalized_custom.as_deref());
        if let Ok(mut cache) = self.inner.binary_cache.lock() {
            cache.insert(
                key,
                CachedBinaryLookup {
                    resolved: resolved.clone(),
                    checked_at: Instant::now(),
                },
            );
        }
        resolved
    }

    pub async fn active_server_count(&self) -> u32 {
        let map = self.inner.instances.lock().await;
        let count = map.values().filter(|e| e.client.is_alive()).count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    pub async fn status(&self) -> LspStatusOverview {
        let cfg = self.config();
        let active_by_lang: HashMap<LspLanguage, u32> = {
            let map = self.inner.instances.lock().await;
            let mut counts = HashMap::new();
            for ((_, lang), entry) in map.iter() {
                if entry.client.is_alive() {
                    *counts.entry(*lang).or_insert(0) += 1;
                }
            }
            counts
        };

        let probes = LspLanguage::ALL.iter().copied().map(|lang| {
            let custom = normalized_override(cfg.binary_overrides.get(&lang).map(String::as_str));
            let active_instances = active_by_lang.get(&lang).copied().unwrap_or(0);
            let manager = self.clone();
            async move {
                let key = (lang, custom.clone());
                let cached = manager.inner.version_cache.lock().ok().and_then(|cache| {
                    cache
                        .get(&key)
                        .filter(|entry| entry.checked_at.elapsed() < LSP_PROBE_CACHE_TTL)
                        .map(|entry| (entry.binary_path.clone(), entry.version.clone()))
                });

                let (resolved, version) = if let Some(hit) = cached {
                    hit
                } else {
                    let mut resolved = manager.resolve_binary_cached(lang, custom.as_deref());
                    let version = match &resolved {
                        Some(path) => match probe_lsp_version(path).await {
                            VersionProbe::Valid(ver) => ver,
                            VersionProbe::MissingShim => {
                                resolved = None;
                                if let Ok(mut bin_cache) = manager.inner.binary_cache.lock() {
                                    bin_cache.insert(
                                        key.clone(),
                                        CachedBinaryLookup {
                                            resolved: None,
                                            checked_at: Instant::now(),
                                        },
                                    );
                                }
                                None
                            }
                        },
                        None => None,
                    };

                    let current_custom = normalized_override(
                        manager
                            .config()
                            .binary_overrides
                            .get(&lang)
                            .map(String::as_str),
                    );
                    if current_custom == custom {
                        if let Ok(mut ver_cache) = manager.inner.version_cache.lock() {
                            ver_cache.insert(
                                key,
                                CachedVersionProbe {
                                    binary_path: resolved.clone(),
                                    version: version.clone(),
                                    checked_at: Instant::now(),
                                },
                            );
                        }
                    }

                    (resolved, version)
                };

                LspServerStatusView {
                    language: lang,
                    display_name: lang.display_name().to_string(),
                    binary_found: resolved.is_some(),
                    binary_path: resolved.map(|p| p.to_string_lossy().to_string()),
                    custom_binary_path: custom,
                    version,
                    active_instances,
                    install_hint: lang.install_hint().to_string(),
                }
            }
        });
        let servers: Vec<LspServerStatusView> = futures_util::future::join_all(probes).await;
        let total_active: u32 = servers.iter().map(|s| s.active_instances).sum();

        LspStatusOverview {
            enabled: cfg.enabled,
            auto_diagnostics: cfg.auto_diagnostics,
            active_server_count: total_active,
            servers,
        }
    }

    /// Post-edit convenience hook: silently returns `None` if LSP or auto-diagnostics is disabled,
    /// the file extension has no language mapping, or no language server is installed.
    pub async fn post_edit_diagnostics(
        &self,
        workspace_root: &Path,
        file_path: &Path,
        wait_timeout: Option<Duration>,
        cancel: &CancellationToken,
    ) -> Option<(String, Vec<LspDiagnostic>)> {
        let cfg = self.config();
        if !cfg.enabled || !cfg.auto_diagnostics {
            return None;
        }
        let language = LspLanguage::from_path(file_path)?;
        let disk_stamp = tokio::fs::metadata(file_path)
            .await
            .ok()
            .map(|meta| FileDiskStamp::from_metadata(&meta));
        let text = tokio::fs::read_to_string(file_path).await.ok()?;
        let client = self
            .get_or_spawn_client(workspace_root, language)
            .await
            .ok()??;
        let timeout = wait_timeout
            .unwrap_or_else(|| Duration::from_millis(DEFAULT_POST_EDIT_DIAGNOSTIC_WAIT_MS));
        let diags = client
            .sync_and_wait_diagnostics_with_stamp(file_path, &text, disk_stamp, timeout, cancel)
            .await
            .ok()?;
        Some((client.server_name().to_string(), diags))
    }

    pub async fn diagnostics_for_file(
        &self,
        workspace_root: &Path,
        file_path: &Path,
        wait_timeout: Duration,
        cancel: &CancellationToken,
    ) -> Result<(String, Vec<LspDiagnostic>), ToolError> {
        let client = self
            .require_client_for_file(workspace_root, file_path)
            .await?;
        let disk_stamp = tokio::fs::metadata(file_path)
            .await
            .ok()
            .map(|meta| FileDiskStamp::from_metadata(&meta));
        let text = tokio::fs::read_to_string(file_path).await.map_err(|err| {
            ToolError::Execution(format!("failed reading '{}': {err}", file_path.display()))
        })?;
        let diags = client
            .sync_and_wait_diagnostics_with_stamp(
                file_path,
                &text,
                disk_stamp,
                wait_timeout,
                cancel,
            )
            .await?;
        Ok((client.server_name().to_string(), diags))
    }

    pub async fn definition(
        &self,
        workspace_root: &Path,
        file_path: &Path,
        line_1: u32,
        character_1: u32,
    ) -> Result<(String, Vec<LspLocation>), ToolError> {
        let client = self
            .require_client_for_file(workspace_root, file_path)
            .await?;
        sync_file_from_disk(&client, file_path).await?;
        let locs = client
            .definition(file_path, line_1, character_1, DEFAULT_LSP_REQUEST_TIMEOUT)
            .await?;
        Ok((client.server_name().to_string(), locs))
    }

    pub async fn references(
        &self,
        workspace_root: &Path,
        file_path: &Path,
        line_1: u32,
        character_1: u32,
        include_declaration: bool,
    ) -> Result<(String, Vec<LspLocation>), ToolError> {
        let client = self
            .require_client_for_file(workspace_root, file_path)
            .await?;
        sync_file_from_disk(&client, file_path).await?;
        let locs = client
            .references(
                file_path,
                line_1,
                character_1,
                include_declaration,
                DEFAULT_LSP_REQUEST_TIMEOUT,
            )
            .await?;
        Ok((client.server_name().to_string(), locs))
    }

    pub async fn hover(
        &self,
        workspace_root: &Path,
        file_path: &Path,
        line_1: u32,
        character_1: u32,
    ) -> Result<(String, Option<String>), ToolError> {
        let client = self
            .require_client_for_file(workspace_root, file_path)
            .await?;
        sync_file_from_disk(&client, file_path).await?;
        let info = client
            .hover(file_path, line_1, character_1, DEFAULT_LSP_REQUEST_TIMEOUT)
            .await?;
        Ok((client.server_name().to_string(), info))
    }

    pub async fn shutdown_for_root(&self, root: &Path) {
        let canonical = canonical_root_key(root);
        let mut removed = Vec::new();
        {
            let mut map = self.inner.instances.lock().await;
            let keys: Vec<_> = map
                .keys()
                .filter(|(r, _)| *r == canonical)
                .cloned()
                .collect();
            for key in keys {
                if let Some(entry) = map.remove(&key) {
                    removed.push(entry);
                }
            }
        }
        for entry in removed {
            entry.client.shutdown();
        }
    }

    pub async fn shutdown_all(&self) {
        let removed: Vec<_> = {
            let mut map = self.inner.instances.lock().await;
            map.drain().map(|(_, entry)| entry).collect()
        };
        for entry in removed {
            entry.client.shutdown();
        }
    }

    pub async fn register_client_for_test(
        &self,
        workspace_root: &Path,
        language: LspLanguage,
        client: LspClient,
    ) {
        let key = (canonical_root_key(workspace_root), language);
        let entry = Arc::new(ManagedLspInstance {
            client,
            last_used_ms: AtomicU64::new(now_ms_u64()),
        });
        self.inner.instances.lock().await.insert(key, entry);
    }

    async fn require_client_for_file(
        &self,
        workspace_root: &Path,
        file_path: &Path,
    ) -> Result<LspClient, ToolError> {
        let cfg = self.config();
        if !cfg.enabled {
            return Err(ToolError::Execution(
                "LSP Code Intelligence is disabled in Settings.".to_string(),
            ));
        }
        let language = LspLanguage::from_path(file_path).ok_or_else(|| {
            ToolError::InvalidInput(format!(
                "no built-in LSP language mapping for '{}'",
                file_path.display()
            ))
        })?;
        self.get_or_spawn_client(workspace_root, language)
            .await?
            .ok_or_else(|| {
                ToolError::Execution(format!(
                    "No LSP server binary found for {}. {}",
                    language.display_name(),
                    language.install_hint()
                ))
            })
    }

    async fn get_or_spawn_client(
        &self,
        workspace_root: &Path,
        language: LspLanguage,
    ) -> Result<Option<LspClient>, ToolError> {
        let manager = self.clone();
        self.get_or_spawn_client_with(
            workspace_root,
            language,
            move || {
                let cfg = manager.config();
                let custom =
                    normalized_override(cfg.binary_overrides.get(&language).map(String::as_str));
                manager.resolve_binary_cached(language, custom.as_deref())
            },
            |root, lang, binary| async move {
                let client = LspClient::spawn(&binary, lang.default_args(), &root, lang)?;
                if let Err(err) = client.initialize(DEFAULT_LSP_REQUEST_TIMEOUT).await {
                    client.shutdown();
                    return Err(err);
                }
                Ok(client)
            },
        )
        .await
    }

    pub(crate) async fn get_or_spawn_client_with<R, S, Fut>(
        &self,
        workspace_root: &Path,
        language: LspLanguage,
        resolve_binary: R,
        spawn_and_init: S,
    ) -> Result<Option<LspClient>, ToolError>
    where
        R: FnOnce() -> Option<PathBuf>,
        S: FnOnce(PathBuf, LspLanguage, PathBuf) -> Fut,
        Fut: Future<Output = Result<LspClient, ToolError>>,
    {
        let key = (canonical_root_key(workspace_root), language);
        {
            let map = self.inner.instances.lock().await;
            if let Some(existing) = map.get(&key) {
                if existing.client.is_alive() {
                    existing.touch();
                    return Ok(Some(existing.client.clone()));
                }
            }
        }

        // Per-(root, language) singleflight guard prevents parallel calls from
        // racing to spawn duplicate language servers.
        let spawn_lock = self.spawn_lock_for(&key);
        let _singleflight = spawn_lock.lock().await;

        {
            let mut map = self.inner.instances.lock().await;
            if let Some(existing) = map.get(&key) {
                if existing.client.is_alive() {
                    existing.touch();
                    return Ok(Some(existing.client.clone()));
                }
                map.remove(&key);
            }
        }

        if !self.config().enabled {
            return Ok(None);
        }
        let Some(binary) = resolve_binary() else {
            return Ok(None);
        };

        let client = spawn_and_init(key.0.clone(), language, binary).await?;

        let entry = Arc::new(ManagedLspInstance {
            client: client.clone(),
            last_used_ms: AtomicU64::new(now_ms_u64()),
        });
        {
            let mut map = self.inner.instances.lock().await;
            map.insert(key, entry);
        }
        self.ensure_reaper_started();
        Ok(Some(client))
    }

    fn ensure_reaper_started(&self) {
        if self
            .inner
            .reaper_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let manager = self.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(LSP_IDLE_REAPER_POLL);
            loop {
                interval.tick().await;
                let mut expired = Vec::new();
                {
                    let mut map = manager.inner.instances.lock().await;
                    let stale_keys: Vec<_> = map
                        .iter()
                        .filter(|(_, entry)| {
                            !entry.client.is_alive()
                                || entry.idle_ms() >= LSP_IDLE_REAPER_TIMEOUT_MS
                        })
                        .map(|(k, _)| k.clone())
                        .collect();
                    for key in stale_keys {
                        if let Some(entry) = map.remove(&key) {
                            expired.push(entry);
                        }
                    }
                }
                for entry in expired {
                    entry.client.shutdown();
                }
            }
        });
    }
}

async fn sync_file_from_disk(client: &LspClient, file_path: &Path) -> Result<(), ToolError> {
    let disk_stamp = tokio::fs::metadata(file_path)
        .await
        .ok()
        .map(|meta| FileDiskStamp::from_metadata(&meta));
    if let Some(stamp) = disk_stamp {
        if client.is_disk_stamp_synced(file_path, stamp) {
            return Ok(());
        }
    }
    let text = tokio::fs::read_to_string(file_path).await.map_err(|err| {
        ToolError::Execution(format!("failed reading '{}': {err}", file_path.display()))
    })?;
    let _ = client.sync_document_with_stamp(file_path, &text, disk_stamp)?;
    Ok(())
}

fn normalized_override(custom: Option<&str>) -> Option<String> {
    custom
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn canonical_root_key(root: &Path) -> PathBuf {
    std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

pub fn resolve_binary_for_language(
    language: LspLanguage,
    custom_override: Option<&str>,
) -> Option<PathBuf> {
    if let Some(custom) = custom_override.map(str::trim).filter(|s| !s.is_empty()) {
        let p = PathBuf::from(custom);
        return p.is_file().then_some(p);
    }

    for candidate_name in language.default_binaries() {
        if let Some(found) = find_executable_in_path(candidate_name) {
            return Some(found);
        }
    }
    None
}

fn find_executable_in_path(name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    let variants: Vec<String> = vec![
        format!("{name}.exe"),
        format!("{name}.cmd"),
        format!("{name}.bat"),
        name.to_string(),
    ];
    #[cfg(not(windows))]
    let variants: Vec<String> = vec![name.to_string()];

    if let Some(path_os) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_os) {
            for variant in &variants {
                let candidate = dir.join(variant);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

enum VersionProbe {
    Valid(Option<String>),
    MissingShim,
}

async fn probe_lsp_version(path: &Path) -> VersionProbe {
    let mut cmd = tokio::process::Command::new(path);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }

    let Ok(Ok(output)) = tokio::time::timeout(LSP_VERSION_PROBE_TIMEOUT, cmd.output()).await else {
        return VersionProbe::Valid(None);
    };
    if !output.status.success() {
        let stderr_lower = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        if stderr_lower.contains("unknown binary")
            || stderr_lower.contains("is not installed")
            || stderr_lower.contains("rustup component")
        {
            return VersionProbe::MissingShim;
        }
        return VersionProbe::Valid(None);
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !stdout.is_empty() {
        return VersionProbe::Valid(stdout.lines().next().map(|l| l.trim().to_string()));
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !stderr.is_empty() {
        return VersionProbe::Valid(stderr.lines().next().map(|l| l.trim().to_string()));
    }
    VersionProbe::Valid(None)
}

fn now_ms_u64() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
