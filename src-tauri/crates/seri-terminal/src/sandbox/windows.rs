#[cfg(target_os = "windows")]
use crate::sandbox::OsSandboxCapabilities;

#[cfg(target_os = "windows")]
pub fn detect_windows_sandbox_capabilities() -> OsSandboxCapabilities {
    OsSandboxCapabilities {
        platform: "windows".to_string(),
        supported: true,
        mechanism: "windows-job-object-ui-restrictions".to_string(),
        summary: "Windows Job Object (KILL_ON_JOB_CLOSE + UILIMIT_ALL blocking clipboard/SendInput/desktop) + ConPTY isolation active."
            .to_string(),
    }
}
