# Projects

Projects organize work into the default `General` workspace and user-created local workspace projects backed by one or more folder roots in SQLite.

## Sub-features

- `projects-default` seeds and selects `General` on first launch from an empty data directory.
- `projects-create` opens the New Project modal, attaches a folder root, creates a workspace project, and switches to it.
- `projects-switch` switches back and forth between `General` and workspace projects via the sidebar switcher.
- `projects-persist` preserves created projects and mounted roots across a full app restart.

## How to get to it (user POV)

- Click the project switcher in the top of the left sidebar (`General` by default).
- Click the `+` (New project) button beside the project switcher, or choose `New project` inside the switcher menu.
- Open Settings (`Settings` button or `Ctrl+,`) and select the `Projects` section.

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.
- No project named `Core Engine` exists yet.

- **Verify default General project.** Check the active workspace heading. Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs text --run <id> --testid workspace-project-name`. Output reports `"text": "General"`.
- **Open New Project modal.** Click `+` in the sidebar. Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid new-project-btn` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid new-project-modal`. The modal dialog opens with focusable inputs.
- **Enter project name and manual root path.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs fill --run <id> --testid project-name-input --value "Core Engine"`, `node .agents/skills/verify-seri/scripts/drive-seri.mjs fill --run <id> --aria "Manual folder path" --value "C:/projects/core-engine"`, and `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --text "Add"`. The path chip `C:/projects/core-engine` appears inside the modal.
- **Submit project.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid create-project-submit` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid new-project-modal --absent`. The modal closes and `[data-testid="workspace-project-name"]` updates to `Core Engine`.
- **Confirm persistence across restart.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs restart-app --run <id>`, open the switcher with `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid project-selector`, and select `Core Engine` with `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --text "Core Engine"`. `Core Engine` and `C:/projects/core-engine` load back from `seri.db`.
- **Capture proof.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/projects.json` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/projects.png`.

## Gotchas

- The native OS folder dialog (`Add Folder` button) opens a Win32/macOS/Linux system dialog outside the WebView2 DOM; automated CDP runs test path attachment via the `Manual folder path` input and must report native OS dialog clicking as unverified by CDP.
- On fresh boot after `restart-app`, `General` is selected by default until you switch to a workspace project.
