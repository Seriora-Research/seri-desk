use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta_typescript::Number;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::UpdaterExt;

use crate::state::{
    AppState, GateTransition, StagedUpdate, TRAY_CHECK_UPDATES_EVENT, UPDATE_PROGRESS_EVENT,
};

pub const DESKTOP_PREFERENCES_SETTING_KEY: &str = "desktop.preferences";
pub const SERI_DISABLE_NOTIFICATIONS_ENV: &str = "SERI_DISABLE_NOTIFICATIONS";
pub const SERI_DISABLE_GLOBAL_SHORTCUT_ENV: &str = "SERI_DISABLE_GLOBAL_SHORTCUT";
pub const SERI_DISABLE_AUTOSTART_ENV: &str = "SERI_DISABLE_AUTOSTART";
pub const SERI_SKIP_SPLASH_ENV: &str = "SERI_SKIP_SPLASH";
pub const SPLASH_STATUS_EVENT: &str = "seri://splash-status";
pub const STARTUP_SPLASH_FALLBACK_TIMEOUT: Duration = Duration::from_secs(10);
const STARTUP_UPDATE_CHECK_TIMEOUT: Duration = Duration::from_secs(3);
const BACKGROUND_UPDATE_POLL_INTERVAL: Duration = Duration::from_secs(30 * 60);
const FOCUS_UPDATE_CHECK_COOLDOWN: Duration = Duration::from_secs(15 * 60);
const TRAY_ID: &str = "seri-tray";
const TRAY_MENU_SHOW_ID: &str = "show-seri";
const TRAY_MENU_CHECK_UPDATES_ID: &str = "check-for-updates";
const TRAY_MENU_QUIT_ID: &str = "quit-seri";
const MAX_SHORTCUT_LEN: usize = 64;
const UPDATE_PROGRESS_THROTTLE: Duration = Duration::from_millis(100);
const UPDATE_PROGRESS_MIN_PERCENT_DELTA: u8 = 2;

fn default_tray_enabled() -> bool {
    true
}

fn default_autostart_enabled() -> bool {
    true
}

fn default_auto_update_on_startup() -> bool {
    true
}

fn default_auto_resume_interrupted_tasks() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DesktopPreferences {
    pub notifications_enabled: bool,
    #[serde(default = "default_tray_enabled")]
    pub tray_enabled: bool,
    #[serde(default = "default_autostart_enabled")]
    pub autostart_enabled: bool,
    pub quick_launcher_shortcut: Option<String>,
    #[serde(default = "default_auto_update_on_startup")]
    pub auto_update_on_startup: bool,
    #[serde(default = "default_auto_resume_interrupted_tasks")]
    pub auto_resume_interrupted_tasks: bool,
}

