use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::TerminalError;
use crate::types::{ShellFamily, ShellProfile};

/// Generated per-terminal shell launch specification with 128-bit nonce-authenticated
/// OSC 133 (prompt/command/exit) and OSC 7 (live CWD) shell integration without
/// mutating any user dotfiles.
#[derive(Debug, Clone)]
pub struct PreparedShellLaunch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub extra_env: BTreeMap<String, String>,
    pub osc_nonce: String,
    pub cleanup_paths: Vec<PathBuf>,
}

pub fn generate_osc_nonce() -> Result<String, TerminalError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|err| TerminalError::SpawnFailed(format!("failed generating OSC nonce: {err}")))?;
    let mut hex = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

pub fn prepare_shell_launch(
    profile: &ShellProfile,
    command: Option<&str>,
    clean_mode: bool,
    runtime_dir: &Path,
    terminal_id: &str,
) -> Result<PreparedShellLaunch, TerminalError> {
    let osc_nonce = generate_osc_nonce()?;
    let program = PathBuf::from(&profile.executable);

    if let Some(cmd_str) = command.map(str::trim).filter(|s| !s.is_empty()) {
        return Ok(prepare_task_command_launch(
            profile, program, cmd_str, clean_mode, osc_nonce,
        ));
    }

    let mut extra_env = BTreeMap::new();
    let mut cleanup_paths = Vec::new();
    let init_root = runtime_dir.join("shell-init");
    std::fs::create_dir_all(&init_root)?;
    restrict_dir_permissions(&init_root);

    let safe_id: String = terminal_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();

    match profile.family {
        ShellFamily::PowerShell => {
            let script_path = init_root.join(format!("init-{safe_id}.ps1"));
            let script = build_powershell_init_script(&osc_nonce, !clean_mode);
            write_restricted_file(&script_path, script.as_bytes())?;
            cleanup_paths.push(script_path.clone());

            let mut args = profile.default_args.clone();
            args.push("-NoLogo".to_string());
            if clean_mode {
                args.push("-NoProfile".to_string());
            }
            args.push("-NoExit".to_string());
            args.push("-ExecutionPolicy".to_string());
            args.push("Bypass".to_string());
            args.push("-File".to_string());
            args.push(script_path.to_string_lossy().into_owned());

            Ok(PreparedShellLaunch {
                program,
                args,
                extra_env,
                osc_nonce,
                cleanup_paths,
            })
        }
        ShellFamily::Bash => {
            let rc_path = init_root.join(format!("init-{safe_id}.bash"));
            let script = build_bash_init_script(&osc_nonce, !clean_mode);
            write_restricted_file(&rc_path, script.as_bytes())?;
            cleanup_paths.push(rc_path.clone());

            let mut args = profile.default_args.clone();
            args.push("--rcfile".to_string());
            args.push(rc_path.to_string_lossy().into_owned());
            args.push("-i".to_string());

            Ok(PreparedShellLaunch {
                program,
                args,
                extra_env,
                osc_nonce,
                cleanup_paths,
            })
        }
        ShellFamily::Zsh => {
            let zdotdir = init_root.join(format!("zdot-{safe_id}"));
            std::fs::create_dir_all(&zdotdir)?;
            restrict_dir_permissions(&zdotdir);
            let zshrc_path = zdotdir.join(".zshrc");
            let orig_zdotdir = std::env::var("ZDOTDIR").ok();
            let script = build_zsh_init_script(&osc_nonce, !clean_mode, orig_zdotdir.as_deref());
            write_restricted_file(&zshrc_path, script.as_bytes())?;
            cleanup_paths.push(zdotdir.clone());

            extra_env.insert(
                "ZDOTDIR".to_string(),
                zdotdir.to_string_lossy().into_owned(),
            );
            let mut args = profile.default_args.clone();
            args.push("-i".to_string());

            Ok(PreparedShellLaunch {
                program,
                args,
                extra_env,
                osc_nonce,
                cleanup_paths,
            })
        }
        ShellFamily::Fish => {
            let fish_path = init_root.join(format!("init-{safe_id}.fish"));
            let script = build_fish_init_script(&osc_nonce);
            write_restricted_file(&fish_path, script.as_bytes())?;
            cleanup_paths.push(fish_path.clone());

            let mut args = profile.default_args.clone();
            args.push("-C".to_string());
            args.push(format!("source '{}'", fish_path.display()));

            Ok(PreparedShellLaunch {
                program,
                args,
                extra_env,
                osc_nonce,
                cleanup_paths,
            })
        }
        ShellFamily::Cmd => {
            let mut args = profile.default_args.clone();
            args.push("/Q".to_string());
            args.push("/K".to_string());
            args.push("chcp 65001 >nul".to_string());
            Ok(PreparedShellLaunch {
                program,
                args,
                extra_env,
                osc_nonce,
                cleanup_paths,
            })
        }
        ShellFamily::Wsl | ShellFamily::PosixSh | ShellFamily::Other => Ok(PreparedShellLaunch {
            program,
            args: profile.default_args.clone(),
            extra_env,
            osc_nonce,
            cleanup_paths,
        }),
    }
}

