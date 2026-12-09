# Plan and Review

Plan and Review covers read-only Plan Mode with interactive Plan Artifact review cards, the Pending Review inbox for proposed memory and skill diffs, active memory editors, and Plugins & MCP management.

## Sub-features

- `plan-mode-toggle` toggles read-only Plan Mode via `plan-mode-toggle` or `Ctrl+Shift+P`.
- `plan-artifact-card` renders submitted plans (`plan-artifact-card`) with `Approve & Execute` (`plan-approve-btn`), `Request Changes` (`plan-changes-btn`, `plan-feedback-input`), and `Decline` (`plan-decline-btn`).
- `review-inbox` displays pending memory and skill proposals (`review-inbox-settings`) with unified diffs, stale-on-disk badges (`review-stale-<id>`), inline editing, and Approve/Reject actions.
- `active-memory-skills` edits `USER.md`, global `MEMORY.md`, and project `MEMORY.md` (`memory-editor-<scope>`, `memory-save-<scope>`), toggles Archivist settings (`archivist-enabled-toggle`), and lists active skills.
- `plugins-mcp` installs local plugin folders (`plugin-install-path`, `plugin-install-submit`), toggles Global/Project enablement, approves stdio MCP servers (`mcp-approve-<name>`), and refreshes tool fingerprints.

## How to get to it (user POV)

- Toggle Plan Mode from the composer bar (`plan-mode-toggle`) or press `Ctrl+Shift+P`.
- Open Settings → Pending Review (`settings-nav-review`) or click the Settings badge (`settings-pending-badge`) when proposals are waiting.
- Open Settings → Plugins & Hooks (`settings-nav-plugins`) to manage installed plugins and MCP servers.

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.

- **Toggle Plan Mode.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid plan-mode-toggle` and verify `aria-pressed="true"` in the snapshot.
- **Open Pending Review and Active Memory tab.** Open Settings, click `settings-nav-review`, wait for `review-inbox-settings`, then click `review-tab-active` and verify `memory-editor-user` and `archivist-enabled-toggle` render.
- **Inspect Plugins & MCP section.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid settings-nav-plugins` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid plugins-settings`.
- **Capture proof.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/plan-review.json` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/plan-review.png`.

## Gotchas

- Clicking `Settings` (`settings-btn`) opens `Pending Review` automatically whenever `pendingReviewCount > 0`; navigate explicitly to `settings-nav-projects` if testing project management while proposals are queued.
- Plugins that include hooks or stdio MCP servers start disabled until reviewed and enabled.
