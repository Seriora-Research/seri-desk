use std::io::SeekFrom;
use std::path::Path;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use tokio::fs::File;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncSeekExt, BufReader};

use crate::eol::{EolCache, EolKind};
use crate::error::ToolError;
use crate::truncate::{cap_from_bounded_windows, cap_head_tail, DEFAULT_MAX_TOOL_RESULT_UTF16};

pub const LARGE_TEXT_FILE_BYTES: u64 = 2 * 1024 * 1024;
const LARGE_FILE_WINDOW_BYTES: usize = 64 * 1024;
const DEFAULT_SLICE_LIMIT_LINES: usize = 2_000;
const MAX_STREAMED_SLICE_BYTES: usize = 512 * 1024;
const BINARY_SNIFF_LIMIT: usize = 8 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadFileOutput {
    Text {
        content: String,
        total_lines: Option<usize>,
        start_line: usize,
        end_line: usize,
        truncated: bool,
        eol: EolKind,
    },
    Image {
        mime: String,
        bytes_len: usize,
        base64_data: String,
    },
}

fn looks_like_image_header(header: &[u8]) -> bool {
    header.starts_with(&[0x89, 0x50, 0x4E, 0x47])
        || header.starts_with(&[0xFF, 0xD8, 0xFF])
        || header.starts_with(b"GIF8")
        || (header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP")
}

fn contains_nul(bytes: &[u8]) -> bool {
    bytes.iter().take(BINARY_SNIFF_LIMIT).any(|&b| b == 0)
}

fn decode_head_window(bytes: &[u8]) -> String {
    let mut end = bytes.len();
    while end > 0 && (bytes[end - 1] & 0b1100_0000) == 0b1000_0000 {
        end -= 1;
    }
    if end > 0 && std::str::from_utf8(&bytes[..end]).is_err() {
        let candidate = &bytes[..end];
        if let Err(err) = std::str::from_utf8(candidate) {
            if err.error_len().is_none() {
                end = err.valid_up_to();
            }
        }
    }
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

fn decode_tail_window(bytes: &[u8]) -> String {
    let mut start = 0;
    while start < bytes.len() && (bytes[start] & 0b1100_0000) == 0b1000_0000 {
        start += 1;
    }
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

async fn read_exact_or_eof(file: &mut File, max_bytes: usize) -> Result<Vec<u8>, ToolError> {
    let mut buf = vec![0u8; max_bytes];
    let mut total = 0;
    while total < max_bytes {
        let n = file.read(&mut buf[total..]).await?;
        if n == 0 {
            break;
        }
        total += n;
    }
    buf.truncate(total);
    Ok(buf)
}

pub async fn read_file(
    path: &Path,
    offset_line: Option<usize>,
    limit_lines: Option<usize>,
    eol_cache: &EolCache,
) -> Result<ReadFileOutput, ToolError> {
    let observed_epoch = eol_cache.epoch();
    let mut file = File::open(path).await?;
    let meta = file.metadata().await?;
    if meta.is_dir() {
        return Err(ToolError::InvalidInput(format!(
            "cannot read file: \"{}\" is a directory",
            path.display()
        )));
    }
    let file_len = meta.len();

    let header = read_exact_or_eof(&mut file, 12).await?;
    if looks_like_image_header(&header) {
        if file_len > seri_storage::MAX_IMAGE_BYTES as u64 {
            return Err(ToolError::InvalidInput(format!(
                "image exceeds maximum allowed size of {} bytes (got {file_len} bytes)",
                seri_storage::MAX_IMAGE_BYTES
            )));
        }
        file.seek(SeekFrom::Start(0)).await?;
        let mut bytes = Vec::with_capacity(file_len as usize);
        file.take((seri_storage::MAX_IMAGE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .await?;
        let mime = seri_storage::validate_and_sniff_image(&bytes)
            .map_err(|err| ToolError::InvalidInput(err.to_string()))?;
        return Ok(ReadFileOutput::Image {
            mime: mime.to_string(),
            bytes_len: bytes.len(),
            base64_data: BASE64_STANDARD.encode(&bytes),
        });
    }

    if offset_line.is_none() && limit_lines.is_none() && file_len > LARGE_TEXT_FILE_BYTES {
        file.seek(SeekFrom::Start(0)).await?;
        let head_bytes = read_exact_or_eof(&mut file, LARGE_FILE_WINDOW_BYTES).await?;
        if contains_nul(&head_bytes) {
            return Err(ToolError::InvalidInput(format!(
                "file \"{}\" appears to be binary and is not a supported image format",
                path.display()
            )));
        }

        let tail_offset = file_len.saturating_sub(LARGE_FILE_WINDOW_BYTES as u64);
        file.seek(SeekFrom::Start(tail_offset)).await?;
        let tail_bytes = read_exact_or_eof(&mut file, LARGE_FILE_WINDOW_BYTES).await?;

        let head_raw = decode_head_window(&head_bytes);
        let tail_raw = decode_tail_window(&tail_bytes);
        let eol = EolKind::detect_if_present(&head_raw)
            .or_else(|| EolKind::detect_if_present(&tail_raw))
            .unwrap_or(EolKind::Lf);
        eol_cache.set(path, eol, Some(observed_epoch));

        let head_lf = EolKind::normalize_to_lf(&head_raw);
        let tail_lf = EolKind::normalize_to_lf(&tail_raw);
        let approx_total = usize::try_from(file_len).unwrap_or(usize::MAX);
        let content = cap_from_bounded_windows(
            head_lf.as_ref(),
            tail_lf.as_ref(),
            approx_total,
            DEFAULT_MAX_TOOL_RESULT_UTF16,
        );

        return Ok(ReadFileOutput::Text {
            content,
            total_lines: None,
            start_line: 1,
            end_line: 0,
            truncated: true,
            eol,
        });
    }

    file.seek(SeekFrom::Start(0)).await?;

    if offset_line.is_some() || limit_lines.is_some() {
        let start_line = offset_line.unwrap_or(1).max(1);
        let max_lines = limit_lines.unwrap_or(DEFAULT_SLICE_LIMIT_LINES).max(1);
        let mut reader = BufReader::new(file);
        let mut line_buf = Vec::new();
        let mut collected = String::new();
        let mut line_no = 0usize;
        let mut end_line = start_line.saturating_sub(1);
        let mut observed_eol: Option<EolKind> = None;
        let mut reached_eof = false;
        let mut hit_budget = false;

        loop {
            line_buf.clear();
            let n = reader.read_until(b'\n', &mut line_buf).await?;
            if n == 0 {
                reached_eof = true;
                break;
            }
            if line_no == 0 && contains_nul(&line_buf) {
                return Err(ToolError::InvalidInput(format!(
                    "file \"{}\" appears to be binary and is not a supported image format",
                    path.display()
                )));
            }
            line_no += 1;

            if observed_eol.is_none() {
                if line_buf.ends_with(b"\r\n") {
                    observed_eol = Some(EolKind::CrLf);
                } else if line_buf.ends_with(b"\n") {
                    observed_eol = Some(EolKind::Lf);
                }
            }

            if line_no < start_line {
                continue;
            }
            if line_no >= start_line + max_lines {
                break;
            }

            let raw_line = String::from_utf8_lossy(&line_buf);
            let lf_line = EolKind::normalize_to_lf(&raw_line);
            if collected.len() + lf_line.len() > MAX_STREAMED_SLICE_BYTES {
                let remaining = MAX_STREAMED_SLICE_BYTES.saturating_sub(collected.len());
                if remaining > 0 {
                    let mut cut = remaining.min(lf_line.len());
                    while cut > 0 && !lf_line.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    collected.push_str(&lf_line[..cut]);
                }
                end_line = line_no;
                hit_budget = true;
                break;
            }
            collected.push_str(lf_line.as_ref());
            end_line = line_no;
        }

        let eol = observed_eol.unwrap_or(EolKind::Lf);
        eol_cache.set(path, eol, Some(observed_epoch));

        let capped = cap_head_tail(&collected, DEFAULT_MAX_TOOL_RESULT_UTF16);
        let was_capped = capped.len() != collected.len();
        return Ok(ReadFileOutput::Text {
            content: capped,
            total_lines: if reached_eof { Some(line_no) } else { None },
            start_line,
            end_line,
            truncated: !reached_eof || hit_budget || was_capped,
            eol,
        });
    }

    let mut bytes = Vec::with_capacity(file_len as usize);
    file.read_to_end(&mut bytes).await?;
    if contains_nul(&bytes) {
        return Err(ToolError::InvalidInput(format!(
            "file \"{}\" appears to be binary and is not a supported image format",
            path.display()
        )));
    }

    let raw = String::from_utf8_lossy(&bytes);
    let eol = EolKind::detect(&raw);
    eol_cache.set(path, eol, Some(observed_epoch));

    let lf = EolKind::normalize_to_lf(&raw);
    let total_lines = if lf.is_empty() { 0 } else { lf.lines().count() };
    let capped = cap_head_tail(lf.as_ref(), DEFAULT_MAX_TOOL_RESULT_UTF16);
    let truncated = capped.len() != lf.len();

    Ok(ReadFileOutput::Text {
        content: capped,
        total_lines: Some(total_lines),
        start_line: 1,
        end_line: total_lines,
        truncated,
        eol,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn read_file_normalizes_crlf_and_tracks_eol_cache() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("crlf.txt");
        std::fs::write(&path, "first\r\nsecond\r\nthird\r\n").unwrap();

        let cache = EolCache::new();
        let out = read_file(&path, None, None, &cache).await.unwrap();
        assert_eq!(cache.get(&path), Some(EolKind::CrLf));

        match out {
            ReadFileOutput::Text {
                content,
                total_lines,
                eol,
                truncated,
                ..
            } => {
                assert_eq!(content, "first\nsecond\nthird\n");
                assert_eq!(total_lines, Some(3));
                assert_eq!(eol, EolKind::CrLf);
                assert!(!truncated);
            }
            other => panic!("expected text output, got {other:?}"),
        }

        let slice = read_file(&path, Some(2), Some(1), &cache).await.unwrap();
        match slice {
            ReadFileOutput::Text {
                content,
                start_line,
                end_line,
                ..
            } => {
                assert_eq!(content, "second\n");
                assert_eq!(start_line, 2);
                assert_eq!(end_line, 2);
            }
            other => panic!("expected text slice, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn read_file_sniffs_png_magic_bytes_and_rejects_oversize_images() {
        let dir = TempDir::new().unwrap();
        let cache = EolCache::new();

        let png_path = dir.path().join("icon.bin");
        let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-payload";
        std::fs::write(&png_path, png_bytes).unwrap();

        let out = read_file(&png_path, None, None, &cache).await.unwrap();
        match out {
            ReadFileOutput::Image {
                mime,
                bytes_len,
                base64_data,
            } => {
                assert_eq!(mime, "image/png");
                assert_eq!(bytes_len, png_bytes.len());
                assert_eq!(BASE64_STANDARD.decode(&base64_data).unwrap(), png_bytes);
            }
            other => panic!("expected image output, got {other:?}"),
        }

        let huge_png = dir.path().join("huge.png");
        let mut oversized = vec![0u8; seri_storage::MAX_IMAGE_BYTES + 1];
        oversized[..4].copy_from_slice(&[0x89, 0x50, 0x4E, 0x47]);
        std::fs::write(&huge_png, oversized).unwrap();

        let err = read_file(&huge_png, None, None, &cache).await.unwrap_err();
        assert!(matches!(err, ToolError::InvalidInput(_)));
    }

    #[tokio::test]
    async fn read_file_reads_large_file_via_bounded_head_tail_window() {
        let dir = TempDir::new().unwrap();
        let cache = EolCache::new();
        let large_path = dir.path().join("huge.log");

        let mut payload = String::with_capacity((LARGE_TEXT_FILE_BYTES as usize) + 256);
        payload.push_str("START-MARKER-ALPHA\r\n");
        let chunk = "0123456789abcdef0123456789abcdef\r\n";
        while (payload.len() as u64) <= LARGE_TEXT_FILE_BYTES + 1024 {
            payload.push_str(chunk);
        }
        payload.push_str("END-MARKER-OMEGA\r\n");
        std::fs::write(&large_path, &payload).unwrap();

        let out = read_file(&large_path, None, None, &cache).await.unwrap();
        assert_eq!(cache.get(&large_path), Some(EolKind::CrLf));

        match out {
            ReadFileOutput::Text {
                content,
                truncated,
                eol,
                ..
            } => {
                assert!(truncated);
                assert_eq!(eol, EolKind::CrLf);
                assert!(content.starts_with("START-MARKER-ALPHA\n"));
                assert!(content.ends_with("END-MARKER-OMEGA\n"));
                assert!(content.contains("[... omitted "));
                assert!(!content.contains('\r'));
            }
            other => panic!("expected bounded text output, got {other:?}"),
        }
    }
}