impl Default for DesktopPreferences {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            tray_enabled: true,
            autostart_enabled: true,
            quick_launcher_shortcut: None,
            auto_update_on_startup: true,
            auto_resume_interrupted_tasks: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SplashStatusPhase {
    Checking,
    Downloading,
    Installing,
    Loading,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplashStatusEvent {
    pub phase: SplashStatusPhase,
    pub message: Option<String>,
    pub percent: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum UpdateStatusKind {
    Unconfigured,
    UpToDate,
    Available,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub status: UpdateStatusKind,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "stage",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum UpdateProgressEvent {
    Downloading {
        #[specta(type = Number)]
        downloaded_bytes: u64,
        #[specta(type = Option<Number>)]
        total_bytes: Option<u64>,
        percent: Option<u8>,
    },
    Installing,
    Installed {
        version: String,
        restart_required: bool,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstallResult {
    pub installed: bool,
    pub version: Option<String>,
    pub restart_required: bool,
    pub message: Option<String>,
}

struct UpdateInProgressGuard {
    flag: Arc<AtomicBool>,
}

impl UpdateInProgressGuard {
    fn try_acquire(flag: &Arc<AtomicBool>) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self {
                flag: Arc::clone(flag),
            })
    }
}

impl Drop for UpdateInProgressGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

pub fn compute_update_percent(downloaded_bytes: u64, total_bytes: Option<u64>) -> Option<u8> {
    let total = total_bytes.filter(|&total| total > 0)?;
    let scaled = u128::from(downloaded_bytes).saturating_mul(100) / u128::from(total);
    Some(scaled.min(100) as u8)
}

struct DownloadProgressTracker {
    downloaded_bytes: u64,
    total_bytes_seen: Option<u64>,
    last_emitted_at: Instant,
    last_emitted_percent: Option<u8>,
}

impl DownloadProgressTracker {
    fn new() -> Self {
        Self {
            downloaded_bytes: 0,
            total_bytes_seen: None,
            last_emitted_at: Instant::now(),
            last_emitted_percent: None,
        }
    }

    fn record_chunk(
        &mut self,
        chunk_length: usize,
        content_length: Option<u64>,
    ) -> Option<(u64, Option<u64>, Option<u8>)> {
        self.downloaded_bytes = self.downloaded_bytes.saturating_add(chunk_length as u64);
        if content_length.is_some() {
            self.total_bytes_seen = content_length;
        }
        let total_bytes = content_length.or(self.total_bytes_seen);
        let percent = compute_update_percent(self.downloaded_bytes, total_bytes);
        let now = Instant::now();
        let time_elapsed = now.duration_since(self.last_emitted_at) >= UPDATE_PROGRESS_THROTTLE;
        let percent_changed = match (percent, self.last_emitted_percent) {
            (Some(curr), Some(prev)) => {
                curr.saturating_sub(prev) >= UPDATE_PROGRESS_MIN_PERCENT_DELTA
                    || (curr == 100 && prev < 100)
            }
            (Some(_), None) => true,
            _ => false,
        };
        if time_elapsed || percent_changed {
            self.last_emitted_at = now;
            self.last_emitted_percent = percent;
            Some((self.downloaded_bytes, total_bytes, percent))
        } else {
            None
        }
    }
}

pub fn should_run_background_update_check(
    last_check: Option<Instant>,
    now: Instant,
    cooldown: Duration,
) -> bool {
    match last_check {
        None => true,
        Some(prev) => now.saturating_duration_since(prev) >= cooldown,
    }
}

fn normalize_shortcut(raw: Option<String>) -> Result<Option<String>, String> {
    let Some(value) = raw else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_SHORTCUT_LEN {
        return Err(format!(
            "Quick launcher shortcut exceeds maximum length of {MAX_SHORTCUT_LEN} characters."
        ));
    }
    if trimmed.chars().any(char::is_control) {
        return Err("Quick launcher shortcut must not contain control characters.".to_string());
    }
    trimmed.parse::<Shortcut>().map_err(|err| {
        format!(
            "Invalid quick launcher shortcut '{trimmed}': {err}. Use a modifier + key combination such as Alt+Space or Ctrl+Shift+Space."
        )
    })?;
    Ok(Some(trimmed.to_string()))
}

pub fn normalize_desktop_preferences(
    prefs: DesktopPreferences,
) -> Result<DesktopPreferences, String> {
    Ok(DesktopPreferences {
        notifications_enabled: prefs.notifications_enabled,
        tray_enabled: prefs.tray_enabled,
        autostart_enabled: prefs.autostart_enabled,
        quick_launcher_shortcut: normalize_shortcut(prefs.quick_launcher_shortcut)?,
        auto_update_on_startup: prefs.auto_update_on_startup,
        auto_resume_interrupted_tasks: prefs.auto_resume_interrupted_tasks,
    })
}

pub fn get_desktop_preferences_impl(state: &AppState) -> Result<DesktopPreferences, String> {
    let Some(value) = state
        .db
        .get_setting(DESKTOP_PREFERENCES_SETTING_KEY)
        .map_err(|err| err.to_string())?
    else {
        return Ok(DesktopPreferences::default());
    };
    Ok(serde_json::from_value(value).unwrap_or_default())
}

pub fn update_desktop_preferences_impl(
    state: &AppState,
    prefs: DesktopPreferences,
) -> Result<DesktopPreferences, String> {
    let normalized = normalize_desktop_preferences(prefs)?;
    let value = serde_json::to_value(&normalized).map_err(|err| err.to_string())?;
    state
        .db
        .set_setting(DESKTOP_PREFERENCES_SETTING_KEY, &value)
        .map_err(|err| err.to_string())?;
    Ok(normalized)
}

pub fn should_hide_window_on_close(quitting: bool, tray_enabled: bool) -> bool {
    !quitting && tray_enabled
}

pub fn should_hide_on_close_request(state: &AppState) -> bool {
    let quitting = state.quitting.load(Ordering::SeqCst);
    let tray_enabled = get_desktop_preferences_impl(state)
        .map(|prefs| prefs.tray_enabled)
        .unwrap_or(false);
    should_hide_window_on_close(quitting, tray_enabled)
}

fn env_flag_enabled(name: &str) -> bool {
    std::env::var(name)
        .map(|v| {
            let trimmed = v.trim();
            trimmed == "1" || trimmed.eq_ignore_ascii_case("true")
        })
        .unwrap_or(false)
}

fn notifications_disabled_by_env() -> bool {
    env_flag_enabled(SERI_DISABLE_NOTIFICATIONS_ENV)
}

fn global_shortcut_disabled_by_env() -> bool {
    env_flag_enabled(SERI_DISABLE_GLOBAL_SHORTCUT_ENV)
}

fn autostart_disabled_by_env() -> bool {
    env_flag_enabled(SERI_DISABLE_AUTOSTART_ENV)
}

pub fn launched_minimized_arg() -> bool {
    std::env::args().any(|arg| arg == "--minimized")
}

pub fn sync_autostart(app: &AppHandle, enabled: bool) {
    if cfg!(debug_assertions) || autostart_disabled_by_env() {
        return;
    }
    let manager = app.autolaunch();
    let result = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
    if let Err(err) = result {
        eprintln!("[seri-desktop] failed to sync OS autostart ({enabled}): {err}");
    }
}

pub fn skip_splash_by_env() -> bool {
    env_flag_enabled(SERI_SKIP_SPLASH_ENV)
}

pub fn notify_if_unfocused(app: &AppHandle, state: &AppState, title: &str, body: &str) {
    notify_automation_event(app, state, title, body, false);
}

pub fn notify_automation_event(
    app: &AppHandle,
    state: &AppState,
    title: &str,
    body: &str,
    force_even_if_focused: bool,
) {
    if notifications_disabled_by_env() {
        return;
    }
    let Ok(prefs) = get_desktop_preferences_impl(state) else {
        return;
    };
    if !prefs.notifications_enabled {
        return;
    }
    if !force_even_if_focused {
        if let Some(window) = app.get_webview_window("main") {
            if window.is_focused().unwrap_or(false) {
                return;
            }
        }
    }
    let _ = app.notification().builder().title(title).body(body).show();
}

pub fn reveal_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn should_start_hidden_in_tray(app: &AppHandle) -> bool {
    if !launched_minimized_arg() {
        return false;
    }
    app.try_state::<AppState>()
        .and_then(|state| get_desktop_preferences_impl(&state).ok())
        .map(|prefs| prefs.tray_enabled)
        .unwrap_or(true)
}

fn reveal_main_and_close_splash(app: &AppHandle) {
    if !should_start_hidden_in_tray(app) {
        reveal_main_window(app);
    }
    if let Some(splash) = app.get_webview_window("splash") {
        let _ = splash.close();
    }
}

fn emit_splash_status(app: &AppHandle, event: &SplashStatusEvent) {
    let Some(splash) = app.get_webview_window("splash") else {
        return;
    };
    let _ = splash.emit(SPLASH_STATUS_EVENT, event);
    if let Ok(json) = serde_json::to_string(event) {
        let _ = splash.eval(format!("window.__seriSplashStatus?.({json});"));
    }
}

pub fn finish_startup_impl(app: &AppHandle, state: &AppState) {
    let should_reveal = state
        .startup_gate
        .lock()
        .map(|mut gate| gate.mark_ui_ready())
        .unwrap_or(true);
    if should_reveal {
        reveal_main_and_close_splash(app);
    }
}

pub fn force_finish_startup_impl(app: &AppHandle, state: &AppState) {
    let should_reveal = state
        .startup_gate
        .lock()
        .map(|mut gate| gate.force_reveal())
        .unwrap_or(true);
    if should_reveal {
        reveal_main_and_close_splash(app);
    }
}

pub fn complete_startup_update_gate(app: &AppHandle, state: &AppState) {
    let transition = state
        .startup_gate
        .lock()
        .map(|mut gate| gate.mark_update_gate_done())
        .unwrap_or(GateTransition::RevealNow);
    match transition {
        GateTransition::RevealNow => reveal_main_and_close_splash(app),
        GateTransition::WaitingForPeer => {
            let fallback_app = app.clone();
            let fallback_state = state.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(STARTUP_SPLASH_FALLBACK_TIMEOUT).await;
                let force_reveal = fallback_state
                    .startup_gate
                    .lock()
                    .map(|mut gate| gate.force_reveal_if_gate_done())
                    .unwrap_or(true);
                if force_reveal {
                    reveal_main_and_close_splash(&fallback_app);
                }
            });
        }
        GateTransition::NoOp => {}
    }
}

pub fn spawn_startup_update_gate(app: AppHandle, state: AppState) {
    if skip_splash_by_env() {
        force_finish_startup_impl(&app, &state);
        return;
    }

    let auto_update_enabled = get_desktop_preferences_impl(&state)
        .map(|prefs| prefs.auto_update_on_startup)
        .unwrap_or(true);
    if !is_updater_configured(&app) || !auto_update_enabled {
        complete_startup_update_gate(&app, &state);
        return;
    }

    tauri::async_runtime::spawn(async move {
        emit_splash_status(
            &app,
            &SplashStatusEvent {
                phase: SplashStatusPhase::Checking,
                message: Some("Checking for updates...".to_string()),
                percent: None,
            },
        );

        let updater = match app.updater() {
            Ok(updater) => updater,
            Err(err) => {
                eprintln!("[seri-desktop] startup updater init failed: {err}");
                emit_splash_status(
                    &app,
                    &SplashStatusEvent {
                        phase: SplashStatusPhase::Loading,
                        message: None,
                        percent: None,
                    },
                );
                complete_startup_update_gate(&app, &state);
                return;
            }
        };

        if let Ok(mut guard) = state.last_background_update_check.lock() {
            *guard = Some(Instant::now());
        }

        let check_outcome =
            tokio::time::timeout(STARTUP_UPDATE_CHECK_TIMEOUT, updater.check()).await;

        let update = match check_outcome {
            Ok(Ok(Some(update))) => update,
            Ok(Ok(None)) => {
                emit_splash_status(
                    &app,
                    &SplashStatusEvent {
                        phase: SplashStatusPhase::Loading,
                        message: None,
                        percent: None,
                    },
                );
                complete_startup_update_gate(&app, &state);
                return;
            }
            Ok(Err(err)) => {
                eprintln!("[seri-desktop] startup update check failed: {err}");
                emit_splash_status(
                    &app,
                    &SplashStatusEvent {
                        phase: SplashStatusPhase::Loading,
                        message: None,
                        percent: None,
                    },
                );
                complete_startup_update_gate(&app, &state);
                return;
            }
            Err(_) => {
                eprintln!("[seri-desktop] startup update check timed out");
                emit_splash_status(
                    &app,
                    &SplashStatusEvent {
                        phase: SplashStatusPhase::Loading,
                        message: None,
                        percent: None,
                    },
                );
                complete_startup_update_gate(&app, &state);
                return;
            }
        };

        let Some(_guard) = UpdateInProgressGuard::try_acquire(&state.update_in_progress) else {
            complete_startup_update_gate(&app, &state);
            return;
        };

        let version = update.version.clone();
        let download_message = format!("Downloading v{version}...");
        emit_splash_status(
            &app,
            &SplashStatusEvent {
                phase: SplashStatusPhase::Downloading,
                message: Some(download_message.clone()),
                percent: None,
            },
        );

        let mut tracker = DownloadProgressTracker::new();
        let download_result = update
            .download(
                |chunk_length, content_length| {
                    if let Some((_, _, percent)) =
                        tracker.record_chunk(chunk_length, content_length)
                    {
                        emit_splash_status(
                            &app,
                            &SplashStatusEvent {
                                phase: SplashStatusPhase::Downloading,
                                message: Some(download_message.clone()),
                                percent,
                            },
                        );
                    }
                },
                || {},
            )
            .await;

        let bytes = match download_result {
            Ok(bytes) => bytes,
            Err(err) => {
                eprintln!("[seri-desktop] startup update download failed: {err}");
                emit_splash_status(
                    &app,
                    &SplashStatusEvent {
                        phase: SplashStatusPhase::Loading,
                        message: None,
                        percent: None,
                    },
                );
                complete_startup_update_gate(&app, &state);
                return;
            }
        };

        if state.quitting.load(Ordering::SeqCst) {
            return;
        }

        emit_splash_status(
            &app,
            &SplashStatusEvent {
                phase: SplashStatusPhase::Installing,
                message: Some(format!("Installing v{version}...")),
                percent: Some(100),
            },
        );

        let install_result = tokio::task::spawn_blocking(move || update.install(&bytes)).await;
        match install_result {
            Ok(Ok(())) => {
                if state.quitting.load(Ordering::SeqCst) {
                    return;
                }
                state.quitting.store(true, Ordering::SeqCst);
                state.scheduler_cancel.cancel();
                app.restart();
            }
            Ok(Err(err)) => {
                eprintln!("[seri-desktop] startup update install failed: {err}");
                emit_splash_status(
                    &app,
                    &SplashStatusEvent {
                        phase: SplashStatusPhase::Loading,
                        message: None,
                        percent: None,
                    },
                );
                complete_startup_update_gate(&app, &state);
            }
            Err(err) => {
                eprintln!("[seri-desktop] startup update install task failed: {err}");
                emit_splash_status(
                    &app,
                    &SplashStatusEvent {
                        phase: SplashStatusPhase::Loading,
                        message: None,
                        percent: None,
                    },
                );
                complete_startup_update_gate(&app, &state);
            }
        }
    });
}

pub fn sync_quick_launcher_shortcut(app: &AppHandle, shortcut: Option<&str>) -> Result<(), String> {
    if global_shortcut_disabled_by_env() {
        return Ok(());
    }
    let manager = app.global_shortcut();
    let _ = manager.unregister_all();
    let Some(raw) = shortcut.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let parsed = raw
        .parse::<Shortcut>()
        .map_err(|err| format!("Invalid quick launcher shortcut '{raw}': {err}"))?;
    manager
        .register(parsed)
        .map_err(|err| format!("Failed to register quick launcher shortcut '{raw}': {err}"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrayMenuAction {
    Show,
    CheckForUpdates,
    Quit,
}

pub(crate) fn parse_tray_menu_action(id: &str) -> Option<TrayMenuAction> {
    match id {
        TRAY_MENU_SHOW_ID => Some(TrayMenuAction::Show),
        TRAY_MENU_CHECK_UPDATES_ID => Some(TrayMenuAction::CheckForUpdates),
        TRAY_MENU_QUIT_ID => Some(TrayMenuAction::Quit),
        _ => None,
    }
}

pub fn sync_system_tray(app: &AppHandle, enabled: bool) {
    if !enabled {
        let _ = app.remove_tray_by_id(TRAY_ID);
        return;
    }
    if app.tray_by_id(TRAY_ID).is_some() {
        return;
    }

    let Ok(show_item) = MenuItem::with_id(app, TRAY_MENU_SHOW_ID, "Show Seri", true, None::<&str>)
    else {
        return;
    };
    let Ok(check_updates_item) = MenuItem::with_id(
        app,
        TRAY_MENU_CHECK_UPDATES_ID,
        "Check for Updates",
        true,
        None::<&str>,
    ) else {
        return;
    };
    let Ok(separator) = PredefinedMenuItem::separator(app) else {
        return;
    };
    let Ok(quit_item) = MenuItem::with_id(app, TRAY_MENU_QUIT_ID, "Quit", true, None::<&str>)
    else {
        return;
    };
    let Ok(menu) = Menu::with_items(
        app,
        &[&show_item, &check_updates_item, &separator, &quit_item],
    ) else {
        return;
    };

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Seri")
        .show_menu_on_left_click(false)
        .on_menu_event(
            |app, event| match parse_tray_menu_action(event.id().as_ref()) {
                Some(TrayMenuAction::Show) => reveal_main_window(app),
                Some(TrayMenuAction::CheckForUpdates) => {
                    reveal_main_window(app);
                    let state = app.state::<AppState>();
                    state.emit_ui_event(TRAY_CHECK_UPDATES_EVENT, &serde_json::json!({}));
                }
                Some(TrayMenuAction::Quit) => {
                    let state = app.state::<AppState>();
                    state.quitting.store(true, Ordering::SeqCst);
                    state.scheduler_cancel.cancel();
                    state.trajectories.flush_blocking_if_outside_runtime();
                    let acp = state.acp.clone();
                    let lsp = state.lsp.clone();
                    let browser = state.browser.clone();
                    let voice = state.voice.clone();
                    let screencast_tasks = state.browser_screencast_tasks.clone();
                    let trajectories = state.trajectories.clone();
                    tauri::async_runtime::spawn(async move {
                        for (_, handle) in screencast_tasks.lock().await.drain() {
                            handle.abort();
                        }
                        voice.shutdown().await;
                        trajectories.shutdown().await;
                        acp.shutdown().await;
                        lsp.shutdown_all().await;
                        browser.shutdown_all().await;
                    });
                    app.exit(0);
                }
                None => {}
            },
        )
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reveal_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    let _ = builder.build(app);
}

fn is_updater_config_value_valid(config: Option<&Value>) -> bool {
    let Some(obj) = config.and_then(Value::as_object) else {
        return false;
    };
    let has_pubkey = obj
        .get("pubkey")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.trim().is_empty());
    let has_endpoints = obj
        .get("endpoints")
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|entry| entry.as_str().is_some_and(|s| !s.trim().is_empty()))
        });
    has_pubkey && has_endpoints
}

pub fn is_updater_configured(app: &AppHandle) -> bool {
    is_updater_config_value_valid(app.config().plugins.0.get("updater"))
}

pub fn register_updater_if_configured(app: &AppHandle) -> Result<(), String> {
    if !is_updater_configured(app) {
        return Ok(());
    }
    app.plugin(tauri_plugin_updater::Builder::new().build())
        .map_err(|err| format!("failed to initialize updater plugin: {err}"))
}

pub async fn check_for_updates_impl(app: &AppHandle) -> UpdateCheckResult {
    let current_version = app.package_info().version.to_string();
    if !is_updater_configured(app) {
        return UpdateCheckResult {
            status: UpdateStatusKind::Unconfigured,
            current_version,
            latest_version: None,
            notes: Some(
                "Auto-updater signing key and release endpoints are not configured in this build."
                    .to_string(),
            ),
        };
    }

    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(err) => {
            return UpdateCheckResult {
                status: UpdateStatusKind::Error,
                current_version,
                latest_version: None,
                notes: Some(err.to_string()),
            };
        }
    };

