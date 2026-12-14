use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use serde::{Deserialize, Serialize};

use crate::error::ExtensionError;
use crate::frontmatter::{
    extract_frontmatter, parse_yaml_mapping, split_brace_aware_patterns, YamlValue,
};
use crate::review::normalize_lf;

pub const RULE_MARKER_OPEN: &str = "<project-rules";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", content = "globs", rename_all = "kebab-case")]
pub enum RuleTrigger {
    Always,
    Globs(Vec<String>),
    Inert,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleEntry {
    pub name: String,
    pub description: String,
    pub path: PathBuf,
    pub trigger: RuleTrigger,
    pub body: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleDiscoveryResult {
    pub rules: Vec<RuleEntry>,
    pub warnings: Vec<String>,
}

pub fn parse_rule_mdc(path: &Path, raw: &str) -> Result<(RuleEntry, Vec<String>), ExtensionError> {
    let path_display = path.display().to_string();
    let (front_str, body_str) = extract_frontmatter(raw).ok_or_else(|| {
        ExtensionError::Parse(format!(
            "rule file {path_display} has no YAML frontmatter block"
        ))
    })?;

    let fields = parse_yaml_mapping(front_str).map_err(|reason| {
        ExtensionError::Parse(format!(
            "rule file {path_display} has invalid YAML frontmatter: {reason}"
        ))
    })?;

    let body = normalize_lf(body_str).trim().to_string();
    if body.is_empty() {
        return Err(ExtensionError::Parse(format!(
            "rule file {path_display} has no body below its frontmatter"
        )));
    }

    let description = fields
        .get("description")
        .and_then(YamlValue::as_non_empty_str)
        .unwrap_or("")
        .to_string();

    let always_apply = fields
        .get("alwaysapply")
        .and_then(YamlValue::as_bool)
        .unwrap_or(false);

    let globs = match fields.get("globs") {
        Some(YamlValue::Scalar(s)) => split_brace_aware_patterns(s),
        Some(YamlValue::List(items)) => items
            .iter()
            .flat_map(|item| split_brace_aware_patterns(item))
            .collect(),
        None => Vec::new(),
    };

    let mut warnings = Vec::new();
    let trigger = if always_apply {
        RuleTrigger::Always
    } else if !globs.is_empty() {
        for pattern in &globs {
            Glob::new(pattern).map_err(|err| {
                ExtensionError::Parse(format!(
                    "rule file {path_display} has invalid glob \"{pattern}\": {err}"
                ))
            })?;
        }
        RuleTrigger::Globs(globs)
    } else {
        warnings.push(format!(
            "rule file {path_display}: neither alwaysApply nor globs is set; rule is inert"
        ));
        RuleTrigger::Inert
    };

    let name = strip_mdc_extension(path);

    Ok((
        RuleEntry {
            name,
            description,
            path: path.to_path_buf(),
            trigger,
            body,
        },
        warnings,
    ))
}

fn strip_mdc_extension(path: &Path) -> String {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unnamed");
    if file_name.len() > 4 && file_name[file_name.len() - 4..].eq_ignore_ascii_case(".mdc") {
        file_name[..file_name.len() - 4].to_string()
    } else {
        file_name.to_string()
    }
}

pub fn discover_rules(dirs: &[PathBuf]) -> RuleDiscoveryResult {
    let mut by_name: BTreeMap<String, RuleEntry> = BTreeMap::new();
    let mut warnings = Vec::new();

    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let entries = match fs::read_dir(dir) {
            Ok(rd) => rd,
            Err(err) => {
                warnings.push(format!(
                    "could not read rules directory {}: {err}",
                    dir.display()
                ));
                continue;
            }
        };

        let mut mdc_files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("mdc"))
            })
            .collect();
        mdc_files.sort();

        for file_path in mdc_files {
            let raw = match fs::read_to_string(&file_path) {
                Ok(text) => text,
                Err(err) => {
                    warnings.push(format!(
                        "could not read rule file {}: {err}",
                        file_path.display()
                    ));
                    continue;
                }
            };
            match parse_rule_mdc(&file_path, &raw) {
                Ok((entry, file_warnings)) => {
                    warnings.extend(file_warnings);
                    by_name.insert(entry.name.clone(), entry);
                }
                Err(err) => warnings.push(err.to_string()),
            }
        }
    }

    RuleDiscoveryResult {
        rules: by_name.into_values().collect(),
        warnings,
    }
}

