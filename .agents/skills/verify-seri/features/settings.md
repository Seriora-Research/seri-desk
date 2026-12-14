# Settings

Settings provides a centralized dark modal for managing local projects (rename, roots, archive, delete) and navigating roadmap sections including Pending Review for Memory and Skills.

## Sub-features

- `settings-open` opens the two-column Settings modal from the sidebar footer button or `Ctrl+,`.
- `settings-projects-manage` renames, archives/unarchives, and deletes workspace projects while keeping `General` protected.
- `settings-navigation` switches across all nine v1.0 sections (`Providers`, `Subscriptions`, `Local Models`, `Permissions`, `Projects`, `Automations`, `Pending Review`, `Plugins & Hooks`, `Diagnostics`).
- `settings-close` closes the modal via the close button or `Escape`.

## How to get to it (user POV)

- Click `Settings` at the bottom of the left sidebar.
- Press `Ctrl+,` (`Cmd+,` on macOS).
- Click `Manage in Settings` inside the workspace canvas header.

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.
- A workspace project (for example `Core Engine`) exists alongside `General`.

- **Open Settings modal.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid settings-btn` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid settings-modal`.
- **Open Projects section.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid settings-nav-projects` and verify `[data-testid="project-settings-row-general"]` is rendered with `Default` badge and no delete button for `General`.
- **Archive and unarchive workspace project.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --aria "Archive Core Engine"`, toggle archived visibility with `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid show-archived-toggle`, and verify `Core Engine` reappears with an `Unarchive Core Engine` button.
- **Inspect Pending Review section.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid settings-nav-review` and capture evidence.
- **Capture proof.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/settings.json` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/settings.png`.
- **Close Settings modal.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --aria "Close settings"` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid settings-modal --absent`.

## Gotchas

- Deleting a project requires two clicks: `Delete <name>` followed by `Confirm delete <name>`.
- Archived projects disappear from the Projects list unless `show-archived-toggle` is enabled.
