use std::sync::atomic::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_updater::UpdaterExt;

use crate::state::AppState;

pub const DESKTOP_PREFERENCES_SETTING_KEY: &str = "desktop.preferences";
pub const SERI_DISABLE_NOTIFICATIONS_ENV: &str = "SERI_DISABLE_NOTIFICATIONS";
pub const SERI_DISABLE_GLOBAL_SHORTCUT_ENV: &str = "SERI_DISABLE_GLOBAL_SHORTCUT";
const TRAY_ID: &str = "seri-tray";
const TRAY_MENU_SHOW_ID: &str = "show-seri";
const TRAY_MENU_QUIT_ID: &str = "quit-seri";
const MAX_SHORTCUT_LEN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DesktopPreferences {
    pub notifications_enabled: bool,
    pub tray_enabled: bool,
    pub quick_launcher_shortcut: Option<String>,
}

impl Default for DesktopPreferences {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            tray_enabled: false,
            quick_launcher_shortcut: None,
        }
    }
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
        quick_launcher_shortcut: normalize_shortcut(prefs.quick_launcher_shortcut)?,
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

pub fn notify_if_unfocused(app: &AppHandle, state: &AppState, title: &str, body: &str) {
    if notifications_disabled_by_env() {
        return;
    }
    let Ok(prefs) = get_desktop_preferences_impl(state) else {
        return;
    };
    if !prefs.notifications_enabled {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        if window.is_focused().unwrap_or(false) {
            return;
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
    let Ok(quit_item) = MenuItem::with_id(app, TRAY_MENU_QUIT_ID, "Quit", true, None::<&str>)
    else {
        return;
    };
    let Ok(menu) = Menu::with_items(app, &[&show_item, &quit_item]) else {
        return;
    };

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("Seri")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            TRAY_MENU_SHOW_ID => reveal_main_window(app),
            TRAY_MENU_QUIT_ID => {
                let state = app.state::<AppState>();
                state.quitting.store(true, Ordering::SeqCst);
                state.scheduler_cancel.cancel();
                state.trajectories.flush_blocking_if_outside_runtime();
                let acp = state.acp.clone();
                let lsp = state.lsp.clone();
                let browser = state.browser.clone();
                let trajectories = state.trajectories.clone();
                tauri::async_runtime::spawn(async move {
                    trajectories.shutdown().await;
                    acp.shutdown().await;
                    lsp.shutdown_all().await;
                    browser.shutdown_all().await;
                });
                app.exit(0);
            }
            _ => {}
        })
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
        assert!(!defaults.tray_enabled);
        assert!(defaults.quick_launcher_shortcut.is_none());

        let updated = update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: false,
                tray_enabled: true,
                quick_launcher_shortcut: Some("  CmdOrCtrl+Shift+Space  ".to_string()),
            },
        )
        .unwrap();
        assert!(!updated.notifications_enabled);
        assert!(updated.tray_enabled);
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
                quick_launcher_shortcut: Some("   ".to_string()),
            },
        )
        .unwrap();
        assert!(cleared.quick_launcher_shortcut.is_none());

        let err = update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: false,
                quick_launcher_shortcut: Some("Ctrl+\nK".to_string()),
            },
        )
        .unwrap_err();
        assert!(err.contains("control characters"));

        let invalid_syntax = update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: false,
                quick_launcher_shortcut: Some("NotARealKey+++".to_string()),
            },
        )
        .unwrap_err();
        assert!(invalid_syntax.contains("Invalid quick launcher shortcut"));
    }

    #[test]
    fn close_to_tray_hides_only_when_tray_enabled_and_not_quitting() {
        let (_dir, state) = test_state();

        assert!(!should_hide_on_close_request(&state));

        update_desktop_preferences_impl(
            &state,
            DesktopPreferences {
                notifications_enabled: true,
                tray_enabled: true,
                quick_launcher_shortcut: Some("Alt+Space".to_string()),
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
}
