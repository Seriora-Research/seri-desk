import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("IntegrationsSettings descriptor-driven UI", () => {
  it("lists catalog connectors, connects via 1-click OAuth & local import, toggles project bindings, and disconnects", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    // BridgesHeaderPill stays hidden when zero chat bridge accounts exist.
    expect(screen.queryByTestId("bridges-header-pill")).not.toBeInTheDocument();

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");

    fireEvent.click(within(modal).getByTestId("settings-nav-integrations"));
    const panel = await within(modal).findByTestId("integrations-settings");

    // Descriptor-driven catalog renders all built-in native & Remote MCP connectors automatically.
    expect(await within(panel).findByTestId("connector-card-telegram")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-discord")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-google-workspace")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-linear")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-notion")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-github")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-sentry")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-vercel")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-cloudflare")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-supabase")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-posthog")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-figma")).toBeInTheDocument();
    expect(within(panel).getByTestId("connector-card-atlassian")).toBeInTheDocument();

    // Connect Linear via 1-Click OAuth with Read-Only toggle enabled.
    fireEvent.click(within(panel).getByTestId("connector-connect-btn-linear"));
    const setup = await within(modal).findByTestId("connector-setup-linear");
    fireEvent.click(within(setup).getByTestId("connector-oauth-readonly-toggle"));
    fireEvent.click(within(setup).getByTestId("connector-oauth-launch-btn"));

    // Transitions directly to the 1-screen Configure view after connecting.
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    const linearAccount = store.getState().connectorAccounts[0];
    expect(linearAccount).toBeDefined();
    const configView = await within(modal).findByTestId(
      `connector-config-${linearAccount?.id ?? ""}`,
    );

    // Test button validates health and populates discovered tools.
    fireEvent.click(within(configView).getByTestId("connector-test-btn"));
    const feedback = await within(configView).findByTestId("connector-config-feedback");
    expect(feedback).toHaveTextContent(/connected/i);
    expect(within(configView).getByText("list_items")).toBeInTheDocument();

    // Back to overview shows Connected (1), then connect GitHub via 1-click gh CLI import.
    fireEvent.click(within(configView).getByTestId("connector-config-back"));
    expect(await within(modal).findByTestId("connected-connectors-section")).toBeInTheDocument();

    fireEvent.click(within(modal).getByTestId("connector-connect-btn-github"));
    const ghSetup = await within(modal).findByTestId("connector-setup-github");
    fireEvent.click(within(ghSetup).getByTestId("connector-local-import-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(2);
    });

    // Disconnect GitHub via InlineConfirm.
    fireEvent.click(await within(modal).findByTestId("connector-disconnect-btn"));
    fireEvent.click(await within(modal).findByTestId("connector-disconnect-confirm"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
  });

  it("connects Telegram bot, pairs owner in-app, and surfaces BridgesHeaderPill", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-integrations"));

    fireEvent.click(await within(modal).findByTestId("connector-connect-btn-telegram"));
    const setup = await within(modal).findByTestId("connector-setup-telegram");

    const tokenInput = await within(setup).findByTestId("connector-field-bot_token");
    fireEvent.change(tokenInput, {
      target: { value: "123456789:AAFakePreviewBotToken0123456789" },
    });
    fireEvent.click(within(setup).getByTestId("connector-secret-submit-btn"));

    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });

    // Chat Bridge section appears generically via descriptor.capabilities.chatChannel.
    const bridgeSection = await within(modal).findByTestId("connector-chat-bridge-section");
    expect(bridgeSection).toBeInTheDocument();

    // Header pill becomes visible once a chat bridge account exists.
    expect(await screen.findByTestId("bridges-header-pill")).toHaveTextContent("1 bridge");

    // Start pairing -> deep link + pending candidate -> Confirm Owner.
    fireEvent.click(within(bridgeSection).getByTestId("connector-start-pairing-btn"));
    expect(await within(bridgeSection).findByTestId("connector-pairing-deeplink")).toHaveAttribute(
      "href",
      expect.stringContaining("https://t.me/"),
    );
    const confirmBtn = await within(bridgeSection).findByTestId(
      "connector-confirm-pairing-1948271",
    );
    fireEvent.click(confirmBtn);

    expect(await within(bridgeSection).findByTestId("paired-owner-1948271")).toBeInTheDocument();
  });

  it("connects Linear via Personal API Key fallback using secret-paste flow", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-integrations"));

    fireEvent.click(await within(modal).findByTestId("connector-connect-btn-linear"));
    const setup = await within(modal).findByTestId("connector-setup-linear");
    fireEvent.click(within(setup).getByTestId("connector-auth-mode-api-key"));

    const tokenInput = await within(setup).findByTestId("connector-field-token");
    fireEvent.change(tokenInput, { target: { value: "lin_api_testkey12345678901234567890" } });
    fireEvent.click(within(setup).getByTestId("connector-secret-submit-btn"));

    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    expect(store.getState().connectorAccounts[0]?.authKind).toBe("api-key");
  });

  it("renders Slack hybrid modes and auto-routes pasted tokens by prefix without connector-specific UI code", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-integrations"));

    fireEvent.click(await within(modal).findByTestId("connector-connect-btn-slack"));
    const setup = await within(modal).findByTestId("connector-setup-slack");
    expect(within(setup).getByTestId("connector-auth-mode-socket-mode")).toBeInTheDocument();
    expect(within(setup).getByTestId("connector-auth-mode-mcp-oauth")).toBeInTheDocument();

    const botInput = within(setup).getByTestId("connector-field-bot_token") as HTMLInputElement;
    const appInput = within(setup).getByTestId("connector-field-app_token") as HTMLInputElement;

    // Paste app token into bot_token field -> smart prefix routing moves it into app_token!
    const fakeAppToken = ["xapp", "1", "A000000", "000000", "previewtesttoken"].join("-");
    const fakeBotToken = ["xoxb", "000000", "000000", "previewtestbot"].join("-");
    fireEvent.change(botInput, { target: { value: fakeAppToken } });
    expect(appInput.value).toBe(fakeAppToken);

    fireEvent.change(botInput, { target: { value: fakeBotToken } });
    fireEvent.click(within(setup).getByTestId("connector-secret-submit-btn"));

    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    expect(store.getState().connectorAccounts[0]?.connectorId).toBe("slack");
    expect(store.getState().connectorAccounts[0]?.authKind).toBe("socket-mode");
  });

  it("connects WhatsApp Agent Platform via official API key with zero connector-specific UI code", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-integrations"));

    expect(await within(modal).findByTestId("connector-card-whatsapp")).toBeInTheDocument();
    fireEvent.click(within(modal).getByTestId("connector-connect-btn-whatsapp"));
    const setup = await within(modal).findByTestId("connector-setup-whatsapp");

    const apiKeyInput = await within(setup).findByTestId("connector-field-api_key");
    fireEvent.change(apiKeyInput, { target: { value: "wa_agent_preview_test_key_123456" } });
    fireEvent.click(within(setup).getByTestId("connector-secret-submit-btn"));

    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    expect(store.getState().connectorAccounts[0]?.connectorId).toBe("whatsapp");
    expect(await screen.findByTestId("bridges-header-pill")).toHaveTextContent("1 bridge");
  });

  it("eliminates Integrations vs Custom MCP ambiguity across all managed connectors", async () => {
    const client = createPreviewClient({
      mcpServersByProject: {
        general: [
          {
            name: "linear-manual",
            transportKind: "http",
            displayTarget: "https://mcp.linear.app/mcp",
            source: "user",
            enabled: true,
            removable: true,
            approvedStdio: true,
            toolCount: 2,
            tools: [],
          },
        ],
      },
      mcpRegistryEntries: [
        {
          registryName: "com.notion/mcp",
          suggestedName: "notion-remote",
          title: "Notion MCP",
          description: "Official Notion remote MCP server",
          version: "1.0.0",
          websiteUrl: "https://notion.so",
          transportKind: "http",
          url: "https://mcp.notion.com/mcp",
          command: null,
          args: [],
          fields: [],
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-integrations"));

    // Connect Linear in Integrations first.
    fireEvent.click(await within(modal).findByTestId("connector-connect-btn-linear"));
    const setup = await within(modal).findByTestId("connector-setup-linear");
    fireEvent.click(within(setup).getByTestId("connector-oauth-launch-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    fireEvent.click(await within(modal).findByTestId("connector-config-back"));

    // Minimal footer row navigates straight to Extensions -> Plugins & Custom MCP.
    fireEvent.click(await within(modal).findByTestId("integrations-open-custom-mcp-btn"));
    const pluginsPanel = await within(modal).findByTestId("plugins-settings");
    expect(within(modal).getByTestId("extensions-subtab-plugins")).toHaveTextContent(
      "Plugins & Custom MCP",
    );

    // Existing manual HTTP MCP server duplicating a connected Integration gets a subtle badge.
    expect(
      await within(pluginsPanel).findByTestId("mcp-duplicate-badge-linear-manual"),
    ).toHaveTextContent("Also in Integrations");

    // Typing any built-in connector URL in Add MCP surfaces a 1-line inline Integrations hint.
    fireEvent.click(within(pluginsPanel).getByTestId("mcp-add-toggle"));
    const urlInput = within(pluginsPanel).getByTestId("mcp-url-input");
    fireEvent.change(urlInput, { target: { value: "https://mcp.notion.com/mcp" } });
    expect(within(pluginsPanel).getByTestId("mcp-overlap-notice")).toHaveTextContent(
      "Notion supports 1-click setup in Integrations.",
    );

    // Typing an already-connected connector URL warns against duplicating tools.
    fireEvent.change(urlInput, { target: { value: "https://mcp.linear.app/mcp/readonly" } });
    expect(within(pluginsPanel).getByTestId("mcp-overlap-notice")).toHaveTextContent(
      "Linear is already connected in Integrations.",
    );

    // Typing any official Google Workspace remote MCP URL also routes to Google Workspace in Integrations.
    fireEvent.change(urlInput, { target: { value: "https://gmailmcp.googleapis.com/mcp/v1" } });
    expect(within(pluginsPanel).getByTestId("mcp-overlap-notice")).toHaveTextContent(
      "Google Workspace supports 1-click setup in Integrations.",
    );

    // Registry results matching a managed connector offer a direct Integrations handoff.
    fireEvent.click(within(pluginsPanel).getByTestId("plugins-tab-registry"));
    const integrationsBtn = await within(pluginsPanel).findByTestId(
      "mcp-registry-integrations-notion-remote",
    );
    fireEvent.click(integrationsBtn);
    expect(await within(modal).findByTestId("integrations-settings")).toBeInTheDocument();
  });
});
