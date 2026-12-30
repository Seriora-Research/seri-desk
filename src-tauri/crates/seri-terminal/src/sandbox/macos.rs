use std::path::Path;

use crate::sandbox::OsSandboxPolicy;

#[cfg(target_os = "macos")]
use std::path::PathBuf;

#[cfg(target_os = "macos")]
use crate::sandbox::OsSandboxCapabilities;

fn escape_sbpl_string(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

fn push_subpath_variants(lines: &mut Vec<String>, rule_prefix: &str, path: &Path) {
    let raw = escape_sbpl_string(path);
    lines.push(format!("({rule_prefix} (subpath \"{raw}\"))"));
    if let Ok(canon) = std::fs::canonicalize(path) {
        let canon_str = escape_sbpl_string(&canon);
        if canon_str != raw {
            lines.push(format!("({rule_prefix} (subpath \"{canon_str}\"))"));
        }
    }
}

/// Generates a Seatbelt SBPL profile for agent-spawned macOS PTY sessions:
/// - Restricts file writes to workspace roots, temp directories, `/dev`, and runtime dir.
/// - Denies reads & writes to Seri protected system roots (`SERI_DATA_DIR`) and sensitive credential stores.
///
/// Note: Apple SBPL only permits `*` or `localhost` in `(remote ip ...)` filters, so arbitrary
/// IP literals such as cloud IMDS cannot be expressed in SBPL and are enforced at the tool layer.
pub fn build_macos_sbpl_profile(policy: &OsSandboxPolicy) -> String {
    let mut lines = vec![
        "(version 1)".to_string(),
        "(allow default)".to_string(),
        "(deny file-write*)".to_string(),
        "(allow file-write* (subpath \"/dev\"))".to_string(),
        "(allow file-write* (subpath \"/tmp\"))".to_string(),
        "(allow file-write* (subpath \"/private/tmp\"))".to_string(),
        "(allow file-write* (subpath \"/private/var/folders\"))".to_string(),
        "(allow file-write* (subpath \"/var/folders\"))".to_string(),
    ];

    push_subpath_variants(&mut lines, "allow file-write*", &policy.runtime_dir);

    if let Some(tmpdir) = std::env::var_os("TMPDIR") {
        let p = Path::new(&tmpdir);
        if p.is_absolute() {
            push_subpath_variants(&mut lines, "allow file-write*", p);
        }
    }

    for root in &policy.workspace_roots {
        push_subpath_variants(&mut lines, "allow file-write*", root);
    }

    if let Some(home) = std::env::var_os("HOME") {
        let home_path = Path::new(&home);
        for cache_rel in [".cache", ".npm", ".cargo", ".rustup", "Library/Caches"] {
            let cache_dir = home_path.join(cache_rel);
            push_subpath_variants(&mut lines, "allow file-write*", &cache_dir);
        }
        for sensitive_rel in [".ssh", ".aws/credentials", "Library/Keychains"] {
            let sens_path = home_path.join(sensitive_rel);
            push_subpath_variants(&mut lines, "deny file-read*", &sens_path);
            push_subpath_variants(&mut lines, "deny file-write*", &sens_path);
        }
    }

    for protected in &policy.protected_system_roots {
        push_subpath_variants(&mut lines, "deny file-read*", protected);
        push_subpath_variants(&mut lines, "deny file-write*", protected);
    }

    lines.join("\n")
}

#[cfg(target_os = "macos")]
pub fn detect_macos_sandbox_capabilities() -> OsSandboxCapabilities {
    let available = Path::new("/usr/bin/sandbox-exec").is_file();
    OsSandboxCapabilities {
        platform: "macos".to_string(),
        supported: available,
        mechanism: if available {
            "macos-seatbelt-sbpl".to_string()
        } else {
            "process-group".to_string()
        },
        summary: if available {
            "macOS Seatbelt SBPL filesystem write-scoping & protected-root containment active for agent terminals."
                .to_string()
        } else {
            "sandbox-exec not found; using POSIX process-group teardown only.".to_string()
        },
    }
}

/// If `/usr/bin/sandbox-exec` is available and policy is enabled, writes a 0600 SBPL profile
/// into `policy.runtime_dir` and returns `(wrapped_program, wrapped_args, cleanup_profile_path)`.
#[cfg(target_os = "macos")]
pub fn prepare_macos_sandbox_wrap(
    policy: &OsSandboxPolicy,
    program: &Path,
    args: &[String],
    terminal_id: &str,
) -> Option<(PathBuf, Vec<String>, PathBuf)> {
    if !policy.enabled {
        return None;
    }
    let sandbox_bin = Path::new("/usr/bin/sandbox-exec");
    if !sandbox_bin.is_file() {
        return None;
    }
    let _ = std::fs::create_dir_all(&policy.runtime_dir);
    let profile_path = policy
        .runtime_dir
        .join(format!("seri-sandbox-{terminal_id}.sb"));
    let sbpl = build_macos_sbpl_profile(policy);
    if std::fs::write(&profile_path, sbpl).is_err() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&profile_path, std::fs::Permissions::from_mode(0o600));
    }

    let mut wrapped_args = Vec::with_capacity(args.len() + 4);
    wrapped_args.push("-f".to_string());
    wrapped_args.push(profile_path.to_string_lossy().into_owned());
    wrapped_args.push("--".to_string());
    wrapped_args.push(program.to_string_lossy().into_owned());
    wrapped_args.extend(args.iter().cloned());

    Some((sandbox_bin.to_path_buf(), wrapped_args, profile_path))
}