fn prepare_task_command_launch(
    profile: &ShellProfile,
    program: PathBuf,
    command: &str,
    clean_mode: bool,
    osc_nonce: String,
) -> PreparedShellLaunch {
    let mut args = profile.default_args.clone();
    match profile.family {
        ShellFamily::PowerShell => {
            args.push("-NoLogo".to_string());
            if clean_mode {
                args.push("-NoProfile".to_string());
            }
            args.push("-Command".to_string());
            args.push(format!(
                "[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false); \
                 [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
                 $OutputEncoding = [System.Text.UTF8Encoding]::new($false); \
                 {command}"
            ));
        }
        ShellFamily::Bash | ShellFamily::Zsh | ShellFamily::Fish | ShellFamily::PosixSh => {
            if clean_mode && profile.family == ShellFamily::Bash {
                args.push("--noprofile".to_string());
                args.push("--norc".to_string());
            } else if clean_mode && profile.family == ShellFamily::Zsh {
                args.push("--no-rcs".to_string());
            }
            args.push("-c".to_string());
            args.push(command.to_string());
        }
        ShellFamily::Cmd => {
            args.push("/C".to_string());
            args.push(command.to_string());
        }
        ShellFamily::Wsl => {
            args.push("--".to_string());
            args.push("sh".to_string());
            args.push("-c".to_string());
            args.push(command.to_string());
        }
        ShellFamily::Other => {
            args.push("-c".to_string());
            args.push(command.to_string());
        }
    }

    PreparedShellLaunch {
        program,
        args,
        extra_env: BTreeMap::new(),
        osc_nonce,
        cleanup_paths: Vec::new(),
    }
}

/// PowerShell 5.1 & 7+ compatible init script.
/// Uses `$([char]0x1b)` and `$([char]0x07)` (NOT backtick-e) so Windows PowerShell 5.1 works cleanly.
pub fn build_powershell_init_script(nonce: &str, _load_user_profile: bool) -> String {
    format!(
        r#"[Console]::InputEncoding = [System.Text.UTF8Encoding]::new($false)
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$OutputEncoding = [System.Text.UTF8Encoding]::new($false)
$script:__seri_nonce = '{nonce}'
$script:__seri_esc = [char]0x1b
$script:__seri_bel = [char]0x07
$script:__seri_cmd_ran = $false
$script:__seri_orig_prompt = if (Test-Path Function:\prompt) {{ $function:prompt }} else {{ $null }}

function global:prompt {{
    $ok = $?
    $code = if ($ok) {{ 0 }} elseif ($null -ne $global:LASTEXITCODE -and $global:LASTEXITCODE -ne 0) {{ [int]$global:LASTEXITCODE }} else {{ 1 }}
    $out = ''
    if ($script:__seri_cmd_ran) {{
        $out += "$($script:__seri_esc)]133;D;$code;nonce=$($script:__seri_nonce)$($script:__seri_bel)"
    }}
    $script:__seri_cmd_ran = $true
    $cwd = (Get-Location).ProviderPath
    $uriCwd = $cwd -replace '\\', '/'
    if ($uriCwd -notmatch '^/') {{ $uriCwd = '/' + $uriCwd }}
    $out += "$($script:__seri_esc)]7;nonce=$($script:__seri_nonce);file://localhost$uriCwd$($script:__seri_bel)"
    $out += "$($script:__seri_esc)]133;A;nonce=$($script:__seri_nonce)$($script:__seri_bel)"
    if ($null -ne $script:__seri_orig_prompt) {{
        $out += & $script:__seri_orig_prompt
    }} else {{
        $out += "PS $cwd> "
    }}
    $out += "$($script:__seri_esc)]133;B;nonce=$($script:__seri_nonce)$($script:__seri_bel)"
    $out
}}

if (Get-Command PSConsoleHostReadLine -ErrorAction SilentlyContinue) {{
    $script:__seri_orig_readline = $function:PSConsoleHostReadLine
    function global:PSConsoleHostReadLine {{
        $line = & $script:__seri_orig_readline
        [Console]::Write("$($script:__seri_esc)]133;C;nonce=$($script:__seri_nonce)$($script:__seri_bel)")
        $line
    }}
}}
"#
    )
}

