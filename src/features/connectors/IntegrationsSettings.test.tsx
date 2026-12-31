import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("IntegrationsView standalone workspace (Catalog & Installed)", () => {
  it("lists categorized shelves and Seri banner, connects via 1-click OAuth & local import, manages bindings, and disconnects without modals", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    // BridgesHeaderPill stays hidden when zero chat bridge accounts exist.
    expect(screen.queryByTestId("bridges-header-pill")).not.toBeInTheDocument();

    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");

    // Full-page view renders with no Settings modal open, exclusively Catalog | Installed tabs + Seri Banner.
    expect(screen.queryByTestId("settings-modal")).not.toBeInTheDocument();
    expect(within(view).getByTestId("integrations-tab-catalog")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-tab-installed")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-featured-banner")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-shelf-bridges")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-shelf-dev")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-shelf-productivity")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-shelf-finance")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-shelf-business")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-shelf-design")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-shelf-research")).toBeInTheDocument();

    // Overview paginates each category shelf (max 4 initially) instead of dumping all 40 at once.
    expect(await within(view).findByTestId("connector-card-telegram")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-discord")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-google-workspace")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-linear")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-notion")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-atlassian")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-github")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-sentry")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-vercel")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-cloudflare")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-stripe")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-lapyme")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-mercadopago")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-wise")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-tiendanube")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-figma")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-canva")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-context7")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-firecrawl")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-exa")).toBeInTheDocument();

    // Items beyond the initial 4-card overview cap stay behind "+N more" until expanded.
    expect(within(view).queryByTestId("connector-card-supabase")).not.toBeInTheDocument();
    expect(within(view).queryByTestId("connector-card-neon")).not.toBeInTheDocument();
    expect(within(view).queryByTestId("connector-card-calendly")).not.toBeInTheDocument();

    // Clicking "+8 more" expands the Developer & Cloud shelf in place; "Show less" collapses it back.
    fireEvent.click(within(view).getByTestId("shelf-more-btn-dev"));
    expect(within(view).getByTestId("connector-card-supabase")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-posthog")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-neon")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-datadog")).toBeInTheDocument();
    fireEvent.click(within(view).getByTestId("shelf-less-btn-dev"));
    expect(within(view).queryByTestId("connector-card-neon")).not.toBeInTheDocument();

    // Connect Linear via 1-Click OAuth with Read-Only toggle enabled inline inside IntegrationsView.
    fireEvent.click(within(view).getByTestId("connector-connect-btn-linear"));
    const setup = await within(view).findByTestId("connector-setup-linear");
    fireEvent.click(within(setup).getByTestId("connector-oauth-readonly-toggle"));
    fireEvent.click(within(setup).getByTestId("connector-oauth-launch-btn"));

    // Transitions directly to the inline Configure view after connecting.
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    const linearAccount = store.getState().connectorAccounts[0];
    expect(linearAccount).toBeDefined();
    const configView = await within(view).findByTestId(
      `connector-config-${linearAccount?.id ?? ""}`,
    );

    // Test button validates health and populates discovered tools.
    fireEvent.click(within(configView).getByTestId("connector-test-btn"));
    const feedback = await within(configView).findByTestId("connector-config-feedback");
    expect(feedback).toHaveTextContent(/connected/i);
    expect(within(configView).getByText("list_items")).toBeInTheDocument();

    // Back to Catalog, switch to Installed to verify Connected Integrations count, then connect GitHub via gh CLI import.
    fireEvent.click(within(configView).getByTestId("connector-config-back"));
    fireEvent.click(within(view).getByTestId("integrations-tab-installed"));
    expect(await within(view).findByTestId("connected-connectors-section")).toBeInTheDocument();
    expect(within(view).getByTestId("integrations-installed-count")).toHaveTextContent("1");

    fireEvent.click(within(view).getByTestId("integrations-tab-catalog"));
    fireEvent.click(await within(view).findByTestId("connector-connect-btn-github"));
    const ghSetup = await within(view).findByTestId("connector-setup-github");
    fireEvent.click(within(ghSetup).getByTestId("connector-local-import-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(2);
    });

    // Disconnect GitHub via InlineConfirm.
    fireEvent.click(await within(view).findByTestId("connector-disconnect-btn"));
    fireEvent.click(await within(view).findByTestId("connector-disconnect-confirm"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });

    // Back to chat header breadcrumb returns cleanly to ChatView.
    fireEvent.click(screen.getByTestId("integrations-back-to-chat-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("integrations-view")).not.toBeInTheDocument();
    });
  });

  it("connects Telegram bot, pairs owner in-app, and surfaces BridgesHeaderPill that opens Installed", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");

    fireEvent.click(await within(view).findByTestId("connector-connect-btn-telegram"));
    const setup = await within(view).findByTestId("connector-setup-telegram");

    const tokenInput = await within(setup).findByTestId("connector-field-bot_token");
    fireEvent.change(tokenInput, {
      target: { value: "123456789:AAFakePreviewBotToken0123456789" },
    });
    fireEvent.click(within(setup).getByTestId("connector-secret-submit-btn"));

    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });

    // Chat Bridge section appears generically via descriptor.capabilities.chatChannel.
    const bridgeSection = await within(view).findByTestId("connector-chat-bridge-section");
    expect(bridgeSection).toBeInTheDocument();

    // Header pill becomes visible once a chat bridge account exists.
    const pill = await screen.findByTestId("bridges-header-pill");
    expect(pill).toHaveTextContent("1 bridge");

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

    // Returning to chat and clicking BridgesHeaderPill opens Integrations directly on Installed tab.
    fireEvent.click(screen.getByTestId("integrations-back-to-chat-btn"));
    fireEvent.click(screen.getByTestId("bridges-header-pill"));
    expect(await screen.findByTestId("integrations-installed-tab")).toBeInTheDocument();
  });

  it("connects Linear via Personal API Key fallback using secret-paste flow", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");

    fireEvent.click(await within(view).findByTestId("connector-connect-btn-linear"));
    const setup = await within(view).findByTestId("connector-setup-linear");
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

    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");

    fireEvent.click(await within(view).findByTestId("connector-connect-btn-slack"));
    const setup = await within(view).findByTestId("connector-setup-slack");
    expect(within(setup).getByTestId("connector-auth-mode-socket-mode")).toBeInTheDocument();
    expect(within(setup).getByTestId("connector-auth-mode-mcp-oauth")).toBeInTheDocument();

    const botInput = within(setup).getByTestId("connector-field-bot_token") as HTMLInputElement;
    const appInput = within(setup).getByTestId("connector-field-app_token") as HTMLInputElement;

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

    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");

    expect(await within(view).findByTestId("connector-card-whatsapp")).toBeInTheDocument();
    fireEvent.click(within(view).getByTestId("connector-connect-btn-whatsapp"));
    const setup = await within(view).findByTestId("connector-setup-whatsapp");

    const apiKeyInput = await within(setup).findByTestId("connector-field-api_key");
    fireEvent.change(apiKeyInput, { target: { value: "wa_agent_preview_test_key_123456" } });
    fireEvent.click(within(setup).getByTestId("connector-secret-submit-btn"));

    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    expect(store.getState().connectorAccounts[0]?.connectorId).toBe("whatsapp");
    expect(await screen.findByTestId("bridges-header-pill")).toHaveTextContent("1 bridge");
  });

  it("eliminates Integrations vs Custom MCP ambiguity across managed connectors, banner CTA, and Community Registry", async () => {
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

    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");

    // Connect Linear in Catalog first.
    fireEvent.click(await within(view).findByTestId("connector-connect-btn-linear"));
    const setup = await within(view).findByTestId("connector-setup-linear");
    fireEvent.click(within(setup).getByTestId("connector-oauth-launch-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    fireEvent.click(await within(view).findByTestId("connector-config-back"));

    // Banner CTA "+ Add Custom MCP" opens Installed with CustomMcpForm ready immediately.
    fireEvent.click(await within(view).findByTestId("integrations-banner-add-mcp-btn"));
    const installedTab = await within(view).findByTestId("integrations-installed-tab");

    // Existing manual HTTP MCP server duplicating a connected Integration gets a subtle badge.
    expect(
      await within(installedTab).findByTestId("mcp-duplicate-badge-linear-manual"),
    ).toHaveTextContent("Also in Integrations");

    // Typing any built-in connector URL in Add MCP surfaces a 1-line inline Integrations hint.
    const urlInput = await within(installedTab).findByTestId("mcp-url-input");
    fireEvent.change(urlInput, { target: { value: "https://mcp.notion.com/mcp" } });
    expect(within(installedTab).getByTestId("mcp-overlap-notice")).toHaveTextContent(
      "Notion supports 1-click setup in Integrations.",
    );

    // Typing an already-connected connector URL warns against duplicating tools.
    fireEvent.change(urlInput, { target: { value: "https://mcp.linear.app/mcp/readonly" } });
    expect(within(installedTab).getByTestId("mcp-overlap-notice")).toHaveTextContent(
      "Linear is already connected in Integrations.",
    );

    // Typing any official Google Workspace remote MCP URL also routes to Google Workspace in Integrations.
    fireEvent.change(urlInput, { target: { value: "https://gmailmcp.googleapis.com/mcp/v1" } });
    expect(within(installedTab).getByTestId("mcp-overlap-notice")).toHaveTextContent(
      "Google Workspace supports 1-click setup in Integrations.",
    );

    // Community MCP Registry shelf in Catalog offers direct built-in setup handoff for managed connectors.
    fireEvent.click(within(view).getByTestId("integrations-tab-catalog"));
    const builtInBtn = await within(view).findByTestId("mcp-registry-integrations-notion-remote");
    fireEvent.click(builtInBtn);
    expect(await within(view).findByTestId("connector-setup-notion")).toBeInTheDocument();
  });

  it("filters Catalog shelves via filter menu and preserves composer draft when toggling Integrations", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({ name: "Core", roots: ["/workspace/core"] });
    const session = await client.createSession({ projectId: project.id, title: "Release prep" });
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId(`session-item-${session.id}`));
    const composer = (await screen.findByTestId("chat-input")) as HTMLTextAreaElement;
    fireEvent.change(composer, { target: { value: "Draft waiting while checking integrations" } });

    // Open Integrations from Sidebar -> Catalog renders, filter to Chat Bridges hides Dev shelf & Banner.
    fireEvent.click(screen.getByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");
    fireEvent.click(within(view).getByTestId("integrations-filter-btn"));
    fireEvent.click(within(view).getByTestId("integrations-filter-option-bridges"));

    expect(within(view).getByTestId("integrations-shelf-bridges")).toBeInTheDocument();
    expect(within(view).queryByTestId("integrations-shelf-dev")).not.toBeInTheDocument();
    expect(within(view).queryByTestId("integrations-featured-banner")).not.toBeInTheDocument();

    // Clicking the same session in Sidebar switches back to chat with the draft intact.
    fireEvent.click(screen.getByTestId(`session-item-${session.id}`));
    const restoredComposer = (await screen.findByTestId("chat-input")) as HTMLTextAreaElement;
    expect(restoredComposer.value).toBe("Draft waiting while checking integrations");
  });

  it("paginates single-category views with +more and filters all 40 integrations via top search input", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");

    // Open Productivity & Knowledge (22 items) via shelf Open button -> shows 8 initially + "+ 8 more (14 left)".
    fireEvent.click(await within(view).findByTestId("shelf-open-productivity"));
    expect(within(view).getByTestId("integrations-shelf-productivity")).toBeInTheDocument();
    expect(within(view).queryByTestId("integrations-shelf-dev")).not.toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-asana")).toBeInTheDocument();
    expect(within(view).queryByTestId("connector-card-box")).not.toBeInTheDocument();
    expect(within(view).getByTestId("shelf-more-btn-productivity")).toHaveTextContent(
      "+ 8 more (14 left)",
    );

    // Clicking "+ 8 more" reveals remaining items inside the opened category.
    fireEvent.click(within(view).getByTestId("shelf-more-btn-productivity"));
    expect(within(view).getByTestId("connector-card-granola")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-dropbox")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-box")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-pandadoc")).toBeInTheDocument();

    // Clear category filter and search across all 125 integrations by keyword/alias via top input.
    fireEvent.click(within(view).getByTestId("integrations-clear-filter-btn"));
    const searchInput = within(view).getByTestId("connector-catalog-search");
    fireEvent.change(searchInput, { target: { value: "postgres" } });

    expect(within(view).getByTestId("integrations-search-summary")).toHaveTextContent(
      /4 built-in integrations matching "postgres"/i,
    );
    expect(within(view).getByTestId("connector-card-supabase")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-neon")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-prisma")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-planetscale")).toBeInTheDocument();
    expect(within(view).queryByTestId("connector-card-github")).not.toBeInTheDocument();
    expect(within(view).queryByTestId("connector-card-stripe")).not.toBeInTheDocument();

    // Search by business/finance keyword ("payments") finds Stripe, Mercado Pago, PayPal, Square, and Mollie.
    fireEvent.change(searchInput, { target: { value: "payments" } });
    expect(within(view).getByTestId("connector-card-stripe")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-mercadopago")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-paypal")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-square")).toBeInTheDocument();
    expect(within(view).queryByTestId("connector-card-neon")).not.toBeInTheDocument();

    // Search by Spanish LATAM finance/invoicing keyword ("afip") finds La Pyme.
    fireEvent.change(searchInput, { target: { value: "afip" } });
    expect(within(view).getByTestId("connector-card-lapyme")).toBeInTheDocument();
    expect(within(view).queryByTestId("connector-card-github")).not.toBeInTheDocument();

    // Search by Spanish sales keyword ("ventas") surfaces Tiendanube, HubSpot, Pipedrive, and La Pyme.
    fireEvent.change(searchInput, { target: { value: "ventas" } });
    expect(within(view).getByTestId("connector-card-tiendanube")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-hubspot")).toBeInTheDocument();
    expect(within(view).getByTestId("connector-card-lapyme")).toBeInTheDocument();

    // Search DeepWiki and connect with 1-click zero-auth Public MCP flow.
    fireEvent.change(searchInput, { target: { value: "deepwiki" } });
    expect(within(view).getByTestId("connector-card-deepwiki")).toBeInTheDocument();
    fireEvent.click(within(view).getByTestId("connector-connect-btn-deepwiki"));
    const deepwikiSetup = await within(view).findByTestId("connector-setup-deepwiki");
    fireEvent.click(within(deepwikiSetup).getByTestId("connector-public-connect-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    expect(store.getState().connectorAccounts[0]?.connectorId).toBe("deepwiki");
    expect(store.getState().connectorAccounts[0]?.authKind).toBe("public-mcp");

    // Once connected, public-mcp hides the "+" add-another button in Catalog.
    fireEvent.click(await within(view).findByTestId("connector-config-back"));
    expect(within(view).queryByTestId("connector-connect-btn-deepwiki")).not.toBeInTheDocument();

    // Importing the same GitHub CLI account twice updates in place instead of creating duplicates.
    fireEvent.change(within(view).getByTestId("connector-catalog-search"), {
      target: { value: "github" },
    });
    fireEvent.click(within(view).getByTestId("connector-connect-btn-github"));
    fireEvent.click(await within(view).findByTestId("connector-local-import-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(2);
    });
    fireEvent.click(await within(view).findByTestId("connector-config-back"));
    fireEvent.click(within(view).getByTestId("connector-connect-btn-github"));
    fireEvent.click(await within(view).findByTestId("connector-local-import-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(2);
    });
  });

  it("pairs Discord in a server channel, displays Paired Channels pills, and auto-links awaiting bridge sub-threads", async () => {
    const client = createPreviewClient();
    const parent = await client.createSession({
      projectId: "general",
      title: "Revisar dominios",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    // Connect Discord bot first.
    fireEvent.click(await screen.findByTestId("sidebar-integrations-btn"));
    const view = await screen.findByTestId("integrations-view");
    fireEvent.click(await within(view).findByTestId("connector-connect-btn-discord"));
    const setup = await within(view).findByTestId("connector-setup-discord");
    fireEvent.change(await within(setup).findByTestId("connector-field-bot_token"), {
      target: { value: "MTIzNDU2Nzg5MDEyMzQ1Njc4.FakeUnit.TestDiscordToken0001" },
    });
    fireEvent.click(within(setup).getByTestId("connector-secret-submit-btn"));
    await waitFor(() => {
      expect(store.getState().connectorAccounts).toHaveLength(1);
    });
    const discordAccount = store.getState().connectorAccounts[0];
    expect(discordAccount?.connectorId).toBe("discord");

    // Attach `#releases` sub-thread BEFORE pairing -> starts awaiting channel link.
    const releases = await client.attachIntegrationThread({
      parentSessionId: parent.id,
      connectorId: "discord",
      accountId: discordAccount?.id ?? null,
      scopeLabel: "#releases",
      scopedToolsOnly: false,
      readOnly: false,
      watchIntervalMins: null,
      modelProvider: null,
      modelId: null,
      credentialKind: null,
      credentialId: null,
      reasoningEffort: null,
      externalChatId: null,
      externalThreadId: null,
    });
    expect(releases.integrationThread?.linkedExternalChatId).toBeNull();

    // Start pairing (mock emits a server channel candidate) and confirm.
    const bridgeSection = await within(view).findByTestId("connector-chat-bridge-section");
    fireEvent.click(within(bridgeSection).getByTestId("connector-start-pairing-btn"));
    const pendingBox = await within(bridgeSection).findByTestId("connector-pending-pairings");
    expect(pendingBox).toHaveTextContent("Channel · User ID: 1948271");
    fireEvent.click(within(bridgeSection).getByTestId("connector-confirm-pairing-1948271"));

    // Paired channel pill renders and can be removed cleanly.
    const channelsBox = await within(bridgeSection).findByTestId("connector-paired-channels");
    expect(
      within(channelsBox).getByTestId("paired-channel-1494115830268952618"),
    ).toBeInTheDocument();

    // The awaiting `#releases` sub-thread was auto-linked immediately on pairing confirmation!
    await waitFor(() => {
      expect(
        store.getState().sessionsById[releases.id]?.integrationThread?.linkedExternalChatId,
      ).toBe("1494115830268952618");
    });

    // Follow chat permissions defaults ON and toggles cleanly in the channel routing policy.
    const followToggle = within(bridgeSection).getByTestId(
      "connector-respect-chat-permissions-toggle",
    ) as HTMLInputElement;
    expect(followToggle.checked).toBe(true);
    fireEvent.click(followToggle);
    await waitFor(() => {
      const binding = store
        .getState()
        .connectorBindings.find((b) => b.accountId === discordAccount?.id && b.kind === "channel");
      expect(binding).toBeDefined();
      const parsed = JSON.parse(binding?.routingPolicyJson ?? "{}") as {
        respectChatPermissions?: boolean;
      };
      expect(parsed.respectChatPermissions).toBe(false);
    });
    expect(followToggle.checked).toBe(false);
  });
});
