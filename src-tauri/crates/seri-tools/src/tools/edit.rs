use std::collections::HashMap;
use std::path::Path;

use tokio::fs;

use crate::diff::{compute_file_diff, FileDiff, DEFAULT_DIFF_CONTEXT_LINES};
use crate::eol::{EolCache, EolKind};
use crate::error::ToolError;
use crate::tools::write_file::reject_reserved_device_name;

pub const DISPROPORTIONATE_MATCH_RATIO: usize = 5;
const MIN_NEAR_MISS_SIMILARITY: f64 = 0.7;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFileOutput {
    pub diff: FileDiff,
    pub eol: EolKind,
    pub written_bytes: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    start: usize,
    end: usize,
}

#[derive(Debug, Clone, Copy)]
struct WsRun {
    orig_start: usize,
    orig_end: usize,
    norm_pos: usize,
}

fn is_usable_anchor(trimmed_line: &str, occurrences: usize) -> bool {
    occurrences == 1
        && trimmed_line
            .bytes()
            .any(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn line_similarity(a: &str, b: &str) -> f64 {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let shorter = a_chars.len().min(b_chars.len());
    if shorter == 0 {
        return 0.0;
    }

    let mut prefix = 0;
    while prefix < shorter && a_chars[prefix] == b_chars[prefix] {
        prefix += 1;
    }

    let mut suffix = 0;
    while suffix < shorter - prefix
        && a_chars[a_chars.len() - 1 - suffix] == b_chars[b_chars.len() - 1 - suffix]
    {
        suffix += 1;
    }

    (prefix + suffix).min(shorter) as f64 / a_chars.len().max(b_chars.len()) as f64
}

fn format_near_miss(line_index: usize, actual: &str, searched: &str) -> String {
    let actual_json = serde_json::to_string(actual).unwrap_or_else(|_| format!("\"{actual}\""));
    let searched_json =
        serde_json::to_string(searched).unwrap_or_else(|_| format!("\"{searched}\""));
    format!(
        "Closest candidate is line {} of the content:\n  actual:   {}\n  searched: {}",
        line_index + 1,
        actual_json,
        searched_json
    )
}

pub fn describe_near_miss(content: &str, old_string: &str) -> Option<String> {
    let old_lines: Vec<&str> = old_string.split('\n').collect();
    let content_lines: Vec<&str> = content.split('\n').collect();
    if old_lines.len() > content_lines.len() {
        return None;
    }

    let trimmed_old: Vec<&str> = old_lines.iter().map(|line| line.trim()).collect();

    let mut occurrences: HashMap<&str, usize> = HashMap::new();
    for line in &content_lines {
        *occurrences.entry(line.trim()).or_insert(0) += 1;
    }

    let mut best_start: Option<usize> = None;
    let mut best_score = 0usize;
    for i in 0..=(content_lines.len() - old_lines.len()) {
        let mut score = 0usize;
        let mut qualifies = false;
        for (j, target) in trimmed_old.iter().enumerate() {
            if content_lines[i + j].trim() != *target {
                continue;
            }
            score += 1;
            if is_usable_anchor(target, occurrences.get(target).copied().unwrap_or(0)) {
                qualifies = true;
            }
        }
        if qualifies && score > best_score {
            best_score = score;
            best_start = Some(i);
        }
    }

    if let Some(start) = best_start {
        let differing = trimmed_old
            .iter()
            .enumerate()
            .find_map(|(j, line)| (content_lines[start + j].trim() != *line).then_some(j))?;
        return Some(format_near_miss(
            start + differing,
            content_lines[start + differing].trim(),
            trimmed_old[differing],
        ));
    }

    let probe = trimmed_old.iter().copied().find(|line| !line.is_empty())?;
    let mut best_index: Option<usize> = None;
    let mut best_similarity = 0.0f64;
    for (i, line) in content_lines.iter().enumerate() {
        let candidate = line.trim();
        if candidate == probe {
            continue;
        }
        let score = line_similarity(candidate, probe);
        if score > best_similarity {
            best_similarity = score;
            best_index = Some(i);
        }
    }

    let idx = best_index?;
    if best_similarity < MIN_NEAR_MISS_SIMILARITY {
        return None;
    }
    Some(format_near_miss(idx, content_lines[idx].trim(), probe))
}

fn looks_like_numbered_lines(text: &str) -> bool {
    let mut non_empty = 0usize;
    let mut numbered = 0usize;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            continue;
        }
        non_empty += 1;
        let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && trimmed[digits..].starts_with("| ") {
            numbered += 1;
        }
    }
    non_empty > 0 && numbered * 2 >= non_empty
}

