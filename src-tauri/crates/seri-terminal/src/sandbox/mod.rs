use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub mod linux;
pub mod macos;
pub mod windows;

/// OS-level containment policy attached to agent-spawned terminals when `os_containment_enabled` is true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OsSandboxPolicy {
    pub enabled: bool,
    pub workspace_roots: Vec<PathBuf>,
    pub protected_system_roots: Vec<PathBuf>,
    pub runtime_dir: PathBuf,
    pub deny_cloud_imds: bool,
}

impl Default for OsSandboxPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            workspace_roots: Vec::new(),
            protected_system_roots: Vec::new(),
            runtime_dir: std::env::temp_dir(),
            deny_cloud_imds: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct OsSandboxCapabilities {
    pub platform: String,
    pub supported: bool,
    pub mechanism: String,
    pub summary: String,
}

pub fn detect_sandbox_capabilities() -> OsSandboxCapabilities {
    #[cfg(target_os = "windows")]
    {
        windows::detect_windows_sandbox_capabilities()
    }
    #[cfg(target_os = "macos")]
    {
        macos::detect_macos_sandbox_capabilities()
    }
    #[cfg(target_os = "linux")]
    {
        linux::detect_linux_sandbox_capabilities()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        OsSandboxCapabilities {
            platform: std::env::consts::OS.to_string(),
            supported: false,
            mechanism: "none".to_string(),
            summary: "Process-tree containment only on this target OS.".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_host_sandbox_capabilities() {
        let caps = detect_sandbox_capabilities();
        assert!(!caps.platform.is_empty());
        assert!(!caps.mechanism.is_empty());
        assert!(!caps.summary.is_empty());
    }

    #[test]
    fn builds_valid_macos_sbpl_profile_blocking_protected_roots() {
        let policy = OsSandboxPolicy {
            enabled: true,
            workspace_roots: vec![PathBuf::from("/Users/dev/my-repo")],
            protected_system_roots: vec![PathBuf::from(
                "/Users/dev/Library/Application Support/Seri",
            )],
            runtime_dir: PathBuf::from("/tmp/seri-runtime"),
            deny_cloud_imds: true,
        };
        let sbpl = macos::build_macos_sbpl_profile(&policy);
        assert!(sbpl.contains("(version 1)"));
        assert!(sbpl.contains("(deny file-write*)"));
        assert!(sbpl.contains("/Users/dev/my-repo"));
        assert!(sbpl.contains(
            "(deny file-read* (subpath \"/Users/dev/Library/Application Support/Seri\"))"
        ));
        assert!(sbpl.contains(
            "(deny file-write* (subpath \"/Users/dev/Library/Application Support/Seri\"))"
        ));
        assert!(!sbpl.contains("169.254.169.254"));
    }
}
