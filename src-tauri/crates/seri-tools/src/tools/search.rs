use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use globset::{GlobBuilder, GlobMatcher};
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::sinks::UTF8;
use grep_searcher::{
    BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkContextKind, SinkMatch,
};
use ignore::{DirEntry, ParallelVisitor, ParallelVisitorBuilder, WalkBuilder, WalkState};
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

struct GlobShared<'a> {
    root: &'a Path,
    matcher: &'a GlobMatcher,
    basename_prefilter: Option<&'a GlobMatcher>,
    has_slash: bool,
    has_doublestar: bool,
    cancel: &'a CancellationToken,
    hit_count: AtomicUsize,
    truncated: AtomicBool,
    files: Mutex<Vec<String>>,
}

struct GlobVisitorBuilder<'a> {
    shared: &'a GlobShared<'a>,
}

struct GlobVisitor<'a> {
    shared: &'a GlobShared<'a>,
    local_files: Vec<String>,
}

impl<'s> ParallelVisitorBuilder<'s> for GlobVisitorBuilder<'s> {
    fn build(&mut self) -> Box<dyn ParallelVisitor + 's> {
        Box::new(GlobVisitor {
            shared: self.shared,
            local_files: Vec::new(),
        })
    }
}

impl Drop for GlobVisitor<'_> {
    fn drop(&mut self) {
        if !self.local_files.is_empty() {
            if let Ok(mut guard) = self.shared.files.lock() {
                guard.append(&mut self.local_files);
            }
        }
    }
}

impl ParallelVisitor for GlobVisitor<'_> {
    fn visit(&mut self, entry: Result<DirEntry, ignore::Error>) -> WalkState {
        if self.shared.cancel.is_cancelled() || self.shared.truncated.load(Ordering::Acquire) {
            return WalkState::Quit;
        }
        let Ok(entry) = entry else {
            return WalkState::Continue;
        };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            return WalkState::Continue;
        }

        let file_path = entry.path();
        let rel_opt: Option<String> = if !self.shared.has_slash {
            let name_matches = file_path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|name| self.shared.matcher.is_match(name));
            if name_matches {
                Some(rel_posix(self.shared.root, file_path))
            } else if self.shared.has_doublestar {
                let rel = rel_posix(self.shared.root, file_path);
                if self.shared.matcher.is_match(&rel) {
                    Some(rel)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            if let Some(prefilter) = self.shared.basename_prefilter {
                let name_matches = file_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|name| prefilter.is_match(name));
                if !name_matches {
                    return WalkState::Continue;
                }
            }
            let rel = rel_posix(self.shared.root, file_path);
            if self.shared.matcher.is_match(&rel) {
                Some(rel)
            } else {
                None
            }
        };

        if let Some(rel) = rel_opt {
            if self.shared.truncated.load(Ordering::Acquire) {
                return WalkState::Quit;
            }
            let prev = self.shared.hit_count.fetch_add(1, Ordering::AcqRel);
            if prev >= MAX_FILE_RESULTS {
                self.shared.truncated.store(true, Ordering::Release);
                return WalkState::Quit;
            }
            self.local_files.push(rel);
        }

        WalkState::Continue
    }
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
    let trimmed = pattern.trim().replace('\\', "/");
    let normalized = trimmed.strip_prefix("./").unwrap_or(&trimmed);
    let has_slash = normalized.contains('/');
    let has_doublestar = normalized.contains("**");
    let basename_prefilter = normalized
        .strip_prefix("**/")
        .filter(|suffix| !suffix.is_empty() && !suffix.contains('/') && !suffix.contains("**"))
        .and_then(|suffix| compile_glob(suffix).ok());
    let root_buf = root.to_path_buf();

    tokio::task::spawn_blocking(move || {
        if !root_buf.exists() {
            return Err(ToolError::InvalidInput(format!(
                "search root does not exist: \"{}\"",
                root_buf.display()
            )));
        }

        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 8))
            .unwrap_or(4);

        let shared = GlobShared {
            root: &root_buf,
            matcher: &matcher,
            basename_prefilter: basename_prefilter.as_ref(),
            has_slash,
            has_doublestar,
            cancel: &cancel,
            hit_count: AtomicUsize::new(0),
            truncated: AtomicBool::new(false),
            files: Mutex::new(Vec::new()),
        };

        let mut visitor_builder = GlobVisitorBuilder { shared: &shared };
        build_walker(&root_buf)
            .threads(threads)
            .build_parallel()
            .visit(&mut visitor_builder);

        if cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }

        let truncated = shared.truncated.load(Ordering::Acquire);
        let mut files = shared
            .files
            .into_inner()
            .unwrap_or_else(|err| err.into_inner());
        files.sort();
        Ok(GlobOutput { files, truncated })
    })
    .await
    .map_err(|err| ToolError::Execution(format!("glob task failed: {err}")))?
}

