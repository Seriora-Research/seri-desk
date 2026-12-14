use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::error::StorageError;

#[cfg(windows)]
const RENAME_MAX_ATTEMPTS: usize = 5;
#[cfg(windows)]
const RENAME_RETRY_DELAY: std::time::Duration = std::time::Duration::from_millis(20);

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "atomic_write path must include a valid UTF-8 file name",
            )
        })?;

    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };

    ensure_parent_dir(dir)?;
    sweep_stale_tmp(dir, file_name);

    let tmp_path = unique_tmp_path(dir, file_name)?;
    let write_result = write_and_sync(&tmp_path, bytes);
    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    if let Err(err) = rename_into_place(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    Ok(())
}

fn ensure_parent_dir(dir: &Path) -> io::Result<()> {
    if dir.exists() {
        return Ok(());
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }

    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

fn unique_tmp_path(dir: &Path, file_name: &str) -> io::Result<PathBuf> {
    let mut rand_bytes = [0u8; 4];
    getrandom::fill(&mut rand_bytes)
        .map_err(|err| io::Error::other(format!("random byte generation failed: {err}")))?;
    let suffix = format!(
        "{:02x}{:02x}{:02x}{:02x}",
        rand_bytes[0], rand_bytes[1], rand_bytes[2], rand_bytes[3]
    );
    let pid = std::process::id();
    Ok(dir.join(format!("{file_name}.{pid}.{suffix}.tmp")))
}

fn write_and_sync(tmp_path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);

    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }

    let mut file = options.open(tmp_path)?;
    file.write_all(bytes)?;
    file.sync_all()?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(tmp_path, fs::Permissions::from_mode(0o600))?;
    }

    Ok(())
}

fn rename_into_place(tmp_path: &Path, target_path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        for attempt in 0..RENAME_MAX_ATTEMPTS {
            match fs::rename(tmp_path, target_path) {
                Ok(()) => return Ok(()),
                Err(err)
                    if is_retryable_windows_rename_error(&err)
                        && attempt + 1 < RENAME_MAX_ATTEMPTS =>
                {
                    std::thread::sleep(RENAME_RETRY_DELAY);
                }
                Err(err) => return Err(err),
            }
        }
        unreachable!("rename retry loop returns on last attempt");
    }

    #[cfg(not(windows))]
    {
        fs::rename(tmp_path, target_path)
    }
}

#[cfg(windows)]
fn is_retryable_windows_rename_error(err: &io::Error) -> bool {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_LOCK_VIOLATION: i32 = 33;

    err.kind() == io::ErrorKind::PermissionDenied
        || matches!(
            err.raw_os_error(),
            Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
        )
}

fn sweep_stale_tmp(dir: &Path, target_file_name: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        let Some(pid) = parse_stale_tmp_pid(target_file_name, name) else {
            continue;
        };
        if is_process_confirmed_dead(pid) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn parse_stale_tmp_pid(target_file_name: &str, candidate: &str) -> Option<u32> {
    let rest = candidate.strip_prefix(target_file_name)?;
    let rest = rest.strip_prefix('.')?;
    let rest = rest.strip_suffix(".tmp")?;
    let (pid_str, rand_hex) = rest.split_once('.')?;

    if pid_str.is_empty() || !pid_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if rand_hex.len() != 8
        || !rand_hex
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return None;
    }

    pid_str.parse::<u32>().ok()
}

#[cfg(unix)]
fn is_process_confirmed_dead(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Ok(pid_t) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: kill(pid, 0) performs an existence/permission check without delivering a signal.
    let rc = unsafe { libc::kill(pid_t, 0) };
    if rc == 0 {
        return false;
    }
    matches!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH))
}

