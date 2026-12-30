import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

beforeEach(() => {
  window.localStorage.clear();
  window.sessionStorage.clear();
});

afterEach(() => {
  cleanup();
});

describe("Composer draft persistence across chat switches & Sidebar pencil indicator", () => {
  it("preserves unsent draft text per conversation when switching chats and displays a pencil icon in Sidebar", async () => {
    const client = createPreviewClient();
    const first = await client.createSession({
      projectId: GENERAL_PROJECT_ID,
      title: "UI Integration For Bots",
    });
    const second = await client.createSession({
      projectId: GENERAL_PROJECT_ID,
      title: "Release Checklist",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    // Select first conversation and type an unsent draft
    const firstRow = await screen.findByTestId(`session-item-${first.id}`);
    fireEvent.click(firstRow);
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(first.id);
    });

    const input = await screen.findByTestId("chat-input");
    fireEvent.change(input, { target: { value: "Drafting hotfix checklist for sidebar..." } });
    expect(input).toHaveValue("Drafting hotfix checklist for sidebar...");

    // While active, no redundant pencil icon on the selected row
    expect(screen.queryByTestId(`session-draft-indicator-${first.id}`)).not.toBeInTheDocument();

    // Switch to second conversation -> input clears for second chat, first row shows pencil icon
    fireEvent.click(screen.getByTestId(`session-item-${second.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(second.id);
      expect(screen.getByTestId("chat-input")).toHaveValue("");
    });
    expect(screen.getByTestId(`session-draft-indicator-${first.id}`)).toBeInTheDocument();

    // Type a different draft in second conversation
    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "Verify CI green" } });

    // Switch back to first conversation -> restores exact draft text & second now shows pencil
    fireEvent.click(screen.getByTestId(`session-item-${first.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(first.id);
      expect(screen.getByTestId("chat-input")).toHaveValue(
        "Drafting hotfix checklist for sidebar...",
      );
    });
    expect(screen.queryByTestId(`session-draft-indicator-${first.id}`)).not.toBeInTheDocument();
    expect(screen.getByTestId(`session-draft-indicator-${second.id}`)).toBeInTheDocument();

    // Clearing the first draft removes its indicator even after switching away
    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "" } });
    fireEvent.click(screen.getByTestId(`session-item-${second.id}`));
    await waitFor(() => {
      expect(store.getState().activeSessionId).toBe(second.id);
    });
    expect(screen.queryByTestId(`session-draft-indicator-${first.id}`)).not.toBeInTheDocument();
    expect(screen.getByTestId("chat-input")).toHaveValue("Verify CI green");
  });
});
