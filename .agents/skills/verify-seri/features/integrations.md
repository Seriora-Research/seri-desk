# Integrations

External Integrations connect Seri Desktop to SaaS MCP servers (Linear, Notion, GitHub, Sentry) and bidirectional native chat bridges (Telegram, Slack Socket Mode, WhatsApp Agent Platform) directly from Rust with OS Keychain storage and zero hosted backend.

## Sub-features

- `integrations-catalog`: Opens `Settings -> Integrations`, displays all 7 Rust-registered descriptors (`telegram`, `slack`, `whatsapp`, `linear`, `notion`, `github`, `sentry`), and filters by category pill and search input.
- `integrations-setup-flows`: Launches descriptor-driven setup screens for OAuth 2.1 (CIMD/DCR), `gh auth token` local import, Slack Hybrid (`socket-mode` + `mcp-oauth` mode switch and smart `xoxb-`/`xapp-` prefix routing), Telegram `@BotFather` paste, and WhatsApp Agent API key paste.
- `integrations-chat-bridge`: Surfaces `BridgesHeaderPill` in `ChatHeader` only when at least one chat-bridge account exists, and renders capability-gated Chat Bridge & Owner Pairing controls inside `ConnectorConfigureView`.
- `integrations-permissions`: Exposes `Connector Read` and `Connector Write` permission categories under `Settings -> Permissions`.
- `integrations-sub-threads`: Attaches Bridge, built-in Integration, or Custom MCP (`mcp:<server_name>`) sub-threads to any conversation via `AttachIntegrationModal`, renders Rail × Spine nesting in `Sidebar` (brand glyphs for built-ins, teal `McpServerGlyph` for Custom MCPs), surfaces breadcrumb + `ConnectedThreadsPopover` in `ChatHeader`, renders the slim docked integration rail + persisted `Scoped` toggle in `ChatComposer`, and reloads hierarchy + toggle state from SQLite after `restart-app`.

## How to get to it (user POV)

- Click the Settings button (`settings-btn`) in the top bar and select `Integrations` (`settings-nav-integrations`) in the Settings modal sidebar.
- Press `Ctrl+,` to open Settings, or search `"Integrations"` in the Settings search bar.
- Once at least one chat bridge is connected, click `bridges-header-pill` in the top bar to jump straight to `Settings -> Integrations`.
- From any conversation, click `+ Integrations` (`connected-threads-attach-pill`), `+ Attach integration` in the empty state (`empty-attach-integration-btn`) or composer (`composer-quiet-attach-btn`), or the hover `+` button on a Sidebar row (`session-attach-integration-<id>`) to open `AttachIntegrationModal`.

## Driving it with drive-seri

Preconditions: `doctor --run <id>` reports `"ok": true`, `hasTauriInternals: true`, `previewBadgePresent: false`, and `dbExists: true`.

1. Open Settings (`click --testid settings-btn`) and verify `settings-modal` mounts.
2. Navigate to Integrations (`click --testid settings-nav-integrations`) and wait for `integrations-settings`.
3. Assert all 7 Rust-registered connector cards render: `connector-card-telegram`, `connector-card-slack`, `connector-card-whatsapp`, `connector-card-linear`, `connector-card-notion`, `connector-card-github`, `connector-card-sentry`.
4. Filter catalog with `fill --testid connector-catalog-search --value "Slack"` and confirm `connector-card-slack` stays visible; clear search.
5. Open Slack setup (`click --testid connector-connect-btn-slack`), verify `connector-setup-slack` renders both `connector-auth-mode-socket-mode` and `connector-auth-mode-mcp-oauth`, and return (`click --testid connector-setup-back`).
6. Open WhatsApp setup (`click --testid connector-connect-btn-whatsapp`), verify `connector-setup-whatsapp` renders `connector-field-api_key`, and return (`click --testid connector-setup-back`).
7. Open Linear setup (`click --testid connector-connect-btn-linear`), verify `connector-oauth-readonly-toggle` and `connector-oauth-launch-btn` render, then return.
8. Navigate to Permissions (`click --testid settings-nav-permissions`) and verify `Connector Read` and `Connector Write` rows appear cleanly.
9. Create or open a conversation, open `AttachIntegrationModal` (`click --testid empty-attach-integration-btn` or `click --testid connected-threads-attach-pill`), pick `attach-connector-option-linear`, fill `attach-integration-scope-input` with `"Sprint 14"`, click `attach-integration-confirm-btn`, and verify `breadcrumb-parent-session`, `header-integration-badge`, and `composer-scope-toggle` (`Scoped · Linear`).
10. Click `composer-scope-toggle` to switch to `All project tools`, attach a second sub-thread (`telegram` / `"Mark"`) via `connected-threads-pill` -> `connected-threads-popover-attach`, run `restart-app`, and confirm Rail × Spine nesting and persisted `All project tools` state survive restart.
11. Capture `snapshot` and `screenshot` evidence into `.seri-verify-tmp/evidence/<run-id>/`.

## Gotchas

- Never commit real credentials or trigger external OAuth browser popups during automated verification; set `SERI_TEST_MEMORY_SECRETS=1` and `SERI_DISABLE_BROWSER_OPEN=1` if exercising live mock-HTTP connectors against loopback (`127.0.0.1`).
- `bridges-header-pill` is intentionally absent when zero chat-bridge accounts exist; verify its absence on a fresh `SERI_DATA_DIR`.
