use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use tokio::net::TcpStream;

use crate::emulator::ShellIntegrationPhase;
use crate::pty::OsForegroundInfo;
use crate::types::{TerminalActivityState, TerminalKind};

pub const QUIET_PROMPT_THRESHOLD: Duration = Duration::from_millis(1_200);
pub const SECRET_PROMPT_QUIET_THRESHOLD: Duration = Duration::from_millis(250);
pub const CPU_DELTA_SAMPLE_WINDOW: Duration = Duration::from_millis(250);
/// >1% CPU core over 250ms = 2,500 us of combined kernel + user CPU time.
pub const COMPILING_CPU_DELTA_THRESHOLD_US: u64 = 2_500;

struct PromptPatterns {
    secret_prompt: Regex,
    interactive_prompt: Regex,
}

fn prompt_patterns() -> &'static PromptPatterns {
    static PATTERNS: OnceLock<PromptPatterns> = OnceLock::new();
    PATTERNS.get_or_init(|| PromptPatterns {
        secret_prompt: Regex::new(
            r"(?i)(?:password|passphrase|passcode|pin\b|otp\b|2fa|verification code|enter\s+(?:api\s+)?token|access\s+token|secret\s+key|sudo.*:)\s*[:?>]?\s*$",
        )
        .expect("valid secret prompt regex"),
        interactive_prompt: Regex::new(
            r"(?i)(?:\[(?:y/n|n/y|yes/no)\]|\((?:y/n|n/y|yes/no)\)|continue\?\s*$|proceed\?\s*$|overwrite\?\s*$|confirm\?\s*$|\?\s*$|>>>\s*$|\.\.\.\s*$|\(gdb\)\s*$|\(pdb\)\s*$|sqlite>\s*$|=#\s*$|=>\s*$|›\s*$|:\s*$)",
        )
        .expect("valid interactive prompt regex"),
    })
}

pub fn looks_like_secret_prompt(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && prompt_patterns().secret_prompt.is_match(trimmed)
}

pub fn looks_like_interactive_prompt(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && prompt_patterns().interactive_prompt.is_match(trimmed)
}

pub struct ClassifierInput<'a> {
    pub kind: TerminalKind,
    pub exited: Option<i32>,
    pub stopped: bool,
    pub alt_screen: bool,
    pub shell_phase: ShellIntegrationPhase,
    pub supports_osc133: bool,
    pub has_output: bool,
    pub os_info: &'a OsForegroundInfo,
    pub last_visible_line: &'a str,
    pub quiet_duration: Duration,
    /// Measured CPU delta across `CPU_DELTA_SAMPLE_WINDOW` if a child process is active & quiet.
    pub cpu_delta_us: Option<u64>,
    pub since_start: Duration,
}

/// 4-signal activity classifier distinguishing `PromptReady`, `Running` (incl. silent compiling),
/// `AwaitingInput` (normal vs sensitive password/2FA), and `AltScreenTui`.
pub fn classify_activity(input: &ClassifierInput<'_>) -> TerminalActivityState {
    if let Some(code) = input.exited {
        return TerminalActivityState::Exited { exit_code: code };
    }
    if input.stopped {
        return TerminalActivityState::Stopped;
    }

    let fg_proc = input.os_info.foreground_process.clone();

    // Signal 3a: Alternate screen buffer immediately signals a full-screen TUI.
    if input.alt_screen {
        return TerminalActivityState::AltScreenTui {
            foreground_process: fg_proc,
        };
    }

    // Signal 1: Authenticated OSC 133 PromptReady + no foreground child.
    if input.kind == TerminalKind::Shell
        && input.shell_phase == ShellIntegrationPhase::PromptReady
        && input.os_info.foreground_pid.is_none()
    {
        return TerminalActivityState::PromptReady;
    }

    // Signal 2: OS foreground process introspection fallback for shells without OSC 133
    // (cmd.exe, sh, WSL) or when an OSC 133 shell fails to emit its prompt marker after startup.
    let min_startup_for_fallback = if input.supports_osc133 {
        Duration::from_secs(5)
    } else {
        Duration::from_millis(350)
    };
    if input.kind == TerminalKind::Shell
        && input.has_output
        && input.os_info.foreground_pid.is_none()
        && input.shell_phase != ShellIntegrationPhase::Executing
        && input.since_start >= min_startup_for_fallback
        && input.quiet_duration >= Duration::from_millis(200)
    {
        return TerminalActivityState::PromptReady;
    }

    // Signal 3b: OS echo-off line discipline or explicit secret prompt on quiet foreground child.
    if input.os_info.echo_disabled == Some(true)
        && (input.os_info.foreground_pid.is_some() || input.kind == TerminalKind::Task)
        && input.quiet_duration >= SECRET_PROMPT_QUIET_THRESHOLD
    {
        return TerminalActivityState::AwaitingInput {
            prompt_tail: input.last_visible_line.to_string(),
            sensitive: true,
        };
    }

    if input.quiet_duration >= SECRET_PROMPT_QUIET_THRESHOLD
        && looks_like_secret_prompt(input.last_visible_line)
        && (input.os_info.foreground_pid.is_some() || input.kind == TerminalKind::Task)
    {
        return TerminalActivityState::AwaitingInput {
            prompt_tail: input.last_visible_line.to_string(),
            sensitive: true,
        };
    }

    // Signal 4: CPU-delta tiebreaker distinguishing silent compiling from waiting for input.
    if input.quiet_duration >= QUIET_PROMPT_THRESHOLD
        && (input.os_info.foreground_pid.is_some() || input.kind == TerminalKind::Task)
    {
        if let Some(delta_us) = input.cpu_delta_us {
            if delta_us > COMPILING_CPU_DELTA_THRESHOLD_US {
                return TerminalActivityState::Running {
                    foreground_process: fg_proc,
                };
            }
        }
        if looks_like_interactive_prompt(input.last_visible_line) {
            return TerminalActivityState::AwaitingInput {
                prompt_tail: input.last_visible_line.to_string(),
                sensitive: false,
            };
        }
    }

    if input.kind == TerminalKind::Shell
        && input.os_info.foreground_pid.is_none()
        && input.shell_phase == ShellIntegrationPhase::Unknown
        && (!input.has_output || input.since_start < min_startup_for_fallback)
    {
        return TerminalActivityState::Starting;
    }

    TerminalActivityState::Running {
        foreground_process: fg_proc,
    }
}

