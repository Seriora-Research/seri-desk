import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { Sidebar } from "./Sidebar";
import { HOVER_CARD_DELAY_MS } from "./SidebarHoverCard";

afterEach(() => {
  vi.useRealTimers();
  cleanup();
});

describe("Sidebar context menus, inline rename, pin/archive/unread, Copy, and 1000ms Hover Card", () => {
  it("supports session context menu (Rename, Pin, Mark Unread/Read, Copy submenu, Fork, Split, Archive) and enforces parent-only archive on integration children", async () => {
    const clipboardSpy = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText: clipboardSpy },
      configurable: true,
    });

    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Seri Desk",
      roots: ["/workspace/seri-desk"],
    });
    const parent = await client.createSession({
      projectId: project.id,
      title: "Release Ops",
    });
    const other = await client.createSession({
      projectId: project.id,
      title: "Infra Audit",
    });
    const child = await client.attachIntegrationThread({
      parentSessionId: parent.id,
      connectorId: "telegram",
      scopeLabel: "Mark",
    });

    const store = createAppStore(client);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <Sidebar />
      </AppStoreContext.Provider>,
    );

    // Inline Rename via context menu
    fireEvent.click(screen.getByTestId(`session-menu-btn-${other.id}`));
    fireEvent.click(await screen.findByTestId("menu-rename-session"));
    const renameInput = await screen.findByTestId(`session-rename-input-${other.id}`);
    fireEvent.change(renameInput, { target: { value: "Infra Audit v2" } });
    fireEvent.keyDown(renameInput, { key: "Enter" });
    await waitFor(() => {
      expect(store.getState().sessionsById[other.id]?.title).toBe("Infra Audit v2");
    });

    // Pin conversation + Pin entire project
    fireEvent.click(screen.getByTestId(`session-menu-btn-${other.id}`));
    fireEvent.click(await screen.findByTestId("menu-pin-session"));
    await waitFor(() => {
      expect(screen.getByTestId(`session-pinned-icon-${other.id}`)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId(`session-menu-btn-${other.id}`));
    fireEvent.click(await screen.findByTestId("menu-pin-project"));
    await waitFor(() => {
      expect(screen.getByTestId(`project-pinned-icon-${project.id}`)).toBeInTheDocument();
    });

    // Mark Unread -> shows blue dot -> Mark Project as Read clears it
    fireEvent.click(screen.getByTestId(`session-menu-btn-${other.id}`));
    fireEvent.click(await screen.findByTestId("menu-toggle-read-session"));
    await waitFor(() => {
      expect(screen.getByTestId(`session-unread-dot-${other.id}`)).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId(`project-menu-btn-${project.id}`));
    fireEvent.click(await screen.findByTestId("menu-project-mark-read"));
    await waitFor(() => {
      expect(screen.queryByTestId(`session-unread-dot-${other.id}`)).not.toBeInTheDocument();
    });

    // Copy submenu copies conversation ID
    fireEvent.click(screen.getByTestId(`session-menu-btn-${other.id}`));
    fireEvent.mouseEnter(await screen.findByTestId("menu-copy-trigger"));
    fireEvent.click(await screen.findByTestId("menu-copy-conversation-id"));
    expect(clipboardSpy).toHaveBeenCalledWith(other.id);
    expect(await screen.findByTestId("sidebar-copy-toast")).toHaveTextContent(
      "Copied Conversation ID",
    );

    // Integration child menu has NO Archive and NO Pin This Conversation
    fireEvent.click(screen.getByTestId(`session-menu-btn-${child.id}`));
    await screen.findByTestId(`session-context-menu-${child.id}`);
    expect(screen.queryByTestId("menu-archive-session")).not.toBeInTheDocument();
    expect(screen.queryByTestId("menu-pin-session")).not.toBeInTheDocument();
    expect(screen.getByTestId("menu-delete-session")).toHaveTextContent("Detach & Delete");
    fireEvent.keyDown(window, { key: "Escape" });

    // Archiving parent hides both parent and its integration child from active list
    fireEvent.click(screen.getByTestId(`session-menu-btn-${parent.id}`));
    fireEvent.click(await screen.findByTestId("menu-archive-session"));
    await waitFor(() => {
      expect(screen.queryByTestId(`session-item-${parent.id}`)).not.toBeInTheDocument();
      expect(screen.queryByTestId(`session-item-${child.id}`)).not.toBeInTheDocument();
    });
  });

  it("shows the hover status card after exactly 1000ms with project, updated time, and live task count", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Google Collab Research",
      roots: ["/workspace/collab"],
    });
    const session = await client.createSession({
      projectId: project.id,
      title: "Analizar Repositorio Parametro Golfo",
    });

    const store = createAppStore(client);
    await store.getState().bootstrap();
    store.setState((state) => ({
      subagentsBySession: {
        ...state.subagentsBySession,
        [session.id]: [
          {
            subagentId: "sub-1",
            role: "researcher",
            status: "started",
            summary: "scan",
            usage: { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0 },
            cost: {
              amountUsd: null,
              status: "unknown",
              source: "test",
            },
          },
          {
            subagentId: "sub-2",
            role: "verifier",
            status: "started",
            summary: "test",
            usage: { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0 },
            cost: {
              amountUsd: null,
              status: "unknown",
              source: "test",
            },
          },
        ],
      },
    }));

    vi.useFakeTimers();
    render(
      <AppStoreContext.Provider value={store}>
        <Sidebar />
      </AppStoreContext.Provider>,
    );

    const rowItem = screen.getByTestId(`session-item-${session.id}`).closest("li");
    expect(rowItem).toBeTruthy();

    fireEvent.mouseEnter(rowItem as HTMLElement);
    act(() => {
      vi.advanceTimersByTime(HOVER_CARD_DELAY_MS - 100);
    });
    expect(screen.queryByTestId(`sidebar-hover-card-${session.id}`)).not.toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(100);
    });
    const card = screen.getByTestId(`sidebar-hover-card-${session.id}`);
    expect(card).toHaveTextContent("Analizar Repositorio Parametro Golfo");
    expect(card).toHaveTextContent("Google Collab Research");
    expect(card).toHaveTextContent(/Updated /i);
    expect(card).toHaveTextContent("2 tasks running");

    fireEvent.mouseLeave(rowItem as HTMLElement);
    expect(screen.queryByTestId(`sidebar-hover-card-${session.id}`)).not.toBeInTheDocument();
  });

  it("keeps the full session row highlighted when hovering the right-side action buttons and matches selected overlay surface", async () => {
    const client = createPreviewClient();
    const first = await client.createSession({
      projectId: "general",
      title: "Selected conversation",
    });
    const second = await client.createSession({
      projectId: "general",
      title: "Buscar vuelos baratos Buenos Aires",
    });

    const store = createAppStore(client);
    await store.getState().bootstrap();
    await store.getState().selectSession(first.id, "general");

    render(
      <AppStoreContext.Provider value={store}>
        <Sidebar />
      </AppStoreContext.Provider>,
    );

    const unselectedBtn = screen.getByTestId(`session-item-${second.id}`);
    expect(unselectedBtn).toHaveClass(
      "group-hover:bg-[var(--ds-bg-hover)]",
      "group-hover:text-[var(--ds-text-primary)]",
      "group-focus-within:bg-[var(--ds-bg-hover)]",
    );
    expect(unselectedBtn).not.toHaveClass("hover:bg-[var(--ds-bg-hover)]");

    const unselectedActions = screen.getByTestId(`session-actions-${second.id}`);
    expect(unselectedActions).toHaveClass("inset-y-0", "right-0", "bg-[var(--ds-bg-hover)]");

    const selectedActions = screen.getByTestId(`session-actions-${first.id}`);
    expect(selectedActions).toHaveClass("bg-[var(--ds-bg-selected)]");
  });
});
