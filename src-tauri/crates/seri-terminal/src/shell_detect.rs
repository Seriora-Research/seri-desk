use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::types::{CustomShellConfig, ShellFamily, ShellProfile};

const SHELL_CACHE_TTL: Duration = Duration::from_secs(60);

struct CachedShellList {
    fetched_at: Instant,
    profiles: Vec<ShellProfile>,
}

/// Lazy cross-OS detector for installed shells on Windows, macOS, and Linux.
/// Runs zero subprocesses at construction time and caches results for 60 seconds.
pub struct ShellDetector {
    cache: Mutex<Option<CachedShellList>>,
}

impl Default for ShellDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl ShellDetector {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(None),
        }
    }

    pub fn invalidate(&self) {
        if let Ok(mut guard) = self.cache.lock() {
            *guard = None;
        }
    }

    pub fn list_profiles(
        &self,
        include_wsl: bool,
        custom: Option<&CustomShellConfig>,
    ) -> Vec<ShellProfile> {
        let mut profiles = {
            let guard = self.cache.lock().expect("shell detector lock");
            if let Some(cached) = guard.as_ref() {
                if cached.fetched_at.elapsed() < SHELL_CACHE_TTL
                    && (!include_wsl
                        || cached.profiles.iter().any(|p| p.family == ShellFamily::Wsl)
                        || !cfg!(windows))
                {
                    cached.profiles.clone()
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        };

        if profiles.is_empty() {
            profiles = discover_os_shells(include_wsl);
            if let Ok(mut guard) = self.cache.lock() {
                *guard = Some(CachedShellList {
                    fetched_at: Instant::now(),
                    profiles: profiles.clone(),
                });
            }
        }

        if let Some(custom_cfg) = custom {
            if let Some(profile) = build_custom_profile(custom_cfg) {
                profiles.push(profile);
            }
        }

        profiles
    }

    pub fn resolve_profile(
        &self,
        requested_id: Option<&str>,
        for_agent: bool,
        allow_wsl_for_agent: bool,
        custom: Option<&CustomShellConfig>,
    ) -> Option<ShellProfile> {
        let include_wsl =
            requested_id.is_some_and(|id| id.starts_with("wsl:")) || (!for_agent && cfg!(windows));
        let profiles = self.list_profiles(include_wsl, custom);

        if let Some(req) = requested_id.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(found) = profiles.iter().find(|p| p.id.eq_ignore_ascii_case(req)) {
                if !for_agent
                    || found.agent_eligible
                    || (allow_wsl_for_agent && found.family == ShellFamily::Wsl)
                {
                    return Some(found.clone());
                }
            }
        }

        if for_agent {
            profiles
                .iter()
                .find(|p| p.agent_eligible && p.supports_osc133 && p.is_os_default)
                .or_else(|| {
                    profiles
                        .iter()
                        .find(|p| p.agent_eligible && p.supports_osc133)
                })
                .or_else(|| profiles.iter().find(|p| p.agent_eligible))
                .cloned()
        } else {
            profiles
                .iter()
                .find(|p| p.is_os_default)
                .or_else(|| profiles.first())
                .cloned()
        }
    }
}

fn build_custom_profile(cfg: &CustomShellConfig) -> Option<ShellProfile> {
    let exe = cfg.executable.trim();
    if exe.is_empty() {
        return None;
    }
    let path = PathBuf::from(exe);
    if !is_usable_executable(&path) {
        return None;
    }
    let family = classify_shell_family(&path);
    let label = cfg
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Custom Shell")
        .to_string();
    Some(ShellProfile {
        id: "custom".to_string(),
        label,
        family,
        executable: path.to_string_lossy().into_owned(),
        default_args: cfg.args.clone(),
        is_os_default: false,
        supports_osc133: matches!(
            family,
            ShellFamily::PowerShell | ShellFamily::Bash | ShellFamily::Zsh | ShellFamily::Fish
        ),
        supports_clean_mode: matches!(
            family,
            ShellFamily::PowerShell | ShellFamily::Bash | ShellFamily::Zsh
        ),
        agent_eligible: false,
    })
}

