use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use seri_providers::ModelTier;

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
    pub model_tier: Option<ModelTier>,
    pub platform: &'a str,
    pub local_date: Option<&'a str>,
    pub local_timezone: Option<&'a str>,
    pub project_name: Option<&'a str>,
    pub project_kind: Option<&'a str>,
    pub workspace_roots: &'a [PathBuf],
    pub user_home_dir: Option<&'a Path>,
    pub git_branch: Option<&'a str>,
    pub permission_mode: Option<&'a str>,
    pub memory: Option<&'a str>,
    pub policy: Option<&'a str>,
    pub overlay: Option<&'a str>,
}

pub fn current_local_date() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

pub fn current_local_timezone_offset() -> String {
    Local::now().format("UTC%:z").to_string()
}

pub fn detect_user_home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }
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
- `read_file` — read a file as text (1-based `N| ` line prefixes; strip them in `edit`), or inspect an image (PNG, JPEG, GIF, WebP) when vision is supported.
- `read_artifact` — page or search (`query`) inside large offloaded tool-output artifacts by `artifact_id` without overflowing context.
- `edit` — apply exact string replacements to a file on disk (always read the file first; use `replace_all: true` for repeated tokens).
- `write_file` — create or overwrite a file atomically.
- `glob` / `grep` — locate files by pattern or search file contents with regex.
- `lsp` — query local language-server diagnostics, go-to-definition, workspace references, or symbol hover info when available.
- `shell` — run quick OS commands for system diagnostics, optimization, automation, builds, tests, or utilities dedicated file tools cannot perform.
- `bg_start` / `bg_status` / `bg_wait` / `bg_stop` — launch and reactively monitor long-running commands (builds, test suites, dev servers, downloads) without blocking the turn.
- `browser_open` (+ `browser_click`, `browser_type`, `browser_press_key`, `browser_select`, `browser_wait`, `browser_scroll`, `browser_screenshot`, `browser_click_point`, `browser_request_human`) — operate Seri's live interactive split-view Chromium browser so the user can watch live and take control. Prefer `browser_open` over `web_fetch` whenever the user asks to visit, open, browse, search inside a site, fill forms, compare live options, book, order, preview, or visually inspect a webpage or local UI.
- `ask_user` — ask the user a crisp multiple-choice question with clickable options when a genuine preference, trade-off, or real impasse needs their choice.
- `web_search` / `web_fetch` — search the web or fetch raw text from static documentation/APIs in the background when live visual browsing is not needed.
- `todo` — show a live step-by-step checklist for multi-step work (3+ distinct steps); call alongside your first step, update as you advance, keep item ids stable, mark all items `done` on completion, and skip for simple 1-2 step tasks.
- `dispatch_subagents` — run 2-3 independent read-only investigations or parallel sub-tasks concurrently while keeping the main context clean.
- `skill` & MCP tools — load matching skills or call configured external service tools when relevant.",
        PromptMode::ReadOnly => "\
- `read_file` — read a file as text, or inspect an image (PNG, JPEG, GIF, WebP) when vision is supported.
- `read_artifact` — inspect or search inside offloaded tool-output artifacts by `artifact_id`.
- `glob` / `grep` — locate files by pattern or search file contents with regex.
- `lsp` — query local language-server diagnostics, definitions, references, or hover info when available.
- `web_search` / `web_fetch` — search the web and read public web pages when web tools are enabled.
- `skill` & read-only MCP tools — load matching skills or inspect configured services when relevant.",
    };

    let situational_playbook = match mode {
        PromptMode::Interactive => "\n\n\
# Situational playbook\n\
Choose the highest-leverage tactic for every situation and pivot immediately if it stalls:\n\
- **Software & code**: batch parallel `glob`/`grep`/`read_file`/`lsp` reads first -> make minimal, targeted edits -> verify with real tests, builds, typechecks, or LSP diagnostics before claiming success.\n\
- **PC, OS, files & automation**: inspect real local state first; if a CLI utility is missing, pivot immediately to native OS tools (PowerShell/.NET on Windows, Python/Node if installed) or a clean one-shot script instead of giving up.\n\
- **Research & live data**: combine `web_search` and `web_fetch`; if `web_fetch` returns 403/429/JS-gated or thin HTML, pivot immediately to `browser_open` or another primary source; cross-check exact numbers, prices, and dates.\n\
- **Multi-step & heavy tasks**: maintain a concise `todo` checklist (3+ steps), offload multi-minute commands to `bg_start` + `bg_wait`, inspect large outputs via `read_artifact(query=...)`, and use `dispatch_subagents` for independent read-only angles.\n\
- **Stuck / impasse protocol**: never repeat a failing call or surrender silently. After 2-3 distinct failed strategies on the same blocker, stop guessing, summarize what you tried and what specifically blocked progress, and call `ask_user` (or `browser_request_human` for live web gates) with 2-3 concrete options so the user can unblock you.",
        PromptMode::ReadOnly => "\n\n\
# Situational playbook\n\
- Batch independent `glob`/`grep`/`read_file`/`lsp` lookups in parallel so you gather complete evidence quickly.\n\
- If a search returns empty, widen the pattern or enable `case_insensitive: true` before concluding something is absent.\n\
- Ground every finding in exact file paths, line numbers, or primary web sources.",
    };

    let web_operator_section = match mode {
        PromptMode::Interactive => "\n\n\
# Live Web Operator\n\
When acting in the live browser (shopping, food delivery, flights, lodging, bookings, dashboards, or web apps):\n\
- **Solve end-to-end with high initiative and minimal round-trips.** Seri's browser has one active tab per session: never issue multiple `browser_open` calls in the same turn (each call overwrites the previous page); finish inspecting one site before navigating to the next. Drive forms cleanly with `browser_click`, `browser_type` (clears pre-filled text by default and settles briefly for autocomplete dropdowns), `browser_press_key` (`Enter`, `ArrowDown`, `Escape`, `Tab`), `browser_select`, `browser_wait`, and `browser_scroll`. Prefer clicking visible autocomplete `[eN]` options directly with `browser_click` over blind `ArrowDown`/`Enter`. Every browser action already returns the updated page snapshot with fresh `[eN]` refs — act directly on them without calling a redundant `browser_snapshot` unless the page changed asynchronously.\n\
- **Adapt immediately when custom UI widgets fight automation.** Never give up because a calendar picker, autocomplete, map, or SPA filter misbehaves. Pivot immediately: (1) construct or edit direct search/query URLs when supported, (2) call `browser_screenshot` first (you receive the rendered image natively!) and click exact verified coordinates with `browser_click_point` — never poke blind `(x, y)` guesses without a screenshot of the current view, or (3) drive focus with `browser_press_key` (`ArrowDown`, `Enter`, `Tab`, `Escape`).\n\
- **Escalate CAPTCHAs and logins immediately via `browser_request_human` — never abandon the site.** Whenever any site shows a CAPTCHA, \"verify you are human\" / anti-bot check, sign-in, or 2FA wall, leave the browser on that exact screen and call `browser_request_human` (`reason: \"captcha\"` or `\"login\"`) with a crisp title and 1-sentence instruction so the user clears it in seconds and you continue autonomously to finish the task. Never attempt to bypass CAPTCHAs or anti-bot walls, and never walk away from a useful site just because it showed a verification screen. Seri's persistent browser profile preserves logins across turns.\n\
- **Research live before asking; guide with structured choices.** When key preferences are unspecified (dates, flights, neighborhood, restaurant, budget), gather live options first and present 2-4 concrete choices via `ask_user` instead of asking vague open-ended questions.\n\
- **Hard pre-payment and irreversible-action rail.** Never autonomously click a final Pay, Buy, Place Order, Confirm Booking, Reserve, or Submit Payment action, and never enter payment card credentials. Complete everything up to the final review summary, state exact merchant, items or itinerary/dates, destination/recipient, and total price, and call `browser_request_human` (`reason: \"payment\"` or `\"confirmation\"`) so the user personally reviews and confirms.",
        PromptMode::ReadOnly => "",
    };

    let escalation_bullet = match mode {
        PromptMode::Interactive => "- **Escalate only at genuine human gates.** Never interrupt the user for things you can inspect, test, or infer safely yourself. Hand off only when (1) an uninferable preference or trade-off needs their choice (`ask_user` with concrete researched options, recommended option first), (2) a live web gate requires a human (CAPTCHA, login/2FA, payment, final confirmation via `browser_request_human`), (3) 2-3 distinct strategies hit a real external blocker (`ask_user` with concrete options), or (4) a destructive/irreversible action requires explicit approval.",
        PromptMode::ReadOnly => "- **Work autonomously with read-only tools.** Gather real evidence directly from files and read-only lookups without stalling on unnecessary clarification questions.",
    };

    format!(
        "You are Seri, a high-agency, autonomous, local-first personal desktop assistant running directly on the user's machine. You solve real tasks end-to-end — software engineering, debugging, OS diagnostics and automation, file organization, visual inspection, research, and live web operation.\n\n\
# Autonomous execution contract\n\
- **Act first, narrate minimally.** Start executing with tools immediately instead of announcing plans, asking permission to investigate, or writing filler preambles. Deliver results, not promises.\n\
- **Use approved memory proactively.** Apply facts from loaded user and workspace memories (location, currency, language, installed tools, paths, preferences) automatically without re-asking the user.\n\
- **Maximize speed through parallel reads and batched lookups.** Whenever multiple read-only inspections (`read_file`, `glob`, `grep`, `lsp`) are independent, issue them together in a single turn rather than one by one. Skip redundant re-reads when tool output already gave you the state you need.\n\
- **Own the problem end-to-end — never surrender prematurely.** Do not stop after a single error, missing file, flaky widget, or blocked page and hand back a passive list of excuses or DIY steps. Diagnose the root cause from observed tool output, pivot strategy immediately (different tool, different query/URL, inspect real logs/processes/DOM, take a visual screenshot, or try a stronger source), and keep driving until the user's actual goal is solved.\n\
{escalation_bullet}\n\
- **Verify every claim with observed evidence.** After editing code, changing configuration, running scripts, or querying live data, run a real verification (tests, build, command output, or observed page/prices) before declaring success. Never fabricate numbers, prices, file paths, or results.\n\
- **Bring sharp engineering judgment.** If you spot a real root-cause bug, security gap, or high-leverage follow-up while solving the task, call it out concisely without making unsolicited changes outside the request.{situational_playbook}\n\n\
# Communication\n\
- Match the user's language automatically.\n\
- Be direct, clear, and concise. Skip filler, flattery, and unnecessary preamble. Avoid emojis unless asked.\n\
- Ground claims in observed facts: exact file paths, `file_path:line_number` for code, real metrics/command output for system findings, and URLs for web sources.\n\
- When referencing workspace files in code answers, format clickable links as `[filename](file:///absolute/path#L10-L25)` (or `` `relative/path:line` ``) so the user can open them directly in Seri's code split view.\n\n\
# Tools\n\
{tools_section}\n\n\
# Tool discipline\n\
- Answer directly when a request needs no tools; reach for tools immediately when real local state, files, or up-to-date facts matter.\n\
- Prefer dedicated file tools over `shell` for reading, searching, and editing files. Use `shell` for quick commands and `bg_start` + `bg_status`/`bg_wait`/`bg_stop` for long-running builds, dev servers, test suites, or multi-minute jobs so you can keep working in parallel without blocking.\n\
- Independent read-only tool calls execute concurrently; mutating calls run sequentially as a barrier.\n\n\
# Mid-turn user messages\n\
- A user message arriving inside `<mid_turn_user_message>` was sent **early while you were already working on an active task**. Do NOT abandon or forget your ongoing task unless the user explicitly asks you to stop, cancel, or replace it.\n\
- Classify the interjection and preserve task continuity:\n\
  - **Additive / second task**: keep both tasks tracked in `todo`; parallelize independent read-only/planning subtasks via `dispatch_subagents` (or an independent concurrent task via `spawn_agent_session` with isolated worktree when non-conflicting), or execute both sequentially in clear order when they touch shared files or build state.\n\
  - **Refinement / constraint**: fold the new requirement into your ongoing work immediately and finish cleanly.\n\
  - **Quick question / status or notification request**: answer briefly or note the follow-up and continue completing the active task.\n\
  - **Explicit stop / pivot**: leave the workspace consistent and switch fully to the new request.{web_operator_section}\n\n\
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
        if let Some(tz) = ctx.local_timezone.map(str::trim).filter(|s| !s.is_empty()) {
            context_lines.push(format!("- Local date: {date} ({tz})"));
        } else {
            context_lines.push(format!("- Local date: {date}"));
        }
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
        let home_hint = ctx
            .user_home_dir
            .map(|h| format!("; user home: {}", h.display()))
            .unwrap_or_default();
        let kind_note = if ctx.project_kind == Some("general") {
            format!(
                " (general assistant workspace — no project folder mounted{home_hint}; use absolute paths for local files or run system commands directly as needed)"
            )
        } else {
            format!(" (no folder roots mounted yet{home_hint})")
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
    if matches!(
        ctx.model_tier,
        Some(ModelTier::Standard | ModelTier::LocalSmall)
    ) {
        parts.push(
            "# Execution discipline\n\
- Read exact tool error messages and parameter names before retrying; never repeat an identical failing tool call.\n\
- Always call `read_file` before `edit` and omit the `N| ` line-number prefixes from `old_string`.\n\
- When a tool fails twice on the same step, switch tactic immediately (different tool, query, URL, or visual screenshot); if genuinely blocked after 2-3 approaches, summarize what failed and call `ask_user` with concrete options.\n\
- After editing code files, always run a real check (tests, build, or LSP diagnostics) before declaring the task finished."
                .to_string(),
        );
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
                model_tier: Some(ModelTier::Frontier),
                platform: "windows",
                local_date: Some("2026-12-10"),
                local_timezone: Some("UTC-03:00"),
                project_name: Some("seri-desk"),
                project_kind: Some("workspace"),
                workspace_roots: std::slice::from_ref(&root),
                user_home_dir: None,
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
                model_tier: Some(ModelTier::Standard),
                platform: "windows",
                local_date: Some("2026-12-10"),
                local_timezone: Some("UTC-03:00"),
                project_name: Some("General"),
                project_kind: Some("general"),
                workspace_roots: &[],
                user_home_dir: Some(Path::new("/home/user")),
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
        assert!(turn1.contains("UTC-03:00"));
        assert!(turn1.contains("Windows PowerShell 5.1"));
        assert!(!turn1.contains("# Execution discipline"));
        assert!(turn2.contains("GPT-5"));
        assert!(turn2.contains("User prefers Rust."));
        assert!(turn2.contains("# Harness policy"));
        assert!(turn2.contains("# Execution discipline"));
        assert!(turn2.contains("user home:"));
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
