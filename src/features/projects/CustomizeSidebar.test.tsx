import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { Sidebar } from "./Sidebar";

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  cleanup();
});

describe("Customize Sidebar (Group By, Sort By, Filters, Archived Only, Mark All as Read)", () => {
  it("switches Group By (Project / None / Status), Sort By (Alphabetical / Manual Order), Filters, Archived Only, and Mark All as Read", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "Seri Desk",
      roots: ["/workspace/seri-desk"],
    });
    const zebra = await client.createSession({ projectId: project.id, title: "Zebra Deploy" });
    const alpha = await client.createSession({ projectId: project.id, title: "Alpha Spec" });
    const archived = await client.createSession({ projectId: project.id, title: "Old Sprint" });
    const genUnread = await client.createSession({
      projectId: GENERAL_PROJECT_ID,
      title: "General Follow-up",
    });

    await client.updateSessionMetadata(archived.id, { archived: true });
    await client.updateSessionMetadata(zebra.id, { markedUnread: true });
    await client.updateSessionMetadata(genUnread.id, { markedUnread: true });

    const store = createAppStore(client);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <Sidebar />
      </AppStoreContext.Provider>,
    );

    // Default Project view hides archived session
    expect(screen.getByTestId(`session-item-${zebra.id}`)).toBeInTheDocument();
    expect(screen.getByTestId(`session-item-${alpha.id}`)).toBeInTheDocument();
    expect(screen.queryByTestId(`session-item-${archived.id}`)).not.toBeInTheDocument();

    // Sort By -> Alphabetical puts Alpha Spec before Zebra Deploy
    fireEvent.click(screen.getByTestId("customize-sidebar-btn"));
    fireEvent.mouseEnter(await screen.findByTestId("customize-sort-trigger"));
    fireEvent.click(await screen.findByTestId("customize-sort-alphabetical"));

    const projectList = screen.getByTestId(`project-sessions-${project.id}`);
    const itemsAlpha = within(projectList)
      .getAllByRole("button")
      .filter((el) => el.getAttribute("data-testid")?.startsWith("session-item-"))
      .map((el) => el.getAttribute("data-testid"));
    expect(itemsAlpha).toEqual([`session-item-${alpha.id}`, `session-item-${zebra.id}`]);

    // Group By -> Status separates Unread vs Idle
    fireEvent.click(screen.getByTestId("customize-sidebar-btn"));
    fireEvent.mouseEnter(await screen.findByTestId("customize-group-trigger"));
    fireEvent.click(await screen.findByTestId("customize-group-status"));

    const unreadGroup = await screen.findByTestId("sidebar-status-group-unread");
    expect(within(unreadGroup).getByTestId(`session-item-${zebra.id}`)).toBeInTheDocument();
    expect(within(unreadGroup).getByTestId(`session-item-${genUnread.id}`)).toBeInTheDocument();
    const idleGroup = screen.getByTestId("sidebar-status-group-idle");
    expect(within(idleGroup).getByTestId(`session-item-${alpha.id}`)).toBeInTheDocument();

    // Group By -> None (Flat) renders all active conversations in one flat list
    fireEvent.click(screen.getByTestId("customize-sidebar-btn"));
    fireEvent.mouseEnter(await screen.findByTestId("customize-group-trigger"));
    fireEvent.click(await screen.findByTestId("customize-group-none"));
    const flatList = await screen.findByTestId("sidebar-flat-list");
    expect(within(flatList).getByTestId(`session-item-${zebra.id}`)).toBeInTheDocument();
    expect(within(flatList).getByTestId(`session-item-${genUnread.id}`)).toBeInTheDocument();

    // Advanced -> Mark All as Read clears unread across ALL projects
    fireEvent.click(screen.getByTestId("customize-sidebar-btn"));
    fireEvent.click(await screen.findByTestId("customize-advanced-toggle"));
    fireEvent.click(await screen.findByTestId("customize-mark-all-read"));
    await waitFor(() => {
      expect(store.getState().sessionsById[zebra.id]?.markedUnread).toBe(false);
      expect(store.getState().sessionsById[genUnread.id]?.markedUnread).toBe(false);
    });

    // Archived Only toggle switches list to show ONLY archived sessions
    fireEvent.click(screen.getByTestId("customize-sidebar-btn"));
    fireEvent.click(await screen.findByTestId("customize-archived-only-toggle"));
    await waitFor(() => {
      expect(screen.getByTestId("sidebar-archived-banner")).toBeInTheDocument();
      expect(screen.getByTestId(`session-item-${archived.id}`)).toBeInTheDocument();
      expect(screen.queryByTestId(`session-item-${alpha.id}`)).not.toBeInTheDocument();
    });

    // Exit Archived Only restores normal list
    fireEvent.click(screen.getByTestId("sidebar-exit-archived-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("sidebar-archived-banner")).not.toBeInTheDocument();
      expect(screen.getByTestId(`session-item-${alpha.id}`)).toBeInTheDocument();
    });
  });

  it("supports drag-and-drop manual reordering when Sort By is Manual Order", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({ name: "Reorder Lab", roots: [] });
    const first = await client.createSession({ projectId: project.id, title: "First" });
    const second = await client.createSession({ projectId: project.id, title: "Second" });

    const store = createAppStore(client);
    await store.getState().bootstrap();

    render(
      <AppStoreContext.Provider value={store}>
        <Sidebar />
      </AppStoreContext.Provider>,
    );

    fireEvent.click(screen.getByTestId("customize-sidebar-btn"));
    fireEvent.mouseEnter(await screen.findByTestId("customize-sort-trigger"));
    fireEvent.click(await screen.findByTestId("customize-sort-manual"));

    const firstBtn = screen.getByTestId(`session-item-${first.id}`);
    const secondBtn = screen.getByTestId(`session-item-${second.id}`);
    expect(firstBtn).toHaveAttribute("draggable", "true");

    fireEvent.dragStart(firstBtn);
    fireEvent.dragOver(secondBtn);
    fireEvent.drop(secondBtn);
    fireEvent.dragEnd(firstBtn);

    await waitFor(() => {
      expect(store.getState().sessionsById[first.id]?.sortOrder).toBe(0);
      expect(store.getState().sessionsById[second.id]?.sortOrder).toBe(1);
    });
  });
});
