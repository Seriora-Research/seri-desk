import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import type { Project, SessionSummary } from "./bindings/tauri";
import { createPreviewClient, type DesktopClient, GENERAL_PROJECT_ID } from "./lib/ipc";
import { createAppStore } from "./stores/appStore";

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
    expect(screen.getByTestId("project-selector")).toHaveTextContent("General");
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
    const modal = screen.getByTestId("new-project-modal");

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
    expect(screen.getByTestId("project-selector")).toHaveTextContent("Seri Core");

    fireEvent.click(screen.getByTestId("project-selector"));
    fireEvent.click(screen.getByRole("menuitem", { name: "General" }));
    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });
  });

  it("creates, selects, and deletes sessions from the sidebar", async () => {
    const client = createPreviewClient({
      sessions: [
        makeSession({
          id: "sess-init",
          projectId: GENERAL_PROJECT_ID,
          title: "Initial thread",
          updatedAtMs: 5_000,
        }),
      ],
    });
    const store = createAppStore(client);

    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("Initial thread");
    });

    fireEvent.click(screen.getByTestId("new-session-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("New session");
    });

    const sessionList = screen.getByTestId("session-list");
    fireEvent.click(within(sessionList).getByRole("button", { name: "Initial thread" }));
    expect(screen.getByTestId("active-session-title")).toHaveTextContent("Initial thread");

    fireEvent.click(within(sessionList).getByRole("button", { name: "Delete Initial thread" }));

    await waitFor(() => {
      expect(screen.queryByRole("button", { name: "Initial thread" })).not.toBeInTheDocument();
      expect(screen.getByTestId("active-session-title")).toHaveTextContent("New session");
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

    fireEvent.change(screen.getByTestId("search-input"), { target: { value: "FTS5" } });

    await waitFor(() => {
      const results = screen.getByTestId("search-results");
      expect(within(results).getByText("SQLite setup")).toBeInTheDocument();
      expect(within(results).getByText(/external content triggers/i)).toBeInTheDocument();
    });

    fireEvent.click(within(screen.getByTestId("search-results")).getByRole("button"));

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
    const modal = screen.getByTestId("settings-modal");

    const generalRow = within(modal).getByTestId("project-settings-row-general");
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
    fireEvent.click(within(restoredRow).getByRole("button", { name: "Confirm delete Alpha v2" }));

    await waitFor(() => {
      expect(
        within(modal).queryByTestId("project-settings-row-proj-alpha"),
      ).not.toBeInTheDocument();
    });

    fireEvent.click(within(modal).getByTestId("settings-nav-review"));
    await waitFor(() => {
      expect(within(modal).getByTestId("review-inbox-settings")).toBeInTheDocument();
      expect(within(modal).getByText(/No pending memory or skill proposals/i)).toBeInTheDocument();
    });

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("settings-modal")).not.toBeInTheDocument();
    });
  });

  it("toggles sidebar via button and keyboard shortcuts", async () => {
    const store = createAppStore(createPreviewClient());
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("workspace-project-name")).toHaveTextContent("General");
    });

    fireEvent.click(screen.getByRole("button", { name: "Collapse sidebar" }));
    expect(screen.queryByTestId("project-selector")).not.toBeInTheDocument();
    expect(screen.getByTestId("reopen-sidebar-btn")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("reopen-sidebar-btn"));
    expect(screen.getByTestId("project-selector")).toBeInTheDocument();

    fireEvent.keyDown(window, { key: "b", ctrlKey: true });
    expect(screen.queryByTestId("project-selector")).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: ",", ctrlKey: true });
    expect(screen.getByTestId("settings-modal")).toBeInTheDocument();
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
});