/// Probes IPv4 and IPv6 loopback (`127.0.0.1` and `[::1]`) for an open listening TCP port.
pub async fn is_loopback_port_open(port: u16) -> bool {
    if port == 0 {
        return false;
    }
    let timeout = Duration::from_millis(120);
    let v4 = tokio::time::timeout(timeout, TcpStream::connect(("127.0.0.1", port))).await;
    if matches!(v4, Ok(Ok(_))) {
        return true;
    }
    let v6 = tokio::time::timeout(timeout, TcpStream::connect(("::1", port))).await;
    matches!(v6, Ok(Ok(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg_child(name: &str) -> OsForegroundInfo {
        OsForegroundInfo {
            shell_pid: 100,
            foreground_pid: Some(200),
            foreground_process: Some(name.to_string()),
            foreground_cpu_us: Some(50_000),
            echo_disabled: Some(false),
            live_cwd: None,
        }
    }

    #[test]
    fn cpu_delta_keeps_silent_compiler_in_running_state() {
        let info = fg_child("rustc");
        let state = classify_activity(&ClassifierInput {
            kind: TerminalKind::Shell,
            exited: None,
            stopped: false,
            alt_screen: false,
            shell_phase: ShellIntegrationPhase::Executing,
            supports_osc133: true,
            has_output: true,
            os_info: &info,
            last_visible_line: "Compiling seri-terminal:",
            quiet_duration: Duration::from_secs(3),
            cpu_delta_us: Some(80_000),
            since_start: Duration::from_secs(5),
        });
        assert_eq!(
            state,
            TerminalActivityState::Running {
                foreground_process: Some("rustc".to_string())
            }
        );
    }

    #[test]
    fn idle_prompt_with_near_zero_cpu_classifies_as_awaiting_input() {
        let info = fg_child("npm");
        let state = classify_activity(&ClassifierInput {
            kind: TerminalKind::Shell,
            exited: None,
            stopped: false,
            alt_screen: false,
            shell_phase: ShellIntegrationPhase::Executing,
            supports_osc133: true,
            has_output: true,
            os_info: &info,
            last_visible_line: "Proceed? [Y/n]",
            quiet_duration: Duration::from_secs(2),
            cpu_delta_us: Some(100),
            since_start: Duration::from_secs(5),
        });
        assert_eq!(
            state,
            TerminalActivityState::AwaitingInput {
                prompt_tail: "Proceed? [Y/n]".to_string(),
                sensitive: false,
            }
        );
    }

    #[test]
    fn echo_disabled_or_password_prompt_marks_sensitive_awaiting_input() {
        let mut info = fg_child("sudo");
        info.echo_disabled = Some(true);
        let state = classify_activity(&ClassifierInput {
            kind: TerminalKind::Shell,
            exited: None,
            stopped: false,
            alt_screen: false,
            shell_phase: ShellIntegrationPhase::Executing,
            supports_osc133: true,
            has_output: true,
            os_info: &info,
            last_visible_line: "[sudo] password for user:",
            quiet_duration: Duration::from_millis(400),
            cpu_delta_us: None,
            since_start: Duration::from_secs(5),
        });
        assert_eq!(
            state,
            TerminalActivityState::AwaitingInput {
                prompt_tail: "[sudo] password for user:".to_string(),
                sensitive: true,
            }
        );
    }
}