fn build_searcher(context: usize) -> Searcher {
    SearcherBuilder::new()
        .binary_detection(BinaryDetection::quit(b'\x00'))
        .line_number(true)
        .before_context(context)
        .after_context(context)
        .build()
}

struct ContentCollector<'a> {
    root: &'a Path,
    file_path: &'a Path,
    rel: Option<String>,
    matches: Vec<GrepContentMatch>,
    pending_before: Vec<GrepContentMatch>,
    hit_count: &'a AtomicUsize,
    truncated: &'a AtomicBool,
    cancel: &'a CancellationToken,
}

impl ContentCollector<'_> {
    fn rel_path(&mut self) -> &str {
        self.rel
            .get_or_insert_with(|| rel_posix(self.root, self.file_path))
    }
}

impl Sink for ContentCollector<'_> {
    type Error = io::Error;

    fn matched(&mut self, _searcher: &Searcher, mat: &SinkMatch<'_>) -> Result<bool, Self::Error> {
        if self.cancel.is_cancelled() || self.truncated.load(Ordering::Acquire) {
            self.pending_before.clear();
            return Ok(false);
        }
        let prev = self.hit_count.fetch_add(1, Ordering::AcqRel);
        if prev >= MAX_MATCHES {
            self.pending_before.clear();
            self.truncated.store(true, Ordering::Release);
            return Ok(false);
        }
        self.matches.append(&mut self.pending_before);
        let path = self.rel_path().to_string();
        let text = String::from_utf8_lossy(mat.bytes())
            .trim_end_matches(['\r', '\n'])
            .to_string();
        self.matches.push(GrepContentMatch {
            path,
            line_number: mat.line_number().unwrap_or(0),
            text,
            is_context: false,
        });
        Ok(true)
    }

    fn context(
        &mut self,
        _searcher: &Searcher,
        ctx: &SinkContext<'_>,
    ) -> Result<bool, Self::Error> {
        if self.cancel.is_cancelled() || self.truncated.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let path = self.rel_path().to_string();
        let text = String::from_utf8_lossy(ctx.bytes())
            .trim_end_matches(['\r', '\n'])
            .to_string();
        let entry = GrepContentMatch {
            path,
            line_number: ctx.line_number().unwrap_or(0),
            text,
            is_context: true,
        };
        match ctx.kind() {
            SinkContextKind::Before => self.pending_before.push(entry),
            SinkContextKind::After | SinkContextKind::Other => {
                if !self.matches.is_empty() {
                    self.matches.push(entry);
                }
            }
        }
        Ok(true)
    }
}

struct GrepShared<'a> {
    root: &'a Path,
    matcher: &'a RegexMatcher,
    glob_filter: Option<&'a (GlobMatcher, bool)>,
    mode: GrepMode,
    context: usize,
    cancel: &'a CancellationToken,
    hit_count: AtomicUsize,
    truncated: AtomicBool,
    files: Mutex<Vec<String>>,
    counts: Mutex<Vec<(String, usize)>>,
    content: Mutex<Vec<(String, Vec<GrepContentMatch>)>>,
}

