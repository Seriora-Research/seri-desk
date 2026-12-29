# Sessions

Sessions store conversations scoped to a project and appear in the sidebar list with creation, selection, search, and deletion controls.

## Sub-features

- `sessions-create` creates a new session in the active project and activates it in the workspace canvas.
- `sessions-persist` reloads sessions from SQLite after restarting `seri-desk`.
- `sessions-delete` removes a session from the active project and clears it from the sidebar.
- `sessions-search` queries the backend FTS5 search endpoint from the sidebar search input without errors.

## How to get to it (user POV)

- Click `New chat` in the left sidebar.
- Click `Start a new session` in the empty workspace canvas.
- Click any session row in the sidebar to select it, or click its delete icon to remove it.
- Type into the `Search messages` box in the sidebar.

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.

- **Create a session.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid new-session-btn` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid active-session-title`. `[data-testid="active-session-title"]` displays `New session` and `[data-testid="session-list"]` contains the new row.
- **Verify search input.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs fill --run <id> --testid search-input --value "hello"` and confirm no error alert banner appears, then clear via `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --aria "Clear search"`.
- **Confirm persistence across restart.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs restart-app --run <id>` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs text --run <id> --testid session-list`. `New session` remains persisted in `seri.db`.
- **Delete session.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --aria "Delete New session"`, confirm `[data-testid="delete-conversation-dialog"]` opens with `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid delete-conversation-dialog`, then click `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid confirm-dialog-confirm` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid active-session-title --absent`.
- **Capture proof.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/sessions.json` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/sessions.png`.

## Gotchas

- Search is debounced by 150 ms; wait briefly before asserting search results.
- In Phase 1 no chat messages can be sent from the UI yet, so FTS5 search queries execute against the real backend and return zero message hits until Phase 3 adds the chat composer.
