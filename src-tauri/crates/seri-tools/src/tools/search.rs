use std::io;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobMatcher};
use grep_regex::RegexMatcherBuilder;
use grep_searcher::sinks::UTF8;
use grep_searcher::{BinaryDetection, SearcherBuilder, Sink, SinkContext, SinkMatch};
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::error::ToolError;
use crate::safety::fs_boundary::to_posix_string;

pub const MAX_FILE_RESULTS: usize = 250;
pub const MAX_MATCHES: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlobOutput {
    pub files: Vec<String>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GrepMode {
    #[default]
    FilesWithMatches,
    Count,
    Content,
}

#[derive(Debug, Clone)]
pub struct GrepOptions {
    pub pattern: String,
    pub root: PathBuf,
    pub glob_filter: Option<String>,
    pub case_insensitive: bool,
    pub mode: GrepMode,
    pub context_lines: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepContentMatch {
    pub path: String,
    pub line_number: u64,
    pub text: String,
    pub is_context: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrepOutput {
    FilesWithMatches {
        files: Vec<String>,
        truncated: bool,
    },
    Count {
        counts: Vec<(String, usize)>,
        truncated: bool,
    },
    Content {
        matches: Vec<GrepContentMatch>,
        truncated: bool,
    },
}

fn compile_glob(pattern: &str) -> Result<GlobMatcher, ToolError> {
    let trimmed = pattern.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return Err(ToolError::InvalidInput(
            "glob pattern must not be empty".to_string(),
        ));
    }
    let normalized = trimmed.strip_prefix("./").unwrap_or(&trimmed);
    let glob = GlobBuilder::new(normalized)
        .literal_separator(true)
        .build()
        .map_err(|err| {
            ToolError::InvalidInput(format!("invalid glob pattern \"{pattern}\": {err}"))
        })?;
    Ok(glob.compile_matcher())
}

fn build_walker(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .ignore(true)
        .require_git(false)
        .filter_entry(|entry| entry.file_name() != ".git");
    builder
}

fn rel_posix(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    to_posix_string(rel)
}

pub async fn glob_files(
    root: &Path,
    pattern: &str,
    cancel: CancellationToken,
) -> Result<GlobOutput, ToolError> {
    if cancel.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let matcher = compile_glob(pattern)?;
    let root_buf = root.to_path_buf();
    let has_slash = pattern.contains('/') || pattern.contains('\\');

    tokio::task::spawn_blocking(move || {
        if !root_buf.exists() {
            return Err(ToolError::InvalidInput(format!(
                "search root does not exist: \"{}\"",
                root_buf.display()
            )));
        }

        let mut files = Vec::new();
        let mut truncated = false;

        for entry in build_walker(&root_buf).build() {
            if cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let Ok(entry) = entry else {
                continue;
            };
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let rel = rel_posix(&root_buf, entry.path());
            let matched = if has_slash {
                matcher.is_match(&rel)
            } else {
                let file_name = entry
                    .path()
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&rel);
                matcher.is_match(&rel) || matcher.is_match(file_name)
            };
            if matched {
                if files.len() >= MAX_FILE_RESULTS {
                    truncated = true;
                    break;
                }
                files.push(rel);
            }
        }

        files.sort();
        Ok(GlobOutput { files, truncated })
    })
    .await
    .map_err(|err| ToolError::Execution(format!("glob task failed: {err}")))?
}

struct ContentCollector<'a> {
    path: &'a str,
    matches: &'a mut Vec<GrepContentMatch>,
    match_count: &'a mut usize,
    truncated: &'a mut bool,
    cancel: &'a CancellationToken,
}

impl Sink for ContentCollector<'_> {
    type Error = io::Error;

    fn matched(
        &mut self,
        _searcher: &grep_searcher::Searcher,
        mat: &SinkMatch<'_>,
    ) -> Result<bool, Self::Error> {
        if self.cancel.is_cancelled() {
            return Ok(false);
        }
        if *self.match_count >= MAX_MATCHES {
            *self.truncated = true;
            return Ok(false);
        }
        *self.match_count += 1;
        let text = String::from_utf8_lossy(mat.bytes())
            .trim_end_matches(['\r', '\n'])
            .to_string();
        self.matches.push(GrepContentMatch {
            path: self.path.to_string(),
            line_number: mat.line_number().unwrap_or(0),
            text,
            is_context: false,
        });
        Ok(*self.match_count < MAX_MATCHES)
    }

    fn context(
        &mut self,
        _searcher: &grep_searcher::Searcher,
        ctx: &SinkContext<'_>,
    ) -> Result<bool, Self::Error> {
        if self.cancel.is_cancelled() {
            return Ok(false);
        }
        let text = String::from_utf8_lossy(ctx.bytes())
            .trim_end_matches(['\r', '\n'])
            .to_string();
        self.matches.push(GrepContentMatch {
            path: self.path.to_string(),
            line_number: ctx.line_number().unwrap_or(0),
            text,
            is_context: true,
        });
        Ok(true)
    }
}