    match updater.check().await {
        Ok(Some(update)) => UpdateCheckResult {
            status: UpdateStatusKind::Available,
            current_version: update.current_version,
            latest_version: Some(update.version),
            notes: update.body,
        },
        Ok(None) => UpdateCheckResult {
            status: UpdateStatusKind::UpToDate,
            current_version,
            latest_version: None,
            notes: None,
        },
        Err(err) => UpdateCheckResult {
            status: UpdateStatusKind::Error,
            current_version,
            latest_version: None,
            notes: Some(err.to_string()),
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateDownloadMode {
    Interactive,
    SilentBackground,
}

async fn download_available_update_internal(
    app: &AppHandle,
    state: &AppState,
    mode: UpdateDownloadMode,
) -> Result<UpdateInstallResult, String> {
    if !is_updater_configured(app) {
        return Err(
            "Auto-updater signing key and release endpoints are not configured in this build."
                .to_string(),
        );
    }

    if mode == UpdateDownloadMode::SilentBackground {
        if state.quitting.load(Ordering::SeqCst) {
            return Ok(UpdateInstallResult {
                installed: false,
                version: None,
                restart_required: false,
                message: None,
            });
        }
        let has_staged = state
            .staged_update
            .lock()
            .ok()
            .is_some_and(|guard| guard.is_some());
        if has_staged {
            return Ok(UpdateInstallResult {
                installed: false,
                version: None,
                restart_required: false,
                message: None,
            });
        }
    }

    let _guard = UpdateInProgressGuard::try_acquire(&state.update_in_progress)
        .ok_or_else(|| "An update installation is already in progress.".to_string())?;

    if let Ok(mut guard) = state.last_background_update_check.lock() {
        *guard = Some(Instant::now());
    }

    let emit_error = |message: String| {
        if mode == UpdateDownloadMode::Interactive {
            state.emit_ui_event(
                UPDATE_PROGRESS_EVENT,
                &UpdateProgressEvent::Error {
                    message: message.clone(),
                },
            );
        } else {
            eprintln!("[seri-desktop] background update check/download skipped: {message}");
        }
        Err(message)
    };

    let updater = match app.updater() {
        Ok(updater) => updater,
        Err(err) => return emit_error(format!("Failed to initialize updater: {err}")),
    };

    let update = match updater.check().await {
        Ok(Some(update)) => update,
        Ok(None) => {
            return Ok(UpdateInstallResult {
                installed: false,
                version: None,
                restart_required: false,
                message: Some("Seri is already up to date.".to_string()),
            });
        }
        Err(err) => return emit_error(format!("Failed to check for updates: {err}")),
    };

    let target_version = update.version.clone();
    let already_staged = state
        .staged_update
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|s| s.update.version.clone()))
        .is_some_and(|staged_ver| staged_ver == target_version);
    if already_staged {
        state.emit_ui_event(
            UPDATE_PROGRESS_EVENT,
            &UpdateProgressEvent::Installed {
                version: target_version.clone(),
                restart_required: true,
            },
        );
        return Ok(UpdateInstallResult {
            installed: true,
            version: Some(target_version),
            restart_required: true,
            message: None,
        });
    }

    if mode == UpdateDownloadMode::Interactive {
        state.emit_ui_event(
            UPDATE_PROGRESS_EVENT,
            &UpdateProgressEvent::Downloading {
                downloaded_bytes: 0,
                total_bytes: None,
                percent: None,
            },
        );
    }

    let mut tracker = DownloadProgressTracker::new();

    // Download and verify signature in background without exiting the app (including Windows NSIS).
    // Installation is deferred until the user explicitly triggers "Restart to Update".
    let download_result = update
        .download(
            |chunk_length, content_length| {
                if mode != UpdateDownloadMode::Interactive {
                    return;
                }
                if let Some((downloaded_bytes, total_bytes, percent)) =
                    tracker.record_chunk(chunk_length, content_length)
                {
                    state.emit_ui_event(
                        UPDATE_PROGRESS_EVENT,
                        &UpdateProgressEvent::Downloading {
                            downloaded_bytes,
                            total_bytes,
                            percent,
                        },
                    );
                }
            },
            || {},
        )
        .await;

    match download_result {
        Ok(bytes) => {
            if state.quitting.load(Ordering::SeqCst) {
                return Ok(UpdateInstallResult {
                    installed: false,
                    version: None,
                    restart_required: false,
                    message: None,
                });
            }
            if let Ok(mut guard) = state.staged_update.lock() {
                *guard = Some(StagedUpdate { update, bytes });
            }
            state.emit_ui_event(
                UPDATE_PROGRESS_EVENT,
                &UpdateProgressEvent::Installed {
                    version: target_version.clone(),
                    restart_required: true,
                },
            );
            Ok(UpdateInstallResult {
                installed: true,
                version: Some(target_version),
                restart_required: true,
                message: None,
            })
        }
        Err(err) => emit_error(format!("Failed to download update: {err}")),
    }
}

pub async fn install_available_update_impl(
    app: &AppHandle,
    state: &AppState,
) -> Result<UpdateInstallResult, String> {
    download_available_update_internal(app, state, UpdateDownloadMode::Interactive).await
}

fn spawn_silent_background_update_check(app: AppHandle, state: AppState) {
    tauri::async_runtime::spawn(async move {
        let _ =
            download_available_update_internal(&app, &state, UpdateDownloadMode::SilentBackground)
                .await;
    });
}

pub fn trigger_focus_background_update_check(app: &AppHandle, state: &AppState) {
    if !is_updater_configured(app)
        || state.quitting.load(Ordering::SeqCst)
        || state.update_in_progress.load(Ordering::SeqCst)
    {
        return;
    }
    let has_staged = state
        .staged_update
        .lock()
        .ok()
        .is_some_and(|guard| guard.is_some());
    if has_staged {
        return;
    }
    let due = state
        .last_background_update_check
        .lock()
        .map(|mut guard| {
            let now = Instant::now();
            if should_run_background_update_check(*guard, now, FOCUS_UPDATE_CHECK_COOLDOWN) {
                *guard = Some(now);
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
    if due {
        spawn_silent_background_update_check(app.clone(), state.clone());
    }
}

pub fn spawn_background_update_poller(app: AppHandle, state: AppState) {
    if !is_updater_configured(&app) {
        return;
    }
    if let Ok(mut guard) = state.last_background_update_check.lock() {
        if guard.is_none() {
            *guard = Some(Instant::now());
        }
    }
    let cancel = state.scheduler_cancel.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = tokio::time::sleep(BACKGROUND_UPDATE_POLL_INTERVAL) => {}
            }
            if state.quitting.load(Ordering::SeqCst)
                || state.update_in_progress.load(Ordering::SeqCst)
            {
                continue;
            }
            let has_staged = state
                .staged_update
                .lock()
                .ok()
                .is_some_and(|guard| guard.is_some());
            if has_staged {
                continue;
            }
            let _ = download_available_update_internal(
                &app,
                &state,
                UpdateDownloadMode::SilentBackground,
            )
            .await;
        }
    });
}

