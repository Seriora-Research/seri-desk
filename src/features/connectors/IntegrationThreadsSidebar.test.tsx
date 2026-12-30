import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

afterEach(() => {
  cleanup();
});

describe("Integration sub-threads Sidebar (Rail x Spine) & Attach modal", () => {
  it("attaches MCP and bridge sub-threads via AttachIntegrationModal, renders Rail x Spine, and toggles collapse micro-dots", async () => {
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

    // Open the project section and wait for the parent conversation to appear in Sidebar.
    const parentId = parent.id;
    const attachBtn = await screen.findByTestId(`session-attach-integration-${parentId}`);
    fireEvent.click(attachBtn);

    const modal = await screen.findByTestId("attach-integration-modal");
    expect(within(modal).getByTestId("attach-connector-option-telegram")).toBeInTheDocument();
    expect(within(modal).getByTestId("attach-connector-option-linear")).toBeInTheDocument();
    expect(within(modal).getByTestId("attach-connector-option-github")).toBeInTheDocument();

    // Select Linear (MCP), set custom scope label, enable Read-only, and attach.
    fireEvent.click(within(modal).getByTestId("attach-connector-option-linear"));
    const scopeInput = within(modal).getByTestId("attach-integration-scope-input");
    fireEvent.change(scopeInput, { target: { value: "Sprint 14" } });
    fireEvent.click(within(modal).getByTestId("attach-integration-readonly-toggle"));
    fireEvent.click(within(modal).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const linearChild = Object.values(store.getState().sessionsById).find(
      (s) => s.parentSessionId === parentId && s.integrationThread?.connectorId === "linear",
    );
    expect(linearChild).toBeDefined();
    expect(linearChild?.title).toBe("Sprint 14");
    expect(linearChild?.integrationThread?.kind).toBe("mcp-thread");
    expect(linearChild?.integrationThread?.scopedToolsOnly).toBe(true);
    expect(linearChild?.integrationThread?.readOnly).toBe(true);
    expect(store.getState().activeSessionId).toBe(linearChild?.id);

    // Rail x Spine nested container and active 2px blue rail indicator appear.
    const rail = await screen.findByTestId(`integration-children-rail-${parentId}`);
    expect(within(rail).getByTestId(`session-item-${linearChild?.id}`)).toBeInTheDocument();
    expect(
      within(rail).getByTestId(`integration-rail-active-${linearChild?.id}`),
    ).toBeInTheDocument();
    expect(within(rail).getByText("RO")).toBeInTheDocument();

    // Attach a second sub-thread (Telegram bridge) under the same parent.
    fireEvent.click(screen.getByTestId(`session-attach-integration-${parentId}`));
    const modal2 = await screen.findByTestId("attach-integration-modal");
    fireEvent.click(within(modal2).getByTestId("attach-connector-option-telegram"));
    fireEvent.change(within(modal2).getByTestId("attach-integration-scope-input"), {
      target: { value: "Mark" },
    });
    expect(
      within(modal2).queryByTestId("attach-integration-scoped-toggle"),
    ).not.toBeInTheDocument();
    fireEvent.click(within(modal2).getByTestId("attach-integration-confirm-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("attach-integration-modal")).not.toBeInTheDocument();
    });

    const telegramChild = Object.values(store.getState().sessionsById).find(
      (s) => s.parentSessionId === parentId && s.integrationThread?.connectorId === "telegram",
    );
    expect(telegramChild).toBeDefined();
    expect(telegramChild?.integrationThread?.kind).toBe("bridge");
    expect(telegramChild?.integrationThread?.scopedToolsOnly).toBe(false);

    // Both children live under the parent's vertical hairline rail.
    const railAfter = screen.getByTestId(`integration-children-rail-${parentId}`);
    expect(within(railAfter).getByTestId(`session-item-${linearChild?.id}`)).toBeInTheDocument();
    expect(within(railAfter).getByTestId(`session-item-${telegramChild?.id}`)).toBeInTheDocument();
    expect(
      within(railAfter).getByTestId(`integration-rail-active-${telegramChild?.id}`),
    ).toBeInTheDocument();

    // Collapsing the parent hides the rail and reveals colored micro-dots.
    const toggleBtn = screen.getByTestId(`integration-tree-toggle-${parentId}`);
    fireEvent.click(toggleBtn);
    expect(screen.queryByTestId(`integration-children-rail-${parentId}`)).not.toBeInTheDocument();
    const dots = screen.getByTestId(`integration-collapsed-dots-${parentId}`);
    expect(dots.children).toHaveLength(2);

    // Re-expanding brings the rail back.
    fireEvent.click(toggleBtn);
    expect(screen.getByTestId(`integration-children-rail-${parentId}`)).toBeInTheDocument();
  });

  it("clears unread count via markIntegrationThreadRead when selecting an unread child thread", async () => {
    const client = createPreviewClient();
    const parent = await client.createSession({
      projectId: GENERAL_PROJECT_ID,
      title: "Ops Desk",
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const parentId = parent.id;
    await screen.findByTestId(`session-item-${parentId}`);

    const child = await act(async () =>
      store.getState().attachIntegrationThread({
        parentSessionId: parentId,
        connectorId: "slack",
        scopeLabel: "#dev-alerts",
      }),
    );
    expect(child).toBeTruthy();
    const childId = child?.id as string;

    await act(async () => {
      await store.getState().selectSession(parentId, GENERAL_PROJECT_ID);
      const currentChild = store.getState().sessionsById[childId];
      if (currentChild?.integrationThread) {
        const unreadChild = {
          ...currentChild,
          integrationThread: {
            ...currentChild.integrationThread,
            unreadCount: 3,
          },
        };
        store.setState((state) => ({
          sessionsById: { ...state.sessionsById, [childId]: unreadChild },
          sessionsByProject: {
            ...state.sessionsByProject,
            [unreadChild.projectId]: (state.sessionsByProject[unreadChild.projectId] ?? []).map(
              (s) => (s.id === childId ? unreadChild : s),
            ),
          },
        }));
      }
    });

    expect(await screen.findByTestId(`integration-unread-${childId}`)).toHaveTextContent("3");

    // Clicking the child row selects it and clears unread count automatically.
    fireEvent.click(screen.getByTestId(`session-item-${childId}`));
    await waitFor(() => {
      expect(store.getState().sessionsById[childId]?.integrationThread?.unreadCount).toBe(0);
    });
    expect(screen.queryByTestId(`integration-unread-${childId}`)).not.toBeInTheDocument();
  });
});
