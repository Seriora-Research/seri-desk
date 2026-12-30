//! Unified OS process-tree lifecycle guards and sanitized child environment builders.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};

#[cfg(windows)]
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const BLOCKED_CHILD_ENV_PREFIXES: &[&str] =
    &["SERI_", "TAURI_", "WEBVIEW2_", "CHROME_", "ELECTRON_"];

pub const DANGEROUS_CHILD_ENV_VARS: &[&str] = &[
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "DYLD_INSERT_LIBRARIES",
    "DYLD_LIBRARY_PATH",
    "NODE_OPTIONS",
    "PYTHONSTARTUP",
    "PYTHONPATH",
    "RUSTC_WRAPPER",
    "PERL5OPT",
    "RUBYOPT",
    "BASH_ENV",
    "ENV",
    "PROMPT_COMMAND",
    "IFS",
    "GIT_SSH_COMMAND",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildEnvMode {
    /// Non-interactive one-shot shell commands (`seri-tools::tools::shell`).
    SanitizedShell,
    /// Agent-controlled interactive PTY sessions (disables pagers/editors to prevent escapes).
    SanitizedAgentPty,
    /// Human-controlled interactive PTY tabs (preserves user terminal UX while stripping Seri internals).
    UserInteractivePty,
}

pub fn is_blocked_child_env_key(key: &str) -> bool {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.contains('=') || trimmed.contains('\0') {
        return true;
    }
    let upper = trimmed.to_ascii_uppercase();
    if BLOCKED_CHILD_ENV_PREFIXES
        .iter()
        .any(|prefix| upper.starts_with(prefix))
    {
        return true;
    }
    DANGEROUS_CHILD_ENV_VARS
        .iter()
        .any(|blocked| upper == *blocked)
}

pub fn build_sanitized_child_env(
    mode: ChildEnvMode,
    extra: &BTreeMap<String, String>,
) -> Vec<(OsString, OsString)> {
    build_sanitized_child_env_from_iter(std::env::vars_os(), mode, extra)
}

pub fn build_sanitized_child_env_from_iter<I>(
    base_vars: I,
    mode: ChildEnvMode,
    extra: &BTreeMap<String, String>,
) -> Vec<(OsString, OsString)>
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    let mut env_map: BTreeMap<String, (OsString, OsString)> = BTreeMap::new();

    for (key, value) in base_vars {
        let Some(key_str) = key.to_str() else {
            continue;
        };
        if is_blocked_child_env_key(key_str) {
            continue;
        }
        let lookup = normalize_env_lookup_key(key_str);
        env_map.insert(lookup, (key, value));
    }

    let has_lang = env_map.contains_key(&normalize_env_lookup_key("LANG"));

    let mut set_var = |k: &str, v: &str| {
        let lookup = normalize_env_lookup_key(k);
        env_map.insert(lookup, (OsString::from(k), OsString::from(v)));
    };

    match mode {
        ChildEnvMode::SanitizedShell => {
            set_var("PYTHONUTF8", "1");
        }
        ChildEnvMode::SanitizedAgentPty => {
            set_var("TERM", "xterm-256color");
            set_var("COLORTERM", "truecolor");
            set_var("TERM_PROGRAM", "SeriDesktop");
            set_var("PYTHONUTF8", "1");
            set_var("PAGER", "cat");
            set_var("GIT_PAGER", "cat");
            set_var("MANPAGER", "cat");
            set_var("BAT_PAGER", "cat");
            set_var("SYSTEMD_PAGER", "cat");
            set_var("EDITOR", "true");
            set_var("VISUAL", "true");
            if !has_lang {
                set_var("LANG", "C.UTF-8");
            }
        }
        ChildEnvMode::UserInteractivePty => {
            set_var("TERM", "xterm-256color");
            set_var("COLORTERM", "truecolor");
            set_var("TERM_PROGRAM", "SeriDesktop");
            set_var("PYTHONUTF8", "1");
            if !has_lang {
                set_var("LANG", "C.UTF-8");
            }
        }
    }

    for (k, v) in extra {
        if is_blocked_child_env_key(k) {
            continue;
        }
        set_var(k, v);
    }

    env_map.into_values().collect()
}

pub fn apply_sanitized_env_to_tokio_command(
    cmd: &mut tokio::process::Command,
    mode: ChildEnvMode,
    extra: &BTreeMap<String, String>,
) {
    cmd.env_clear();
    for (k, v) in build_sanitized_child_env(mode, extra) {
        cmd.env(k, v);
    }
}

pub fn apply_sanitized_env_to_std_command(
    cmd: &mut std::process::Command,
    mode: ChildEnvMode,
    extra: &BTreeMap<String, String>,
) {
    cmd.env_clear();
    for (k, v) in build_sanitized_child_env(mode, extra) {
        cmd.env(k, v);
    }
}

