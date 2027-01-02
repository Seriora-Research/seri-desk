//! Portable zero-token OS event watchers (filesystem, process, loopback port, resource)
//! and opt-in LAN Wake-on-LAN helpers for Seri Desktop & `seri-daemon`.
//!
//! Deliberately zero OS Accessibility / TCC / UI Automation dependencies.

pub mod error;
pub mod power;
pub mod types;
pub mod watchers;

pub use error::OsError;
pub use power::{
    build_wol_magic_packet, parse_mac_address, read_power_status, send_wol_magic_packet,
};
pub use types::{
    OsEventCallback, OsEventPayload, OsEventTriggerConfig, OsTriggerKind, OsWatcherRuntimeStatus,
    OsWatcherSpec, OsWatcherStatusEntry, PortTriggerCondition, PowerStatus,
    ProcessTriggerCondition, ResourceMetricKind, WolResult, DEFAULT_COOLDOWN_SECS,
    DEFAULT_FS_STABILITY_MS, DEFAULT_MAX_FIRES_PER_HOUR, MAX_FIRES_PER_HOUR_LIMIT,
};
pub use watchers::{is_excluded_watch_path, FireRateLimiter, OsWatcherRuntime};