pub fn classify_shell_family(path: &Path) -> ShellFamily {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match stem.as_str() {
        "pwsh" | "powershell" => ShellFamily::PowerShell,
        "bash" => ShellFamily::Bash,
        "zsh" => ShellFamily::Zsh,
        "fish" => ShellFamily::Fish,
        "cmd" => ShellFamily::Cmd,
        "wsl" => ShellFamily::Wsl,
        "sh" | "dash" | "ash" => ShellFamily::PosixSh,
        _ => ShellFamily::Other,
    }
}

fn is_usable_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if is_usable_executable(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(windows)]
fn discover_os_shells(include_wsl: bool) -> Vec<ShellProfile> {
    let mut out = Vec::new();
    let mut has_default = false;

    let program_files = std::env::var_os("ProgramFiles").map(PathBuf::from);
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));

    // 1. PowerShell 7+ (pwsh.exe) — preferred Windows default when present
    let pwsh_candidates = [
        find_in_path(&["pwsh.exe"]),
        program_files
            .as_ref()
            .map(|p| p.join("PowerShell").join("7").join("pwsh.exe")),
    ];
    if let Some(pwsh) = pwsh_candidates
        .into_iter()
        .flatten()
        .find(|p| is_usable_executable(p))
    {
        has_default = true;
        out.push(ShellProfile {
            id: "pwsh".to_string(),
            label: "PowerShell 7".to_string(),
            family: ShellFamily::PowerShell,
            executable: pwsh.to_string_lossy().into_owned(),
            default_args: Vec::new(),
            is_os_default: true,
            supports_osc133: true,
            supports_clean_mode: true,
            agent_eligible: true,
        });
    }

    // 2. Windows PowerShell 5.1 (guaranteed fallback on Windows)
    let ps51 = system_root
        .join("System32")
        .join("WindowsPowerShell")
        .join("v1.0")
        .join("powershell.exe");
    let ps51 = if is_usable_executable(&ps51) {
        Some(ps51)
    } else {
        find_in_path(&["powershell.exe"])
    };
    if let Some(ps) = ps51 {
        let is_default = !has_default;
        has_default = true;
        out.push(ShellProfile {
            id: "powershell".to_string(),
            label: "Windows PowerShell".to_string(),
            family: ShellFamily::PowerShell,
            executable: ps.to_string_lossy().into_owned(),
            default_args: Vec::new(),
            is_os_default: is_default,
            supports_osc133: true,
            supports_clean_mode: true,
            agent_eligible: true,
        });
    }

    // 3. Git Bash
    let git_bash_candidates = [
        program_files
            .as_ref()
            .map(|p| p.join("Git").join("bin").join("bash.exe")),
        local_app_data
            .as_ref()
            .map(|p| p.join("Programs").join("Git").join("bin").join("bash.exe")),
    ];
    if let Some(git_bash) = git_bash_candidates
        .into_iter()
        .flatten()
        .find(|p| is_usable_executable(p))
    {
        out.push(ShellProfile {
            id: "git-bash".to_string(),
            label: "Git Bash".to_string(),
            family: ShellFamily::Bash,
            executable: git_bash.to_string_lossy().into_owned(),
            default_args: Vec::new(),
            is_os_default: false,
            supports_osc133: true,
            supports_clean_mode: true,
            agent_eligible: true,
        });
    }

    // 4. Command Prompt (cmd.exe)
    let cmd_exe = std::env::var_os("COMSPEC")
        .map(PathBuf::from)
        .filter(|p| is_usable_executable(p))
        .unwrap_or_else(|| system_root.join("System32").join("cmd.exe"));
    if is_usable_executable(&cmd_exe) {
        let is_default = !has_default;
        out.push(ShellProfile {
            id: "cmd".to_string(),
            label: "Command Prompt".to_string(),
            family: ShellFamily::Cmd,
            executable: cmd_exe.to_string_lossy().into_owned(),
            default_args: Vec::new(),
            is_os_default: is_default,
            supports_osc133: false,
            supports_clean_mode: false,
            agent_eligible: true,
        });
    }

    // 5. Optional Nushell
    if let Some(nu) = find_in_path(&["nu.exe"]) {
        out.push(ShellProfile {
            id: "nu".to_string(),
            label: "Nushell".to_string(),
            family: ShellFamily::Other,
            executable: nu.to_string_lossy().into_owned(),
            default_args: Vec::new(),
            is_os_default: false,
            supports_osc133: false,
            supports_clean_mode: false,
            agent_eligible: false,
        });
    }

    // 6. WSL distros (probed lazily only when requested)
    if include_wsl {
        let wsl_exe = system_root.join("System32").join("wsl.exe");
        if is_usable_executable(&wsl_exe) {
            for distro in discover_wsl_distros(&wsl_exe) {
                let id = format!("wsl:{distro}");
                out.push(ShellProfile {
                    id,
                    label: format!("WSL · {distro}"),
                    family: ShellFamily::Wsl,
                    executable: wsl_exe.to_string_lossy().into_owned(),
                    default_args: vec!["-d".to_string(), distro],
                    is_os_default: false,
                    supports_osc133: false,
                    supports_clean_mode: false,
                    // WSL crosses the Linux VM boundary outside Win32 Job Objects / FS boundaries.
                    agent_eligible: false,
                });
            }
        }
    }

    out
}

