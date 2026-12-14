# Chat

Chat provides the main workspace conversation loop with real-time token streaming, grouped model and reasoning-effort switching, image attachments, context compaction, message forking, and Markdown export.

## Sub-features

- `chat-model-switcher` opens the grouped model picker (`Subscriptions`, `Local`, `BYOK`, `Aggregators`) and switches the active model and reasoning effort.
- `chat-send-stream` sends prompts via `chat-input` and `chat-send-btn`, renders streaming tokens in `streaming-assistant-bubble`, and supports turn cancellation via `chat-stop-btn`.
- `chat-session-actions` triggers context compaction (`compact-btn`), session forking (`header-fork-btn` / `fork-msg-btn`), and Markdown export (`export-md-btn`).
- `chat-reasoning-metadata` toggles collapsible reasoning blocks (`reasoning-toggle`) and displays per-turn token usage, latency, and cost badges (`turn-metadata`).

## How to get to it (user POV)

- Select or create a session from the left sidebar (`new-session-btn`) to open the chat canvas.
- Type in the composer at the bottom of the workspace and press `Enter` or click Send.
- Click the model pill (`model-switcher-btn`) or effort pill (`effort-selector`) in the composer bar.

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.
- At least one provider API key, subscription, or online local endpoint is configured if verifying live model responses.

- **Create a session.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid new-session-btn` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid chat-input`.
- **Open model switcher.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs click --run <id> --testid model-switcher-btn` and `node .agents/skills/verify-seri/scripts/drive-seri.mjs wait --run <id> --testid model-switcher-popover`.
- **Inspect context bar and export button.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs snapshot --run <id> --out .seri-verify-tmp/evidence/<id>/chat.json` and confirm `context-usage-bar`, `compact-btn`, and `export-md-btn` are present.
- **Capture visual proof.** Run `node .agents/skills/verify-seri/scripts/drive-seri.mjs screenshot --run <id> --out .seri-verify-tmp/evidence/<id>/chat.png`.

## Gotchas

- `chat-send-btn` remains disabled when no model route is configured; configure a local endpoint or provider key in Settings first or report the unmet precondition honestly.
- Image attachment via `attach-image-btn` uses a native file input; automated verification should note if native OS file dialog selection is skipped.
