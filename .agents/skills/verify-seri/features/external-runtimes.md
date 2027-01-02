# Official ACP Runtimes, Custom ACP Agents & Claude Code CLI

`Settings -> Models & Accounts -> Subscriptions` manages official local agent CLIs (ChatGPT Codex App-Server, Grok Build ACP, Google Antigravity ACP, Google Gemini CLI ACP, AWS Kiro CLI ACP, Qwen Code ACP, OpenCode ACP, Claude Code CLI commercial stream-json) and user-defined Custom ACP Agents (`custom-acp:<slug>`). Installed or connected runtimes appear in **Active & Detected** while uninstalled official CLIs collapse into **Add another official CLI · N available**.

## Sub-features

- `subscriptions-collapsible-clis` keeps uninstalled official CLIs collapsed by default and expands them on demand with `Install / Docs` and inline `Set path`.
- `custom-acp-handshake-persist` validates a user-defined ACP executable with a real `initialize` handshake over stdio, saves it to SQLite (`external_runtimes.custom_acp.v1`), supports multi-account env-dir isolation, streams real chat turns, and survives `restart-app`.
- `claude-cli-legal-gate` blocks consumer `claude.ai` Pro/Max OAuth fail-closed per Anthropic Terms of Service and permits only Commercial API / Bedrock / Vertex / Foundry / Enterprise credentials.
- `zero-idle-processes` keeps zero external CLI processes running on startup and after turns finish.

## How to get to it (user POV)

- Click `Settings` (`settings-btn`) in the sidebar footer, open `Models & Accounts` (`settings-nav-models`), and select the `Subscriptions` sub-tab (`models-subtab-subscriptions`).

## Driving it with drive-seri

Preconditions:

- Isolated Seri Desktop instance is running and `doctor --run <id>` returns `"ok": true`.
- Disposable local ACP / Claude mock CLI fixtures exist under `.seri-verify-tmp/fixtures/`.

- **Open Subscriptions tab.** Click `settings-btn`, wait for `settings-modal`, click `settings-nav-models`, wait for `subscriptions-settings`.
- **Verify collapsible official CLIs drawer.** Confirm `available-official-clis-toggle` is visible and `available-official-clis-list` is absent until clicked; click `available-official-clis-toggle` and verify `available-runtime-row-gemini-cli`, `available-runtime-row-kiro`, `available-runtime-row-qwen-code`, `available-runtime-row-opencode`, and `available-runtime-row-claude-cli` appear.
- **Test & Save Custom ACP Agent.** Click `add-custom-acp-toggle`, fill `custom-acp-name-input`, `custom-acp-command-input`, `custom-acp-args-input`, and `custom-acp-env-input`, click `custom-acp-test-btn`, verify `custom-acp-handshake-result` reports `ACP handshake succeeded`, then click `custom-acp-save-btn` and wait for `external-runtime-custom-acp:<slug>`.
- **Verify multi-account isolation & restart persistence.** Create a secondary isolated account (`runtime-add-account-toggle-custom-acp:<slug>`), refresh/connect models, run `restart-app --run <id>`, reopen Subscriptions, and verify the custom agent and accounts reload from SQLite.
- **Verify live chat turn over Custom ACP.** Close Settings, open `model-switcher-btn`, choose the custom ACP model, send a prompt in the chat composer, and verify the streamed reply and `session-acp-badge`.
- **Verify Claude Code CLI Legal Gate.** Point `claude-cli` to a consumer-OAuth `claude auth status` shim via `available-set-path-claude-cli`, click `runtime-login-claude-cli-default`, and confirm `runtime-feedback-claude-cli` blocks it fail-closed citing Anthropic Terms of Service.

## Gotchas

- Never pass a shell wrapper (`bash`, `cmd.exe`, `powershell.exe`) as a Custom ACP command; Seri rejects shell wrappers fail-closed.
- Always run `stop --run <id>` after verification so Vite and `seri-desk` exit cleanly while `.seri-verify-tmp/evidence/<id>/` is preserved.