#[cfg(windows)]
fn discover_wsl_distros(wsl_exe: &Path) -> Vec<String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    let Ok(output) = Command::new(wsl_exe)
        .args(["-l", "-q"])
        .creation_flags(seri_core::process::CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_wsl_distro_output(&output.stdout)
}

/// Parses `wsl.exe -l -q` output, which is UTF-16LE on Windows (with fallback to UTF-8).
pub fn parse_wsl_distro_output(raw: &[u8]) -> Vec<String> {
    let decoded = if raw.len() >= 2
        && raw.len().is_multiple_of(2)
        && raw.iter().skip(1).step_by(2).any(|&b| b == 0)
    {
        let u16s: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&u16s)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    };

    decoded
        .lines()
        .map(|line| line.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c == '\0'))
        .filter(|line| {
            !line.is_empty()
                && !line.eq_ignore_ascii_case("docker-desktop")
                && !line.eq_ignore_ascii_case("docker-desktop-data")
        })
        .map(ToString::to_string)
        .collect()
}

#[cfg(unix)]
fn discover_os_shells(_include_wsl: bool) -> Vec<ShellProfile> {
    use std::collections::HashSet;

    let mut candidates: Vec<PathBuf> = Vec::new();
    let user_shell = std::env::var_os("SHELL").map(PathBuf::from);
    if let Some(ref sh) = user_shell {
        candidates.push(sh.clone());
    }

    if let Ok(etc_shells) = std::fs::read_to_string("/etc/shells") {
        for line in parse_etc_shells(&etc_shells) {
            candidates.push(PathBuf::from(line));
        }
    }

    for extra in [
        "/opt/homebrew/bin/zsh",
        "/opt/homebrew/bin/bash",
        "/opt/homebrew/bin/fish",
        "/opt/homebrew/bin/nu",
        "/usr/local/bin/zsh",
        "/usr/local/bin/bash",
        "/usr/local/bin/fish",
        "/usr/local/bin/nu",
        "/bin/zsh",
        "/bin/bash",
        "/usr/bin/fish",
        "/bin/sh",
    ] {
        candidates.push(PathBuf::from(extra));
    }

    for name in ["zsh", "bash", "fish", "nu", "sh"] {
        if let Some(found) = find_in_path(&[name]) {
            candidates.push(found);
        }
    }

    let user_canon = user_shell
        .as_ref()
        .and_then(|p| std::fs::canonicalize(p).ok());

    let mut seen_canon: HashSet<PathBuf> = HashSet::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut out = Vec::new();

    for path in candidates {
        if !is_usable_executable(&path) {
            continue;
        }
        let canon = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !seen_canon.insert(canon.clone()) {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("shell")
            .to_ascii_lowercase();
        if matches!(stem.as_str(), "nologin" | "false" | "true") {
            continue;
        }
        let family = classify_shell_family(&path);
        let id = if seen_ids.contains(&stem) {
            let suffix = path
                .parent()
                .and_then(|p| p.file_name())
                .and_then(|s| s.to_str())
                .unwrap_or("alt");
            format!("{stem}-{suffix}")
        } else {
            stem.clone()
        };
        seen_ids.insert(id.clone());

        let label = match family {
            ShellFamily::Zsh => "Zsh".to_string(),
            ShellFamily::Bash => "Bash".to_string(),
            ShellFamily::Fish => "Fish".to_string(),
            ShellFamily::PosixSh => stem.clone(),
            _ => stem.clone(),
        };
        let is_os_default = user_canon.as_ref().is_some_and(|u| u == &canon)
            || user_shell.as_ref().is_some_and(|u| u == &path);
        let supports_osc133 = matches!(
            family,
            ShellFamily::Bash | ShellFamily::Zsh | ShellFamily::Fish
        );
        let supports_clean_mode = matches!(family, ShellFamily::Bash | ShellFamily::Zsh);
        let agent_eligible = matches!(
            family,
            ShellFamily::Bash | ShellFamily::Zsh | ShellFamily::Fish | ShellFamily::PosixSh
        );

        out.push(ShellProfile {
            id,
            label,
            family,
            executable: path.to_string_lossy().into_owned(),
            default_args: Vec::new(),
            is_os_default,
            supports_osc133,
            supports_clean_mode,
            agent_eligible,
        });
    }

    if !out.iter().any(|p| p.is_os_default) {
        if let Some(first) = out.first_mut() {
            first.is_os_default = true;
        }
    }

    out
}

pub fn parse_etc_shells(contents: &str) -> Vec<String> {
    contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter(|line| !line.ends_with("/nologin") && !line.ends_with("/false"))
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utf16le_wsl_distro_output_and_skips_docker_internal_distros() {
        let text = "\u{feff}Ubuntu-24.04\r\ndocker-desktop\r\ndocker-desktop-data\r\nDebian\r\n";
        let utf16_bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let distros = parse_wsl_distro_output(&utf16_bytes);
        assert_eq!(distros, vec!["Ubuntu-24.04", "Debian"]);
    }

    #[test]
    fn parses_etc_shells_skipping_comments_and_nologin() {
        let raw = "# valid login shells\n/bin/zsh\n/bin/bash\n/usr/sbin/nologin\n/bin/false\n/opt/homebrew/bin/fish\n";
        let shells = parse_etc_shells(raw);
        assert_eq!(
            shells,
            vec!["/bin/zsh", "/bin/bash", "/opt/homebrew/bin/fish"]
        );
    }

    #[test]
    fn detects_at_least_one_native_os_shell_lazily() {
        let detector = ShellDetector::new();
        let profiles = detector.list_profiles(false, None);
        assert!(
            !profiles.is_empty(),
            "host OS should expose at least one shell"
        );
        assert!(
            profiles.iter().any(|p| p.is_os_default),
            "one profile must be marked as OS default"
        );
        let agent_default = detector.resolve_profile(None, true, false, None);
        assert!(
            agent_default.is_some(),
            "host OS must resolve an agent-eligible default shell"
        );
    }
}