struct GrepVisitorBuilder<'a> {
    shared: &'a GrepShared<'a>,
}

struct GrepVisitor<'a> {
    shared: &'a GrepShared<'a>,
    searcher: Searcher,
    local_files: Vec<String>,
    local_counts: Vec<(String, usize)>,
    local_content: Vec<(String, Vec<GrepContentMatch>)>,
}

impl<'s> ParallelVisitorBuilder<'s> for GrepVisitorBuilder<'s> {
    fn build(&mut self) -> Box<dyn ParallelVisitor + 's> {
        Box::new(GrepVisitor {
            shared: self.shared,
            searcher: build_searcher(self.shared.context),
            local_files: Vec::new(),
            local_counts: Vec::new(),
            local_content: Vec::new(),
        })
    }
}

impl Drop for GrepVisitor<'_> {
    fn drop(&mut self) {
        if !self.local_files.is_empty() {
            if let Ok(mut guard) = self.shared.files.lock() {
                guard.append(&mut self.local_files);
            }
        }
        if !self.local_counts.is_empty() {
            if let Ok(mut guard) = self.shared.counts.lock() {
                guard.append(&mut self.local_counts);
            }
        }
        if !self.local_content.is_empty() {
            if let Ok(mut guard) = self.shared.content.lock() {
                guard.append(&mut self.local_content);
            }
        }
    }
}

impl ParallelVisitor for GrepVisitor<'_> {
    fn visit(&mut self, entry: Result<DirEntry, ignore::Error>) -> WalkState {
        if self.shared.cancel.is_cancelled() || self.shared.truncated.load(Ordering::Acquire) {
            return WalkState::Quit;
        }
        let Ok(entry) = entry else {
            return WalkState::Continue;
        };
        if !entry.file_type().is_some_and(|ft| ft.is_file()) {
            return WalkState::Continue;
        }

        let file_path = entry.path();
        let mut cached_rel: Option<String> = None;
        if let Some((glob, has_slash)) = self.shared.glob_filter {
            let matched = if *has_slash {
                let rel = rel_posix(self.shared.root, file_path);
                let ok = glob.is_match(&rel);
                cached_rel = Some(rel);
                ok
            } else {
                let name_matches = file_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|name| glob.is_match(name));
                if name_matches {
                    true
                } else {
                    let rel = rel_posix(self.shared.root, file_path);
                    let ok = glob.is_match(&rel);
                    cached_rel = Some(rel);
                    ok
                }
            };
            if !matched {
                return WalkState::Continue;
            }
        }

        match self.shared.mode {
            GrepMode::FilesWithMatches => {
                let mut found = false;
                let _ = self.searcher.search_path(
                    self.shared.matcher,
                    file_path,
                    UTF8(|_lnum, _line| {
                        found = true;
                        Ok(false)
                    }),
                );
                if self.shared.cancel.is_cancelled() {
                    return WalkState::Quit;
                }
                if found {
                    if self.shared.truncated.load(Ordering::Acquire) {
                        return WalkState::Quit;
                    }
                    let prev = self.shared.hit_count.fetch_add(1, Ordering::AcqRel);
                    if prev >= MAX_FILE_RESULTS {
                        self.shared.truncated.store(true, Ordering::Release);
                        return WalkState::Quit;
                    }
                    let rel = cached_rel.unwrap_or_else(|| rel_posix(self.shared.root, file_path));
                    self.local_files.push(rel);
                }
                WalkState::Continue
            }
            GrepMode::Count => {
                let mut count = 0usize;
                let _ = self.searcher.search_path(
                    self.shared.matcher,
                    file_path,
                    UTF8(|_lnum, _line| {
                        if self.shared.cancel.is_cancelled()
                            || self.shared.truncated.load(Ordering::Relaxed)
                        {
                            return Ok(false);
                        }
                        count += 1;
                        Ok(true)
                    }),
                );
                if self.shared.cancel.is_cancelled()
                    || self.shared.truncated.load(Ordering::Acquire)
                {
                    return WalkState::Quit;
                }
                if count > 0 {
                    let prev = self.shared.hit_count.fetch_add(1, Ordering::AcqRel);
                    if prev >= MAX_FILE_RESULTS {
                        self.shared.truncated.store(true, Ordering::Release);
                        return WalkState::Quit;
                    }
                    let rel = cached_rel.unwrap_or_else(|| rel_posix(self.shared.root, file_path));
                    self.local_counts.push((rel, count));
                }
                WalkState::Continue
            }
            GrepMode::Content => {
                let mut sink = ContentCollector {
                    root: self.shared.root,
                    file_path,
                    rel: cached_rel,
                    matches: Vec::new(),
                    pending_before: Vec::new(),
                    hit_count: &self.shared.hit_count,
                    truncated: &self.shared.truncated,
                    cancel: self.shared.cancel,
                };
                let _ = self
                    .searcher
                    .search_path(self.shared.matcher, file_path, &mut sink);
                if !sink.matches.is_empty() {
                    let rel = sink
                        .rel
                        .unwrap_or_else(|| rel_posix(self.shared.root, file_path));
                    self.local_content.push((rel, sink.matches));
                }
                if self.shared.cancel.is_cancelled()
                    || self.shared.truncated.load(Ordering::Acquire)
                {
                    WalkState::Quit
                } else {
                    WalkState::Continue
                }
            }
        }
    }
}

