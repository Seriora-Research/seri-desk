use std::sync::Arc;

use serde::{Deserialize, Serialize};
use specta_typescript::Number;

pub const DEFAULT_FS_STABILITY_MS: u32 = 1_500;
pub const DEFAULT_COOLDOWN_SECS: u32 = 60;
pub const DEFAULT_MAX_FIRES_PER_HOUR: u32 = 10;
pub const MAX_FIRES_PER_HOUR_LIMIT: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum OsTriggerKind {
    FsWatch,
    ProcessWatch,
    PortWatch,
    ResourceWatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ProcessTriggerCondition {
    Started,
    Exited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum PortTriggerCondition {
    Opened,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum ResourceMetricKind {
    Cpu,
    Memory,
    Disk,
}

fn default_stability_ms() -> u32 {
    DEFAULT_FS_STABILITY_MS
}

fn default_cooldown_secs() -> u32 {
    DEFAULT_COOLDOWN_SECS
}

fn default_max_fires_per_hour() -> u32 {
    DEFAULT_MAX_FIRES_PER_HOUR
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum OsEventTriggerConfig {
    FsWatch {
        path: String,
        #[serde(default)]
        recursive: bool,
        #[serde(default)]
        extensions: Vec<String>,
        #[serde(default = "default_stability_ms")]
        stability_ms: u32,
        #[serde(default = "default_cooldown_secs")]
        cooldown_secs: u32,
        #[serde(default = "default_max_fires_per_hour")]
        max_fires_per_hour: u32,
    },
    ProcessWatch {
        process_name: String,
        trigger_on: ProcessTriggerCondition,
        #[serde(default = "default_cooldown_secs")]
        cooldown_secs: u32,
        #[serde(default = "default_max_fires_per_hour")]
        max_fires_per_hour: u32,
    },
    PortWatch {
        port: u16,
        trigger_on: PortTriggerCondition,
        #[serde(default = "default_cooldown_secs")]
        cooldown_secs: u32,
        #[serde(default = "default_max_fires_per_hour")]
        max_fires_per_hour: u32,
    },
    ResourceWatch {
        metric: ResourceMetricKind,
        threshold_pct: u8,
        #[serde(default = "default_cooldown_secs")]
        cooldown_secs: u32,
        #[serde(default = "default_max_fires_per_hour")]
        max_fires_per_hour: u32,
    },
}

impl OsEventTriggerConfig {
    pub fn kind(&self) -> OsTriggerKind {
        match self {
            Self::FsWatch { .. } => OsTriggerKind::FsWatch,
            Self::ProcessWatch { .. } => OsTriggerKind::ProcessWatch,
            Self::PortWatch { .. } => OsTriggerKind::PortWatch,
            Self::ResourceWatch { .. } => OsTriggerKind::ResourceWatch,
        }
    }

    pub fn cooldown_secs(&self) -> u32 {
        match self {
            Self::FsWatch { cooldown_secs, .. }
            | Self::ProcessWatch { cooldown_secs, .. }
            | Self::PortWatch { cooldown_secs, .. }
            | Self::ResourceWatch { cooldown_secs, .. } => *cooldown_secs,
        }
    }

    pub fn max_fires_per_hour(&self) -> u32 {
        let raw = match self {
            Self::FsWatch {
                max_fires_per_hour, ..
            }
            | Self::ProcessWatch {
                max_fires_per_hour, ..
            }
            | Self::PortWatch {
                max_fires_per_hour, ..
            }
            | Self::ResourceWatch {
                max_fires_per_hour, ..
            } => *max_fires_per_hour,
        };
        raw.clamp(1, MAX_FIRES_PER_HOUR_LIMIT)
    }

    pub fn target_summary(&self) -> String {
        match self {
            Self::FsWatch { path, .. } => format!("Folder: {path}"),
            Self::ProcessWatch {
                process_name,
                trigger_on,
                ..
            } => format!("Process '{process_name}' ({trigger_on:?})"),
            Self::PortWatch {
                port, trigger_on, ..
            } => format!("127.0.0.1:{port} ({trigger_on:?})"),
            Self::ResourceWatch {
                metric,
                threshold_pct,
                ..
            } => format!("{metric:?} >= {threshold_pct}%"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsWatcherSpec {
    pub schedule_id: String,
    pub name: String,
    pub config: OsEventTriggerConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OsEventPayload {
    pub schedule_id: String,
    pub trigger_kind: OsTriggerKind,
    pub summary: String,
    pub dedupe_key: String,
    #[specta(type = Number)]
    pub occurred_at_ms: i64,
}

pub type OsEventCallback = Arc<dyn Fn(OsEventPayload) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OsWatcherStatusEntry {
    pub schedule_id: String,
    pub name: String,
    pub trigger_kind: OsTriggerKind,
    pub target_summary: String,
    pub fires_last_hour: u32,
    pub max_fires_per_hour: u32,
    pub circuit_open: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OsWatcherRuntimeStatus {
    pub active_watcher_count: u32,
    pub total_fired_events: u32,
    pub watchers: Vec<OsWatcherStatusEntry>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct PowerStatus {
    pub on_ac_power: Option<bool>,
    pub battery_pct: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct WolResult {
    pub mac_address: String,
    pub broadcast_addr: String,
    pub bytes_sent: u32,
}
