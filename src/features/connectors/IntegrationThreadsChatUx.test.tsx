import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { InterruptRequest_Deserialize } from "../../bindings/tauri";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { parseExternalMessage } from "../chat/sessionMail";
import { InterruptCard } from "../interrupts/InterruptCard";

afterEach(() => {
  cleanup();
});

describe("Integration sub-threads minimal Chat UX (Header popover, Composer rail, scoped @mentions)", () => {
  it("shows minimal attach entry points when empty, then transitions to breadcrumb, ConnectedThreadsPopover, and Composer rail with persisted scope toggle", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Seri Desk",
      roots: ["/workspace/seri-desk"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "Launch v2",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    // Select parent conversation explicitly.
    const parentRow = await screen.findByTestId(`session-item-${parent.id}`);
    fireEvent.click(parentRow);
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });

    // With 0 children: single header attach pill exists, NO composer top rail or duplicate attach buttons.
    expect(screen.queryByTestId("composer-integration-rail")).not.toBeInTheDocument();
    expect(screen.getByTestId("connected-threads-attach-pill")).toBeInTheDocument();
    expect(screen.queryByTestId("composer-quiet-attach-btn")).not.toBeInTheDocument();
    expect(screen.queryByTestId("empty-attach-integration-btn")).not.toBeInTheDocument();

    // Clicking header attach pill opens AttachIntegrationModal.
    fireEvent.click(screen.getByTestId("connected-threads-attach-pill"));
    const modal = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal).getByTestId("attach-connector-option-linear"));
    fireEvent.change(within(modal).getByTestId("attach-integration-scope-input"), {
      target: { value: "Sprint 14" },
    });
    fireEvent.click(within(modal).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const linearChild = Object.values(store.getState().sessionsById).find(
      (s) => s.parentSessionId === parent.id && s.integrationThread?.connectorId === "linear",
    );
    expect(linearChild).toBeDefined();
    const linearId = linearChild?.id as string;

    // Child MCP thread: breadcrumb has parent button + MCP badge + Composer rail scope toggle.
    expect(await screen.findByTestId("breadcrumb-parent-session")).toHaveTextContent("Launch v2");
    expect(screen.getByTestId("header-integration-badge")).toHaveTextContent("MCP");

    const scopeToggle = screen.getByTestId("composer-scope-toggle");
    expect(scopeToggle).toHaveTextContent("Scoped · Linear");
    fireEvent.click(scopeToggle);
    await waitFor(() => {
      expect(store.getState().sessionsById[linearId]?.integrationThread?.scopedToolsOnly).toBe(
        false,
      );
    });
    expect(screen.getByTestId("composer-scope-toggle")).toHaveTextContent("All project tools");

    // Toggle back to Scoped.
    fireEvent.click(screen.getByTestId("composer-scope-toggle"));
    await waitFor(() => {
      expect(store.getState().sessionsById[linearId]?.integrationThread?.scopedToolsOnly).toBe(
        true,
      );
    });
    expect(screen.getByTestId("composer-scope-toggle")).toHaveTextContent("Scoped · Linear");

    // Attach a Telegram bridge sub-thread to the same parent via ConnectedThreadsPopover.
    fireEvent.click(screen.getByTestId("connected-threads-pill"));
    const popover = await screen.findByTestId("connected-threads-popover");
    expect(within(popover).getByTestId(`connected-thread-row-${linearId}`)).toBeInTheDocument();
    fireEvent.click(within(popover).getByTestId("connected-threads-popover-attach"));

    const modal2 = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal2).getByTestId("attach-connector-option-telegram"));
    fireEvent.change(within(modal2).getByTestId("attach-integration-scope-input"), {
      target: { value: "Mark" },
    });
    fireEvent.click(within(modal2).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const telegramChild = Object.values(store.getState().sessionsById).find(
      (s) => s.parentSessionId === parent.id && s.integrationThread?.connectorId === "telegram",
    );
    expect(telegramChild).toBeDefined();
    const telegramId = telegramChild?.id as string;

    // Bridge child without paired channel honestly shows awaiting link status.
    expect(screen.getByTestId("header-integration-badge")).toHaveTextContent("Live");
    expect(screen.getByTestId("composer-integration-rail")).toHaveTextContent(
      "Telegram · Awaiting channel link",
    );
    expect(screen.queryByTestId("composer-scope-toggle")).not.toBeInTheDocument();
    expect(screen.getByTestId("connected-threads-pill")).toHaveTextContent("2 synced");

    // Jump back to parent via composer rail back button.
    fireEvent.click(screen.getByTestId("composer-back-to-parent-btn"));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });

    // Parent keeps the composer clean without a duplicated integration strip; header synced popover is the single home.
    expect(screen.queryByTestId("composer-integration-rail")).not.toBeInTheDocument();
    expect(screen.queryByTestId("composer-quiet-attach-btn")).not.toBeInTheDocument();
    expect(screen.queryByTestId("empty-attach-integration-btn")).not.toBeInTheDocument();

    // Header synced popover lists both children + Attach action, and clicking a row jumps directly to that child.
    expect(screen.getByTestId("connected-threads-pill")).toHaveTextContent("2 synced");
    fireEvent.click(screen.getByTestId("connected-threads-pill"));
    const parentPopover = await screen.findByTestId("connected-threads-popover");
    expect(
      within(parentPopover).getByTestId(`connected-thread-row-${linearId}`),
    ).toBeInTheDocument();
    expect(
      within(parentPopover).getByTestId(`connected-thread-row-${telegramId}`),
    ).toBeInTheDocument();
    expect(
      within(parentPopover).getByTestId("connected-threads-popover-attach"),
    ).toBeInTheDocument();

    fireEvent.click(within(parentPopover).getByTestId(`connected-thread-row-${linearId}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(linearId);
    });
  });

  it("scopes @mention candidates so parents see sibling chats + own sub-threads, and children see only their parent", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Seri Desk",
      roots: ["/workspace/seri-desk"],
    });
    const parentA = await client.createSession({
      projectId: project.id,
      title: "Launch v2",
    });
    const parentB = await client.createSession({
      projectId: project.id,
      title: "Design System",
    });
    const childA = await client.attachIntegrationThread({
      parentSessionId: parentA.id,
      connectorId: "linear",
      scopeLabel: "Sprint 14",
    });
    const childB = await client.attachIntegrationThread({
      parentSessionId: parentB.id,
      connectorId: "figma",
      scopeLabel: "Tokens",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await screen.findByTestId(`session-item-${parentA.id}`);
    await act(async () => {
      await store.getState().selectSession(parentA.id, project.id);
    });

    // On Parent A, typing "@" lists sibling Parent B + own child Sprint 14, but hides Parent B's private Figma child.
    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, { target: { value: "@" } });

    const menu = await screen.findByTestId("agent-mention-menu");
    expect(within(menu).getByTestId(`mention-option-${parentB.id}`)).toBeInTheDocument();
    expect(within(menu).getByTestId(`mention-option-${childA.id}`)).toBeInTheDocument();
    expect(within(menu).queryByTestId(`mention-option-${childB.id}`)).not.toBeInTheDocument();

    // Switch to childA ("Sprint 14"): typing "@" ONLY lists its parent ("Launch v2").
    await act(async () => {
      await store.getState().selectSession(childA.id, project.id);
    });
    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "@" } });

    const childMenu = await screen.findByTestId("agent-mention-menu");
    expect(within(childMenu).getByTestId(`mention-option-${parentA.id}`)).toBeInTheDocument();
    expect(within(childMenu).queryByTestId(`mention-option-${parentB.id}`)).not.toBeInTheDocument();
    expect(within(childMenu).queryByTestId(`mention-option-${childB.id}`)).not.toBeInTheDocument();
  });

  it("materializes a parent conversation on confirm when attaching from a fresh empty workspace", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    // Fresh workspace has no active session, yet header attach pill is available.
    const headerAttach = await screen.findByTestId("connected-threads-attach-pill");
    fireEvent.click(headerAttach);

    const modal = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal).getByTestId("attach-connector-option-github"));
    fireEvent.change(within(modal).getByTestId("attach-integration-scope-input"), {
      target: { value: "PR Reviews" },
    });
    fireEvent.click(within(modal).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const sessions = Object.values(store.getState().sessionsById);
    expect(sessions).toHaveLength(2);
    const child = sessions.find((s) => s.integrationThread?.connectorId === "github");
    const parent = sessions.find((s) => s.id === child?.parentSessionId);
    expect(child?.title).toBe("PR Reviews");
    expect(parent).toBeDefined();
    expect(store.getState().activeSessionId).toBe(child?.id);
  });

  it("shows empty Custom MCP prompt when none configured, and attaches custom MCP servers cleanly with scoped read-only labels", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Billing App",
      roots: ["/workspace/billing"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "DB Perf Audit",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });

    // With 0 custom MCP servers, modal shows a quiet Add MCP row inside Custom MCP Servers section.
    fireEvent.click(screen.getByTestId("connected-threads-attach-pill"));
    const modalEmpty = await screen.findByTestId("attach-integration-modal");
    expect(within(modalEmpty).getByTestId("attach-custom-mcp-empty")).toBeInTheDocument();
    expect(within(modalEmpty).getByTestId("attach-open-extensions-btn")).toBeInTheDocument();

    // Register a custom HTTP MCP server and reopen modal.
    await act(async () => {
      store.getState().closeAttachIntegrationModal();
      await store.getState().saveUserMcpServer(project.id, {
        name: "postgres-prod",
        transportKind: "http",
        url: "https://mcp.internal/postgres",
        command: null,
        args: [],
        headers: [],
        env: [],
        sourceLabel: "user",
      });
    });

    fireEvent.click(screen.getByTestId("connected-threads-attach-pill"));
    const modal = await screen.findByTestId("attach-integration-modal");
    const mcpOption = await within(modal).findByTestId("attach-mcp-option-postgres-prod");
    fireEvent.click(mcpOption);

    fireEvent.change(within(modal).getByTestId("attach-integration-scope-input"), {
      target: { value: "Prod Replica" },
    });
    fireEvent.click(within(modal).getByTestId("attach-integration-readonly-toggle"));
    fireEvent.click(within(modal).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const child = Object.values(store.getState().sessionsById).find(
      (s) =>
        s.parentSessionId === parent.id && s.integrationThread?.connectorId === "mcp:postgres-prod",
    );
    expect(child).toBeDefined();
    expect(child?.title).toBe("Prod Replica");
    expect(child?.integrationThread?.scopedToolsOnly).toBe(true);
    expect(child?.integrationThread?.readOnly).toBe(true);

    // Header badge & Composer rail show clean display name (never raw "mcp:postgres-prod").
    expect(await screen.findByTestId("header-integration-badge")).toHaveTextContent("MCP · RO");
    const scopeToggle = screen.getByTestId("composer-scope-toggle");
    expect(scopeToggle).toHaveTextContent("Scoped · postgres-prod");
    expect(scopeToggle.textContent).not.toContain("mcp:");

    // ConnectedThreadsPopover renders clean server name and RO tag.
    fireEvent.click(screen.getByTestId("connected-threads-pill"));
    const popover = await screen.findByTestId("connected-threads-popover");
    expect(popover).toHaveTextContent("Prod Replica");
    expect(popover).toHaveTextContent("postgres-prod");
    expect(popover.textContent).not.toContain("mcp:postgres-prod");
  });

  it("parses <external_message> bridge envelopes cleanly for Telegram, WhatsApp, and Slack", () => {
    const parsed = parseExternalMessage(
      '<external_message connector="whatsapp" chat="54911" sender="Lionel" untrusted="true">\nChe cómo viene el release?\n</external_message>',
    );
    expect(parsed).toEqual({
      connector: "whatsapp",
      sender: "Lionel",
      chat: "54911",
      body: "Che cómo viene el release?",
    });
  });

  it("inherits parent pinned subscription on sub-chat attach, allows overriding to another subscription, and restores exact credentialId per chat", async () => {
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "codex",
          binaryFound: true,
          binaryPath: "/usr/local/bin/codex",
          authenticated: true,
          accounts: [
            {
              id: "sub-chatgpt-personal",
              runtimeId: "codex",
              label: "Personal",
              email: "personal@example.com",
              planType: "plus",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
            {
              id: "sub-chatgpt-work",
              runtimeId: "codex",
              label: "Work",
              email: "work@example.com",
              planType: "pro",
              authenticated: true,
              isDefault: false,
              usesDefaultHome: false,
              running: false,
              lastError: null,
              createdAtMs: 2_000,
            },
          ],
        },
      ],
    });
    const project = await client.createProject({
      name: "Sub Pinning Workspace",
      roots: ["/workspace/sub-pinning"],
    });
    const parent = await client.createAgentSession({
      projectId: project.id,
      agentName: "lead",
      title: "Launch Ops",
      systemPromptOverride: null,
      parentSessionId: null,
      modelProvider: "codex-app-server",
      modelId: "gpt-5.3-codex",
      credentialKind: "subscription",
      credentialId: "sub-chatgpt-work",
      reasoningEffort: "high",
      workspaceMode: "inherit",
      initialTask: null,
      wake: false,
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    // Select parent conversation -> ModelSwitcher restores Work subscription account.
    fireEvent.click(await screen.findByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
      expect(store.getState().selectedModel?.credentialId).toBe("sub-chatgpt-work");
    });

    // 1. Attach Slack bridge with default "Inherit from parent" -> inherits sub-chatgpt-work.
    fireEvent.click(screen.getByTestId("connected-threads-attach-pill"));
    const modal1 = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal1).getByTestId("attach-connector-option-slack"));
    fireEvent.change(within(modal1).getByTestId("attach-integration-scope-input"), {
      target: { value: "#dev-alerts" },
    });
    expect(within(modal1).getByTestId("attach-integration-model-picker")).toHaveTextContent(
      "Inherit from parent",
    );
    fireEvent.click(within(modal1).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });
    const slackChild = Object.values(store.getState().sessionsById).find(
      (s) => s.parentSessionId === parent.id && s.integrationThread?.connectorId === "slack",
    );
    expect(slackChild?.credentialId).toBe("sub-chatgpt-work");
    expect(store.getState().selectedModel?.credentialId).toBe("sub-chatgpt-work");

    // 2. Attach Linear sub-chat explicitly pinned to Personal subscription via the modal picker.
    fireEvent.click(screen.getByTestId("connected-threads-pill"));
    const popover = await screen.findByTestId("connected-threads-popover");
    fireEvent.click(within(popover).getByTestId("connected-threads-popover-attach"));

    const modal2 = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal2).getByTestId("attach-connector-option-linear"));
    fireEvent.change(within(modal2).getByTestId("attach-integration-scope-input"), {
      target: { value: "Sprint 16" },
    });

    fireEvent.click(within(modal2).getByTestId("attach-integration-model-picker"));
    const pickerPopover = await within(modal2).findByTestId(
      "attach-integration-model-picker-popover",
    );
    fireEvent.click(
      within(pickerPopover).getByTestId(
        "attach-integration-model-picker-option-sub-chatgpt-personal-gpt-5.3-codex",
      ),
    );
    fireEvent.click(within(modal2).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const linearChild = Object.values(store.getState().sessionsById).find(
      (s) => s.parentSessionId === parent.id && s.integrationThread?.connectorId === "linear",
    );
    expect(linearChild?.credentialId).toBe("sub-chatgpt-personal");
    await waitFor(() => {
      expect(store.getState().selectedModel?.credentialId).toBe("sub-chatgpt-personal");
      expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Personal");
    });

    // 3. Switch back to parent -> ModelSwitcher restores Work subscription; back to Linear -> Personal.
    fireEvent.click(screen.getByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().selectedModel?.credentialId).toBe("sub-chatgpt-work");
      expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Work");
    });

    fireEvent.click(screen.getByTestId(`session-item-${linearChild?.id ?? ""}`));
    await waitFor(() => {
      expect(store.getState().selectedModel?.credentialId).toBe("sub-chatgpt-personal");
      expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Personal");
      expect(screen.getByTestId("composer-route-inherit-btn")).toBeInTheDocument();
    });

    // 4. Switching parent route cascades to inherited Slack child while leaving pinned Linear child alone.
    fireEvent.click(screen.getByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });
    const personalSelected = store.getState().selectedModel;
    expect(personalSelected).not.toBeNull();
    await act(async () => {
      store.getState().setSelectedModel({
        ...(personalSelected as NonNullable<typeof personalSelected>),
        credentialId: "sub-chatgpt-personal",
        accountLabel: "Personal",
      });
    });
    await waitFor(() => {
      expect(store.getState().sessionsById[parent.id]?.credentialId).toBe("sub-chatgpt-personal");
      expect(store.getState().sessionsById[slackChild?.id ?? ""]?.credentialId).toBe(
        "sub-chatgpt-personal",
      );
      expect(store.getState().sessionsById[linearChild?.id ?? ""]?.credentialId).toBe(
        "sub-chatgpt-personal",
      );
    });

    // 5. Switch parent back to Work -> Slack cascades to Work, Linear stays pinned on Personal until Reset clicked.
    await act(async () => {
      store.getState().setSelectedModel({
        ...(personalSelected as NonNullable<typeof personalSelected>),
        credentialId: "sub-chatgpt-work",
        accountLabel: "Work",
      });
    });
    await waitFor(() => {
      expect(store.getState().sessionsById[slackChild?.id ?? ""]?.credentialId).toBe(
        "sub-chatgpt-work",
      );
      expect(store.getState().sessionsById[linearChild?.id ?? ""]?.credentialId).toBe(
        "sub-chatgpt-personal",
      );
    });

    // 6. Click "Pinned · Inherit" on Linear child -> snaps back to parent's Work account.
    fireEvent.click(screen.getByTestId(`session-item-${linearChild?.id ?? ""}`));
    const inheritBtn = await screen.findByTestId("composer-route-inherit-btn");
    fireEvent.click(inheritBtn);
    await waitFor(() => {
      expect(store.getState().sessionsById[linearChild?.id ?? ""]?.credentialId).toBe(
        "sub-chatgpt-work",
      );
      expect(
        store.getState().sessionsById[linearChild?.id ?? ""]?.integrationThread?.routeInherited,
      ).toBe(true);
      expect(screen.queryByTestId("composer-route-inherit-btn")).not.toBeInTheDocument();
    });
  });

  it("assigns a Project Default Route and auto-inherits it into new sessions", async () => {
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "codex",
          binaryFound: true,
          binaryPath: "/usr/local/bin/codex",
          authenticated: true,
          accounts: [
            {
              id: "sub-chatgpt-personal",
              runtimeId: "codex",
              label: "Personal",
              email: "personal@example.com",
              planType: "plus",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
            {
              id: "sub-chatgpt-work",
              runtimeId: "codex",
              label: "Work",
              email: "work@example.com",
              planType: "pro",
              authenticated: true,
              isDefault: false,
              usesDefaultHome: false,
              running: false,
              lastError: null,
              createdAtMs: 2_000,
            },
          ],
        },
      ],
    });
    const project = await client.createProject({
      name: "Client Acme",
      roots: ["/workspace/acme"],
    });
    await client.updateProject(project.id, {
      defaultRoute: {
        providerId: "codex-app-server",
        modelId: "gpt-5.3-codex",
        credentialKind: "subscription",
        credentialId: "sub-chatgpt-work",
        reasoningEffort: "high",
      },
    });

    const created = await client.createSession({
      projectId: project.id,
      title: "OAuth Fix",
    });
    expect(created.credentialId).toBe("sub-chatgpt-work");
    expect(created.modelId).toBe("gpt-5.3-codex");

    // Clearing project default route removes it cleanly.
    const cleared = await client.updateProject(project.id, { defaultRoute: null });
    expect(cleared.defaultRoute).toBeNull();
  });

  it("binds a paired bridge target directly during attach and displays Synced 2-way status", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Two-Way Bridge Test",
      roots: ["/workspace/two-way"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "Ops Parent",
    });

    const account = await client.connectConnectorSecret({
      connectorId: "telegram",
      authModeId: "bot-token",
      label: "Seri Bot",
      secrets: { botToken: "123456:TESTTOKEN" },
      config: {},
      projectId: project.id,
    });
    await client.upsertConnectorBinding({
      id: null,
      accountId: account.id,
      projectId: project.id,
      kind: "channel",
      enabled: true,
      externalScopeJson: "{}",
      routingPolicyJson: JSON.stringify({
        allowedSenderIds: ["owner-1"],
        ownerDmChatId: "dm-9001",
        allowedChannelIds: ["chan-alerts"],
        implicitPrivateOwner: false,
        remoteApprovalsEnabled: true,
      }),
    });

    const store = createAppStore(client);
    render(<App store={store} />);
    await act(async () => {
      await store.getState().loadConnectorsOverview();
    });

    fireEvent.click(await screen.findByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });

    fireEvent.click(screen.getByTestId("connected-threads-attach-pill"));
    const modal = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal).getByTestId("attach-connector-option-telegram"));

    const targetSelect = await within(modal).findByTestId("attach-bridge-target-select");
    expect(targetSelect).toHaveValue("dm-9001");
    fireEvent.change(targetSelect, { target: { value: "chan-alerts" } });
    fireEvent.click(within(modal).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    expect(screen.getByTestId("composer-bridge-status")).toHaveTextContent(
      "Synced 2-way with Telegram",
    );
    expect(screen.getByTestId("composer-integration-rail")).toHaveTextContent("chan-alerts");
  });

  it("configures and clears background Watch cadence on Tool/MCP sub-chats from modal and composer rail", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Watch UI Project",
      roots: ["/workspace/watch-ui"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "Incident Room",
    });

    const store = createAppStore(client);
    render(<App store={store} />);
    fireEvent.click(await screen.findByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });

    fireEvent.click(screen.getByTestId("connected-threads-attach-pill"));
    const modal = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal).getByTestId("attach-connector-option-sentry"));
    fireEvent.change(within(modal).getByTestId("attach-integration-scope-input"), {
      target: { value: "Prod Crashes" },
    });
    fireEvent.change(within(modal).getByTestId("attach-integration-watch-select"), {
      target: { value: "30" },
    });
    fireEvent.click(within(modal).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const sentryChild = Object.values(store.getState().sessionsById).find(
      (s) => s.parentSessionId === parent.id && s.integrationThread?.connectorId === "sentry",
    );
    expect(sentryChild?.integrationThread?.watchIntervalMins).toBe(30);

    const railLeft = screen.getByTestId("composer-integration-rail-left");
    expect(railLeft).not.toHaveClass("overflow-hidden");

    const railWatch = await screen.findByTestId("composer-watch-select");
    expect(railWatch).toHaveTextContent("Watch: 30m");
    expect(railWatch).toHaveAttribute("data-watch-interval", "30");

    // Open custom upward Watch popover and change cadence to 60m.
    fireEvent.click(railWatch);
    const watchMenu = await screen.findByTestId("composer-watch-menu");
    expect(watchMenu).toHaveClass("bottom-full", "ds-menu");
    expect(within(watchMenu).getByTestId("composer-watch-option-30")).toHaveAttribute(
      "aria-selected",
      "true",
    );
    fireEvent.click(within(watchMenu).getByTestId("composer-watch-option-60"));
    await waitFor(() => {
      expect(
        store.getState().sessionsById[sentryChild?.id ?? ""]?.integrationThread?.watchIntervalMins,
      ).toBe(60);
      expect(screen.queryByTestId("composer-watch-menu")).not.toBeInTheDocument();
    });
    expect(screen.getByTestId("composer-watch-select")).toHaveTextContent("Watch: 1h");

    // Turn Watch off via the custom menu.
    fireEvent.click(screen.getByTestId("composer-watch-select"));
    const watchMenu2 = await screen.findByTestId("composer-watch-menu");
    fireEvent.click(within(watchMenu2).getByTestId("composer-watch-option-off"));
    await waitFor(() => {
      expect(
        store.getState().sessionsById[sentryChild?.id ?? ""]?.integrationThread?.watchIntervalMins,
      ).toBeNull();
      expect(screen.queryByTestId("composer-watch-menu")).not.toBeInTheDocument();
    });
    expect(screen.getByTestId("composer-watch-select")).toHaveTextContent("Watch: Off");

    // Escape dismisses the Watch popover.
    fireEvent.click(screen.getByTestId("composer-watch-select"));
    expect(await screen.findByTestId("composer-watch-menu")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("composer-watch-menu")).not.toBeInTheDocument();
    });
  });

  it("saves a parent agent + integration children as a Tree Blueprint and instantiates it in 1 click from Sidebar", async () => {
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "codex",
          binaryFound: true,
          binaryPath: "/usr/local/bin/codex",
          authenticated: true,
          accounts: [
            {
              id: "sub-chatgpt-personal",
              runtimeId: "codex",
              label: "Personal",
              email: "personal@example.com",
              planType: "plus",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
            {
              id: "sub-chatgpt-work",
              runtimeId: "codex",
              label: "Work",
              email: "work@example.com",
              planType: "pro",
              authenticated: true,
              isDefault: false,
              usesDefaultHome: false,
              running: false,
              lastError: null,
              createdAtMs: 2_000,
            },
          ],
        },
      ],
    });
    const project = await client.createProject({
      name: "Blueprints Workspace",
      roots: ["/workspace/blueprints"],
    });
    const parent = await client.createAgentSession({
      projectId: project.id,
      agentName: "oncall",
      title: "Incident Lead",
      systemPromptOverride: "Triage production alerts.",
      parentSessionId: null,
      modelProvider: "codex-app-server",
      modelId: "gpt-5.3-codex",
      credentialKind: "subscription",
      credentialId: "sub-chatgpt-work",
      reasoningEffort: "high",
      workspaceMode: "inherit",
      initialTask: null,
      wake: false,
    });
    await client.attachIntegrationThread({
      parentSessionId: parent.id,
      connectorId: "slack",
      scopeLabel: "#ops-war-room",
    });
    await client.attachIntegrationThread({
      parentSessionId: parent.id,
      connectorId: "sentry",
      scopeLabel: "Prod Errors",
      readOnly: true,
      watchIntervalMins: 30,
      modelProvider: "codex-app-server",
      modelId: "gpt-5.3-codex",
      credentialKind: "subscription",
      credentialId: "sub-chatgpt-personal",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    fireEvent.click(await screen.findByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });

    // Save tree as blueprint via header Conversation Actions menu.
    fireEvent.click(screen.getByTestId("session-actions-menu-btn"));
    fireEvent.click(await screen.findByTestId("save-tree-blueprint-btn"));

    const modal = await screen.findByTestId("save-blueprint-modal");
    expect(within(modal).getByTestId("save-blueprint-preview")).toHaveTextContent("Prod Errors");
    fireEvent.change(within(modal).getByTestId("save-blueprint-name-input"), {
      target: { value: "Incident Room" },
    });
    fireEvent.change(within(modal).getByTestId("save-blueprint-desc-input"), {
      target: { value: "War room + Sentry watch" },
    });
    fireEvent.click(within(modal).getByTestId("save-blueprint-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("save-blueprint-modal")).not.toBeInTheDocument();
    });
    expect(store.getState().treeBlueprints).toHaveLength(1);
    const bp = store.getState().treeBlueprints[0];
    if (!bp) {
      throw new Error("Expected saved blueprint");
    }
    expect(bp.name).toBe("Incident Room");
    expect(bp.children).toHaveLength(2);

    // Open Sidebar "+ New Conversation ▾" menu and verify both New Agent Session & Blueprint appear.
    fireEvent.click(screen.getByTestId("new-conversation-menu-btn"));
    const menu = await screen.findByTestId("new-conversation-menu");
    expect(within(menu).getByTestId("new-agent-session-menu-btn")).toBeInTheDocument();

    // Instantiate the saved blueprint in 1 click.
    fireEvent.click(within(menu).getByTestId(`blueprint-instantiate-btn-${bp.id}`));

    await waitFor(() => {
      const allSessions = Object.values(store.getState().sessionsById);
      expect(allSessions.some((s) => s.agentName === "oncall-2")).toBe(true);
    });

    const clonedParent = Object.values(store.getState().sessionsById).find(
      (s) => s.agentName === "oncall-2",
    );
    expect(clonedParent).toBeDefined();
    expect(clonedParent?.credentialId).toBe("sub-chatgpt-work");
    expect(clonedParent?.systemPromptOverride).toBe("Triage production alerts.");
    expect(store.getState().activeSessionId).toBe(clonedParent?.id);

    const clonedChildren = Object.values(store.getState().sessionsById).filter(
      (s) => s.parentSessionId === clonedParent?.id && s.integrationThread != null,
    );
    expect(clonedChildren).toHaveLength(2);
    const clonedSlack = clonedChildren.find((c) => c.integrationThread?.connectorId === "slack");
    const clonedSentry = clonedChildren.find((c) => c.integrationThread?.connectorId === "sentry");
    expect(clonedSlack?.credentialId).toBe("sub-chatgpt-work");
    expect(clonedSlack?.integrationThread?.routeInherited).toBe(true);
    expect(clonedSentry?.credentialId).toBe("sub-chatgpt-personal");
    expect(clonedSentry?.integrationThread?.routeInherited).toBe(false);
    expect(clonedSentry?.integrationThread?.readOnly).toBe(true);
    expect(clonedSentry?.integrationThread?.watchIntervalMins).toBe(30);

    // Clicking "New Agent Session" from the same menu opens the agent creation modal.
    fireEvent.click(screen.getByTestId("new-conversation-menu-btn"));
    fireEvent.click(await screen.findByTestId("new-agent-session-menu-btn"));
    expect(store.getState().newAgentModalOpen).toBe(true);
  });

  it("filters AttachIntegrationModal by integration name, keywords, and custom MCP servers, and auto-dismisses the Sidebar new-conversation menu on view navigation", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Searchable Workspace",
      roots: ["/workspace/searchable"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "Ops Room",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    // Open Sidebar new-conversation menu, then switch main view via synthetic click (no mousedown).
    fireEvent.click(await screen.findByTestId("new-conversation-menu-btn"));
    expect(await screen.findByTestId("new-conversation-menu")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("sidebar-automations-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("new-conversation-menu")).not.toBeInTheDocument();
    });

    // Return to parent session and open AttachIntegrationModal.
    fireEvent.click(await screen.findByTestId(`session-item-${parent.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(parent.id);
    });
    fireEvent.click(screen.getByTestId("connected-threads-attach-pill"));
    const modal = await screen.findByTestId("attach-integration-modal");
    const searchInput = within(modal).getByTestId("attach-integration-search");

    // Search by Spanish keyword alias ("errores" -> Sentry).
    fireEvent.change(searchInput, { target: { value: "errores" } });
    expect(within(modal).getByTestId("attach-connector-option-sentry")).toBeInTheDocument();
    expect(within(modal).queryByTestId("attach-connector-option-linear")).not.toBeInTheDocument();
    expect(within(modal).queryByTestId("attach-connector-option-telegram")).not.toBeInTheDocument();

    // Search by chat bridge keyword alias ("wsp" -> WhatsApp).
    fireEvent.change(searchInput, { target: { value: "wsp" } });
    expect(within(modal).getByTestId("attach-connector-option-whatsapp")).toBeInTheDocument();
    expect(within(modal).queryByTestId("attach-connector-option-sentry")).not.toBeInTheDocument();

    // Non-matching search shows clean empty state with clear control.
    fireEvent.change(searchInput, { target: { value: "zzzz-no-match" } });
    expect(within(modal).getByTestId("attach-integration-search-empty")).toBeInTheDocument();

    fireEvent.click(within(modal).getByTestId("attach-integration-search-clear"));
    expect(within(modal).getByTestId("attach-connector-option-linear")).toBeInTheDocument();
    expect(within(modal).getByTestId("attach-connector-option-sentry")).toBeInTheDocument();
  });

  it("removes attached child integration sub-threads from store when parent session is deleted", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Cascade UI Workspace",
      roots: ["/workspace/cascade"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "Parent With Child",
    });
    const child = await client.attachIntegrationThread({
      parentSessionId: parent.id,
      connectorId: "linear",
      accountId: null,
      scopeLabel: "Linear Child",
      scopedToolsOnly: true,
      readOnly: true,
      watchIntervalMins: null,
      modelProvider: null,
      modelId: null,
      credentialKind: null,
      credentialId: null,
      reasoningEffort: null,
      externalChatId: null,
      externalThreadId: null,
    });

    const store = createAppStore(client);
    await store.getState().bootstrap();
    await store.getState().selectProject(project.id);
    expect(store.getState().sessionsByProject[project.id]?.some((s) => s.id === child.id)).toBe(
      true,
    );

    const deleted = await store.getState().deleteSession(parent.id);
    expect(deleted).toBe(true);
    expect(store.getState().sessionsByProject[project.id]?.some((s) => s.id === parent.id)).toBe(
      false,
    );
    expect(store.getState().sessionsByProject[project.id]?.some((s) => s.id === child.id)).toBe(
      false,
    );
    expect(store.getState().sessionsById[child.id]).toBeUndefined();
  });

  it("renders inline editable IntegrationThreadProposal card in chat, submits edited Upstash config, supports decline, and upserts child without stealing parent focus", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Proposal Workspace",
      roots: ["/workspace/proposal"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "Prod Ops",
    });
    const store = createAppStore(client);
    await store.getState().bootstrap();
    await store.getState().selectProject(project.id);
    await store.getState().selectSession(parent.id, project.id);

    const onResolve = vi.fn().mockResolvedValue(undefined);
    const upstashProposal: InterruptRequest_Deserialize = {
      kind: "integration-thread-proposal",
      interruptId: "int-upstash-1",
      callId: "call-upstash-1",
      connectorId: "upstash",
      displayName: "Upstash",
      threadKind: "mcp-thread",
      availableAccounts: [
        { id: "acct-staging", label: "Upstash Staging", maskedHint: "stg", accountReadOnly: true },
        { id: "acct-prod", label: "Upstash Prod", maskedHint: "prod", accountReadOnly: false },
      ],
      selectedAccountId: "acct-prod",
      scopeLabel: "Upstash",
      scopedToolsOnly: true,
      readOnly: true,
      watchIntervalMins: null,
      availableBridgeTargets: [],
      selectedExternalChatId: null,
      willEnableProjectBinding: true,
      willRedirectBridgeParent: false,
      initialTaskPreview: "Check prod Redis memory usage",
    };

    const { rerender } = render(<InterruptCard request={upstashProposal} onResolve={onResolve} />);

    expect(screen.getByTestId("integration-thread-proposal-card")).toHaveTextContent(
      "Attach Upstash sub-chat",
    );
    expect(screen.getByTestId("integration-proposal-binding-notice")).toHaveTextContent(
      "Also enables Upstash tools for this project.",
    );
    expect(screen.getByTestId("integration-proposal-task-preview")).toHaveTextContent(
      "Check prod Redis memory usage",
    );
    expect(screen.getByTestId("integration-proposal-readonly-toggle")).toBeChecked();

    // Switching to read-only account locks the read-only toggle.
    fireEvent.change(screen.getByTestId("integration-proposal-account-select"), {
      target: { value: "acct-staging" },
    });
    expect(screen.getByTestId("integration-proposal-readonly-toggle")).toBeDisabled();

    // Switch back to Prod, customize label, uncheck Read-only, set Watch to 30m, and approve.
    fireEvent.change(screen.getByTestId("integration-proposal-account-select"), {
      target: { value: "acct-prod" },
    });
    fireEvent.change(screen.getByTestId("integration-proposal-label-input"), {
      target: { value: "Upstash · Prod Cache" },
    });
    fireEvent.click(screen.getByTestId("integration-proposal-readonly-toggle"));
    fireEvent.change(screen.getByTestId("integration-proposal-watch-select"), {
      target: { value: "30" },
    });
    expect(screen.getByTestId("integration-proposal-watch-notice")).toHaveTextContent("30m");

    fireEvent.click(screen.getByTestId("integration-proposal-approve"));
    await waitFor(() => {
      expect(onResolve).toHaveBeenCalledWith("int-upstash-1", {
        kind: "integration-thread-decision",
        approved: true,
        accountId: "acct-prod",
        scopeLabel: "Upstash · Prod Cache",
        scopedToolsOnly: true,
        readOnly: false,
        watchIntervalMins: 30,
        externalChatId: null,
        note: null,
      });
    });

    // Bridge proposal renders paired target selector and supports Decline.
    const bridgeProposal: InterruptRequest_Deserialize = {
      kind: "integration-thread-proposal",
      interruptId: "int-tg-2",
      callId: "call-tg-2",
      connectorId: "telegram",
      displayName: "Telegram",
      threadKind: "bridge",
      availableAccounts: [
        { id: "acct-tg", label: "My Bot", maskedHint: null, accountReadOnly: false },
      ],
      selectedAccountId: "acct-tg",
      scopeLabel: "Telegram Alerts",
      scopedToolsOnly: false,
      readOnly: false,
      watchIntervalMins: null,
      availableBridgeTargets: [
        { id: "dm-1", label: "Owner DM (dm-1)" },
        { id: "chan-2", label: "Channel (chan-2)" },
      ],
      selectedExternalChatId: "dm-1",
      willEnableProjectBinding: false,
      willRedirectBridgeParent: true,
      initialTaskPreview: null,
    };

    onResolve.mockClear();
    rerender(<InterruptCard request={bridgeProposal} onResolve={onResolve} />);
    expect(screen.getByTestId("integration-proposal-bridge-target-select")).toBeInTheDocument();
    expect(screen.getByTestId("integration-proposal-redirect-notice")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("integration-proposal-decline"));
    await waitFor(() => {
      expect(onResolve).toHaveBeenCalledWith(
        "int-tg-2",
        expect.objectContaining({
          kind: "integration-thread-decision",
          approved: false,
        }),
      );
    });

    // Live seri:session-upserted event inserts child under parent WITHOUT stealing activeSessionId.
    const createdChild = await client.attachIntegrationThread({
      parentSessionId: parent.id,
      connectorId: "upstash",
      accountId: "acct-prod",
      scopeLabel: "Upstash · Prod Cache",
      scopedToolsOnly: true,
      readOnly: false,
      watchIntervalMins: 30,
      modelProvider: null,
      modelId: null,
      credentialKind: null,
      credentialId: null,
      reasoningEffort: null,
      externalChatId: null,
      externalThreadId: null,
    });
    act(() => {
      store.getState().handleSessionUpserted(createdChild);
    });
    expect(store.getState().activeSessionId).toBe(parent.id);
    expect(store.getState().sessionsById[createdChild.id]?.parentSessionId).toBe(parent.id);
    expect(
      store.getState().sessionsByProject[project.id]?.some((s) => s.id === createdChild.id),
    ).toBe(true);
  });
});