fn format_edit_not_found(base: &str, content: &str, old_string: &str) -> String {
    let mut parts = vec![base.to_string()];
    if looks_like_numbered_lines(old_string) {
        parts.push(
            "Note: old_string appears to contain 'N| ' line-number prefixes copied from read_file output; strip the 'N| ' prefixes and pass only the raw file lines."
                .to_string(),
        );
    }
    if let Some(near_miss) = describe_near_miss(content, old_string) {
        parts.push(near_miss);
    }
    parts.join("\n")
}

fn try_exact_match(content: &str, old_string: &str) -> Result<Option<Span>, ToolError> {
    let Some(start) = content.find(old_string) else {
        return Ok(None);
    };
    if content.rfind(old_string) != Some(start) {
        return Err(ToolError::Execution(
            "old_string matched multiple times in content (exact match); cannot determine which occurrence to replace (include 2-3 surrounding lines to make it unique, or pass replace_all: true)".to_string(),
        ));
    }
    Ok(Some(Span {
        start,
        end: start + old_string.len(),
    }))
}

fn try_line_trimmed_match(content: &str, old_string: &str) -> Result<Option<Span>, ToolError> {
    let content_lines: Vec<&str> = content.split('\n').collect();
    let old_lines: Vec<&str> = old_string.split('\n').collect();
    if old_lines.len() > content_lines.len() {
        return Ok(None);
    }
    let trimmed_old: Vec<&str> = old_lines.iter().map(|line| line.trim()).collect();

    let mut line_starts = Vec::with_capacity(content_lines.len());
    let mut offset = 0usize;
    for line in &content_lines {
        line_starts.push(offset);
        offset += line.len() + 1;
    }

    let mut matches = Vec::new();
    for i in 0..=(content_lines.len() - old_lines.len()) {
        let matched = trimmed_old
            .iter()
            .enumerate()
            .all(|(j, target)| content_lines[i + j].trim() == *target);
        if matched {
            let last_line = i + old_lines.len() - 1;
            matches.push(Span {
                start: line_starts[i],
                end: line_starts[last_line] + content_lines[last_line].len(),
            });
        }
    }

    match matches.len() {
        0 => Ok(None),
        1 => Ok(Some(matches[0])),
        _ => Err(ToolError::Execution(
            "old_string matched multiple times in content (line-trimmed match); cannot determine which occurrence to replace (include 2-3 surrounding lines to make it unique, or pass replace_all: true)".to_string(),
        )),
    }
}

fn normalize_whitespace_with_runs(input: &str) -> (String, Vec<WsRun>) {
    let mut normalized = String::with_capacity(input.len());
    let mut runs = Vec::new();
    let mut iter = input.char_indices().peekable();

    while let Some((byte_idx, ch)) = iter.next() {
        if ch.is_whitespace() {
            let orig_start = byte_idx;
            let mut orig_end = byte_idx + ch.len_utf8();
            while let Some(&(next_idx, next_ch)) = iter.peek() {
                if next_ch.is_whitespace() {
                    orig_end = next_idx + next_ch.len_utf8();
                    iter.next();
                } else {
                    break;
                }
            }
            let norm_pos = normalized.len();
            normalized.push(' ');
            runs.push(WsRun {
                orig_start,
                orig_end,
                norm_pos,
            });
        } else {
            normalized.push(ch);
        }
    }

    (normalized, runs)
}

fn last_run_at_or_before(runs: &[WsRun], norm_byte_index: usize) -> Option<WsRun> {
    let idx = runs.partition_point(|run| run.norm_pos <= norm_byte_index);
    if idx == 0 {
        None
    } else {
        Some(runs[idx - 1])
    }
}

fn orig_byte_start(runs: &[WsRun], norm_byte_index: usize) -> usize {
    match last_run_at_or_before(runs, norm_byte_index) {
        None => norm_byte_index,
        Some(run) if run.norm_pos == norm_byte_index => run.orig_start,
        Some(run) => run.orig_end + (norm_byte_index - run.norm_pos - 1),
    }
}

fn orig_byte_end(runs: &[WsRun], normalized: &str, norm_end_byte: usize) -> usize {
    if norm_end_byte == 0 {
        return 0;
    }
    let last_ch = normalized[..norm_end_byte]
        .chars()
        .next_back()
        .expect("norm_end_byte > 0 has a preceding char");
    let last_char_start = norm_end_byte - last_ch.len_utf8();
    match last_run_at_or_before(runs, last_char_start) {
        None => norm_end_byte,
        Some(run) if run.norm_pos == last_char_start => run.orig_end,
        Some(run) => {
            let orig_start = run.orig_end + (last_char_start - run.norm_pos - 1);
            orig_start + last_ch.len_utf8()
        }
    }
}

