import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { Project, SessionSummary } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

function makeSession(
  overrides: Partial<SessionSummary> & { id: string; projectId: string },
): SessionSummary {
  return {
    parentSessionId: null,
    forkFromSeq: null,
    title: "Session",
    modelProvider: null,
    modelId: null,
    credentialKind: null,
    reasoningEffort: null,
    createdAtMs: 1_000,
    updatedAtMs: 1_000,
    ...overrides,
  };
}

function makeWorkspace(overrides: Partial<Project> & { id: string; name: string }): Project {
  return {
    kind: "workspace",
    roots: ["/work/core"],
    archived: false,
    createdAtMs: 2_000,
    updatedAtMs: 2_000,
    ...overrides,
  };
}

describe("CommandPalette (Ctrl+K)", () => {
  it("opens with Ctrl+K, ignores IME composition, closes on Escape, and filters actions", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });

    // Active IME composition should not toggle palette.
    fireEvent.keyDown(window, { key: "k", ctrlKey: true, isComposing: true });
    expect(screen.queryByTestId("command-palette")).not.toBeInTheDocument();

    // Ctrl+K opens palette.
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const palette = await screen.findByTestId("command-palette");
    const input = within(palette).getByTestId("command-palette-input");

    // Filter to Plan Mode and run via Enter.
    fireEvent.change(input, { target: { value: "Plan Mode" } });
    expect(
      within(palette).getByTestId("command-palette-item-action-toggle-plan-mode"),
    ).toBeInTheDocument();
    expect(
      within(palette).queryByTestId("command-palette-item-action-new-chat"),
    ).not.toBeInTheDocument();

    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(screen.queryByTestId("command-palette")).not.toBeInTheDocument();
      expect(store.getState().planMode).toBe(true);
    });

    // Re-open with Ctrl+K and close via Escape.
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    expect(await screen.findByTestId("command-palette")).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("command-palette")).not.toBeInTheDocument();
    });
  });

  it("switches projects, switches models, opens Settings sections, and triggers Undo", async () => {
    const undoSpy = vi.fn().mockResolvedValue({
      preUndoCheckpointId: "cp-pre-1",
      restored: ["src/main.rs"],
      deleted: [],
      preserved: [],
    });

    const client = createPreviewClient({
      projects: [makeWorkspace({ id: "proj-core", name: "Seri Core" })],
      sessions: [
        makeSession({
          id: "sess-1",
          projectId: GENERAL_PROJECT_ID,
          title: "Refactor pass",
          updatedAtMs: 5_000,
        }),
      ],
      providerKeys: {
        anthropic: "sk-ant-test-1234567890",
        openai: "sk-openai-test-1234567890",
      },
      checkpointsBySession: {
        "sess-1": [
          {
            id: "cp-mut-1",
            sessionId: "sess-1",
            projectId: GENERAL_PROJECT_ID,
            seq: 1,
            kind: "mutation",
            toolName: "edit_file",
            summary: "Edit src/main.rs",
            createdAtMs: 5_100,
          },
        ],
      },
      onUndoLastCheckpoint: undoSpy,
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Refactor pass");
    });

    // Trigger Undo Last Change from Ctrl+K palette.
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    let palette = await screen.findByTestId("command-palette");
    fireEvent.click(within(palette).getByTestId("command-palette-item-action-undo-last-change"));
    await waitFor(() => {
      expect(undoSpy).toHaveBeenCalledWith("sess-1");
    });

    // Switch model via palette.
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    palette = await screen.findByTestId("command-palette");
    fireEvent.change(within(palette).getByTestId("command-palette-input"), {
      target: { value: "GPT-4.1" },
    });
    fireEvent.click(within(palette).getByTestId("command-palette-item-model-openai-gpt-4.1"));
    await waitFor(() => {
      expect(store.getState().selectedModel?.modelId).toBe("gpt-4.1");
      expect(screen.getByTestId("model-switcher-btn")).toHaveTextContent("GPT-4.1");
    });

    // Switch project via palette.
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    palette = await screen.findByTestId("command-palette");
    fireEvent.change(within(palette).getByTestId("command-palette-input"), {
      target: { value: "Seri Core" },
    });
    fireEvent.click(within(palette).getByTestId("command-palette-item-project-proj-core"));
    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("Seri Core");
    });

    // Open Automations Preferences settings section via palette.
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    palette = await screen.findByTestId("command-palette");
    const input = within(palette).getByTestId("command-palette-input");
    fireEvent.change(input, { target: { value: "Automations Preferences" } });
    expect(within(palette).getAllByRole("option")).toHaveLength(1);
    fireEvent.keyDown(input, { key: "Enter" });

    const modal = await screen.findByTestId("settings-modal");
    await waitFor(() => {
      expect(within(modal).getByTestId("automations-settings")).toBeInTheDocument();
    });
  });

  it("runs debounced FTS5 history search in the palette and jumps to the matching session", async () => {
    const client = createPreviewClient({
      sessions: [
        makeSession({
          id: "sess-top",
          projectId: GENERAL_PROJECT_ID,
          title: "Daily planning",
          updatedAtMs: 5_000,
        }),
        makeSession({
          id: "sess-fts",
          projectId: GENERAL_PROJECT_ID,
          title: "Hooks digest design",
          updatedAtMs: 2_000,
        }),
      ],
      messages: [
        {
          sessionId: "sess-fts",
          projectId: GENERAL_PROJECT_ID,
          seq: 1,
          text: "Recursive SHA-256 hashing prevents silent hook tampering",
        },
      ],
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Daily planning");
    });

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const palette = await screen.findByTestId("command-palette");
    const input = within(palette).getByTestId("command-palette-input");

    fireEvent.change(input, { target: { value: "tampering" } });

    const hitItem = await within(palette).findByTestId("command-palette-item-history-sess-fts-1");
    expect(hitItem).toHaveTextContent("Hooks digest design");
    fireEvent.click(hitItem);

    await waitFor(() => {
      expect(screen.queryByTestId("command-palette")).not.toBeInTheDocument();
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Hooks digest design");
    });
  });

  it("differentiates multiple subscription and API key accounts in CommandPalette and preserves credentialId", async () => {
    const client = createPreviewClient({
      externalRuntimes: [
        {
          runtimeId: "codex",
          binaryFound: true,
          binaryPath: "/usr/local/bin/codex",
          authenticated: true,
          accounts: [
            {
              id: "sub-work",
              runtimeId: "codex",
              label: "Work",
              email: "work@example.com",
              planType: "team",
              authenticated: true,
              isDefault: true,
              usesDefaultHome: true,
              running: true,
              lastError: null,
              createdAtMs: 1_000,
            },
            {
              id: "sub-personal",
              runtimeId: "codex",
              label: "Personal",
              email: "personal@example.com",
              planType: "plus",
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
      apiKeyAccounts: [
        {
          id: "api-prod",
          providerId: "openai",
          label: "Prod",
          apiKey: "sk-openai-prod-1234567890",
          isDefault: true,
        },
      ],
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("model-switcher-btn")).toHaveAttribute(
        "data-route-kind",
        "subscription",
      );
      expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Work");
    });

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const palette = await screen.findByTestId("command-palette");
    fireEvent.change(within(palette).getByTestId("command-palette-input"), {
      target: { value: "Personal" },
    });

    const personalItem = within(palette).getByTestId(
      "command-palette-item-model-codex-app-server-gpt-5.3-codex-subscription-sub-personal",
    );
    expect(personalItem).toHaveTextContent("ChatGPT · Personal · Codex");
    fireEvent.click(personalItem);

    await waitFor(() => {
      expect(store.getState().selectedModel?.credentialKind).toBe("subscription");
      expect(store.getState().selectedModel?.credentialId).toBe("sub-personal");
      expect(screen.getByTestId("model-switcher-btn")).toHaveAttribute(
        "data-route-kind",
        "subscription",
      );
      expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Personal");
    });

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const palette2 = await screen.findByTestId("command-palette");
    fireEvent.change(within(palette2).getByTestId("command-palette-input"), {
      target: { value: "API Prod" },
    });
    const prodItem = within(palette2).getByTestId("command-palette-item-model-openai-gpt-4.1");
    expect(prodItem).toHaveTextContent("API · Prod");
    fireEvent.click(prodItem);

    await waitFor(() => {
      expect(store.getState().selectedModel?.credentialKind).toBe("apiKey");
      expect(store.getState().selectedModel?.credentialId).toBe("api-prod");
      expect(screen.getByTestId("model-switcher-btn")).toHaveAttribute(
        "data-route-kind",
        "api-key",
      );
      expect(screen.getByTestId("model-switcher-active-pill")).toHaveTextContent("Prod");
    });
  });

  it("opens in Conversations category from topbar search icon and switches categories cleanly", async () => {
    const now = Date.now();
    const client = createPreviewClient({
      projects: [makeWorkspace({ id: "proj-halo", name: "halo-competition" })],
      sessions: [
        makeSession({
          id: "sess-halo",
          projectId: "proj-halo",
          title: "Post Training Analysis",
          updatedAtMs: now - 3 * 86_400_000,
        }),
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("command-palette-trigger")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("command-palette-trigger"));
    const palette = await screen.findByTestId("command-palette");
    expect(within(palette).getByTestId("search-category-trigger")).toHaveTextContent(
      "Conversations",
    );
    const convRow = within(palette).getByTestId("command-palette-item-conversation-sess-halo");
    expect(convRow).toHaveTextContent("Post Training Analysis");
    expect(convRow).toHaveTextContent("halo-competition");
    expect(convRow).toHaveTextContent("3d");

    // Switch category dropdown to Settings and verify all 8 sections appear once.
    fireEvent.click(within(palette).getByTestId("search-category-trigger"));
    fireEvent.click(within(palette).getByTestId("search-category-option-settings"));
    expect(within(palette).getByTestId("search-category-trigger")).toHaveTextContent("Settings");
    expect(within(palette).getAllByRole("option")).toHaveLength(8);
    fireEvent.click(within(palette).getByTestId("command-palette-item-settings-extensions"));

    const modal = await screen.findByTestId("settings-modal");
    expect(await within(modal).findByTestId("extensions-settings")).toBeInTheDocument();
    expect(within(modal).getByTestId("extensions-subtab-hooks")).toBeInTheDocument();
  });

  it("enforces monotony across modes, actions, and all 8 settings sections without duplicates", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toBeInTheDocument();
    });

    // Sidebar trims top action list to New Conversation, Arena, and Automations.
    expect(screen.getByTestId("new-session-btn")).toBeInTheDocument();
    expect(screen.getByTestId("sidebar-arena-btn")).toBeInTheDocument();
    expect(screen.getByTestId("sidebar-automations-btn")).toBeInTheDocument();
    expect(screen.queryByTestId("new-agent-session-btn")).not.toBeInTheDocument();
    expect(screen.queryByTestId("sidebar-reflexes-btn")).not.toBeInTheDocument();
    expect(screen.queryByTestId("sidebar-plugins-btn")).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    const palette = await screen.findByTestId("command-palette");

    // Every mode and action appears once.
    for (const id of [
      "action-new-agent-session",
      "action-open-arena",
      "action-open-persistent",
      "action-open-swarm",
      "action-open-automations",
      "action-new-automation",
      "action-open-reflexes",
      "action-open-evolve",
      "settings-general",
      "settings-projects",
      "settings-models",
      "settings-permissions",
      "settings-review",
      "settings-automations",
      "settings-extensions",
      "settings-diagnostics",
    ]) {
      expect(within(palette).getAllByTestId(`command-palette-item-${id}`)).toHaveLength(1);
    }
    expect(
      within(palette).queryByTestId("command-palette-item-action-open-plugins"),
    ).not.toBeInTheDocument();
  });
});
