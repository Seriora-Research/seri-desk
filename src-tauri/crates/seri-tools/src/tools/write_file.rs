use std::path::{Component, Path};

use tokio::fs;

use crate::diff::{compute_file_diff, FileDiff, DEFAULT_DIFF_CONTEXT_LINES};
use crate::eol::{EolCache, EolKind};
use crate::error::ToolError;

const WINDOWS_RESERVED_DEVICES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteFileOutput {
    pub diff: FileDiff,
    pub created: bool,
    pub eol: EolKind,
    pub written_bytes: Vec<u8>,
}

pub fn is_windows_reserved_device_name(path: &Path) -> bool {
    for component in path.components() {
        let Component::Normal(segment) = component else {
            continue;
        };
        let Some(name) = segment.to_str() else {
            continue;
        };
        let trimmed = name.trim_end_matches([' ', '.']);
        let stem = trimmed.split('.').next().unwrap_or("");
        if stem.is_empty() {
            continue;
        }
        let upper = stem.to_ascii_uppercase();
        if WINDOWS_RESERVED_DEVICES.contains(&upper.as_str()) {
            return true;
        }
    }
    false
}

pub(crate) fn reject_reserved_device_name(path: &Path) -> Result<(), ToolError> {
    if is_windows_reserved_device_name(path) {
        return Err(ToolError::InvalidInput(format!(
            "path \"{}\" uses a Windows reserved device name",
            path.display()
        )));
    }
    Ok(())
}

pub async fn write_file(
    path: &Path,
    content: &str,
    eol_cache: &EolCache,
) -> Result<WriteFileOutput, ToolError> {
    reject_reserved_device_name(path)?;

    let (existed, before_raw) = match fs::metadata(path).await {
        Ok(meta) => {
            if meta.is_dir() {
                return Err(ToolError::InvalidInput(format!(
                    "cannot write file: \"{}\" is a directory",
                    path.display()
                )));
            }
            let existing = fs::read_to_string(path).await?;
            (true, existing)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (false, String::new()),
        Err(err) => return Err(err.into()),
    };

    let eol = if existed {
        EolKind::detect_if_present(&before_raw)
            .or_else(|| eol_cache.get(path))
            .unwrap_or_else(|| EolKind::detect(content))
    } else {
        eol_cache
            .get(path)
            .unwrap_or_else(|| EolKind::detect(content))
    };

    let before_lf = EolKind::normalize_to_lf(&before_raw);
    let after_lf = EolKind::normalize_to_lf(content);
    let diff = compute_file_diff(
        &path.to_string_lossy(),
        before_lf.as_ref(),
        after_lf.as_ref(),
        DEFAULT_DIFF_CONTEXT_LINES,
    );

    let encoded = eol.apply(after_lf.as_ref()).into_owned().into_bytes();
    let target_path = path.to_path_buf();
    let written_bytes = tokio::task::spawn_blocking(move || {
        seri_storage::fs::atomic_write(&target_path, &encoded)?;
        Ok::<Vec<u8>, seri_storage::StorageError>(encoded)
    })
    .await
    .map_err(|err| ToolError::Execution(format!("write task failed: {err}")))?
    .map_err(|err| ToolError::Execution(format!("atomic write failed: {err}")))?;

    eol_cache.advance_epoch();
    eol_cache.set(path, eol, None);

    Ok(WriteFileOutput {
        diff,
        created: !existed,
        eol,
        written_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn detects_windows_reserved_device_names_with_extensions_case_and_nested_segments() {
        for bad in [
            "CON",
            "con",
            "Con.txt",
            "PRN.rs",
            "aux.tar.gz",
            "NUL",
            "nul.",
            "nul ",
            "COM1",
            "com9.log",
            "LPT1.txt",
            "lpt9",
            "src/CON/file.txt",
            "nested/NUL.json",
        ] {
            assert!(
                is_windows_reserved_device_name(Path::new(bad)),
                "expected reserved device name rejection for {bad}"
            );
        }

        for good in [
            "console.rs",
            "null.txt",
            "com10.txt",
            "lpt0.txt",
            "src/config.json",
            "aux_helper.rs",
        ] {
            assert!(
                !is_windows_reserved_device_name(Path::new(good)),
                "expected normal path to be allowed: {good}"
            );
        }
    }

    #[tokio::test]
    async fn write_file_rejects_reserved_names_and_preserves_crlf_with_diff() {
        let dir = TempDir::new().unwrap();
        let cache = EolCache::new();

        let err = write_file(&dir.path().join("CON.txt"), "hi", &cache)
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::InvalidInput(_)));

        let target = dir.path().join("notes.txt");
        std::fs::write(&target, "alpha\r\nbeta\r\n").unwrap();

        let before_epoch = cache.epoch();
        let out = write_file(&target, "alpha\ngamma\n", &cache).await.unwrap();
        assert!(!out.created);
        assert_eq!(out.eol, EolKind::CrLf);
        assert_eq!(out.diff.added, 1);
        assert_eq!(out.diff.removed, 1);
        assert!(cache.epoch() > before_epoch);

        let disk_bytes = std::fs::read(&target).unwrap();
        assert_eq!(disk_bytes, b"alpha\r\ngamma\r\n");
    }
}
