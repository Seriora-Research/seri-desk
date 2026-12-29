import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("Phase 15 Swarm Mode — /swarm slash, mailbox feed, sidebar nesting, Split View & apply", () => {
  it("configures Swarm defaults via /swarm, launches parallel workers, nests children in Sidebar, and applies", async () => {
    const client = createPreviewClient({
      providerKeys: {
        openai: "sk-test-openai",
      },
      projects: [
        {
          id: "proj-swarm",
          name: "Swarm Repo",
          kind: "workspace",
          roots: ["/workspace/swarm"],
          archived: false,
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });

    await act(async () => {
      await store.getState().selectProject("proj-swarm");
    });

    // Bare /swarm opens the defaults configurator modal.
    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "/swarm" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    expect(await screen.findByTestId("swarm-modal")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("swarm-workers-3"));
    fireEvent.change(screen.getByTestId("swarm-verify-input"), {
      target: { value: "pnpm test" },
    });
    fireEvent.click(screen.getByTestId("swarm-save-defaults-btn"));

    await waitFor(() => {
      expect(store.getState().swarmDefaults?.maxWorkers).toBe(3);
    });

    fireEvent.change(screen.getByTestId("swarm-prompt-input"), {
      target: { value: "Build OAuth backend, UI, and tests" },
    });
    fireEvent.click(screen.getByTestId("swarm-launch-btn"));

    expect(await screen.findByTestId("swarm-inline-panel")).toBeInTheDocument();
    expect(screen.getByTestId("swarm-worker-row-backend")).toBeInTheDocument();
    expect(screen.getByTestId("swarm-worker-row-ui")).toBeInTheDocument();
    expect(screen.getByTestId("swarm-worker-row-tests")).toBeInTheDocument();
    expect(screen.getByTestId("swarm-coordination-feed")).toBeInTheDocument();

    // Child worker sessions are collapsed cleanly under the Swarm parent in Sidebar (zero clutter!).
    const swarmSessionId = store.getState().activeSessionId;
    expect(swarmSessionId).not.toBeNull();
    if (swarmSessionId) {
      const toggleBtn = await screen.findByTestId(`swarm-workers-toggle-${swarmSessionId}`);
      expect(toggleBtn.textContent).toContain("3 workers");
      expect(screen.queryByTestId(`swarm-workers-list-${swarmSessionId}`)).toBeNull();
      fireEvent.click(toggleBtn);
      expect(await screen.findByTestId(`swarm-workers-list-${swarmSessionId}`)).toBeInTheDocument();
    }

    // 1-click Split View opens a worker session alongside the Swarm chat.
    fireEvent.click(screen.getByTestId("swarm-worker-split-backend"));
    await waitFor(() => {
      expect(store.getState().splitSessionId).not.toBeNull();
    });

    // Inspect diff & Apply Swarm.
    fireEvent.click(screen.getByTestId("swarm-inspect-diff-btn"));
    fireEvent.click(screen.getByTestId("swarm-apply-btn"));

    await waitFor(() => {
      expect(swarmSessionId && store.getState().swarmRunsBySession[swarmSessionId]?.applied).toBe(
        true,
      );
    });

    // Clicking Defaults from SwarmInlinePanel opens defaults-only mode (no task prompt or launch button).
    fireEvent.click(screen.getByTestId("swarm-defaults-btn"));
    expect(await screen.findByTestId("swarm-modal")).toBeInTheDocument();
    expect(screen.queryByTestId("swarm-prompt-input")).not.toBeInTheDocument();
    expect(screen.queryByTestId("swarm-launch-btn")).not.toBeInTheDocument();
    expect(screen.getByTestId("swarm-save-defaults-btn")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByTestId("swarm-modal")).not.toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("swarm-discard-btn"));
    const discardDialog = await screen.findByTestId("discard-swarm-dialog");
    expect(discardDialog).toHaveTextContent("Discard Swarm Run");
    expect(screen.getByTestId("swarm-inline-panel")).toBeInTheDocument();

    fireEvent.click(within(discardDialog).getByTestId("confirm-dialog-cancel"));
    expect(screen.queryByTestId("discard-swarm-dialog")).not.toBeInTheDocument();
    expect(screen.getByTestId("swarm-inline-panel")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("swarm-discard-btn"));
    const confirmDiscardDialog = await screen.findByTestId("discard-swarm-dialog");
    fireEvent.click(within(confirmDiscardDialog).getByTestId("confirm-dialog-confirm"));
    await waitFor(() => {
      expect(screen.queryByTestId("swarm-inline-panel")).not.toBeInTheDocument();
    });
  });

  it("launches 1-step via /swarm <task> and routes @worker mid-run steering into mailbox feed", async () => {
    const client = createPreviewClient({
      providerKeys: {
        openai: "sk-test-openai",
      },
      projects: [
        {
          id: "proj-swarm-quick",
          name: "Quick Swarm",
          kind: "workspace",
          roots: ["/workspace/quick-swarm"],
          archived: false,
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });

    await act(async () => {
      await store.getState().selectProject("proj-swarm-quick");
    });

    fireEvent.change(screen.getByTestId("chat-input"), {
      target: { value: "/swarm Refactor billing module across API and UI" },
    });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    expect(await screen.findByTestId("swarm-inline-panel")).toBeInTheDocument();
    const sid = store.getState().activeSessionId;
    expect(sid).not.toBeNull();

    // Put Swarm in active running state and send @ui steering note via composer.
    if (sid) {
      const current = store.getState().swarmRunsBySession[sid];
      if (current) {
        act(() => {
          store.setState({
            swarmRunsBySession: {
              ...store.getState().swarmRunsBySession,
              [sid]: { ...current, status: "running" },
            },
          });
        });
      }
    }

    fireEvent.change(screen.getByTestId("chat-input"), {
      target: { value: "@ui Keep the invoice table borderless" },
    });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    expect(await screen.findByTestId("queued-messages-tray")).toBeInTheDocument();
    expect(screen.getByTestId("queued-messages-tray").textContent).toContain("@ui");
    expect(screen.getByTestId("queued-messages-tray").textContent).toContain(
      "Keep the invoice table borderless",
    );

    const earlyBtn = screen.getByRole("button", { name: "Send early" });
    fireEvent.click(earlyBtn);

    await waitFor(() => {
      expect(screen.getByTestId("swarm-coordination-feed").textContent).toContain(
        "Keep the invoice table borderless",
      );
    });
  });
});
