use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const AGENTS_FILENAME: &str = "AGENTS.md";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptTiers {
    pub stable: String,
    pub session_context: String,
    pub volatile: String,
}

fn find_git_root(start_dir: &Path) -> Option<PathBuf> {
    let mut dir = start_dir.to_path_buf();
    loop {
        if dir.join(".git").exists() {
            return Some(dir);
        }
        let parent = dir.parent()?;
        if parent == dir {
            return None;
        }
        dir = parent.to_path_buf();
    }
}

fn local_ceiling(start_dir: &Path) -> PathBuf {
    find_git_root(start_dir).unwrap_or_else(|| start_dir.to_path_buf())
}

fn find_agents_file_in_root(root: &Path) -> Option<PathBuf> {
    if !root.exists() {
        return None;
    }
    let start = if root.is_file() { root.parent()? } else { root };
    let start_resolved = fs::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    let ceiling = local_ceiling(&start_resolved);
    let mut dir = start_resolved;

    loop {
        let candidate = dir.join(AGENTS_FILENAME);
        if candidate.is_file() {
            return Some(candidate);
        }
        if dir == ceiling {
            break;
        }
        let Some(parent) = dir.parent() else {
            break;
        };
        if parent == dir {
            break;
        }
        dir = parent.to_path_buf();
    }

    None
}

pub fn load_agents_md(workspace_roots: &[PathBuf]) -> Option<String> {
    if workspace_roots.is_empty() {
        return None;
    }

    let mut seen_paths = HashSet::new();
    let mut sections = Vec::new();

    for root in workspace_roots {
        let Some(path) = find_agents_file_in_root(root) else {
            continue;
        };
        let key = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        if !seen_paths.insert(key) {
            continue;
        }
        if let Ok(content) = fs::read_to_string(&path) {
            let trimmed = content.trim();
            if !trimmed.is_empty() {
                sections.push(trimmed.to_string());
            }
        }
    }

    if sections.is_empty() {
        None
    } else {
        Some(sections.join("\n\n"))
    }
}

pub fn build_stable_tier(include_subagents: bool) -> String {
    let parent_tools = if include_subagents {
        "- `dispatch_subagents` — run one or more subagents in parallel on separate goals when work is genuinely parallel or isolable.\n- `todo` — replace-all checklist for multi-step work; keep item ids stable across calls.\n"
    } else {
        ""
    };
    let read_file_line = if include_subagents {
        "- `read_file` — read a file's contents as text, or an image (PNG, JPEG, GIF, WebP) when the model accepts images."
    } else {
        "- `read_file` — read a file's contents as text."
    };

    format!(
        "You are Seri, a local-first AI coding and desktop agent. Answer directly when a task does not need tools, and use tools when inspecting or changing the project.\n\n\
         # Tone\n\
         Be short and direct. Avoid filler and emojis unless asked. Reference code as `file_path:line_number`. Report results and decisions concisely.\n\n\
         # Tools\n\
         {read_file_line}\n\
         - `write_file` — write a file's full contents to disk.\n\
         - `edit` — apply exact string replacements to file contents.\n\
         - `grep` — search file contents by pattern.\n\
         - `glob` — list files matching a pattern.\n\
         - `shell` — run a shell command when dedicated file tools are insufficient.\n\
         {parent_tools}\n\
         # Calling tools\n\
         Call tools directly to perform work; never claim a write or check succeeded without a successful tool result. Prefer dedicated file tools over shell commands. Independent read-only tool calls run concurrently; mutating calls run sequentially as a barrier.\n\n\
         # Acting with care\n\
         Avoid destructive shortcuts when a safer fix exists. Inspect unfamiliar state before deleting or overwriting it. Treat `AGENTS.md` and project configuration files as user contracts."
    )
}

pub fn build_session_context_tier(
    agents_md: Option<&str>,
    rules: &[String],
    skills: &[String],
) -> String {
    let mut parts = Vec::new();
    if let Some(agents) = agents_md.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(agents.to_string());
    }
    let rules_block: Vec<&str> = rules
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !rules_block.is_empty() {
        parts.push(format!("# Project rules\n{}", rules_block.join("\n\n")));
    }
    let skills_block: Vec<&str> = skills
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !skills_block.is_empty() {
        parts.push(format!("# Available skills\n{}", skills_block.join("\n")));
    }
    parts.join("\n\n")
}