pub async fn grep_files(
    options: GrepOptions,
    cancel: CancellationToken,
) -> Result<GrepOutput, ToolError> {
    if cancel.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    if options.pattern.is_empty() {
        return Err(ToolError::InvalidInput(
            "grep pattern must not be empty".to_string(),
        ));
    }

    let matcher = RegexMatcherBuilder::new()
        .case_insensitive(options.case_insensitive)
        .build(&options.pattern)
        .map_err(|err| ToolError::InvalidInput(format!("invalid regex pattern: {err}")))?;

    let glob_filter = match &options.glob_filter {
        Some(raw) if !raw.trim().is_empty() => {
            Some((compile_glob(raw)?, raw.contains('/') || raw.contains('\\')))
        }
        _ => None,
    };

    tokio::task::spawn_blocking(move || {
        if !options.root.exists() {
            return Err(ToolError::InvalidInput(format!(
                "search root does not exist: \"{}\"",
                options.root.display()
            )));
        }

        let context = if options.mode == GrepMode::Content {
            options.context_lines.min(10)
        } else {
            0
        };
        let mut searcher = SearcherBuilder::new()
            .binary_detection(BinaryDetection::quit(b'\x00'))
            .line_number(true)
            .before_context(context)
            .after_context(context)
            .build();

        let mut files_out = Vec::new();
        let mut counts_out = Vec::new();
        let mut content_out = Vec::new();
        let mut content_match_count = 0usize;
        let mut truncated = false;

        let walker_entries: Vec<PathBuf> = if options.root.is_file() {
            vec![options.root.clone()]
        } else {
            let mut paths = Vec::new();
            for entry in build_walker(&options.root).build() {
                if cancel.is_cancelled() {
                    return Err(ToolError::Cancelled);
                }
                let Ok(entry) = entry else {
                    continue;
                };
                if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                    continue;
                }
                if let Some((ref glob, has_slash)) = glob_filter {
                    let rel = rel_posix(&options.root, entry.path());
                    let ok = if has_slash {
                        glob.is_match(&rel)
                    } else {
                        let name = entry
                            .path()
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or(&rel);
                        glob.is_match(&rel) || glob.is_match(name)
                    };
                    if !ok {
                        continue;
                    }
                }
                paths.push(entry.into_path());
            }
            paths.sort();
            paths
        };

        for file_path in walker_entries {
            if cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            let rel = if options.root.is_file() {
                to_posix_string(&file_path)
            } else {
                rel_posix(&options.root, &file_path)
            };

            match options.mode {
                GrepMode::FilesWithMatches => {
                    let mut found = false;
                    let _ = searcher.search_path(
                        &matcher,
                        &file_path,
                        UTF8(|_lnum, _line| {
                            found = true;
                            Ok(false)
                        }),
                    );
                    if found {
                        if files_out.len() >= MAX_FILE_RESULTS {
                            truncated = true;
                            break;
                        }
                        files_out.push(rel);
                    }
                }
                GrepMode::Count => {
                    let mut count = 0usize;
                    let _ = searcher.search_path(
                        &matcher,
                        &file_path,
                        UTF8(|_lnum, _line| {
                            if cancel.is_cancelled() {
                                return Ok(false);
                            }
                            count += 1;
                            Ok(true)
                        }),
                    );
                    if cancel.is_cancelled() {
                        return Err(ToolError::Cancelled);
                    }
                    if count > 0 {
                        if counts_out.len() >= MAX_FILE_RESULTS {
                            truncated = true;
                            break;
                        }
                        counts_out.push((rel, count));
                    }
                }
                GrepMode::Content => {
                    if content_match_count >= MAX_MATCHES {
                        truncated = true;
                        break;
                    }
                    let mut sink = ContentCollector {
                        path: &rel,
                        matches: &mut content_out,
                        match_count: &mut content_match_count,
                        truncated: &mut truncated,
                        cancel: &cancel,
                    };
                    let _ = searcher.search_path(&matcher, &file_path, &mut sink);
                    if cancel.is_cancelled() {
                        return Err(ToolError::Cancelled);
                    }
                    if content_match_count >= MAX_MATCHES {
                        truncated = true;
                        break;
                    }
                }
            }
        }

        match options.mode {
            GrepMode::FilesWithMatches => Ok(GrepOutput::FilesWithMatches {
                files: files_out,
                truncated,
            }),
            GrepMode::Count => Ok(GrepOutput::Count {
                counts: counts_out,
                truncated,
            }),
            GrepMode::Content => Ok(GrepOutput::Content {
                matches: content_out,
                truncated,
            }),
        }
    })
    .await
    .map_err(|err| ToolError::Execution(format!("grep task failed: {err}")))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[tokio::test]
    async fn glob_and_grep_honor_gitignore_and_support_all_three_modes() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join(".gitignore"), "ignored_dir/\n*.log\n").unwrap();

        fs::create_dir_all(dir.path().join("src")).unwrap();
        fs::create_dir_all(dir.path().join("ignored_dir")).unwrap();

        fs::write(
            dir.path().join("src/a.rs"),
            "fn alpha() {\n    let needle = 1;\n    let needle_two = 2;\n}\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("src/b.rs"),
            "fn beta() {\n    let needle = 3;\n}\n",
        )
        .unwrap();
        fs::write(dir.path().join("src/c.txt"), "no match here\n").unwrap();
        fs::write(
            dir.path().join("ignored_dir/secret.rs"),
            "let needle = 999;\n",
        )
        .unwrap();
        fs::write(dir.path().join("debug.log"), "needle in log\n").unwrap();

        let cancel = CancellationToken::new();

        let glob_out = glob_files(dir.path(), "**/*.rs", cancel.clone())
            .await
            .unwrap();
        assert_eq!(glob_out.files, vec!["src/a.rs", "src/b.rs"]);
        assert!(!glob_out.truncated);

        let files_mode = grep_files(
            GrepOptions {
                pattern: "needle".to_string(),
                root: dir.path().to_path_buf(),
                glob_filter: None,
                case_insensitive: false,
                mode: GrepMode::FilesWithMatches,
                context_lines: 0,
            },
            cancel.clone(),
        )
        .await
        .unwrap();
        assert_eq!(
            files_mode,
            GrepOutput::FilesWithMatches {
                files: vec!["src/a.rs".to_string(), "src/b.rs".to_string()],
                truncated: false,
            }
        );

        let count_mode = grep_files(
            GrepOptions {
                pattern: "needle".to_string(),
                root: dir.path().to_path_buf(),
                glob_filter: Some("*.rs".to_string()),
                case_insensitive: false,
                mode: GrepMode::Count,
                context_lines: 0,
            },
            cancel.clone(),
        )
        .await
        .unwrap();
        assert_eq!(
            count_mode,
            GrepOutput::Count {
                counts: vec![("src/a.rs".to_string(), 2), ("src/b.rs".to_string(), 1)],
                truncated: false,
            }
        );

        let content_mode = grep_files(
            GrepOptions {
                pattern: "NEEDLE".to_string(),
                root: dir.path().to_path_buf(),
                glob_filter: None,
                case_insensitive: true,
                mode: GrepMode::Content,
                context_lines: 1,
            },
            cancel.clone(),
        )
        .await
        .unwrap();
        match content_mode {
            GrepOutput::Content { matches, truncated } => {
                assert!(!truncated);
                let primary: Vec<_> = matches.iter().filter(|m| !m.is_context).collect();
                assert_eq!(primary.len(), 3);
                assert_eq!(primary[0].path, "src/a.rs");
                assert_eq!(primary[0].line_number, 2);
                assert!(primary[0].text.contains("let needle = 1;"));
                assert!(matches
                    .iter()
                    .any(|m| m.is_context && m.text.contains("fn alpha()")));
            }
            other => panic!("expected content output, got {other:?}"),
        }

        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(
            glob_files(dir.path(), "**/*.rs", cancelled.clone()).await,
            Err(ToolError::Cancelled)
        ));
        assert!(matches!(
            grep_files(
                GrepOptions {
                    pattern: "needle".to_string(),
                    root: dir.path().to_path_buf(),
                    glob_filter: None,
                    case_insensitive: false,
                    mode: GrepMode::FilesWithMatches,
                    context_lines: 0,
                },
                cancelled,
            )
            .await,
            Err(ToolError::Cancelled)
        ));
    }
}