fn try_whitespace_normalized_match(
    content: &str,
    old_string: &str,
) -> Result<Option<Span>, ToolError> {
    let (norm_content, runs) = normalize_whitespace_with_runs(content);
    let (norm_old, _) = normalize_whitespace_with_runs(old_string);
    if norm_old.is_empty() {
        return Ok(None);
    }

    let Some(match_start) = norm_content.find(&norm_old) else {
        return Ok(None);
    };
    if norm_content.rfind(&norm_old) != Some(match_start) {
        return Err(ToolError::Execution(
            "old_string matched multiple times in content (whitespace-normalized match); cannot determine which occurrence to replace (include 2-3 surrounding lines to make it unique, or pass replace_all: true)".to_string(),
        ));
    }

    let match_end = match_start + norm_old.len();
    Ok(Some(Span {
        start: orig_byte_start(&runs, match_start),
        end: orig_byte_end(&runs, &norm_content, match_end),
    }))
}

fn assert_not_disproportionate(old_string: &str, matched: &str) -> Result<(), ToolError> {
    let old_chars = old_string.chars().count();
    let matched_chars = matched.chars().count();
    if matched_chars > old_chars.saturating_mul(DISPROPORTIONATE_MATCH_RATIO) {
        return Err(ToolError::Execution(format!(
            "Matched span ({matched_chars} chars) is disproportionately larger than the search text ({old_chars} chars); refusing to replace"
        )));
    }
    Ok(())
}

pub fn apply_edit_str(
    content: &str,
    old_string: &str,
    new_string: &str,
) -> Result<String, ToolError> {
    apply_edit_str_with_options(content, old_string, new_string, false)
}

pub fn apply_edit_str_with_options(
    content: &str,
    old_string: &str,
    new_string: &str,
    replace_all: bool,
) -> Result<String, ToolError> {
    if old_string.is_empty() {
        return Err(ToolError::InvalidInput(
            "old_string must not be empty".to_string(),
        ));
    }
    if old_string == new_string {
        return Err(ToolError::InvalidInput(
            "old_string and new_string are identical; no edit performed".to_string(),
        ));
    }

    if replace_all {
        if !content.contains(old_string) {
            let base = "Could not find the specified text to replace with replace_all=true";
            return Err(ToolError::Execution(format_edit_not_found(
                base, content, old_string,
            )));
        }
        return Ok(content.replace(old_string, new_string));
    }

    let span = if let Some(s) = try_exact_match(content, old_string)? {
        s
    } else if let Some(s) = try_line_trimmed_match(content, old_string)? {
        s
    } else if let Some(s) = try_whitespace_normalized_match(content, old_string)? {
        s
    } else {
        let base = "Could not find the specified text to replace (tried exact, line-trimmed, and whitespace-normalized matching)";
        return Err(ToolError::Execution(format_edit_not_found(
            base, content, old_string,
        )));
    };

    assert_not_disproportionate(old_string, &content[span.start..span.end])?;

    let mut out = String::with_capacity(content.len() - (span.end - span.start) + new_string.len());
    out.push_str(&content[..span.start]);
    out.push_str(new_string);
    out.push_str(&content[span.end..]);
    Ok(out)
}

pub async fn edit_file(
    path: &Path,
    old_string: &str,
    new_string: &str,
    eol_cache: &EolCache,
) -> Result<EditFileOutput, ToolError> {
    edit_file_with_options(path, old_string, new_string, false, eol_cache).await
}

