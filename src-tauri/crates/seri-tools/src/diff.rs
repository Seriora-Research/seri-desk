use serde::{Deserialize, Serialize};
use similar::{Algorithm, ChangeTag, TextDiff};

use crate::eol::EolKind;

pub const DEFAULT_DIFF_CONTEXT_LINES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum DiffLineKind {
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_line: Option<u32>,
    pub new_line: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<DiffHunk>,
}

impl FileDiff {
    pub fn to_unified_string(&self) -> String {
        if self.hunks.is_empty() {
            return format!("--- {}\n+++ {}\n(no changes)", self.path, self.path);
        }
        let mut out = format!("--- {}\n+++ {}\n", self.path, self.path);
        for hunk in &self.hunks {
            out.push_str(&hunk.header);
            out.push('\n');
            for line in &hunk.lines {
                let prefix = match line.kind {
                    DiffLineKind::Context => ' ',
                    DiffLineKind::Add => '+',
                    DiffLineKind::Del => '-',
                };
                out.push(prefix);
                out.push_str(&line.text);
                out.push('\n');
            }
        }
        out
    }
}

fn format_range(start_zero_based: usize, len: usize) -> String {
    let start = if len == 0 {
        start_zero_based
    } else {
        start_zero_based + 1
    };
    format!("{start},{len}")
}

fn strip_line_ending(value: &str) -> String {
    value
        .strip_suffix('\n')
        .unwrap_or(value)
        .strip_suffix('\r')
        .unwrap_or_else(|| value.strip_suffix('\n').unwrap_or(value))
        .to_string()
}

pub fn compute_file_diff(path: &str, before: &str, after: &str, context_lines: usize) -> FileDiff {
    let before_lf = EolKind::normalize_to_lf(before);
    let after_lf = EolKind::normalize_to_lf(after);

    let diff = TextDiff::configure()
        .algorithm(Algorithm::Patience)
        .diff_lines(before_lf.as_ref(), after_lf.as_ref());

    let mut added: u32 = 0;
    let mut removed: u32 = 0;
    let mut hunks = Vec::new();

    for group in diff.grouped_ops(context_lines) {
        let Some(first) = group.first() else {
            continue;
        };
        let Some(last) = group.last() else {
            continue;
        };

        let old_start = first.old_range().start;
        let old_len = last.old_range().end - old_start;
        let new_start = first.new_range().start;
        let new_len = last.new_range().end - new_start;

        let header = format!(
            "@@ -{} +{} @@",
            format_range(old_start, old_len),
            format_range(new_start, new_len)
        );

        let mut lines = Vec::new();
        for op in &group {
            for change in diff.iter_changes(op) {
                let text = strip_line_ending(change.value());
                let (kind, old_line, new_line) = match change.tag() {
                    ChangeTag::Equal => (
                        DiffLineKind::Context,
                        change.old_index().map(|i| (i + 1) as u32),
                        change.new_index().map(|i| (i + 1) as u32),
                    ),
                    ChangeTag::Delete => {
                        removed = removed.saturating_add(1);
                        (
                            DiffLineKind::Del,
                            change.old_index().map(|i| (i + 1) as u32),
                            None,
                        )
                    }
                    ChangeTag::Insert => {
                        added = added.saturating_add(1);
                        (
                            DiffLineKind::Add,
                            None,
                            change.new_index().map(|i| (i + 1) as u32),
                        )
                    }
                };
                lines.push(DiffLine {
                    kind,
                    old_line,
                    new_line,
                    text,
                });
            }
        }

        hunks.push(DiffHunk { header, lines });
    }

    FileDiff {
        path: path.to_string(),
        added,
        removed,
        hunks,
    }
}

fn parse_hunk_range_start(token: &str, prefix: char) -> Option<u32> {
    let body = token.strip_prefix(prefix)?;
    let start_str = body.split(',').next()?;
    start_str.parse::<u32>().ok()
}

