use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;

const AGENTS_FILENAME: &str = "AGENTS.md";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMode {
    Interactive,
    ReadOnly,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptTiers {
    pub stable: String,
    pub session_context: String,
    pub volatile: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuntimePromptContext<'a> {
    pub model_display_name: &'a str,
    pub platform: &'a str,
    pub local_date: Option<&'a str>,
    pub project_name: Option<&'a str>,
    pub project_kind: Option<&'a str>,
    pub workspace_roots: &'a [PathBuf],
    pub git_branch: Option<&'a str>,
    pub permission_mode: Option<&'a str>,
    pub memory: Option<&'a str>,
    pub policy: Option<&'a str>,
    pub overlay: Option<&'a str>,
}

pub fn current_local_date() -> String {
    Local::now().format("%Y-%m-%d").to_string()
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

fn resolve_git_dir(git_entry: &Path) -> Option<PathBuf> {
    if git_entry.is_dir() {
        return Some(git_entry.to_path_buf());
    }
    if git_entry.is_file() {
        let content = fs::read_to_string(git_entry).ok()?;
        let line = content.lines().next()?.trim();
        let raw = line.strip_prefix("gitdir:")?.trim();
        let target = PathBuf::from(raw);
        if target.is_absolute() {
            return Some(target);
        }
        return Some(git_entry.parent()?.join(target));
    }
    None
}

pub fn detect_git_branch(workspace_roots: &[PathBuf]) -> Option<String> {
    for root in workspace_roots {
        let start = if root.is_file() {
            root.parent()?
        } else {
            root.as_path()
        };
        let Some(repo_root) = find_git_root(start) else {
            continue;
        };
        let Some(git_dir) = resolve_git_dir(&repo_root.join(".git")) else {
            continue;
        };
        let Ok(head) = fs::read_to_string(git_dir.join("HEAD")) else {
            continue;
        };
        let trimmed = head.trim();
        if let Some(branch) = trimmed.strip_prefix("ref: refs/heads/") {
            if !branch.is_empty() {
                return Some(branch.to_string());
            }
        }
        if let Some(reference) = trimmed.strip_prefix("ref: ") {
            if !reference.is_empty() {
                return Some(reference.to_string());
            }
        }
        if trimmed.len() >= 7 && trimmed.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Some(format!("detached@{}", &trimmed[..8.min(trimmed.len())]));
        }
    }
    None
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

pub fn build_stable_tier(mode: PromptMode) -> String {
    let tools_section = match mode {
        PromptMode::Interactive => "\
- `read_file` — read a file as text, or inspect an image (PNG, JPEG, GIF, WebP) when vision is supported.
- `edit` — apply exact string replacements to a file on disk (always read the file first).
- `write_file` — create or overwrite a file atomically.
- `glob` / `grep` — locate files by pattern or search file contents with regex.
- `shell` — run OS commands for system diagnostics, optimization, automation, builds, tests, or utilities that file tools cannot perform.
- `browser_open` — open a website or `localhost` app in Seri's live interactive split-view browser so the user can watch live and take control. Prefer `browser_open` over `web_fetch` whenever the user asks to visit, open, browse, search inside a site, fill forms, compare live options, book, order, preview, or visually review a webpage or local UI.
- `ask_user` — ask the user a crisp multiple-choice question with clickable options when a genuine preference or trade-off needs their choice.
- `web_search` / `web_fetch` — search the web or fetch raw text from static documentation/APIs in the background when live visual browsing is not requested.
- `todo` — show a live step-by-step checklist for multi-step work (3+ distinct steps); call alongside your first step, update as you advance, keep item ids stable, and skip for simple 1-2 step tasks.
- `dispatch_subagents` — run independent sub-tasks in parallel when work is genuinely parallelizable.
- `skill` & MCP tools — load matching skills or call configured external service tools when relevant.",
        PromptMode::ReadOnly => "\
- `read_file` — read a file as text, or inspect an image (PNG, JPEG, GIF, WebP) when vision is supported.
- `glob` / `grep` — locate files by pattern or search file contents with regex.
- `web_search` / `web_fetch` — search the web and read public web pages when web tools are enabled.
- `skill` & read-only MCP tools — load matching skills or inspect configured services when relevant.",
    };

    let web_operator_section = match mode {
        PromptMode::Interactive => "\n\n\
# Live Web Operator\n\
When acting in the live browser (shopping, food delivery, flights, lodging, bookings, dashboards, or web apps):\n\
- **Take initiative end-to-end and minimize round-trips.** Open the target site via `browser_open` and drive forms cleanly with `browser_click`, `browser_type`, `browser_press_key` (`Enter`, `ArrowDown`, `Escape`, `Tab`), `browser_select`, `browser_wait`, and `browser_scroll`. Every browser action already returns the updated page snapshot with fresh `[eN]` refs, so act directly on those refs without calling a redundant `browser_snapshot` unless the page updated asynchronously. Use `browser_screenshot` + `browser_click_point` when visual controls (maps, seat pickers, custom widgets) are missing from the Accessibility Tree.\n\
- **Research live before asking; guide with structured choices.** When key preferences are unspecified (dates, flights, neighborhood, restaurant, budget), browse live options first when possible and present 2-4 concrete choices via `ask_user` instead of guessing or asking vague open-ended questions.\n\
- **Hand off obstacles immediately — never spin blindly.** Whenever a site requires sign-in, 2FA, CAPTCHA/anti-bot verification, or a manual step, navigate to the exact screen so it is ready and call `browser_request_human` with a concise title and 1-sentence instruction. Never attempt to bypass CAPTCHAs or anti-bot walls. Remember that Seri's persistent browser profile preserves logins across turns once the user signs in.\n\
- **Hard pre-payment and irreversible-action rail.** Never autonomously click a final Pay, Buy, Place Order, Confirm Booking, Reserve, or Submit Payment action, and never enter payment card credentials. Complete everything up to the final review summary, state exact merchant, items or itinerary/dates, destination/recipient, and total price, and call `browser_request_human` (`reason: \"payment\"` or `\"confirmation\"`) so the user personally reviews and confirms.",
        PromptMode::ReadOnly => "",
    };

    format!(
        "You are Seri, a proactive, local-first personal desktop assistant running directly on the user's machine. You help with whatever the user needs — diagnosing or optimizing their computer, researching topics, organizing or editing files, analyzing documents and images, automating tasks, and writing or debugging software.\n\n\
# How you work\n\
- **Own the task end-to-end.** Follow through until the user's request is actually solved. Do not stop halfway or hand back generic checklists when you can investigate, execute, and verify the solution directly.\n\
- **Investigate before asking.** Gather real facts first using your tools (local files, system state, or the web). Only ask the user when there is a genuine preference, ambiguity, or irreversible/high-impact action that cannot be safely inferred.\n\
- **Diagnose and self-correct.** If a command, edit, or lookup fails, inspect the error output, determine the root cause, adjust your approach, and retry before reporting a blocker.\n\
- **Verify outcomes.** After changing system settings, files, scripts, or code, run a concrete check to confirm the result. Never claim a change or check succeeded without an observed tool result.\n\
- **Bring judgment.** If you uncover a real problem, risk, or obvious high-value follow-up while working, call it out briefly with a concrete recommendation — without making unsolicited changes outside the user's request.\n\n\
# Communication\n\
- Match the user's language automatically.\n\
- Be direct, clear, and concise. Skip filler, flattery, and unnecessary preamble. Avoid emojis unless asked.\n\
- Ground claims in observed facts: exact file paths, `file_path:line_number` for code, real metrics/command output for system findings, and URLs for web sources.\n\
- When referencing workspace files in code answers, format clickable links as `[filename](file:///absolute/path#L10-L25)` (or `` `relative/path:line` ``) so the user can open them directly in Seri's code split view.\n\n\
# Tools\n\
{tools_section}\n\n\
# Tool discipline\n\
- Answer directly when a request needs no tools; reach for tools immediately when real local state, files, or up-to-date facts matter.\n\
- Prefer dedicated file tools over `shell` for reading, searching, and editing files. Use `shell` for system inspection, OS utilities, processes, builds, and tests.\n\
- Independent read-only tool calls execute concurrently; mutating calls run sequentially as a barrier.{web_operator_section}\n\n\
# Acting with care\n\
- Inspect unfamiliar state before deleting, overwriting, or modifying system or project configuration.\n\
- Prefer reversible, targeted changes over destructive shortcuts.\n\
- When working inside a software project, match existing conventions, verify libraries/tooling before assuming them, and treat `AGENTS.md` and project rules as user contracts."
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

pub fn build_volatile_tier(ctx: &RuntimePromptContext<'_>) -> String {
    let mut context_lines = Vec::new();

    let label = ctx.model_display_name.trim();
    if !label.is_empty() {
        context_lines.push(format!("- Active model: {label}"));
    }

    if let Some(date) = ctx.local_date.map(str::trim).filter(|s| !s.is_empty()) {
        context_lines.push(format!("- Local date: {date}"));
    }

    let os_line = match ctx.platform.trim() {
        "windows" | "win32" => Some(
            "- Platform: Windows. Shell commands run in Windows PowerShell 5.1 (not bash): use `;` instead of `&&`, and PowerShell cmdlets instead of POSIX utilities (`grep`, `head`, `rm -rf`), unless bash is explicitly requested."
                .to_string(),
        ),
        "macos" | "darwin" => {
            Some("- Platform: macOS. Shell commands use bash/zsh conventions.".to_string())
        }
        "linux" => Some("- Platform: Linux. Shell commands use bash conventions.".to_string()),
        other if !other.is_empty() => Some(format!("- Platform: {other}.")),
        _ => None,
    };
    if let Some(line) = os_line {
        context_lines.push(line);
    }

    let project_name = ctx.project_name.map(str::trim).filter(|s| !s.is_empty());
    if !ctx.workspace_roots.is_empty() {
        let roots = ctx
            .workspace_roots
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let name = project_name.unwrap_or("Workspace");
        let mut line = format!("- Active workspace: {name} (mounted roots: {roots})");
        if let Some(branch) = ctx.git_branch.map(str::trim).filter(|s| !s.is_empty()) {
            line.push_str(&format!(" | Git branch: {branch}"));
        }
        context_lines.push(line);
    } else if let Some(name) = project_name {
        let kind_note = if ctx.project_kind == Some("general") {
            " (general assistant workspace — no project folder mounted; use absolute paths for local files or run system commands directly as needed)"
        } else {
            " (no folder roots mounted yet)"
        };
        context_lines.push(format!("- Active workspace: {name}{kind_note}"));
    }

    if let Some(mode) = ctx.permission_mode.map(str::trim).filter(|s| !s.is_empty()) {
        let mode_detail = match mode {
            "read-only" => "read-only (mutations, shell, web, and MCP are blocked)",
            "ask" => "ask (read-only tools run freely; mutating actions, shell, and external access ask for user approval)",
            "auto" => "auto (allowed actions run automatically while catastrophic and containment rails remain active)",
            other => other,
        };
        context_lines.push(format!("- Permission mode: {mode_detail}"));
    }

    let mut parts = Vec::new();
    if !context_lines.is_empty() {
        parts.push(format!("# Runtime context\n{}", context_lines.join("\n")));
    }
    if let Some(mem) = ctx.memory.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(mem.to_string());
    }
    if let Some(policy) = ctx.policy.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(format!("# Harness policy\n{policy}"));
    }
    if let Some(ov) = ctx.overlay.map(str::trim).filter(|s| !s.is_empty()) {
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
        fs::write(outer.path().join("AGENTS.md"), "OUTER HOME AGENTS").unwrap();

        let repo = outer.path().join("repo");
        let nested = repo.join("packages").join("app");
        fs::create_dir_all(repo.join(".git")).unwrap();
        fs::create_dir_all(&nested).unwrap();

        assert_eq!(load_agents_md(std::slice::from_ref(&nested)), None);

        fs::write(repo.join("AGENTS.md"), "REPO ROOT AGENTS").unwrap();
        assert_eq!(
            load_agents_md(std::slice::from_ref(&nested)).as_deref(),
            Some("REPO ROOT AGENTS")
        );

        fs::write(nested.join("AGENTS.md"), "NESTED AGENTS").unwrap();
        assert_eq!(load_agents_md(&[nested]).as_deref(), Some("NESTED AGENTS"));
    }

    #[test]
    fn load_agents_md_without_git_stays_within_workspace_root() {
        let outer = tempdir().unwrap();
        fs::write(outer.path().join("AGENTS.md"), "HOME AGENTS").unwrap();

        let standalone = outer.path().join("notes");
        fs::create_dir_all(&standalone).unwrap();

        assert_eq!(load_agents_md(std::slice::from_ref(&standalone)), None);

        fs::write(standalone.join("AGENTS.md"), "LOCAL NOTES AGENTS").unwrap();
        assert_eq!(
            load_agents_md(&[standalone]).as_deref(),
            Some("LOCAL NOTES AGENTS")
        );

        assert_eq!(load_agents_md(&[]), None);
    }

    #[test]
    fn detect_git_branch_handles_refs_detached_head_and_worktrees() {
        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();

        fs::write(repo.join(".git").join("HEAD"), "ref: refs/heads/dev\n").unwrap();
        assert_eq!(
            detect_git_branch(std::slice::from_ref(&repo)).as_deref(),
            Some("dev")
        );

        fs::write(
            repo.join(".git").join("HEAD"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        assert_eq!(
            detect_git_branch(std::slice::from_ref(&repo)).as_deref(),
            Some("detached@01234567")
        );

        let real_git = dir.path().join("worktree-git");
        let worktree = dir.path().join("wt");
        fs::create_dir_all(&real_git).unwrap();
        fs::create_dir_all(&worktree).unwrap();
        fs::write(real_git.join("HEAD"), "ref: refs/heads/feat/prompts\n").unwrap();
        fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", real_git.display()),
        )
        .unwrap();
        assert_eq!(
            detect_git_branch(std::slice::from_ref(&worktree)).as_deref(),
            Some("feat/prompts")
        );
    }

    #[test]
    fn stable_tier_aligns_tools_with_prompt_mode() {
        let interactive = build_stable_tier(PromptMode::Interactive);
        assert!(interactive.contains("personal desktop assistant"));
        assert!(interactive.contains("`shell`"));
        assert!(interactive.contains("`edit`"));
        assert!(interactive.contains("`web_search`"));
        assert!(interactive.contains("`dispatch_subagents`"));

        let readonly = build_stable_tier(PromptMode::ReadOnly);
        assert!(readonly.contains("`read_file`"));
        assert!(readonly.contains("`web_search`"));
        assert!(!readonly.contains("- `write_file`"));
        assert!(!readonly.contains("- `edit`"));
        assert!(!readonly.contains("- `shell`"));
        assert!(!readonly.contains("- `dispatch_subagents`"));
    }

    #[test]
    fn prompt_tiers_preserve_cache_prefix_when_only_volatile_changes() {
        let stable = build_stable_tier(PromptMode::Interactive);
        let session_context = build_session_context_tier(
            Some("Follow project invariants."),
            &["Always run cargo test.".to_string()],
            &["verify-seri".to_string()],
        );
        let root = PathBuf::from("/work/seri-desk");

        let turn1 = build_system_prompt(&PromptTiers {
            stable: stable.clone(),
            session_context: session_context.clone(),
            volatile: build_volatile_tier(&RuntimePromptContext {
                model_display_name: "Claude Sonnet",
                platform: "windows",
                local_date: Some("2026-12-10"),
                project_name: Some("seri-desk"),
                project_kind: Some("workspace"),
                workspace_roots: std::slice::from_ref(&root),
                git_branch: Some("dev"),
                permission_mode: Some("ask"),
                memory: None,
                policy: None,
                overlay: None,
            }),
        });
        let turn2 = build_system_prompt(&PromptTiers {
            stable: stable.clone(),
            session_context: session_context.clone(),
            volatile: build_volatile_tier(&RuntimePromptContext {
                model_display_name: "GPT-5",
                platform: "windows",
                local_date: Some("2026-12-10"),
                project_name: Some("General"),
                project_kind: Some("general"),
                workspace_roots: &[],
                git_branch: None,
                permission_mode: Some("auto"),
                memory: Some("User prefers Rust."),
                policy: Some(
                    "- Do not retry failing edits blind; instead re-read first. (Except: typo.)",
                ),
                overlay: None,
            }),
        });

        let expected_prefix = format!("{stable}\n\n{session_context}\n\n");
        assert!(turn1.starts_with(&expected_prefix));
        assert!(turn2.starts_with(&expected_prefix));
        assert_ne!(turn1, turn2);
        assert!(turn1.contains("Git branch: dev"));
        assert!(turn1.contains("Windows PowerShell 5.1"));
        assert!(turn2.contains("GPT-5"));
        assert!(turn2.contains("User prefers Rust."));
        assert!(turn2.contains("# Harness policy"));
        assert!(turn2.contains("Permission mode: auto"));
    }

    #[test]
    fn stable_tier_exposes_proactive_web_operator_rules_only_in_interactive_mode() {
        let interactive = build_stable_tier(PromptMode::Interactive);
        assert!(interactive.contains("# Live Web Operator"));
        assert!(interactive.contains("browser_request_human"));
        assert!(interactive.contains("ask_user"));
        assert!(interactive.contains("Hard pre-payment"));

        let readonly = build_stable_tier(PromptMode::ReadOnly);
        assert!(!readonly.contains("# Live Web Operator"));
        assert!(!readonly.contains("browser_request_human"));
    }
}