pub fn build_volatile_tier(
    model_display_name: &str,
    platform: &str,
    memory: Option<&str>,
    overlay: Option<&str>,
) -> String {
    let mut parts = Vec::new();
    let label = model_display_name.trim();
    if !label.is_empty() {
        parts.push(format!("You are powered by the model named {label}."));
    }
    let os_line = match platform {
        "windows" | "win32" => {
            "This machine is Windows. Use PowerShell conventions for shell commands unless bash is explicitly requested."
        }
        "macos" | "darwin" => {
            "This machine is macOS. Use bash/zsh conventions for shell commands."
        }
        "linux" => "This machine is Linux. Use bash conventions for shell commands.",
        other if !other.trim().is_empty() => {
            return join_non_empty(&[
                parts.join("\n\n"),
                format!("This machine's platform is {other}."),
                memory.unwrap_or_default().trim().to_string(),
                overlay.unwrap_or_default().trim().to_string(),
            ]);
        }
        _ => "",
    };
    if !os_line.is_empty() {
        parts.push(os_line.to_string());
    }
    if let Some(mem) = memory.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(mem.to_string());
    }
    if let Some(ov) = overlay.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(ov.to_string());
    }
    parts.join("\n\n")
}

pub fn build_system_prompt(tiers: &PromptTiers) -> String {
    join_non_empty(&[
        tiers.stable.trim().to_string(),
        tiers.session_context.trim().to_string(),
        tiers.volatile.trim().to_string(),
    ])
}

fn join_non_empty(items: &[String]) -> String {
    items
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn load_agents_md_stops_at_git_root_and_never_climbs_above_it() {
        let outer = tempdir().unwrap();
        // Simulated parent / $HOME AGENTS.md outside the repo.
        fs::write(outer.path().join("AGENTS.md"), "OUTER HOME AGENTS").unwrap();

        let repo = outer.path().join("repo");
        let nested = repo.join("packages").join("app");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&nested).unwrap();

        // Repo has no AGENTS.md: must NOT climb above .git to read outer AGENTS.md!
        assert_eq!(load_agents_md(std::slice::from_ref(&nested)), None);

        // Add repo root AGENTS.md: nested directory finds it.
        fs::write(repo.join("AGENTS.md"), "REPO ROOT AGENTS").unwrap();
        assert_eq!(
            load_agents_md(std::slice::from_ref(&nested)).as_deref(),
            Some("REPO ROOT AGENTS")
        );

        // Nearest AGENTS.md in subdir wins over repo root.
        fs::write(nested.join("AGENTS.md"), "NESTED AGENTS").unwrap();
        assert_eq!(load_agents_md(&[nested]).as_deref(), Some("NESTED AGENTS"));
    }

    #[test]
    fn load_agents_md_without_git_stays_within_workspace_root() {
        let outer = tempdir().unwrap();
        fs::write(outer.path().join("AGENTS.md"), "HOME AGENTS").unwrap();

        let standalone = outer.path().join("notes");
        fs::create_dir_all(&standalone).unwrap();

        // Without .git, must NOT climb into outer directory.
        assert_eq!(load_agents_md(std::slice::from_ref(&standalone)), None);

        fs::write(standalone.join("AGENTS.md"), "LOCAL NOTES AGENTS").unwrap();
        assert_eq!(
            load_agents_md(&[standalone]).as_deref(),
            Some("LOCAL NOTES AGENTS")
        );

        assert_eq!(load_agents_md(&[]), None);
    }

    #[test]
    fn prompt_tiers_preserve_cache_prefix_when_only_volatile_changes() {
        let stable = build_stable_tier(true);
        let session_context = build_session_context_tier(
            Some("Follow project invariants."),
            &["Always run cargo test.".to_string()],
            &["verify-seri".to_string()],
        );

        let turn1 = build_system_prompt(&PromptTiers {
            stable: stable.clone(),
            session_context: session_context.clone(),
            volatile: build_volatile_tier("Claude Sonnet", "windows", None, None),
        });
        let turn2 = build_system_prompt(&PromptTiers {
            stable: stable.clone(),
            session_context: session_context.clone(),
            volatile: build_volatile_tier("GPT-5", "windows", Some("User prefers Rust."), None),
        });

        let expected_prefix = format!("{stable}\n\n{session_context}\n\n");
        assert!(turn1.starts_with(&expected_prefix));
        assert!(turn2.starts_with(&expected_prefix));
        assert_ne!(turn1, turn2);
        assert!(turn2.contains("GPT-5"));
        assert!(turn2.contains("User prefers Rust."));
    }
}