pub fn parse_unified_file_diff(input: &str) -> Option<FileDiff> {
    let normalized = EolKind::normalize_to_lf(input);
    let mut lines = normalized.lines().peekable();

    let mut path: Option<String> = None;
    while let Some(line) = lines.next() {
        if let Some(old_path) = line.strip_prefix("--- ") {
            if let Some(next_line) = lines.peek().copied() {
                if let Some(new_path) = next_line.strip_prefix("+++ ") {
                    lines.next();
                    let chosen = if !new_path.trim().is_empty() {
                        new_path.trim()
                    } else {
                        old_path.trim()
                    };
                    path = Some(chosen.to_string());
                    break;
                }
            }
        }
    }

    let path = path?;
    let mut hunks = Vec::new();
    let mut added: u32 = 0;
    let mut removed: u32 = 0;

    while let Some(line) = lines.next() {
        if line == "(no changes)" {
            return Some(FileDiff {
                path,
                added: 0,
                removed: 0,
                hunks: Vec::new(),
            });
        }
        if !line.starts_with("@@ ") || !line.ends_with(" @@") {
            continue;
        }

        let header = line.to_string();
        let inner = line.strip_prefix("@@ ")?.strip_suffix(" @@")?;
        let mut range_parts = inner.split_whitespace();
        let old_token = range_parts.next()?;
        let new_token = range_parts.next()?;
        let mut old_cursor = parse_hunk_range_start(old_token, '-')?;
        let mut new_cursor = parse_hunk_range_start(new_token, '+')?;

        let mut hunk_lines = Vec::new();
        while let Some(&next_line) = lines.peek() {
            if next_line.starts_with("@@ ") || next_line.starts_with("[truncated") {
                break;
            }
            lines.next();
            if let Some(text) = next_line.strip_prefix(' ') {
                hunk_lines.push(DiffLine {
                    kind: DiffLineKind::Context,
                    old_line: Some(old_cursor),
                    new_line: Some(new_cursor),
                    text: text.to_string(),
                });
                old_cursor = old_cursor.saturating_add(1);
                new_cursor = new_cursor.saturating_add(1);
            } else if let Some(text) = next_line.strip_prefix('-') {
                removed = removed.saturating_add(1);
                hunk_lines.push(DiffLine {
                    kind: DiffLineKind::Del,
                    old_line: Some(old_cursor),
                    new_line: None,
                    text: text.to_string(),
                });
                old_cursor = old_cursor.saturating_add(1);
            } else if let Some(text) = next_line.strip_prefix('+') {
                added = added.saturating_add(1);
                hunk_lines.push(DiffLine {
                    kind: DiffLineKind::Add,
                    old_line: None,
                    new_line: Some(new_cursor),
                    text: text.to_string(),
                });
                new_cursor = new_cursor.saturating_add(1);
            } else {
                break;
            }
        }

        hunks.push(DiffHunk {
            header,
            lines: hunk_lines,
        });
    }

    if hunks.is_empty() {
        return None;
    }

    Some(FileDiff {
        path,
        added,
        removed,
        hunks,
    })
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::*;
    use specta::{datatype::DataType, Format, FormatError, Types};
    use specta_typescript::Typescript;

    struct PassthroughFormat;

    impl Format for PassthroughFormat {
        fn map_types(&'_ self, types: &Types) -> Result<Cow<'_, Types>, FormatError> {
            Ok(Cow::Owned(types.clone()))
        }

        fn map_type(
            &'_ self,
            _types: &Types,
            dt: &DataType,
        ) -> Result<Cow<'_, DataType>, FormatError> {
            Ok(Cow::Owned(dt.clone()))
        }
    }

    #[test]
    fn compute_file_diff_produces_separate_hunks_for_distant_edits() {
        let mut before_lines: Vec<String> = (1..=30).map(|i| format!("line {i}")).collect();
        let before = format!("{}\n", before_lines.join("\n"));

        before_lines[1] = "line 2 modified".to_string();
        before_lines[27] = "line 28 modified".to_string();
        before_lines.insert(28, "line 28.5 added".to_string());
        let after = format!("{}\n", before_lines.join("\n"));

        let diff = compute_file_diff("src/lib.rs", &before, &after, 2);
        assert_eq!(diff.path, "src/lib.rs");
        assert_eq!(diff.added, 3);
        assert_eq!(diff.removed, 2);
        assert_eq!(diff.hunks.len(), 2);
        assert!(diff.hunks[0].header.starts_with("@@ -1,"));
        assert!(diff.hunks[1].header.starts_with("@@ -26,"));

        let unified = diff.to_unified_string();
        assert!(unified.contains("-line 2\n+line 2 modified"));
        assert!(unified.contains("+line 28.5 added"));
    }

    #[test]
    fn compute_file_diff_returns_zero_hunks_for_identical_content_or_crlf_equivalence() {
        let diff = compute_file_diff("a.txt", "a\r\nb\r\n", "a\nb\n", 3);
        assert_eq!(diff.added, 0);
        assert_eq!(diff.removed, 0);
        assert!(diff.hunks.is_empty());
    }

    #[test]
    fn diff_types_export_cleanly_with_specta_and_serde() {
        let types = Types::default()
            .register::<DiffLineKind>()
            .register::<DiffLine>()
            .register::<DiffHunk>()
            .register::<FileDiff>();

        let exported = Typescript::default()
            .export(&types, PassthroughFormat)
            .unwrap();
        assert!(exported.contains("export type DiffLineKind"));
        assert!(exported.contains("export type DiffLine"));
        assert!(exported.contains("export type DiffHunk"));
        assert!(exported.contains("export type FileDiff"));

        let diff = compute_file_diff("f.rs", "old\n", "new\n", 1);
        let json = serde_json::to_value(&diff).unwrap();
        assert_eq!(json["added"], 1);
        assert_eq!(json["removed"], 1);
        assert_eq!(json["hunks"][0]["lines"][0]["kind"], "del");
        assert_eq!(json["hunks"][0]["lines"][0]["oldLine"], 1);
        let roundtrip: FileDiff = serde_json::from_value(json).unwrap();
        assert_eq!(roundtrip, diff);
    }

    #[test]
    fn parse_unified_file_diff_roundtrips_multi_hunk_and_new_file_diffs() {
        let mut before_lines: Vec<String> = (1..=25).map(|i| format!("line {i}")).collect();
        let before = format!("{}\n", before_lines.join("\n"));
        before_lines[1] = "line 2 edited".to_string();
        before_lines[22] = "line 23 edited".to_string();
        before_lines.insert(23, "line 23.5 added".to_string());
        let after = format!("{}\n", before_lines.join("\n"));

        let diff = compute_file_diff("src/app.rs", &before, &after, 2);
        let formatted = format!("Edited src/app.rs (+3 -2)\n{}", diff.to_unified_string());
        assert_eq!(parse_unified_file_diff(&formatted), Some(diff));

        let created = compute_file_diff("hello.txt", "", "alpha\nbeta\n", 3);
        let created_text = format!("Created hello.txt (+2 -0)\n{}", created.to_unified_string());
        assert_eq!(parse_unified_file_diff(&created_text), Some(created));

        assert_eq!(parse_unified_file_diff("plain output without diff"), None);
    }
}