pub async fn edit_file_with_options(
    path: &Path,
    old_string: &str,
    new_string: &str,
    replace_all: bool,
    eol_cache: &EolCache,
) -> Result<EditFileOutput, ToolError> {
    reject_reserved_device_name(path)?;

    let raw = fs::read_to_string(path).await?;
    let eol = EolKind::detect_if_present(&raw)
        .or_else(|| eol_cache.get(path))
        .unwrap_or(EolKind::Lf);

    let before_lf = EolKind::normalize_to_lf(&raw);
    let old_lf = EolKind::normalize_to_lf(old_string);
    let new_lf = EolKind::normalize_to_lf(new_string);

    let after_lf = apply_edit_str_with_options(
        before_lf.as_ref(),
        old_lf.as_ref(),
        new_lf.as_ref(),
        replace_all,
    )?;
    let diff = compute_file_diff(
        &path.to_string_lossy(),
        before_lf.as_ref(),
        &after_lf,
        DEFAULT_DIFF_CONTEXT_LINES,
    );

    let encoded = eol.apply(&after_lf).into_owned().into_bytes();
    let target_path = path.to_path_buf();
    let written_bytes = tokio::task::spawn_blocking(move || {
        seri_storage::fs::atomic_write(&target_path, &encoded)?;
        Ok::<Vec<u8>, seri_storage::StorageError>(encoded)
    })
    .await
    .map_err(|err| ToolError::Execution(format!("edit write task failed: {err}")))?
    .map_err(|err| ToolError::Execution(format!("atomic write failed: {err}")))?;

    eol_cache.advance_epoch();
    eol_cache.set(path, eol, None);

    Ok(EditFileOutput {
        diff,
        eol,
        written_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn exact_line_trimmed_and_whitespace_normalized_matching_work_including_utf8() {
        let exact = apply_edit_str("alpha\nbeta\ngamma\n", "beta", "BETA").unwrap();
        assert_eq!(exact, "alpha\nBETA\ngamma\n");

        let identical_err = apply_edit_str("alpha\n", "alpha", "alpha").unwrap_err();
        assert!(identical_err.to_string().contains("identical"));

        let replaced_all =
            apply_edit_str_with_options("foo bar foo baz foo", "foo", "qux", true).unwrap();
        assert_eq!(replaced_all, "qux bar qux baz qux");

        let trimmed = apply_edit_str(
            "fn main() {\n    let x = 1;\n    let y = 2;\n}\n",
            "let x = 1;\nlet y = 2;",
            "    let x = 10;\n    let y = 20;",
        )
        .unwrap();
        assert_eq!(
            trimmed,
            "fn main() {\n    let x = 10;\n    let y = 20;\n}\n"
        );

        let ws = apply_edit_str("héllo   \t  wörld!\n", "héllo wörld", "hola mundo").unwrap();
        assert_eq!(ws, "hola mundo!\n");
    }

    #[test]
    fn rejects_disproportionate_5x_span_and_ambiguous_matches() {
        let stretched = format!("a{}b", " ".repeat(20));
        let err = apply_edit_str(&stretched, "a b", "ab").unwrap_err();
        assert!(
            err.to_string().contains("disproportionately larger"),
            "unexpected error: {err}"
        );

        let dup_exact = apply_edit_str("foo\nbar\nfoo\n", "foo", "baz").unwrap_err();
        assert!(dup_exact.to_string().contains("exact match"));

        let dup_trimmed = apply_edit_str(
            "    let x = 1;\n    let y = 2;\nsep\n  let x = 1;\n  let y = 2;\n",
            "let x = 1;\nlet y = 2;",
            "baz",
        )
        .unwrap_err();
        assert!(dup_trimmed.to_string().contains("line-trimmed match"));

        let dup_ws = apply_edit_str("a   b\nc\na\tb\n", "a b", "x").unwrap_err();
        assert!(dup_ws.to_string().contains("whitespace-normalized match"));
    }

    #[test]
    fn reports_actionable_near_miss_with_exact_1_based_line_number() {
        let content = "fn compute() {\n    let value = 42;\n    println!(\"{value}\");\n}\n";
        let err = apply_edit_str(
            content,
            "fn compute() {\n    let value = 99;\n    println!(\"{value}\");",
            "replaced",
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("Closest candidate is line 2 of the content:"),
            "{msg}"
        );
        assert!(msg.contains("actual:   \"let value = 42;\""), "{msg}");
        assert!(msg.contains("searched: \"let value = 99;\""), "{msg}");

        let single_line_err = apply_edit_str(
            "alpha\nconst TIMEOUT_SECONDS = 120;\n",
            "const TIMEOUT_SECONDS = 60;",
            "x",
        )
        .unwrap_err();
        let single_msg = single_line_err.to_string();
        assert!(
            single_msg.contains("Closest candidate is line 2 of the content:"),
            "{single_msg}"
        );
    }

    #[tokio::test]
    async fn edit_file_operates_directly_on_disk_preserving_crlf_and_returning_diff() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("lib.rs");
        std::fs::write(&path, "fn a() {}\r\nfn b() {}\r\nfn c() {}\r\n").unwrap();

        let cache = EolCache::new();
        let before_epoch = cache.epoch();
        let out = edit_file(&path, "fn b() {}", "fn b_renamed() {}", &cache)
            .await
            .unwrap();

        assert_eq!(out.eol, EolKind::CrLf);
        assert_eq!(out.diff.added, 1);
        assert_eq!(out.diff.removed, 1);
        assert_eq!(out.diff.hunks.len(), 1);
        assert!(cache.epoch() > before_epoch);

        let disk = std::fs::read(&path).unwrap();
        assert_eq!(disk, b"fn a() {}\r\nfn b_renamed() {}\r\nfn c() {}\r\n");
    }

    #[test]
    fn edit_flags_copied_read_file_line_number_prefixes() {
        let err = apply_edit_str(
            "fn main() {\n    let x = 1;\n}\n",
            "1| fn main() {\n2|     let x = 1;\n",
            "fn main() {\n    let x = 2;\n",
        )
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("line-number prefixes copied from read_file"),
            "{msg}"
        );
    }
}
