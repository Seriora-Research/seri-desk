import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

afterEach(() => {
  cleanup();
});

describe("Live background processes pill and popover", () => {
  it("stays hidden when no background processes exist", async () => {
    const client = createPreviewClient();
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("bg-processes-pill")).not.toBeInTheDocument();
  });

  it("shows live running pill, expands logs, stops, and dismisses cleanly", async () => {
    const client = createPreviewClient({
      backgroundProcesses: [
        {
          id: "bg-1",
          sessionId: "session-1",
          projectId: "general",
          label: "Cargo build",
          command: "cargo build --release",
          workingDir: "/workspace",
          status: "running",
          exitCode: null,
          startedAtMs: Date.now() - 4_000,
          finishedAtMs: null,
          outputBytes: 128,
          tailPreview: "Compiling seri-core v0.1.0-beta.9",
        },
      ],
      wakeLockActive: true,
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    const pill = await screen.findByTestId("bg-processes-pill");
    expect(pill).toHaveTextContent("1 running");
    expect(screen.getByTestId("wake-lock-pill")).toHaveTextContent("Awake");

    fireEvent.click(pill);
    expect(await screen.findByTestId("bg-processes-popover")).toBeInTheDocument();
    expect(screen.getByText("Cargo build")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("bg-proc-logs-btn-bg-1"));
    const logs = await screen.findByTestId("bg-proc-logs-bg-1");
    expect(logs).toHaveTextContent("Compiling seri-core v0.1.0-beta.9");

    fireEvent.click(screen.getByTestId("bg-proc-stop-bg-1"));
    await waitFor(() => {
      expect(screen.getByTestId("bg-processes-pill")).toHaveTextContent("1 task");
    });

    fireEvent.click(screen.getByTestId("bg-proc-dismiss-bg-1"));
    await waitFor(() => {
      expect(screen.queryByTestId("bg-processes-pill")).not.toBeInTheDocument();
    });
  });
});