#[cfg(windows)]
fn is_process_confirmed_dead(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_INVALID_PARAMETER, STATUS_PENDING,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 {
        return false;
    }

    // SAFETY: OpenProcess with PROCESS_QUERY_LIMITED_INFORMATION only queries process state.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        // SAFETY: GetLastError reads the calling thread's last-error code.
        return unsafe { GetLastError() } == ERROR_INVALID_PARAMETER;
    }

    let mut exit_code: u32 = 0;
    // SAFETY: handle is a valid non-null process handle returned by OpenProcess.
    let ok = unsafe { GetExitCodeProcess(handle, &mut exit_code) };
    // SAFETY: handle must be closed exactly once after use.
    unsafe { CloseHandle(handle) };

    ok != 0 && exit_code != STATUS_PENDING as u32
}

#[cfg(not(any(unix, windows)))]
fn is_process_confirmed_dead(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn creates_nested_parent_dirs_and_writes_file() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("nested").join("deep").join("config.json");

        atomic_write(&target, br#"{"ok":true}"#).unwrap();

        assert_eq!(fs::read(&target).unwrap(), br#"{"ok":true}"#);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600);
            let dir_mode = fs::metadata(target.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(dir_mode, 0o700);
        }
    }

    #[test]
    fn overwrites_existing_file_atomically() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("state.bin");

        atomic_write(&target, b"first version").unwrap();
        atomic_write(&target, b"second").unwrap();

        assert_eq!(fs::read(&target).unwrap(), b"second");

        let remaining: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining, vec!["state.bin"]);
    }

    #[test]
    fn sweeps_stale_tmp_for_dead_pid_and_preserves_live_pid_and_unrelated_files() {
        let dir = tempdir().unwrap();
        let target = dir.path().join("data.json");

        // Spawn and wait on a short-lived child process so we have a genuinely exited PID.
        let dead_pid = spawn_and_reap_pid();
        let live_pid = std::process::id();

        let dead_tmp = dir
            .path()
            .join(format!("data.json.{dead_pid}.deadbeef.tmp"));
        let live_tmp = dir
            .path()
            .join(format!("data.json.{live_pid}.cafebabe.tmp"));
        let other_tmp = dir
            .path()
            .join(format!("other.json.{dead_pid}.12345678.tmp"));

        fs::write(&dead_tmp, b"stale").unwrap();
        fs::write(&live_tmp, b"in-flight").unwrap();
        fs::write(&other_tmp, b"unrelated").unwrap();

        atomic_write(&target, b"fresh").unwrap();

        assert!(!dead_tmp.exists(), "dead PID tmp file should be swept");
        assert!(live_tmp.exists(), "live PID tmp file must be preserved");
        assert!(other_tmp.exists(), "unrelated tmp file must be preserved");
        assert_eq!(fs::read(&target).unwrap(), b"fresh");
    }

    #[test]
    fn cleans_up_tmp_file_when_rename_target_is_a_directory() {
        let dir = tempdir().unwrap();
        let target_dir = dir.path().join("existing_dir");
        fs::create_dir(&target_dir).unwrap();

        let err = atomic_write(&target_dir, b"cannot overwrite dir").unwrap_err();
        assert!(matches!(err, StorageError::Io(_)));

        let tmp_files: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(|entry| {
                let name = entry.ok()?.file_name().to_string_lossy().into_owned();
                name.ends_with(".tmp").then_some(name)
            })
            .collect();
        assert!(
            tmp_files.is_empty(),
            "temp file must be cleaned up on error"
        );
    }

    #[test]
    fn rejects_path_without_file_name() {
        let err = atomic_write(Path::new(""), b"data").unwrap_err();
        assert!(matches!(err, StorageError::Io(_)));
    }

    fn spawn_and_reap_pid() -> u32 {
        #[cfg(windows)]
        let mut child = std::process::Command::new("cmd")
            .args(["/C", "exit", "0"])
            .spawn()
            .unwrap();

        #[cfg(not(windows))]
        let mut child = std::process::Command::new("true").spawn().unwrap();

        let pid = child.id();
        let _ = child.wait().unwrap();
        pid
    }
}
