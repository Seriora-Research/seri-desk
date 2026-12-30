import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App, handleTrayCheckForUpdates } from "./App";
import type { Project, SessionSummary } from "./bindings/tauri";
import { type DesktopClient, GENERAL_PROJECT_ID } from "./lib/ipc";
import { createPreviewClient } from "./lib/previewClient";
import { createAppStore, getLiveStreamStore } from "./stores/appStore";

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
    roots: ["/work/seri-desk"],
    archived: false,
    createdAtMs: 2_000,
    updatedAtMs: 2_000,
    ...overrides,
  };
}

describe("App desktop shell", () => {
  it("bootstraps with General project and hides Preview badge in desktop runtime", async () => {
    const previewClient = createPreviewClient({
      appInfo: { name: "Seri", version: "0.1.0", platform: "windows" },
    });
    const desktopClient: DesktopClient = { ...previewClient, mode: "desktop" };
    const store = createAppStore(desktopClient);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });
    expect(screen.getByTestId("sidebar-projects-toggle")).toBeInTheDocument();
    expect(screen.getByTestId("sidebar-conversations-toggle")).toBeInTheDocument();
    expect(screen.queryByTestId("search-input")).not.toBeInTheDocument();
    expect(screen.queryByText("Preview")).not.toBeInTheDocument();
  });

  it("creates a workspace project with picked and manual roots and switches to it", async () => {
    const client = createPreviewClient({
      pickFoldersResult: ["/repos/seri-desk"],
    });
    const store = createAppStore(client);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });

    fireEvent.click(screen.getByTestId("new-project-btn"));
    const modal = await screen.findByTestId("new-project-modal");

    fireEvent.click(within(modal).getByTestId("new-project-manual-toggle"));
    fireEvent.change(within(modal).getByTestId("project-name-input"), {
      target: { value: "Seri Core" },
    });
    fireEvent.click(within(modal).getByRole("button", { name: /add folder/i }));

    await waitFor(() => {
      expect(within(modal).getByText("/repos/seri-desk")).toBeInTheDocument();
    });

    fireEvent.change(within(modal).getByLabelText("Manual folder path"), {
      target: { value: "/repos/seri-docs" },
    });
    fireEvent.click(within(modal).getByRole("button", { name: /^add$/i }));
    expect(within(modal).getByText("/repos/seri-docs")).toBeInTheDocument();

    fireEvent.click(within(modal).getByTestId("create-project-submit"));

    await waitFor(() => {
      expect(screen.queryByTestId("new-project-modal")).not.toBeInTheDocument();
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("Seri Core");
    });
    expect(screen.getByText("/repos/seri-desk")).toBeInTheDocument();
    expect(screen.getByText("/repos/seri-docs")).toBeInTheDocument();
    expect(screen.getByTestId("sidebar-projects-list")).toHaveTextContent("Seri Core");

    fireEvent.click(screen.getByTestId("sidebar-conversations-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });
  });

  it("starts lazy draft conversations without creating empty sessions, creates on first message with contextual title, and deletes sessions", async () => {
    const client = createPreviewClient({
      providerKeys: {
        anthropic: "sk-ant-test-key-1234567890",
      },
      sessions: [
        makeSession({
          id: "sess-init",
          projectId: GENERAL_PROJECT_ID,
          title: "Initial thread",
          updatedAtMs: 5_000,
        }),
      ],
      generateSessionTitleResponder: () => "SQLite WAL Lock Debugging",
    });
    const store = createAppStore(client);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Initial thread");
    });

    // Clicking New Conversation repeatedly must never persist empty sessions.
    fireEvent.click(screen.getByTestId("new-session-btn"));
    fireEvent.click(screen.getByTestId("new-session-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("active-session-title")).not.toBeInTheDocument();
      expect(screen.getByTestId("chat-empty-state")).toBeInTheDocument();
      expect(screen.getByTestId("chat-center-spacer").className).toContain("flex-[1.15_1_0%]");
    });
    expect(store.getState().sessionsByProject[GENERAL_PROJECT_ID]).toHaveLength(1);

    // Sending the first message lazily creates the session, transitions the composer down, and refines its title.
    const input = screen.getByTestId("chat-input");
    fireEvent.change(input, {
      target: { value: "Hola, podes revisar por qué se traba SQLite con WAL?" },
    });
    fireEvent.keyDown(input, { key: "Enter" });

    await waitFor(() => {
      expect(screen.getByTestId("chat-center-spacer").className).toContain("flex-[0_0_0px]");
      expect(screen.getByTestId("active-session-title")).toHaveTextContent(
        "SQLite WAL Lock Debugging",
      );
    });
    expect(store.getState().sessionsByProject[GENERAL_PROJECT_ID]).toHaveLength(2);

    const sessionList = screen.getByTestId("session-list");
    fireEvent.click(within(sessionList).getByRole("button", { name: "Initial thread" }));
    expect(screen.getByTestId("active-session-title")).toHaveTextContent("Initial thread");

    fireEvent.click(within(sessionList).getByTestId("session-menu-btn-sess-init"));
    fireEvent.click(await screen.findByTestId("menu-delete-session"));

    const deleteDialog = await screen.findByTestId("delete-conversation-dialog");
    expect(deleteDialog).toHaveTextContent("Delete Conversation");
    expect(deleteDialog).toHaveTextContent(/Initial thread.*cannot be undone/i);
    expect(within(sessionList).getByRole("button", { name: "Initial thread" })).toBeInTheDocument();

    fireEvent.click(within(deleteDialog).getByTestId("confirm-dialog-cancel"));
    expect(screen.queryByTestId("delete-conversation-dialog")).not.toBeInTheDocument();
    expect(within(sessionList).getByRole("button", { name: "Initial thread" })).toBeInTheDocument();

    fireEvent.click(within(sessionList).getByTestId("session-menu-btn-sess-init"));
    fireEvent.click(await screen.findByTestId("menu-delete-session"));
    const confirmDeleteDialog = await screen.findByTestId("delete-conversation-dialog");
    fireEvent.click(within(confirmDeleteDialog).getByTestId("confirm-dialog-confirm"));

    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Initial thread" })).not.toBeInTheDocument();
      expect(screen.getByTestId("active-session-title")).toHaveTextContent(
        "SQLite WAL Lock Debugging",
      );
    });
  });

  it("runs debounced FTS5 search and opens the clicked session hit", async () => {
    const client = createPreviewClient({
      sessions: [
        makeSession({
          id: "sess-a",
          projectId: GENERAL_PROJECT_ID,
          title: "Architecture notes",
          updatedAtMs: 3_000,
        }),
        makeSession({
          id: "sess-b",
          projectId: GENERAL_PROJECT_ID,
          title: "SQLite setup",
          updatedAtMs: 1_000,
        }),
      ],
      messages: [
        {
          sessionId: "sess-b",
          projectId: GENERAL_PROJECT_ID,
          seq: 1,
          text: "Enable FTS5 external content triggers for fast search",
        },
      ],
    });
    const store = createAppStore(client);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Architecture notes");
    });

    fireEvent.click(screen.getByTestId("command-palette-trigger"));
    const palette = await screen.findByTestId("command-palette");
    fireEvent.change(within(palette).getByTestId("command-palette-input"), {
      target: { value: "FTS5" },
    });

    await waitFor(() => {
      expect(within(palette).getByText("SQLite setup")).toBeInTheDocument();
      expect(within(palette).getByText(/external content triggers/i)).toBeInTheDocument();
    });

    fireEvent.click(within(palette).getByText("SQLite setup"));

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("SQLite setup");
    });
  });

  it("manages projects in Settings, protects General, and navigates to Pending Review", async () => {
    const client = createPreviewClient({
      projects: [makeWorkspace({ id: "proj-alpha", name: "Alpha", roots: ["/work/alpha"] })],
    });
    const store = createAppStore(client);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const modal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(modal).getByTestId("settings-nav-projects"));

    const generalRow = await within(modal).findByTestId("project-settings-row-general");
    expect(within(generalRow).getByRole("button", { name: "Archive General" })).toBeDisabled();
    expect(within(generalRow).getByRole("button", { name: "Delete General" })).toBeDisabled();

    const alphaRow = within(modal).getByTestId("project-settings-row-proj-alpha");
    fireEvent.click(within(alphaRow).getByRole("button", { name: "Rename Alpha" }));
    fireEvent.change(within(alphaRow).getByLabelText("Rename Alpha"), {
      target: { value: "Alpha v2" },
    });
    fireEvent.click(within(alphaRow).getByRole("button", { name: "Save project name" }));

    await waitFor(() => {
      expect(within(alphaRow).getByText("Alpha v2")).toBeInTheDocument();
    });

    expect(
      within(alphaRow).queryByLabelText("Add folder path to Alpha v2"),
    ).not.toBeInTheDocument();
    fireEvent.click(within(alphaRow).getByRole("button", { name: /enter path manually/i }));
    fireEvent.change(within(alphaRow).getByLabelText("Add folder path to Alpha v2"), {
      target: { value: "/work/beta" },
    });
    fireEvent.click(within(alphaRow).getByRole("button", { name: /^add$/i }));
    await waitFor(() => {
      expect(within(alphaRow).getByText("/work/beta")).toBeInTheDocument();
    });

    fireEvent.click(within(alphaRow).getByRole("button", { name: "Remove root /work/alpha" }));
    await waitFor(() => {
      expect(within(alphaRow).queryByText("/work/alpha")).not.toBeInTheDocument();
    });

    fireEvent.click(within(alphaRow).getByRole("button", { name: "Archive Alpha v2" }));
    await waitFor(() => {
      expect(
        within(modal).queryByTestId("project-settings-row-proj-alpha"),
      ).not.toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("show-archived-toggle"));
    await waitFor(() => {
      expect(within(modal).getByTestId("project-settings-row-proj-alpha")).toBeInTheDocument();
    });

    const restoredRow = within(modal).getByTestId("project-settings-row-proj-alpha");
    fireEvent.click(within(restoredRow).getByRole("button", { name: "Delete Alpha v2" }));
    expect(within(restoredRow).getByText("Deletes project and its chats.")).toBeInTheDocument();
    fireEvent.click(within(restoredRow).getByRole("button", { name: "Confirm delete Alpha v2" }));

    await waitFor(() => {
      expect(
        within(modal).queryByTestId("project-settings-row-proj-alpha"),
      ).not.toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("settings-nav-review"));
    await waitFor(() => {
      expect(within(modal).getByTestId("review-inbox-settings")).toBeInTheDocument();
      expect(within(modal).getByText(/All caught up\./i)).toBeInTheDocument();
    });

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("settings-modal")).not.toBeInTheDocument();
    });
  });

  it("collapses sidebar into an icon rail, toggles projects tree, and supports shortcuts", async () => {
    const client = createPreviewClient({
      projects: [makeWorkspace({ id: "proj-seri", name: "seri-desk", roots: ["/work/seri-desk"] })],
      sessions: [
        makeSession({
          id: "sess-seri",
          projectId: "proj-seri",
          title: "Desktop polish",
          updatedAtMs: 5_000,
        }),
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
      expect(screen.getByTestId("project-sessions-proj-seri")).toHaveTextContent("Desktop polish");
    });

    // Collapse the whole Projects section and expand again.
    fireEvent.click(screen.getByTestId("sidebar-projects-toggle"));
    expect(screen.queryByTestId("sidebar-projects-list")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("sidebar-projects-toggle"));
    expect(screen.getByTestId("sidebar-projects-list")).toBeInTheDocument();

    // Collapse sidebar into Icon Rail (keeps icons visible instead of hiding completely).
    fireEvent.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    expect(screen.queryByTestId("workspace-sidebar")).not.toBeInTheDocument();
    expect(screen.getByTestId("sidebar-icon-rail")).toBeInTheDocument();
    expect(screen.getByTestId("reopen-sidebar-btn")).toBeInTheDocument();
    expect(screen.getByTestId("settings-btn")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("reopen-sidebar-btn"));
    expect(screen.getByTestId("workspace-sidebar")).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    expect(screen.getByTestId("sidebar-icon-rail")).toBeInTheDocument();

    fireEvent.keyDown(window, { key: ",", ctrlKey: true });
    expect(await screen.findByTestId("settings-modal")).toBeInTheDocument();
  });

  it("renders custom borderless titlebar controls and navigates conversation history back and forward", async () => {
    const client = createPreviewClient({
      sessions: [
        makeSession({
          id: "sess-1",
          projectId: GENERAL_PROJECT_ID,
          title: "First thread",
          updatedAtMs: 5_000,
        }),
        makeSession({
          id: "sess-2",
          projectId: GENERAL_PROJECT_ID,
          title: "Second thread",
          updatedAtMs: 3_000,
        }),
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("First thread");
    });
    expect(screen.getByTestId("window-minimize-btn")).toBeInTheDocument();
    expect(screen.getByTestId("window-maximize-btn")).toBeInTheDocument();
    expect(screen.getByTestId("window-close-btn")).toBeInTheDocument();
    expect(screen.getByTestId("nav-back-btn")).toBeDisabled();
    expect(screen.getByTestId("nav-forward-btn")).toBeDisabled();

    fireEvent.click(
      within(screen.getByTestId("session-list")).getByRole("button", { name: "Second thread" }),
    );
    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Second thread");
    });
    expect(screen.getByTestId("nav-back-btn")).not.toBeDisabled();

    fireEvent.click(screen.getByTestId("nav-back-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("First thread");
    });
    expect(screen.getByTestId("nav-forward-btn")).not.toBeDisabled();

    fireEvent.click(screen.getByTestId("nav-forward-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Second thread");
    });
  });

  it("shows compact sidebar ages, animated working indicator when streaming, and relative message timestamps", async () => {
    const now = Date.now();
    const client = createPreviewClient({
      sessions: [
        makeSession({
          id: "sess-live",
          projectId: GENERAL_PROJECT_ID,
          title: "Live status thread",
          updatedAtMs: now - 2 * 86_400_000,
        }),
      ],
      messages: [
        {
          sessionId: "sess-live",
          projectId: GENERAL_PROJECT_ID,
          seq: 1,
          role: "user",
          text: "Status check",
          createdAtMs: now - 13 * 60_000,
        },
        {
          sessionId: "sess-live",
          projectId: GENERAL_PROJECT_ID,
          seq: 2,
          role: "assistant",
          text: "Everything is healthy.",
          createdAtMs: now - 12 * 60_000,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("session-age-sess-live")).toHaveTextContent("2d");
      expect(screen.getByTestId("message-time-1")).toHaveTextContent("13m ago");
      expect(screen.getByTestId("message-time-2")).toHaveTextContent("12m ago");
    });

    // Simulate active streaming turn on sess-live -> sidebar swaps timestamp for animated working icon.
    act(() => {
      getLiveStreamStore(store).getState().startSessionStream("sess-live", {
        text: "Working...",
      });
      store.setState((state) => ({
        activeStreamingSessionIds: {
          ...state.activeStreamingSessionIds,
          "sess-live": true,
        },
      }));
    });

    await waitFor(() => {
      expect(screen.getByTestId("session-working-sess-live")).toBeInTheDocument();
      expect(screen.queryByTestId("session-age-sess-live")).not.toBeInTheDocument();
    });

    fireEvent.click(
      within(screen.getByTestId("session-list")).getByTestId("session-menu-btn-sess-live"),
    );
    fireEvent.click(await screen.findByTestId("menu-delete-session"));
    const activeDeleteDialog = await screen.findByTestId("delete-conversation-dialog");
    expect(activeDeleteDialog).toHaveTextContent(/The active run will be stopped\./i);
    fireEvent.click(within(activeDeleteDialog).getByTestId("confirm-dialog-cancel"));
    expect(screen.queryByTestId("delete-conversation-dialog")).not.toBeInTheDocument();
  });

  it("opens Settings General and checks for updates when triggered from the system tray", async () => {
    const client = createPreviewClient();
    const checkSpy = vi.spyOn(client, "checkForUpdates");
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    act(() => {
      handleTrayCheckForUpdates(store);
    });

    await waitFor(() => {
      expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
      expect(store.getState().activeSettingsSection).toBe("general");
      expect(checkSpy).toHaveBeenCalledTimes(1);
    });
  });
});