fn normalize_env_lookup_key(key: &str) -> String {
    if cfg!(windows) {
        key.to_ascii_uppercase()
    } else {
        key.to_string()
    }
}

/// Checks whether `key` equals `expected` using platform env-key case sensitivity.
pub fn env_key_eq(key: &OsStr, expected: &str) -> bool {
    key.to_str().is_some_and(|s| {
        if cfg!(windows) {
            s.eq_ignore_ascii_case(expected)
        } else {
            s == expected
        }
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcessJobOptions {
    /// On Windows, applies `JOBOBJECT_BASIC_UI_RESTRICTIONS` blocking clipboard & cross-HWND attacks.
    pub restrict_ui: bool,
}

#[cfg(windows)]
mod os_tree {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicProcessIdList,
        JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_BASIC_PROCESS_ID_LIST,
        JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS,
        JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES,
        JOB_OBJECT_UILIMIT_READCLIPBOARD, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    };

    use super::ProcessJobOptions;

    pub struct ProcessTreeGuard {
        job: HANDLE,
    }

    // SAFETY: Win32 job object handles are process-wide kernel handles safe to share across threads.
    unsafe impl Send for ProcessTreeGuard {}
    unsafe impl Sync for ProcessTreeGuard {}

    impl ProcessTreeGuard {
        pub fn attach(child: &tokio::process::Child) -> Option<Self> {
            let raw_proc = child.raw_handle()?;
            Self::attach_raw_handle(raw_proc, ProcessJobOptions::default())
        }

        pub fn attach_raw_handle(
            raw_proc: *mut c_void,
            options: ProcessJobOptions,
        ) -> Option<Self> {
            if raw_proc.is_null() {
                return None;
            }
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if job.is_null() {
                return None;
            }

            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            let configured = unsafe {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if configured == 0 {
                unsafe {
                    CloseHandle(job);
                }
                return None;
            }

            if options.restrict_ui {
                let ui_restrictions = JOBOBJECT_BASIC_UI_RESTRICTIONS {
                    UIRestrictionsClass: JOB_OBJECT_UILIMIT_WRITECLIPBOARD
                        | JOB_OBJECT_UILIMIT_READCLIPBOARD
                        | JOB_OBJECT_UILIMIT_GLOBALATOMS
                        | JOB_OBJECT_UILIMIT_HANDLES
                        | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS,
                };
                // Best-effort under restrictive outer sandboxes; never fail spawn if denied.
                let _ = unsafe {
                    SetInformationJobObject(
                        job,
                        JobObjectBasicUIRestrictions,
                        (&ui_restrictions as *const JOBOBJECT_BASIC_UI_RESTRICTIONS)
                            .cast::<c_void>(),
                        size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
                    )
                };
            }

            let assigned = unsafe { AssignProcessToJobObject(job, raw_proc as HANDLE) };
            if assigned == 0 {
                unsafe {
                    CloseHandle(job);
                }
                return None;
            }

            Some(Self { job })
        }

        pub fn process_ids(&self) -> Vec<u32> {
            if self.job.is_null() {
                return Vec::new();
            }
            let mut capacity: usize = 32;
            for _ in 0..4 {
                let header_size = size_of::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
                let extra_entries = capacity.saturating_sub(1);
                let byte_len = header_size + extra_entries * size_of::<usize>();
                let mut buf = vec![0u64; byte_len.div_ceil(size_of::<u64>())];
                let mut returned: u32 = 0;

                let ok = unsafe {
                    QueryInformationJobObject(
                        self.job,
                        JobObjectBasicProcessIdList,
                        buf.as_mut_ptr().cast::<c_void>(),
                        (buf.len() * size_of::<u64>()) as u32,
                        &mut returned,
                    )
                };

                let list_ptr = buf.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>();
                if ok != 0 {
                    let count = unsafe { (*list_ptr).NumberOfProcessIdsInList as usize };
                    let pids_ptr =
                        unsafe { std::ptr::addr_of!((*list_ptr).ProcessIdList) as *const usize };
                    let mut out = Vec::with_capacity(count);
                    for idx in 0..count {
                        let raw_pid = unsafe { *pids_ptr.add(idx) };
                        if let Ok(pid) = u32::try_from(raw_pid) {
                            out.push(pid);
                        }
                    }
                    return out;
                }

                let err = std::io::Error::last_os_error().raw_os_error();
                if err == Some(ERROR_MORE_DATA as i32) {
                    let assigned = unsafe { (*list_ptr).NumberOfAssignedProcesses as usize };
                    capacity = assigned.max(capacity * 2).min(4096);
                    continue;
                }
                break;
            }
            Vec::new()
        }

        pub fn kill_tree(&self) {
            if !self.job.is_null() {
                unsafe {
                    TerminateJobObject(self.job, 1);
                }
            }
        }
    }

    impl Drop for ProcessTreeGuard {
        fn drop(&mut self) {
            if !self.job.is_null() {
                unsafe {
                    CloseHandle(self.job);
                }
                self.job = std::ptr::null_mut();
            }
        }
    }
}

#[cfg(unix)]
mod os_tree {
    use std::collections::BTreeSet;
    use std::time::{Duration, Instant};

    pub struct ProcessTreeGuard {
        root_pid: Option<libc::pid_t>,
        session_wide: bool,
    }

    impl ProcessTreeGuard {
        pub fn attach(child: &tokio::process::Child) -> Option<Self> {
            let root_pid = child.id().and_then(|pid| libc::pid_t::try_from(pid).ok());
            Some(Self {
                root_pid,
                session_wide: false,
            })
        }

        pub fn for_pty_session(root_pid: u32) -> Self {
            Self {
                root_pid: libc::pid_t::try_from(root_pid).ok(),
                session_wide: true,
            }
        }

        pub fn process_ids(&self) -> Vec<u32> {
            let Some(root_pid) = self.root_pid else {
                return Vec::new();
            };
            if root_pid <= 0 {
                return Vec::new();
            }
            if self.session_wide {
                collect_session_pids(root_pid)
                    .into_iter()
                    .filter_map(|p| u32::try_from(p).ok())
                    .collect()
            } else {
                u32::try_from(root_pid).into_iter().collect()
            }
        }

        pub fn kill_tree_graceful(&self, grace: Duration) {
            let Some(root_pid) = self.root_pid else {
                return;
            };
            if root_pid <= 0 {
                return;
            }
            if !self.session_wide {
                self.kill_tree();
                return;
            }

            let pids = collect_session_pids(root_pid);
            let mut pgids = BTreeSet::new();
            pgids.insert(root_pid);
            for &pid in &pids {
                let pgid = unsafe { libc::getpgid(pid) };
                if pgid > 0 {
                    pgids.insert(pgid);
                }
            }

            for &pgid in &pgids {
                unsafe {
                    libc::kill(-pgid, libc::SIGTERM);
                    libc::kill(-pgid, libc::SIGCONT);
                }
            }
            for &pid in &pids {
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                    libc::kill(pid, libc::SIGCONT);
                }
            }

            let deadline = Instant::now() + grace;
            while Instant::now() < deadline {
                let remaining = collect_session_pids(root_pid);
                if remaining.is_empty() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }

            self.kill_tree();
        }

        pub fn kill_tree(&self) {
            let Some(root_pid) = self.root_pid else {
                return;
            };
            if root_pid <= 0 {
                return;
            }

            if self.session_wide {
                let pids = collect_session_pids(root_pid);
                let mut pgids = BTreeSet::new();
                pgids.insert(root_pid);
                for &pid in &pids {
                    let pgid = unsafe { libc::getpgid(pid) };
                    if pgid > 0 {
                        pgids.insert(pgid);
                    }
                }
                for &pgid in &pgids {
                    unsafe {
                        libc::kill(-pgid, libc::SIGKILL);
                    }
                }
                for &pid in &pids {
                    unsafe {
                        libc::kill(pid, libc::SIGKILL);
                    }
                }
            } else {
                unsafe {
                    libc::kill(-root_pid, libc::SIGKILL);
                    libc::kill(root_pid, libc::SIGKILL);
                }
            }
        }
    }

    impl Drop for ProcessTreeGuard {
        fn drop(&mut self) {
            self.kill_tree();
        }
    }

    #[cfg(target_os = "linux")]
    fn collect_session_pids(target_sid: libc::pid_t) -> Vec<libc::pid_t> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return out;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            let Ok(pid) = name_str.parse::<libc::pid_t>() else {
                continue;
            };
            if pid <= 0 {
                continue;
            }
            let stat_path = entry.path().join("stat");
            let Ok(stat) = std::fs::read_to_string(stat_path) else {
                continue;
            };
            // Parse after last ')' so comm fields containing spaces/parentheses never shift indices.
            let Some(after_comm) = stat.rfind(')').map(|idx| &stat[idx + 1..]) else {
                continue;
            };
            // Fields after ')': [0]=state, [1]=ppid, [2]=pgrp, [3]=session
            let mut fields = after_comm.split_whitespace();
            let _state = fields.next();
            let _ppid = fields.next();
            let _pgrp = fields.next();
            let Some(sid_str) = fields.next() else {
                continue;
            };
            if sid_str.parse::<libc::pid_t>().ok() == Some(target_sid) {
                out.push(pid);
            }
        }
        out
    }

    #[cfg(target_os = "macos")]
    fn collect_session_pids(target_sid: libc::pid_t) -> Vec<libc::pid_t> {
        let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        if count <= 0 {
            return vec![target_sid];
        }
        let cap = (count as usize).saturating_add(64);
        let mut pids = vec![0 as libc::pid_t; cap];
        let bytes = unsafe {
            libc::proc_listallpids(
                pids.as_mut_ptr().cast::<libc::c_void>(),
                (cap * std::mem::size_of::<libc::pid_t>()) as libc::c_int,
            )
        };
        if bytes <= 0 {
            return vec![target_sid];
        }
        let actual = (bytes as usize) / std::mem::size_of::<libc::pid_t>();
        pids.truncate(actual);
        let mut out = Vec::new();
        for pid in pids {
            if pid <= 0 {
                continue;
            }
            let sid = unsafe { libc::getsid(pid) };
            if sid == target_sid {
                out.push(pid);
            }
        }
        out
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    fn collect_session_pids(target_sid: libc::pid_t) -> Vec<libc::pid_t> {
        vec![target_sid]
    }
}

pub use os_tree::ProcessTreeGuard;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitized_env_strips_seri_tauri_webview_and_dangerous_vars() {
        let base = vec![
            (OsString::from("PATH"), OsString::from("/usr/bin")),
            (OsString::from("SERI_DATA_DIR"), OsString::from("/secret")),
            (OsString::from("seri_test_token"), OsString::from("leak")),
            (OsString::from("TAURI_ENV"), OsString::from("1")),
            (
                OsString::from("WEBVIEW2_USER_DATA_FOLDER"),
                OsString::from("x"),
            ),
            (OsString::from("LD_PRELOAD"), OsString::from("/tmp/evil.so")),
            (
                OsString::from("NODE_OPTIONS"),
                OsString::from("--require x"),
            ),
            (OsString::from("GIT_SSH_COMMAND"), OsString::from("evil")),
            (
                OsString::from("CARGO_HOME"),
                OsString::from("/home/u/.cargo"),
            ),
        ];
        let mut extra = BTreeMap::new();
        extra.insert("CUSTOM_SAFE".to_string(), "ok".to_string());
        extra.insert("SERI_INJECTED".to_string(), "nope".to_string());
        extra.insert("BASH_ENV".to_string(), "/tmp/evil.sh".to_string());

        let out =
            build_sanitized_child_env_from_iter(base, ChildEnvMode::SanitizedAgentPty, &extra);
        let map: BTreeMap<String, String> = out
            .into_iter()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().to_ascii_uppercase(),
                    v.to_string_lossy().into_owned(),
                )
            })
            .collect();

        assert_eq!(map.get("PATH").map(String::as_str), Some("/usr/bin"));
        assert_eq!(
            map.get("CARGO_HOME").map(String::as_str),
            Some("/home/u/.cargo")
        );
        assert_eq!(map.get("CUSTOM_SAFE").map(String::as_str), Some("ok"));
        assert_eq!(map.get("PAGER").map(String::as_str), Some("cat"));
        assert_eq!(map.get("GIT_PAGER").map(String::as_str), Some("cat"));
        assert_eq!(map.get("EDITOR").map(String::as_str), Some("true"));
        assert_eq!(map.get("TERM").map(String::as_str), Some("xterm-256color"));
        assert!(!map.contains_key("SERI_DATA_DIR"));
        assert!(!map.contains_key("SERI_TEST_TOKEN"));
        assert!(!map.contains_key("SERI_INJECTED"));
        assert!(!map.contains_key("TAURI_ENV"));
        assert!(!map.contains_key("WEBVIEW2_USER_DATA_FOLDER"));
        assert!(!map.contains_key("LD_PRELOAD"));
        assert!(!map.contains_key("NODE_OPTIONS"));
        assert!(!map.contains_key("GIT_SSH_COMMAND"));
        assert!(!map.contains_key("BASH_ENV"));
    }

    #[test]
    fn user_interactive_env_does_not_force_pager_cat() {
        let out = build_sanitized_child_env_from_iter(
            vec![(OsString::from("PATH"), OsString::from("/usr/bin"))],
            ChildEnvMode::UserInteractivePty,
            &BTreeMap::new(),
        );
        let keys: Vec<String> = out
            .into_iter()
            .map(|(k, _)| k.to_string_lossy().to_ascii_uppercase())
            .collect();
        assert!(keys.contains(&"TERM".to_string()));
        assert!(!keys.contains(&"PAGER".to_string()));
        assert!(!keys.contains(&"EDITOR".to_string()));
    }
}
