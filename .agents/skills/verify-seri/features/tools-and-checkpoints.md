# Tools and Checkpoints

Tools and Checkpoints expose workspace tool execution with structured activity cards, unified file diffs, configurable per-project permission policies, and Write-Ledger-guarded checkpoint preview and undo/restore.

## Sub-features

- `permissions-policy` configures global and per-project permission modes (`read-only`, `ask`, `auto`), category rules, shell prefix allowlists, and non-bypassable deny rules in Settings → Permissions.
- `composer-perm-mode` switches the active project's permission mode directly from the composer bar (`composer-perm-mode`).
- `tool-activity-diffs` renders collapsible tool call cards (`tool-activity-card`), denial badges (`tool-denied-badge`), and unified diffs (`diff-viewer`, `diff-hunk`).
- `checkpoints-restore` opens the checkpoint drawer (`header-checkpoints-btn`), previews affected paths (`preview-restore-btn`, `checkpoint-restore-preview`), and executes restore or quick undo (`confirm-restore-btn`, `undo-last-btn`).

## How to get to it (user POV)

- Open Settings → Permissions (`settings-nav-permissions`) to edit Global or Project policies and shell prefix rules.
- Click the permission mode control in the composer bar (`composer-perm-mode`).
- Click the Checkpoints button in the chat header (`header-checkpoints-btn`) to inspect, preview, or undo workspace mutations.

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.
- A workspace project with at least one folder root is active for file-mutation checks.

- **Open Permissions settings.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid settings-btn`, then `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid settings-nav-permissions`, and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid permissions-settings`.
- **Switch permission mode.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid perm-mode-read-only` and verify `permissions-status` confirms the policy save.
- **Open Checkpoints drawer.** Close Settings, then run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid header-checkpoints-btn` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid checkpoint-panel`.
- **Capture proof.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/tools-checkpoints.json` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/tools-checkpoints.png`.

## Gotchas

- Generic shell commands cannot receive unrestricted permanent `"always"` approval; only narrow shell prefixes (for example `cargo test`) are accepted in `shell-prefix-input`.
- Checkpoint undo/restore preserves externally modified or user-created files via the Write Ledger; `restore-entry-preserve` entries must never be deleted.