pub async fn relaunch_app_impl(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let staged = state
        .staged_update
        .lock()
        .ok()
        .and_then(|mut guard| guard.take());
    if staged.is_some() {
        state.emit_ui_event(UPDATE_PROGRESS_EVENT, &UpdateProgressEvent::Installing);
    }

    state.quitting.store(true, Ordering::SeqCst);
    state.scheduler_cancel.cancel();
    state.stop_all_browser_screencast_tasks().await;
    state.trajectories.shutdown().await;
    state.acp.shutdown().await;
    state.lsp.shutdown_all().await;
    state.browser.shutdown_all().await;
    state.terminals.shutdown_all().await;

    if let Some(staged) = staged {
        let install_outcome = tokio::task::spawn_blocking(move || {
            let res = staged.update.install(&staged.bytes);
            (staged, res)
        })
        .await
        .map_err(|err| format!("Update installer task failed: {err}"))?;

        if let (staged, Err(err)) = install_outcome {
            state.quitting.store(false, Ordering::SeqCst);
            if let Ok(mut guard) = state.staged_update.lock() {
                *guard = Some(staged);
            }
            let message = format!("Failed to install update: {err}");
            state.emit_ui_event(
                UPDATE_PROGRESS_EVENT,
                &UpdateProgressEvent::Error {
                    message: message.clone(),
                },
            );
            return Err(message);
        }
    }

    app.restart();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;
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

    #[test]
    fn desktop_preferences_defaults_and_persistence_roundtrip() {
        let (_dir, state) = test_state();

        let defaults = get_desktop_preferences_impl(&state).unwrap();
        assert_eq!(defaults, DesktopPreferences::default());
        assert!(defaults.notifications_enabled);
        assert!(defaults.tray_enabled);
        assert!(defaults.autostart_enabled);
        assert!(defaults.quick_launcher_shortcut.is_none());
        assert!(defaults.auto_update_on_startup);
        assert!(defaults.auto_resume_interrupted_tasks);

        let updated = update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: false,
                tray_enabled: false,
                autostart_enabled: false,
                quick_launcher_shortcut: Some("  CmdOrCtrl+Shift+Space  ".to_string()),
                auto_update_on_startup: false,
                auto_resume_interrupted_tasks: false,
            },
        )
        .unwrap();
        assert!(!updated.notifications_enabled);
        assert!(!updated.tray_enabled);
        assert!(!updated.autostart_enabled);
        assert!(!updated.auto_update_on_startup);
        assert!(!updated.auto_resume_interrupted_tasks);
        assert_eq!(
            updated.quick_launcher_shortcut.as_deref(),
            Some("CmdOrCtrl+Shift+Space")
        );

        let reloaded = get_desktop_preferences_impl(&state).unwrap();
        assert_eq!(reloaded, updated);

        let cleared = update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: false,
                autostart_enabled: false,
                quick_launcher_shortcut: Some("   ".to_string()),
                auto_update_on_startup: true,
                auto_resume_interrupted_tasks: true,
            },
        )
        .unwrap();
        assert!(cleared.quick_launcher_shortcut.is_none());
        assert!(cleared.auto_update_on_startup);
        assert!(cleared.auto_resume_interrupted_tasks);

        let err = update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: false,
                autostart_enabled: true,
                quick_launcher_shortcut: Some("Ctrl+\nK".to_string()),
                auto_update_on_startup: true,
                auto_resume_interrupted_tasks: true,
            },
        )
        .unwrap_err();
        assert!(err.contains("control characters"));

        let invalid_syntax = update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: false,
                autostart_enabled: true,
                quick_launcher_shortcut: Some("NotARealKey+++".to_string()),
                auto_update_on_startup: true,
                auto_resume_interrupted_tasks: true,
            },
        )
        .unwrap_err();
        assert!(invalid_syntax.contains("Invalid quick launcher shortcut"));
    }

    #[test]
    fn desktop_preferences_legacy_json_defaults_auto_update_to_true() {
        let (_dir, state) = test_state();
        let legacy = json!({
            "notificationsEnabled": false,
            "trayEnabled": true,
            "quickLauncherShortcut": "Alt+Space"
        });
        state
            .db
            .set_setting(DESKTOP_PREFERENCES_SETTING_KEY, &legacy)
            .unwrap();

        let loaded = get_desktop_preferences_impl(&state).unwrap();
        assert!(!loaded.notifications_enabled);
        assert!(loaded.tray_enabled);
        assert!(loaded.autostart_enabled);
        assert_eq!(loaded.quick_launcher_shortcut.as_deref(), Some("Alt+Space"));
        assert!(loaded.auto_update_on_startup);
        assert!(loaded.auto_resume_interrupted_tasks);
    }

    #[test]
    fn close_to_tray_hides_only_when_tray_enabled_and_not_quitting() {
        let (_dir, state) = test_state();

        // Tray defaults to ON so background automations keep running when closing the window.
        assert!(should_hide_on_close_request(&state));

        update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: false,
                autostart_enabled: false,
                quick_launcher_shortcut: Some("Alt+Space".to_string()),
                auto_update_on_startup: true,
                auto_resume_interrupted_tasks: true,
            },
        )
        .unwrap();
        assert!(!should_hide_on_close_request(&state));

        update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: true,
                autostart_enabled: true,
                quick_launcher_shortcut: Some("Alt+Space".to_string()),
                auto_update_on_startup: true,
                auto_resume_interrupted_tasks: true,
            },
        )
        .unwrap();
        assert!(should_hide_on_close_request(&state));

        state.quitting.store(true, Ordering::SeqCst);
        assert!(!should_hide_on_close_request(&state));
    }

    #[test]
    fn updater_config_validation_distinguishes_unconfigured_and_configured() {
        assert!(!is_updater_config_value_valid(None));
        assert!(!is_updater_config_value_valid(Some(&json!({}))));
        assert!(!is_updater_config_value_valid(Some(&json!({
            "pubkey": "",
            "endpoints": ["https://github.com/Seriora-Research/seri-desk/releases/latest/download/latest.json"]
        }))));
        assert!(!is_updater_config_value_valid(Some(&json!({
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6...",
            "endpoints": []
        }))));
        assert!(is_updater_config_value_valid(Some(&json!({
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6...",
            "endpoints": ["https://github.com/Seriora-Research/seri-desk/releases/latest/download/latest.json"]
        }))));
    }

    #[test]
    fn update_progress_event_and_install_result_serialize_cleanly() {
        let downloading = UpdateProgressEvent::Downloading {
            downloaded_bytes: 2_048,
            total_bytes: Some(4_096),
            percent: Some(50),
        };
        let downloading_json = serde_json::to_value(&downloading).unwrap();
        assert_eq!(
            downloading_json,
            json!({
                "stage": "downloading",
                "downloadedBytes": 2048,
                "totalBytes": 4096,
                "percent": 50
            })
        );
        assert_eq!(
            serde_json::from_value::<UpdateProgressEvent>(downloading_json).unwrap(),
            downloading
        );

        let installing_json = serde_json::to_value(UpdateProgressEvent::Installing).unwrap();
        assert_eq!(installing_json, json!({ "stage": "installing" }));

        let installed = UpdateProgressEvent::Installed {
            version: "0.1.0-beta.2".to_string(),
            restart_required: true,
        };
        let installed_json = serde_json::to_value(&installed).unwrap();
        assert_eq!(
            installed_json,
            json!({
                "stage": "installed",
                "version": "0.1.0-beta.2",
                "restartRequired": true
            })
        );
        assert_eq!(
            serde_json::from_value::<UpdateProgressEvent>(installed_json).unwrap(),
            installed
        );

        let err_event = UpdateProgressEvent::Error {
            message: "network timeout".to_string(),
        };
        let err_json = serde_json::to_value(&err_event).unwrap();
        assert_eq!(
            err_json,
            json!({
                "stage": "error",
                "message": "network timeout"
            })
        );

        let result = UpdateInstallResult {
            installed: true,
            version: Some("0.1.0-beta.2".to_string()),
            restart_required: true,
            message: None,
        };
        let result_json = serde_json::to_value(&result).unwrap();
        assert_eq!(
            result_json,
            json!({
                "installed": true,
                "version": "0.1.0-beta.2",
                "restartRequired": true,
                "message": null
            })
        );
        assert_eq!(
            serde_json::from_value::<UpdateInstallResult>(result_json).unwrap(),
            result
        );
    }

    #[test]
    fn compute_update_percent_handles_zero_none_normal_and_overflow() {
        assert_eq!(compute_update_percent(100, None), None);
        assert_eq!(compute_update_percent(100, Some(0)), None);
        assert_eq!(compute_update_percent(0, Some(100)), Some(0));
        assert_eq!(compute_update_percent(25, Some(100)), Some(25));
        assert_eq!(compute_update_percent(100, Some(100)), Some(100));
        assert_eq!(compute_update_percent(250, Some(100)), Some(100));
        assert_eq!(compute_update_percent(u64::MAX, Some(u64::MAX)), Some(100));
        assert_eq!(compute_update_percent(u64::MAX, Some(1)), Some(100));
    }

    #[test]
    fn update_in_progress_guard_rejects_concurrent_and_resets_on_drop() {
        let (_dir, state) = test_state();
        assert!(!state.update_in_progress.load(Ordering::SeqCst));

        {
            let guard = UpdateInProgressGuard::try_acquire(&state.update_in_progress);
            assert!(guard.is_some());
            assert!(state.update_in_progress.load(Ordering::SeqCst));
            assert!(UpdateInProgressGuard::try_acquire(&state.update_in_progress).is_none());
        }

        assert!(!state.update_in_progress.load(Ordering::SeqCst));

        let panic_result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = UpdateInProgressGuard::try_acquire(&state.update_in_progress)
                .expect("guard should acquire after previous drop");
            assert!(state.update_in_progress.load(Ordering::SeqCst));
            panic!("simulated failure while updating");
        }));
        assert!(panic_result.is_err());
        assert!(!state.update_in_progress.load(Ordering::SeqCst));
        assert!(UpdateInProgressGuard::try_acquire(&state.update_in_progress).is_some());
    }

    #[test]
    fn parse_tray_menu_action_maps_known_items_including_check_for_updates() {
        assert_eq!(
            parse_tray_menu_action("show-seri"),
            Some(TrayMenuAction::Show)
        );
        assert_eq!(
            parse_tray_menu_action("check-for-updates"),
            Some(TrayMenuAction::CheckForUpdates)
        );
        assert_eq!(
            parse_tray_menu_action("quit-seri"),
            Some(TrayMenuAction::Quit)
        );
        assert_eq!(parse_tray_menu_action("unknown"), None);
    }

    #[test]
    fn startup_gate_state_transitions_and_idempotency() {
        use crate::state::StartupGateState;

        let mut ui_first = StartupGateState::default();
        assert!(!ui_first.mark_ui_ready());
        assert!(!ui_first.revealed);
        assert!(!ui_first.force_reveal_if_gate_done());
        assert_eq!(ui_first.mark_update_gate_done(), GateTransition::RevealNow);
        assert!(ui_first.revealed);
        assert!(!ui_first.mark_ui_ready());
        assert_eq!(ui_first.mark_update_gate_done(), GateTransition::NoOp);
        assert!(!ui_first.force_reveal_if_gate_done());

        let mut gate_first = StartupGateState::default();
        assert_eq!(
            gate_first.mark_update_gate_done(),
            GateTransition::WaitingForPeer
        );
        assert_eq!(gate_first.mark_update_gate_done(), GateTransition::NoOp);
        assert!(!gate_first.revealed);
        assert!(gate_first.mark_ui_ready());
        assert!(gate_first.revealed);
        assert!(!gate_first.mark_ui_ready());
        assert!(!gate_first.force_reveal_if_gate_done());

        let mut fallback_case = StartupGateState::default();
        assert!(!fallback_case.force_reveal_if_gate_done());
        assert_eq!(
            fallback_case.mark_update_gate_done(),
            GateTransition::WaitingForPeer
        );
        assert!(fallback_case.force_reveal_if_gate_done());
        assert!(fallback_case.revealed);
        assert!(!fallback_case.mark_ui_ready());
        assert!(!fallback_case.force_reveal());
    }

    #[test]
    fn should_run_background_update_check_enforces_cooldown() {
        let now = Instant::now();
        let cooldown = Duration::from_secs(15 * 60);

        assert!(should_run_background_update_check(None, now, cooldown));
        assert!(!should_run_background_update_check(
            Some(now),
            now,
            cooldown
        ));

        let ten_min_later = now + Duration::from_secs(10 * 60);
        assert!(!should_run_background_update_check(
            Some(now),
            ten_min_later,
            cooldown
        ));

        let fifteen_min_later = now + cooldown;
        assert!(should_run_background_update_check(
            Some(now),
            fifteen_min_later,
            cooldown
        ));
    }

    #[test]
    fn splash_status_event_serializes_cleanly() {
        let event = SplashStatusEvent {
            phase: SplashStatusPhase::Downloading,
            message: Some("Downloading v0.1.0-beta.6...".to_string()),
            percent: Some(64),
        };
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({
                "phase": "downloading",
                "message": "Downloading v0.1.0-beta.6...",
                "percent": 64
            })
        );
    }
}
