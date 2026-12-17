use serde::{Deserialize, Serialize};
use specta_typescript::Number;

pub const MAX_CONCURRENT_BROWSER_SESSIONS: usize = 2;
pub const DEFAULT_AX_SNAPSHOT_MAX_CHARS: usize = 16_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserKind {
    Edge,
    Chrome,
    Brave,
    Chromium,
    Custom,
}

impl BrowserKind {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Edge => "Microsoft Edge",
            Self::Chrome => "Google Chrome",
            Self::Brave => "Brave",
            Self::Chromium => "Chromium",
            Self::Custom => "Custom Chromium Browser",
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, specta::Type,
)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserProfileMode {
    #[default]
    Persistent,
    Ephemeral,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserConfig {
    pub enabled: bool,
    pub headless: bool,
    pub allow_localhost: bool,
    #[serde(default)]
    pub profile_mode: BrowserProfileMode,
    #[serde(default)]
    pub custom_binary_path: Option<String>,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            headless: true,
            allow_localhost: true,
            profile_mode: BrowserProfileMode::Persistent,
            custom_binary_path: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ActiveBrowserSessionView {
    pub session_id: String,
    pub current_url: String,
    pub title: String,
    pub headless: bool,
    #[specta(type = Number)]
    pub started_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserRuntimeStatus {
    pub enabled: bool,
    pub headless: bool,
    pub allow_localhost: bool,
    pub profile_mode: BrowserProfileMode,
    pub persistent_profile_path: Option<String>,
    pub persistent_profile_has_data: bool,
    pub binary_found: bool,
    pub browser_kind: Option<BrowserKind>,
    pub binary_path: Option<String>,
    pub custom_binary_path: Option<String>,
    pub active_sessions: Vec<ActiveBrowserSessionView>,
    pub install_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserPageSummary {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserSnapshot {
    pub url: String,
    pub title: String,
    pub tree_text: String,
    pub element_count: usize,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserScreenshot {
    pub url: String,
    pub title: String,
    pub mime: String,
    pub png_bytes: Vec<u8>,
    pub viewport_width: u32,
    pub viewport_height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserScrollResult {
    pub scroll_y: i64,
    pub scroll_height: i64,
    pub viewport_height: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollDirection {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum BrowserNavDirection {
    Back,
    Forward,
    Reload,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BrowserInputEvent {
    #[serde(rename_all = "camelCase")]
    MouseMove {
        x: f64,
        y: f64,
        #[serde(default)]
        buttons: i32,
    },
    #[serde(rename_all = "camelCase")]
    MouseDown {
        x: f64,
        y: f64,
        button: String,
        click_count: i32,
    },
    #[serde(rename_all = "camelCase")]
    MouseUp {
        x: f64,
        y: f64,
        button: String,
        click_count: i32,
    },
    #[serde(rename_all = "camelCase")]
    Wheel {
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
    },
    #[serde(rename_all = "camelCase")]
    KeyDown {
        key: String,
        code: String,
        text: Option<String>,
        modifiers: i32,
    },
    #[serde(rename_all = "camelCase")]
    KeyUp {
        key: String,
        code: String,
        modifiers: i32,
    },
    #[serde(rename_all = "camelCase")]
    InsertText { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserViewportState {
    pub session_id: String,
    pub url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub viewport_width: u32,
    pub viewport_height: u32,
    pub streaming: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserScreencastFrame {
    pub session_id: String,
    pub data_base64: String,
    pub mime: String,
    pub device_width: u32,
    pub device_height: u32,
    pub page_scale_factor: f64,
    pub scroll_offset_x: f64,
    pub scroll_offset_y: f64,
    pub timestamp_ms: i64,
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserActionEvent {
    pub session_id: String,
    pub kind: String,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub label: Option<String>,
    pub timestamp_ms: i64,
}