pub fn build_bash_init_script(nonce: &str, load_user_profile: bool) -> String {
    let profile_block = if load_user_profile {
        r#"if [ -f /etc/profile ]; then source /etc/profile; fi
if [ -f "$HOME/.bashrc" ]; then source "$HOME/.bashrc"; fi
"#
    } else {
        ""
    };
    format!(
        r#"{profile_block}__seri_nonce='{nonce}'
__seri_in_command=0
__seri_preexec() {{
    if [ "$__seri_in_command" = "0" ]; then
        __seri_in_command=1
        printf '\033]133;C;nonce=%s\007' "$__seri_nonce"
    fi
}}
__seri_precmd() {{
    local ec=$?
    if [ "$__seri_in_command" = "1" ]; then
        printf '\033]133;D;%s;nonce=%s\007' "$ec" "$__seri_nonce"
        __seri_in_command=0
    fi
    printf '\033]7;nonce=%s;file://localhost%s\007' "$__seri_nonce" "$PWD"
    printf '\033]133;A;nonce=%s\007' "$__seri_nonce"
}}
PS1="\[\033]133;B;nonce=$__seri_nonce\007\]${{PS1:-$ }}"
if [ -n "$PROMPT_COMMAND" ]; then
    PROMPT_COMMAND="__seri_precmd; $PROMPT_COMMAND"
else
    PROMPT_COMMAND="__seri_precmd"
fi
trap '__seri_preexec' DEBUG
"#
    )
}

pub fn build_zsh_init_script(
    nonce: &str,
    load_user_profile: bool,
    orig_zdotdir: Option<&str>,
) -> String {
    let restore_zdot = match orig_zdotdir {
        Some(dir) => format!("export ZDOTDIR='{}'\n", dir.replace('\'', "'\\''")),
        None => "unset ZDOTDIR\n".to_string(),
    };
    let profile_block = if load_user_profile {
        r#"if [ -f "${ZDOTDIR:-$HOME}/.zshrc" ]; then source "${ZDOTDIR:-$HOME}/.zshrc"; fi
"#
    } else {
        ""
    };
    format!(
        r#"{restore_zdot}{profile_block}typeset __seri_nonce='{nonce}'
typeset __seri_cmd_ran=0
__seri_preexec() {{
    __seri_cmd_ran=1
    printf '\033]133;C;nonce=%s\007' "$__seri_nonce"
}}
__seri_precmd() {{
    local ec=$?
    if (( __seri_cmd_ran )); then
        printf '\033]133;D;%s;nonce=%s\007' "$ec" "$__seri_nonce"
    fi
    printf '\033]7;nonce=%s;file://localhost%s\007' "$__seri_nonce" "$PWD"
    printf '\033]133;A;nonce=%s\007' "$__seri_nonce"
}}
autoload -Uz add-zsh-hook
add-zsh-hook precmd __seri_precmd
add-zsh-hook preexec __seri_preexec
PROMPT="%{{\033]133;B;nonce=${{__seri_nonce}}\007%}}${{PROMPT:-%n@%m %1~ %# }}"
"#
    )
}

pub fn build_fish_init_script(nonce: &str) -> String {
    format!(
        r#"set -g __seri_nonce '{nonce}'
set -g __seri_cmd_ran 0
function __seri_preexec --on-event fish_preexec
    set -g __seri_cmd_ran 1
    printf '\033]133;C;nonce=%s\007' $__seri_nonce
end
function __seri_postexec --on-event fish_postexec
    set -l ec $status
    if test "$__seri_cmd_ran" = "1"
        printf '\033]133;D;%s;nonce=%s\007' $ec $__seri_nonce
    end
end
function __seri_prompt_mark --on-event fish_prompt
    printf '\033]7;nonce=%s;file://localhost%s\007' $__seri_nonce $PWD
    printf '\033]133;A;nonce=%s\007' $__seri_nonce
    printf '\033]133;B;nonce=%s\007' $__seri_nonce
end
"#
    )
}

fn write_restricted_file(path: &Path, bytes: &[u8]) -> Result<(), TerminalError> {
    std::fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn restrict_dir_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_unique_128bit_hex_nonces() {
        let a = generate_osc_nonce().unwrap();
        let b = generate_osc_nonce().unwrap();
        assert_eq!(a.len(), 32);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn powershell_init_uses_ps51_safe_escape_chars_and_utf8() {
        let script = build_powershell_init_script("deadbeef", false);
        assert!(script.contains("[char]0x1b"));
        assert!(script.contains("[char]0x07"));
        assert!(!script.contains("`e"), "PS 5.1 does not support backtick-e");
        assert!(script.contains("UTF8Encoding"));
        assert!(script.contains("nonce=$($script:__seri_nonce)"));
    }

    #[test]
    fn bash_and_zsh_scripts_do_not_export_osc_nonce() {
        let bash = build_bash_init_script("cafebabe", false);
        assert!(!bash.contains("export __seri_nonce"));
        assert!(!bash.contains("source \"$HOME/.bashrc\""));

        let zsh = build_zsh_init_script("cafebabe", false, None);
        assert!(!zsh.contains("export __seri_nonce"));
        assert!(zsh.contains("unset ZDOTDIR"));
    }
}
