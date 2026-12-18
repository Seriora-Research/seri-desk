import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { MessageBubble } from "./MessageBubble";

afterEach(() => {
  cleanup();
});

describe("Durable recovery status pill and timeline divider", () => {
  it("stays hidden when there are no interrupted tasks", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("recovery-status-pill")).not.toBeInTheDocument();
    expect(screen.queryByTestId("wake-lock-pill")).not.toBeInTheDocument();
  });

  it("shows interrupted task pill, supports 1-click resume and dismiss, and renders wake-lock badge", async () => {
    const client = createPreviewClient({
      recoveryTasks: [
        {
          id: "turn:session-1",
          kind: "chat-turn",
          sessionId: "session-1",
          projectId: "general",
          sessionTitle: "Refactor parser",
          summary: "Update parser error handling",
          status: "needs-confirmation",
          lastToolName: "shell",
          reason: "Interrupted during a terminal command. Confirm to continue.",
          interruptedAtMs: Date.now() - 5_000,
        },
      ],
      wakeLockActive: true,
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const pill = await screen.findByTestId("recovery-status-pill");
    expect(pill).toHaveTextContent("1 interrupted");

    fireEvent.click(pill);
    expect(await screen.findByTestId("recovery-popover")).toBeInTheDocument();
    expect(screen.getByText("Refactor parser")).toBeInTheDocument();
    expect(
      screen.getByText("Interrupted during a terminal command. Confirm to continue."),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("recovery-resume-turn:session-1"));
    await waitFor(() => {
      expect(screen.getByTestId("recovery-status-pill")).toHaveTextContent("Resuming 1");
      expect(screen.getByTestId("wake-lock-pill")).toHaveTextContent("Awake");
    });

    fireEvent.click(screen.getByTestId("recovery-dismiss-turn:session-1"));
    await waitFor(() => {
      expect(screen.queryByTestId("recovery-status-pill")).not.toBeInTheDocument();
    });
  });

  it("renders [Resumed after restart] messages as a soft monochrome timeline divider", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(
      <AppStoreContext.Provider value={store}>
        <MessageBubble
          message={{
            seq: 1,
            role: "user",
            createdAtMs: Date.now() - 10_000,
            parts: [
              {
                type: "text",
                text: "[Resumed after restart] Seri or your machine restarted while this task was in progress.",
              },
            ],
          }}
          onFork={() => {}}
          onForkAndRerun={() => {}}
        />
      </AppStoreContext.Provider>,
    );

    const divider = await screen.findByTestId("message-recovery-1");
    expect(divider).toHaveTextContent("Resumed after restart");
    expect(divider).not.toHaveTextContent("your machine restarted");
  });
});
