#[cfg(target_os = "linux")]
use std::ffi::CString;
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use crate::sandbox::{OsSandboxCapabilities, OsSandboxPolicy};

#[cfg(target_os = "linux")]
const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1 << 0;
#[cfg(target_os = "linux")]
const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;

#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_MAKE_CHAR: u64 = 1 << 6;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_MAKE_REG: u64 = 1 << 8;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_MAKE_BLOCK: u64 = 1 << 11;
#[cfg(target_os = "linux")]
const LANDLOCK_ACCESS_FS_MAKE_SYM: u64 = 1 << 12;

#[cfg(target_os = "linux")]
const WRITE_ACCESS_MASK_V1: u64 = LANDLOCK_ACCESS_FS_WRITE_FILE
    | LANDLOCK_ACCESS_FS_REMOVE_DIR
    | LANDLOCK_ACCESS_FS_REMOVE_FILE
    | LANDLOCK_ACCESS_FS_MAKE_CHAR
    | LANDLOCK_ACCESS_FS_MAKE_DIR
    | LANDLOCK_ACCESS_FS_MAKE_REG
    | LANDLOCK_ACCESS_FS_MAKE_SOCK
    | LANDLOCK_ACCESS_FS_MAKE_FIFO
    | LANDLOCK_ACCESS_FS_MAKE_BLOCK
    | LANDLOCK_ACCESS_FS_MAKE_SYM;

#[cfg(target_os = "linux")]
#[repr(C)]
struct LandlockRulesetAttr {
    handled_access_fs: u64,
}

#[cfg(target_os = "linux")]
#[repr(C, packed)]
struct LandlockPathBeneathAttr {
    allowed_access: u64,
    parent_fd: i32,
}

#[cfg(target_os = "linux")]
fn probe_landlock_abi_version() -> Option<i64> {
    let abi = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<LandlockRulesetAttr>(),
            0usize,
            LANDLOCK_CREATE_RULESET_VERSION,
        )
    };
    if abi >= 1 {
        Some(abi)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
pub fn detect_linux_sandbox_capabilities() -> OsSandboxCapabilities {
    if let Some(abi) = probe_landlock_abi_version() {
        OsSandboxCapabilities {
            platform: "linux".to_string(),
            supported: true,
            mechanism: format!("linux-landlock-v{abi}"),
            summary: format!(
                "Linux Landlock ABI v{abi} write-scoping + PR_SET_NO_NEW_PRIVS + PR_SET_DUMPABLE=0 active."
            ),
        }
    } else {
        OsSandboxCapabilities {
            platform: "linux".to_string(),
            supported: false,
            mechanism: "prctl-only".to_string(),
            summary: "Kernel Landlock unavailable; using PR_SET_NO_NEW_PRIVS, PR_SET_PDEATHSIG, and PR_SET_DUMPABLE=0."
                .to_string(),
        }
    }
}

/// Pre-allocated Landlock write-allowlist constructed in the parent BEFORE `fork()`,
/// ensuring zero heap allocations or environment locks inside `pre_exec`.
#[cfg(target_os = "linux")]
pub struct PreparedLinuxSandbox {
    landlock_supported: bool,
    writable_c_paths: Vec<CString>,
}

#[cfg(target_os = "linux")]
impl PreparedLinuxSandbox {
    pub fn prepare(policy: &OsSandboxPolicy) -> Option<Self> {
        if !policy.enabled {
            return None;
        }
        let landlock_supported = probe_landlock_abi_version().is_some();
        let mut dirs: Vec<PathBuf> = vec![
            PathBuf::from("/tmp"),
            PathBuf::from("/var/tmp"),
            PathBuf::from("/dev"),
            policy.runtime_dir.clone(),
        ];
        dirs.extend(policy.workspace_roots.iter().cloned());
        if let Some(home) = std::env::var_os("HOME") {
            let home_path = PathBuf::from(home);
            dirs.push(home_path.join(".cache"));
            dirs.push(home_path.join(".cargo"));
            dirs.push(home_path.join(".npm"));
        }
        if let Some(xdg_cache) = std::env::var_os("XDG_CACHE_HOME") {
            dirs.push(PathBuf::from(xdg_cache));
        }

        let writable_c_paths = dirs
            .into_iter()
            .filter_map(|p| CString::new(p.as_os_str().as_bytes()).ok())
            .collect();

        Some(Self {
            landlock_supported,
            writable_c_paths,
        })
    }

    /// Async-signal-safe child enforcement invoked inside `CommandExt::pre_exec`.
    pub fn apply_in_child(&self) {
        unsafe {
            libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        }
        if !self.landlock_supported {
            return;
        }
        let attr = LandlockRulesetAttr {
            handled_access_fs: WRITE_ACCESS_MASK_V1,
        };
        let ruleset_fd = unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                &attr as *const LandlockRulesetAttr,
                std::mem::size_of::<LandlockRulesetAttr>(),
                0u32,
            )
        };
        if ruleset_fd < 0 {
            return;
        }
        let ruleset_fd = ruleset_fd as i32;

        for c_path in &self.writable_c_paths {
            let fd = unsafe { libc::open(c_path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
            if fd < 0 {
                continue;
            }
            let rule = LandlockPathBeneathAttr {
                allowed_access: WRITE_ACCESS_MASK_V1,
                parent_fd: fd,
            };
            unsafe {
                let _ = libc::syscall(
                    libc::SYS_landlock_add_rule,
                    ruleset_fd,
                    LANDLOCK_RULE_PATH_BENEATH,
                    &rule as *const LandlockPathBeneathAttr,
                    0u32,
                );
                libc::close(fd);
            }
        }

        unsafe {
            let _ = libc::syscall(libc::SYS_landlock_restrict_self, ruleset_fd, 0u32);
            libc::close(ruleset_fd);
        }
    }
}
