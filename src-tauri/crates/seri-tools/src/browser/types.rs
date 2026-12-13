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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct BrowserConfig {
    pub enabled: bool,
    pub headless: bool,
    pub allow_localhost: bool,
    #[serde(default)]
    pub custom_binary_path: Option<String>,
}

impl Default for BrowserConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            headless: true,
            allow_localhost: true,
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