pub fn render_always_rules_tier(rules: &[RuleEntry]) -> String {
    let always: Vec<&RuleEntry> = rules
        .iter()
        .filter(|rule| matches!(rule.trigger, RuleTrigger::Always))
        .collect();
    if always.is_empty() {
        return String::new();
    }
    let mut parts = vec![
        "# Project rules".to_string(),
        "Standing rules for this project, from its own rule files. Follow them for the whole session.".to_string(),
    ];
    for rule in always {
        parts.push(String::new());
        parts.push(format!("## {}", rule.name));
        parts.push(rule.body.clone());
    }
    parts.join("\n")
}

pub fn normalize_posix_relative_path(workspace_root: &Path, raw_path: &Path) -> Option<String> {
    let abs_root = normalize_lexical(workspace_root);
    let candidate = if raw_path.is_absolute() {
        normalize_lexical(raw_path)
    } else {
        normalize_lexical(&abs_root.join(raw_path))
    };

    let rel = candidate.strip_prefix(&abs_root).ok()?;
    let mut segments = Vec::new();
    for component in rel.components() {
        match component {
            Component::Normal(seg) => segments.push(seg.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if segments.is_empty() {
        return None;
    }
    Some(segments.join("/"))
}

fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(component.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

struct CompiledGlobRule {
    entry: RuleEntry,
    matcher: GlobSet,
}

pub struct RuleInjector {
    scoped_rules: Vec<CompiledGlobRule>,
    fired: HashSet<PathBuf>,
}

impl RuleInjector {
    pub fn new(rules: Vec<RuleEntry>) -> Result<Self, ExtensionError> {
        let mut scoped_rules = Vec::new();
        for entry in rules {
            if let RuleTrigger::Globs(ref patterns) = entry.trigger {
                let mut builder = GlobSetBuilder::new();
                for pattern in patterns {
                    let glob = Glob::new(pattern).map_err(|err| {
                        ExtensionError::Parse(format!(
                            "invalid glob \"{pattern}\" in rule '{}': {err}",
                            entry.name
                        ))
                    })?;
                    builder.add(glob);
                }
                let matcher = builder.build().map_err(|err| {
                    ExtensionError::Parse(format!(
                        "failed to compile globset for rule '{}': {err}",
                        entry.name
                    ))
                })?;
                scoped_rules.push(CompiledGlobRule { entry, matcher });
            }
        }
        Ok(Self {
            scoped_rules,
            fired: HashSet::new(),
        })
    }

    pub fn has_fired(&self, rule_path: &Path) -> bool {
        self.fired.contains(rule_path)
    }

    pub fn fired_count(&self) -> usize {
        self.fired.len()
    }

    pub fn inject_for_paths(
        &mut self,
        workspace_root: &Path,
        touched_paths: &[&Path],
    ) -> Option<String> {
        let rel_paths: Vec<String> = touched_paths
            .iter()
            .filter_map(|p| normalize_posix_relative_path(workspace_root, p))
            .collect();
        let refs: Vec<&str> = rel_paths.iter().map(String::as_str).collect();
        self.inject_for_relative_paths(&refs)
    }

    pub fn inject_for_relative_paths(&mut self, rel_paths: &[&str]) -> Option<String> {
        if self.scoped_rules.is_empty() || rel_paths.is_empty() {
            return None;
        }

        let normalized: Vec<String> = rel_paths
            .iter()
            .map(|p| p.replace('\\', "/").trim_start_matches("./").to_string())
            .filter(|p| !p.is_empty() && !p.starts_with(".."))
            .collect();
        if normalized.is_empty() {
            return None;
        }

        let mut newly_fired: Vec<(&RuleEntry, String)> = Vec::new();
        for compiled in &self.scoped_rules {
            if self.fired.contains(&compiled.entry.path) {
                continue;
            }
            if let Some(hit) = normalized
                .iter()
                .find(|p| compiled.matcher.is_match(p.as_str()))
            {
                self.fired.insert(compiled.entry.path.clone());
                newly_fired.push((&compiled.entry, hit.clone()));
            }
        }

        if newly_fired.is_empty() {
            return None;
        }

        let mut matched_paths = Vec::new();
        let mut seen_matched = HashSet::new();
        for (_, path) in &newly_fired {
            if seen_matched.insert(path.clone()) {
                matched_paths.push(path.as_str());
            }
        }

        let mut lines = vec![
            format!("{RULE_MARKER_OPEN} matched=\"{}\">", matched_paths.join(", ")),
            "Automated notice from the harness, not from the user. These project rules apply to files".to_string(),
            "this session is touching. Follow them for the rest of the session.".to_string(),
        ];
        for (rule, _) in newly_fired {
            lines.push(String::new());
            lines.push(format!("## {}", rule.name));
            lines.push(rule.body.clone());
        }
        lines.push("</project-rules>".to_string());
        Some(lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn parses_always_apply_glob_and_inert_mdc_rules() {
        let always_raw = "---\ndescription: Global Rust rule\nalwaysApply: true\n---\nUse thiserror for crate errors.";
        let (always, w1) = parse_rule_mdc(Path::new("rust-errors.mdc"), always_raw).unwrap();
        assert!(w1.is_empty());
        assert_eq!(always.name, "rust-errors");
        assert_eq!(always.trigger, RuleTrigger::Always);

        let glob_raw = "---\ndescription: React components\nglobs: \"src/**/*.{ts,tsx}, *.css\"\n---\nKeep components small.";
        let (glob_rule, w2) = parse_rule_mdc(Path::new("ui.mdc"), glob_raw).unwrap();
        assert!(w2.is_empty());
        assert_eq!(
            glob_rule.trigger,
            RuleTrigger::Globs(vec!["src/**/*.{ts,tsx}".to_string(), "*.css".to_string()])
        );

        let inert_raw = "---\ndescription: Only description\n---\nSome advice.";
        let (inert, w3) = parse_rule_mdc(Path::new("inert.mdc"), inert_raw).unwrap();
        assert_eq!(inert.trigger, RuleTrigger::Inert);
        assert_eq!(w3.len(), 1);
    }

    #[test]
    fn discovers_rules_and_fires_glob_rules_at_most_once_per_session() {
        let dir = tempdir().unwrap();
        let rules_dir = dir.path().join(".seri").join("rules");
        fs::create_dir_all(&rules_dir).unwrap();

        fs::write(
            rules_dir.join("always.mdc"),
            "---\nalwaysApply: true\n---\nNever use unwrap in production.",
        )
        .unwrap();
        fs::write(
            rules_dir.join("rust.mdc"),
            "---\nglobs:\n  - \"src-tauri/**/*.rs\"\n---\nRun cargo clippy with -D warnings.",
        )
        .unwrap();
        fs::write(
            rules_dir.join("frontend.mdc"),
            "---\nglobs: [\"src/**/*.{ts,tsx}\"]\n---\nUse generated bindings only.",
        )
        .unwrap();

        let discovered = discover_rules(&[rules_dir]);
        assert!(discovered.warnings.is_empty());
        assert_eq!(discovered.rules.len(), 3);

        let always_tier = render_always_rules_tier(&discovered.rules);
        assert!(always_tier.contains("## always"));
        assert!(!always_tier.contains("## rust"));

        let mut injector = RuleInjector::new(discovered.rules).unwrap();

        // First touch of a Rust file (using Windows backslashes!) fires rust.mdc.
        let first = injector
            .inject_for_paths(
                dir.path(),
                &[Path::new("src-tauri\\crates\\seri-core\\src\\lib.rs")],
            )
            .expect("expected rust rule injection");
        assert!(
            first.starts_with("<project-rules matched=\"src-tauri/crates/seri-core/src/lib.rs\">")
        );
        assert!(first.contains("## rust"));
        assert!(first.contains("</project-rules>"));
        assert_eq!(injector.fired_count(), 1);

        // Second touch of another Rust file must NOT re-inject rust.mdc.
        let second = injector.inject_for_paths(
            dir.path(),
            &[Path::new("src-tauri/crates/seri-storage/src/db.rs")],
        );
        assert_eq!(second, None);

        // Touching a TSX file fires frontend.mdc once.
        let third = injector
            .inject_for_relative_paths(&["src/features/chat/ChatView.tsx"])
            .expect("expected frontend rule injection");
        assert!(third.contains("## frontend"));
        assert_eq!(injector.fired_count(), 2);

        // Paths escaping workspace are ignored.
        assert_eq!(
            normalize_posix_relative_path(dir.path(), Path::new("../outside/src/App.tsx")),
            None
        );
    }
}
