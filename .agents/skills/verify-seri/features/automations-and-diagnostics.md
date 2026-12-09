# Automations and Diagnostics

Automations and Diagnostics completes the v1.0 desktop experience with the `Ctrl+K` Command Palette, durable read-only scheduled tasks, SHA-256 content-pinned Hooks Trust review, System Diagnostics with storage GC and secret scrubbing, desktop polish toggles, and signed update checks.

## Sub-features

- `command-palette` opens via `Ctrl+K` (`Cmd+K` on macOS) or `command-palette-trigger`, filters Actions, Projects, Models, and debounced FTS5 History hits, and executes selections with keyboard navigation (`ArrowUp`/`ArrowDown`/`Enter`/`Escape`).
- `automations-schedules` creates `cron`, `interval`, and `once` read-only schedules (`automations-settings`), opts in/out of web tools (`schedule-allow-web-toggle`), runs schedules on demand (`schedule-run-<id>`), pauses/resumes (`schedule-toggle-<id>`), deletes (`schedule-delete-<id>`), and inspects run history.
- `hooks-trust-review` lists discovered `.seri/hooks/` and plugin hook directories inside `Plugins & Hooks` (`hooks-trust-section`), opens `HookReviewModal` (`hook-review-modal`) to audit every script and change badge before clicking `Trust these hooks` (`hooks-approve-confirm`), and revokes trust (`hooks-revoke-btn-<index>`).
- `diagnostics-gc-scrub` displays structured health checks (`diagnostic-check-<id>`), storage footprint with `Run GC & Compact DB` (`diagnostics-gc-btn`), residual secret scan with `Scrub & VACUUM` (`diagnostics-scrub-btn`), desktop preferences (`pref-notifications-toggle`, `pref-tray-toggle`), and `Check for Updates` (`check-updates-btn`).

## How to get to it (user POV)

- Press `Ctrl+K` (`Cmd+K` on macOS) or click the `Ctrl+K` pill in the sidebar header (`command-palette-trigger`).
- Open Settings → Automations (`settings-nav-automations`), Settings → Plugins & Hooks (`settings-nav-plugins`), or Settings → Diagnostics (`settings-nav-diagnostics`).

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.

- **Verify Command Palette.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid command-palette-trigger`, then `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid command-palette`, type `"Automations"` into `command-palette-input`, and click `command-palette-item-action-open-automations` to jump straight to `automations-settings`.
- **Create, pause, and run a schedule.** Fill `schedule-name-input`, `schedule-cadence-kind`, `schedule-cadence-value`, and `schedule-prompt-input`, submit `schedule-create-submit`, confirm the new `schedule-card-<id>` persists across `restart-app --run <id>`, and exercise `schedule-toggle-<id>` and `schedule-run-<id>`.
- **Audit Hooks Trust.** Click `settings-nav-plugins`, verify `hooks-trust-section` renders, click `hooks-review-btn-0` (when hooks are present in the project), inspect files in `hook-review-modal`, click `hooks-approve-confirm`, and confirm `Trusted` status and `hooks-revoke-btn-0`.
- **Run Diagnostics, GC, Secret Scrub, and Preferences.** Click `settings-nav-diagnostics`, wait for `diagnostics-settings`, verify `diagnostic-check-sqlite-integrity` is visible, click `diagnostics-gc-btn`, click `diagnostics-scrub-btn`, toggle `pref-notifications-toggle` and `pref-tray-toggle`, and click `check-updates-btn`.
- **Capture proof.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/phase6.json` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/phase6.png`.

## Gotchas

- Scheduled tasks always enforce read-only sandboxing; never expect file writes or shell execution from an unattended schedule run.
- Modifying even 1 byte in a trusted `.seri/hooks/` script invalidates trust immediately (`Modified` status) and blocks `PreToolUse` until re-approved in `hook-review-modal`.
- In dev or unsigned local builds, `check-updates-btn` cleanly reports `Not configured` (`unconfigured`) when no signed updater endpoint/pubkey is baked into `tauri.conf.json`.
