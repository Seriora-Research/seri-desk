# Seri Desktop verification map

This directory is the maintained source for verifying the user-facing behavior of Seri Desktop. Read this index before driving the app, then follow the matching feature file.

## Baseline preconditions

- Build the debug binary (`cargo build --bin seri-desk` in `src-tauri/`).
- Launch an isolated instance with `node .agents/skills/verify-seri/scripts/drive-seri.mjs start --run <run-id>`.
- Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs doctor --run <run-id>` and confirm `"ok": true`, `hasTauriInternals: true`, `previewBadgePresent: false`, and `dbExists: true`.
- Never drive an app instance or dev server that was not started by this verification run.

## Driving conventions

- Prefer `data-testid` and `aria-label` handles over CSS classes or DOM index.
- Treat every command as literal and keep quoted names unchanged.
- Confirm persistence across restarts with `restart-app --run <run-id>` against the same disposable `SERI_DATA_DIR`.
- Always run `stop --run <run-id>` after verification (including on failure) and confirm proof files remain in `.seri-verify-tmp/evidence/<run-id>/`.

## Proof and skip reporting

- Capture both the action and the resulting state.
- UI proof includes a structured snapshot (`snapshot`) and a desktop screenshot (`screenshot`) with the `Seri` shell visible.
- Persistence proof includes a reload check after `restart-app`.
- Report any unreachable native OS dialog step (such as the OS folder picker modal) honestly with the unmet precondition; never claim it passed via manual input.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behavior, followed by four H2 sections in order:

1. `Sub-features` lists short IDs with one line per behavior.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with drive-seri` starts with `Preconditions:` and pairs each action with an exact command and observable result.
4. `Gotchas` lists traps that can invalidate a run.

## Features

- [Projects](./projects.md) covers creating a local workspace project with folder roots, switching between `General` and workspace projects, and proving SQLite persistence across restarts.
- [Sessions](./sessions.md) covers creating, switching, searching, and deleting sessions inside a project.
- [Settings](./settings.md) covers opening Settings, renaming, archiving, and deleting projects, verifying `General` protection, and navigating all nine v1.0 settings sections.
- [Chat](./chat.md) covers model & effort selection, streaming turns, attachments, compaction, forking, and Markdown export.
- [Tools and Checkpoints](./tools-and-checkpoints.md) covers permission modes, inline permission gates, tool activity cards, file diffs, and Write-Ledger-guarded checkpoint undo/restore.
- [Plan and Review](./plan-and-review.md) covers Plan Mode, Plan Artifact cards, Pending Review for memory/skill proposals, active memory editing, and Plugins & MCP management.
- [Automations and Diagnostics](./automations-and-diagnostics.md) covers Command Palette (`Ctrl+K`), scheduled read-only Automations, SHA-256 Hooks Trust review, System Diagnostics, GC, Secret Scrub, Desktop preferences, and Update checks.
- [Integrations](./integrations.md) covers `Settings -> Integrations` descriptor-driven catalog (Telegram, Slack Hybrid, WhatsApp Agent Platform, Linear, Notion, GitHub, Sentry), setup flows, chat bridge owner pairing, `BridgesHeaderPill`, and `Connector Read`/`Connector Write` permissions.
- [Native Integrated Terminals](./terminal.md) covers explicit-only right-split `@xterm/xterm` terminals, cross-OS shell detection, multi-tab switching, burst flood responsiveness, `Settings -> Tools -> Terminal`, and `native-terminal` Diagnostics.
- [External Runtimes & Custom ACP](./external-runtimes.md) covers `Settings -> Models & Accounts -> Subscriptions` collapsible official CLIs (Gemini CLI, Kiro, Qwen Code, OpenCode, Claude Code CLI legal gate), Custom ACP Agent handshake + SQLite persistence, and live chat turns.