fn grep_single_file(
    file_path: &Path,
    matcher: &RegexMatcher,
    mode: GrepMode,
    context: usize,
    cancel: &CancellationToken,
) -> Result<GrepOutput, ToolError> {
    if cancel.is_cancelled() {
        return Err(ToolError::Cancelled);
    }
    let mut searcher = build_searcher(context);
    let rel = to_posix_string(file_path);

    match mode {
        GrepMode::FilesWithMatches => {
            let mut found = false;
            let _ = searcher.search_path(
                matcher,
                file_path,
                UTF8(|_lnum, _line| {
                    found = true;
                    Ok(false)
                }),
            );
            if cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            Ok(GrepOutput::FilesWithMatches {
                files: if found { vec![rel] } else { Vec::new() },
                truncated: false,
            })
        }
        GrepMode::Count => {
            let mut count = 0usize;
            let _ = searcher.search_path(
                matcher,
                file_path,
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
            Ok(GrepOutput::Count {
                counts: if count > 0 {
                    vec![(rel, count)]
                } else {
                    Vec::new()
                },
                truncated: false,
            })
        }
        GrepMode::Content => {
            let hit_count = AtomicUsize::new(0);
            let truncated = AtomicBool::new(false);
            let mut sink = ContentCollector {
                root: file_path,
                file_path,
                rel: Some(rel),
                matches: Vec::new(),
                pending_before: Vec::new(),
                hit_count: &hit_count,
                truncated: &truncated,
                cancel,
            };
            let _ = searcher.search_path(matcher, file_path, &mut sink);
            if cancel.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            Ok(GrepOutput::Content {
                matches: sink.matches,
                truncated: truncated.load(Ordering::Acquire),
            })
        }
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

        if options.root.is_file() {
            return grep_single_file(&options.root, &matcher, options.mode, context, &cancel);
        }

        let shared = GrepShared {
            root: &options.root,
            matcher: &matcher,
            glob_filter: glob_filter.as_ref(),
            mode: options.mode,
            context,
            cancel: &cancel,
            hit_count: AtomicUsize::new(0),
            truncated: AtomicBool::new(false),
            files: Mutex::new(Vec::new()),
            counts: Mutex::new(Vec::new()),
            content: Mutex::new(Vec::new()),
        };

        let mut visitor_builder = GrepVisitorBuilder { shared: &shared };
        build_walker(&options.root)
            .build_parallel()
            .visit(&mut visitor_builder);

        if cancel.is_cancelled() {
            return Err(ToolError::Cancelled);
        }

        let truncated = shared.truncated.load(Ordering::Acquire);
        match options.mode {
            GrepMode::FilesWithMatches => {
                let mut files = shared
                    .files
                    .into_inner()
                    .unwrap_or_else(|err| err.into_inner());
                files.sort();
                Ok(GrepOutput::FilesWithMatches { files, truncated })
            }
            GrepMode::Count => {
                let mut counts = shared
                    .counts
                    .into_inner()
                    .unwrap_or_else(|err| err.into_inner());
                counts.sort_by(|a, b| a.0.cmp(&b.0));
                Ok(GrepOutput::Count { counts, truncated })
            }
            GrepMode::Content => {
                let mut content_groups = shared
                    .content
                    .into_inner()
                    .unwrap_or_else(|err| err.into_inner());
                content_groups.sort_by(|a, b| a.0.cmp(&b.0));
                let matches = content_groups
                    .into_iter()
                    .flat_map(|(_, file_matches)| file_matches)
                    .collect();
                Ok(GrepOutput::Content { matches, truncated })
            }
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

    #[tokio::test]
    async fn grep_files_parallel_respects_file_cap_gitignore_and_sorted_order() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join(".gitignore"), "ignored_bucket/\n").unwrap();
        fs::create_dir_all(dir.path().join("ignored_bucket")).unwrap();
        fs::write(
            dir.path().join("ignored_bucket/hidden.rs"),
            "let needle = 0;\n",
        )
        .unwrap();

        let total_files = MAX_FILE_RESULTS + 60;
        for i in 0..total_files {
            let subdir = dir.path().join(format!("pkg_{:02}", i % 8));
            fs::create_dir_all(&subdir).unwrap();
            fs::write(
                subdir.join(format!("file_{i:04}.rs")),
                format!("fn f_{i}() {{\n    let needle = {i};\n    let needle_b = {i};\n}}\n"),
            )
            .unwrap();
        }

        let cancel = CancellationToken::new();

        let files_out = grep_files(
            GrepOptions {
                pattern: "needle".to_string(),
                root: dir.path().to_path_buf(),
                glob_filter: Some("*.rs".to_string()),
                case_insensitive: false,
                mode: GrepMode::FilesWithMatches,
                context_lines: 0,
            },
            cancel.clone(),
        )
        .await
        .unwrap();
        match files_out {
            GrepOutput::FilesWithMatches { files, truncated } => {
                assert!(truncated);
                assert_eq!(files.len(), MAX_FILE_RESULTS);
                assert!(files.windows(2).all(|w| w[0] < w[1]));
                assert!(files.iter().all(|f| !f.starts_with("ignored_bucket/")));
            }
            other => panic!("expected FilesWithMatches, got {other:?}"),
        }

        let count_out = grep_files(
            GrepOptions {
                pattern: "needle".to_string(),
                root: dir.path().to_path_buf(),
                glob_filter: None,
                case_insensitive: false,
                mode: GrepMode::Count,
                context_lines: 0,
            },
            cancel,
        )
        .await
        .unwrap();
        match count_out {
            GrepOutput::Count { counts, truncated } => {
                assert!(truncated);
                assert_eq!(counts.len(), MAX_FILE_RESULTS);
                assert!(counts.windows(2).all(|w| w[0].0 < w[1].0));
                assert!(counts
                    .iter()
                    .all(|(path, count)| { !path.starts_with("ignored_bucket/") && *count == 2 }));
            }
            other => panic!("expected Count, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn grep_files_parallel_respects_content_match_cap_and_context_invariants() {
        let dir = TempDir::new().unwrap();
        for f in 0..20 {
            let subdir = dir.path().join(format!("dir_{:02}", f % 5));
            fs::create_dir_all(&subdir).unwrap();
            let mut body = String::new();
            for m in 0..10 {
                body.push_str(&format!("// before {f}-{m}\n"));
                body.push_str(&format!("let hit = \"needle_{f}_{m}\";\n"));
                body.push_str(&format!("// after {f}-{m}\n"));
                body.push_str("// spacer\n");
            }
            fs::write(subdir.join(format!("mod_{f:02}.rs")), body).unwrap();
        }

        let out = grep_files(
            GrepOptions {
                pattern: "needle_".to_string(),
                root: dir.path().to_path_buf(),
                glob_filter: None,
                case_insensitive: false,
                mode: GrepMode::Content,
                context_lines: 1,
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();

        match out {
            GrepOutput::Content { matches, truncated } => {
                assert!(truncated);
                let primary_count = matches.iter().filter(|m| !m.is_context).count();
                assert_eq!(primary_count, MAX_MATCHES);

                // Verify deterministic grouped path ordering and strictly ascending lines per file
                let mut seen_files: Vec<String> = Vec::new();
                let mut prev_path = "";
                let mut prev_line = 0u64;
                let mut current_file_has_primary = false;
                for m in &matches {
                    if m.path != prev_path {
                        if !prev_path.is_empty() {
                            assert!(
                                current_file_has_primary,
                                "file {prev_path} had orphan context without primary match"
                            );
                            assert!(
                                prev_path < m.path.as_str(),
                                "paths not sorted: {prev_path} >= {}",
                                m.path
                            );
                        }
                        seen_files.push(m.path.clone());
                        prev_path = &m.path;
                        prev_line = 0;
                        current_file_has_primary = false;
                    }
                    assert!(
                        m.line_number > prev_line,
                        "line numbers out of order in {}: {} <= {}",
                        m.path,
                        m.line_number,
                        prev_line
                    );
                    prev_line = m.line_number;
                    if !m.is_context {
                        current_file_has_primary = true;
                    }
                }
                if !prev_path.is_empty() {
                    assert!(current_file_has_primary);
                }
                assert!(!seen_files.is_empty());
            }
            other => panic!("expected Content, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn grep_files_deterministic_across_repeated_parallel_runs_and_single_file_root() {
        let dir = TempDir::new().unwrap();
        for d in ["z_dir", "a_dir", "m_dir"] {
            fs::create_dir_all(dir.path().join(d)).unwrap();
            for f in 0..8 {
                fs::write(
                    dir.path().join(d).join(format!("f_{f}.rs")),
                    format!("line1\nneedle {d} {f}\nline3\n"),
                )
                .unwrap();
            }
        }

        let opts = GrepOptions {
            pattern: "needle".to_string(),
            root: dir.path().to_path_buf(),
            glob_filter: None,
            case_insensitive: false,
            mode: GrepMode::Content,
            context_lines: 1,
        };
        let baseline = grep_files(opts.clone(), CancellationToken::new())
            .await
            .unwrap();
        for _ in 0..5 {
            let run = grep_files(opts.clone(), CancellationToken::new())
                .await
                .unwrap();
            assert_eq!(run, baseline);
        }

        let single_file = dir.path().join("many_hits.rs");
        let mut content = String::new();
        for i in 0..(MAX_MATCHES + 25) {
            content.push_str(&format!("needle line {i}\n"));
        }
        fs::write(&single_file, content).unwrap();

        let single_out = grep_files(
            GrepOptions {
                pattern: "needle".to_string(),
                root: single_file,
                glob_filter: None,
                case_insensitive: false,
                mode: GrepMode::Content,
                context_lines: 0,
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
        match single_out {
            GrepOutput::Content { matches, truncated } => {
                assert!(truncated);
                assert_eq!(matches.len(), MAX_MATCHES);
            }
            other => panic!("expected Content, got {other:?}"),
        }
    }
}
