import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

afterEach(() => {
  cleanup();
});

function configuredModelSeed() {
  return {
    providerKeys: {
      anthropic: "sk-ant-test-key-1234567890",
    },
  };
}

describe("Unified Queued Messages and Early Steering", () => {
  it("queues messages while working, supports collapse/edit/delete, and auto-sends FIFO when turn ends", async () => {
    const sentPrompts: string[] = [];
    let releaseFirstTurn: (() => void) | null = null;

    const client = createPreviewClient({
      ...configuredModelSeed(),
      sendChatResponder: async (input, onEvent) => {
        sentPrompts.push(input.text);
        if (sentPrompts.length === 1) {
          onEvent({ type: "text-delta", text: "Working on first task..." });
          await new Promise<void>((resolve) => {
            releaseFirstTurn = resolve;
          });
          onEvent({
            type: "done",
            reason: "no-tool-call",
            totalUsage: {
              inputTokens: 10,
              outputTokens: 10,
              cacheReadTokens: 0,
              cacheWriteTokens: 0,
            },
            totalCost: { amountUsd: 0.001, status: "estimated", source: "catalog" },
          });
          return { assistantText: "First task complete." };
        }
        onEvent({ type: "text-delta", text: `Handled: ${input.text}` });
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: {
            inputTokens: 10,
            outputTokens: 10,
            cacheReadTokens: 0,
            cacheWriteTokens: 0,
          },
          totalCost: { amountUsd: 0.001, status: "estimated", source: "catalog" },
        });
        return { assistantText: `Handled: ${input.text}` };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    fireEvent.change(input, { target: { value: "Deploy static og png" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
    });

    // Queue 2 messages while agent is working
    fireEvent.change(input, { target: { value: "avisame coomk quedo cuando termine" } });
    fireEvent.click(screen.getByTestId("chat-queue-btn"));

    expect(await screen.findByTestId("queued-messages-tray")).toBeInTheDocument();
    expect(screen.getByTestId("queued-messages-count")).toHaveTextContent("1");
    expect(screen.getByTestId("queued-messages-status")).toHaveTextContent(
      "Sends after agent finishes working",
    );

    fireEvent.change(input, { target: { value: "second queued item" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => {
      expect(screen.getByTestId("queued-messages-count")).toHaveTextContent("2");
    });

    // Collapse & expand tray
    fireEvent.click(screen.getByTestId("queued-messages-toggle"));
    expect(screen.queryByTestId("queued-messages-list")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("queued-messages-toggle"));
    expect(screen.getByTestId("queued-messages-list")).toBeInTheDocument();

    // Edit first queued message inline
    const sid = store.getState().activeSessionId;
    expect(sid).toBeTruthy();
    const queuedList = sid ? (store.getState().queuedMessagesBySession[sid] ?? []) : [];
    const [firstMsg, secondMsg] = queuedList;
    expect(firstMsg).toBeDefined();
    expect(secondMsg).toBeDefined();
    if (!firstMsg || !secondMsg) {
      throw new Error("Expected two queued messages");
    }
    fireEvent.click(screen.getByTestId(`queued-msg-edit-${firstMsg.id}`));
    const editInput = screen.getByTestId(`queued-msg-edit-input-${firstMsg.id}`);
    fireEvent.change(editInput, { target: { value: "avisame como quedo cuando termine" } });
    fireEvent.keyDown(editInput, { key: "Enter" });

    await waitFor(() => {
      expect(screen.getByTestId(`queued-message-item-${firstMsg.id}`)).toHaveTextContent(
        "avisame como quedo cuando termine",
      );
    });

    // Delete second queued message
    fireEvent.click(screen.getByTestId(`queued-msg-delete-${secondMsg.id}`));
    await waitFor(() => {
      expect(screen.getByTestId("queued-messages-count")).toHaveTextContent("1");
    });

    // Release first turn -> edited queued message auto-sends FIFO
    await act(async () => {
      releaseFirstTurn?.();
    });

    await waitFor(() => {
      expect(sentPrompts).toEqual(["Deploy static og png", "avisame como quedo cuando termine"]);
      expect(screen.queryByTestId("queued-messages-tray")).not.toBeInTheDocument();
    });
  });

  it("shows running background task status in the queue tray header", async () => {
    const client = createPreviewClient({
      ...configuredModelSeed(),
      sessions: [
        {
          id: "sess-bg",
          projectId: "general",
          parentSessionId: null,
          forkFromSeq: null,
          title: "Live check",
          modelProvider: "anthropic",
          modelId: "claude-sonnet-4-6",
          credentialKind: "api-key",
          credentialId: null,
          reasoningEffort: "medium",
          runtimeKind: "native",
          acpAgentId: null,
          acpSessionId: null,
          agentName: null,
          systemPromptOverride: null,
          agentState: "working",
          unreadMailCount: 0,
          workspaceMode: "inherit",
          worktreePath: null,
          worktreeBranch: null,
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
      backgroundProcesses: [
        {
          id: "bg-1",
          sessionId: "sess-bg",
          projectId: "general",
          label: "45s timer",
          command: "sleep 45",
          workingDir: "/workspace",
          status: "running",
          exitCode: null,
          startedAtMs: Date.now() - 2_000,
          finishedAtMs: null,
          outputBytes: 0,
          tailPreview: "",
        },
      ],
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    fireEvent.change(input, { target: { value: "Check result after timer" } });
    fireEvent.keyDown(input, { key: "Enter" });

    expect(await screen.findByTestId("queued-messages-tray")).toBeInTheDocument();
    expect(screen.getByTestId("queued-messages-status")).toHaveTextContent(
      "Waiting on 1 background task: 45s timer",
    );
  });

  it("injects early-steered messages mid-turn without aborting ongoing work", async () => {
    const steeredTexts: string[] = [];
    let releaseTurn: (() => void) | null = null;

    const client = createPreviewClient({
      ...configuredModelSeed(),
      onEarlySteer: (_sid, msg) => {
        steeredTexts.push(msg.text);
      },
      sendChatResponder: async (_input, onEvent) => {
        onEvent({ type: "text-delta", text: "Halfway through task A..." });
        await new Promise<void>((resolve) => {
          releaseTurn = resolve;
        });
        onEvent({ type: "text-delta", text: "Finished both task A and task B." });
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: {
            inputTokens: 15,
            outputTokens: 20,
            cacheReadTokens: 0,
            cacheWriteTokens: 0,
          },
          totalCost: { amountUsd: 0.002, status: "estimated", source: "catalog" },
        });
        return { assistantText: "Finished both task A and task B." };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    fireEvent.change(input, { target: { value: "Task A" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
    });

    fireEvent.change(input, { target: { value: "Also run Task B in parallel" } });
    fireEvent.keyDown(input, { key: "Enter" });

    const tray = await screen.findByTestId("queued-messages-tray");
    expect(tray).toBeInTheDocument();

    const sid = store.getState().activeSessionId;
    const queuedItem = sid ? store.getState().queuedMessagesBySession[sid]?.[0] : undefined;
    expect(queuedItem).toBeDefined();
    if (!queuedItem) {
      throw new Error("Expected queued item");
    }
    fireEvent.click(screen.getByTestId(`queued-msg-send-early-${queuedItem.id}`));

    await waitFor(() => {
      expect(steeredTexts).toEqual(["Also run Task B in parallel"]);
      expect(screen.queryByTestId("queued-messages-tray")).not.toBeInTheDocument();
      expect(screen.getByTestId("injected-user-bubble")).toHaveTextContent(
        "Also run Task B in parallel",
      );
      expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
    });

    await act(async () => {
      releaseTurn?.();
    });

    await waitFor(() => {
      expect(screen.queryByTestId("chat-stop-btn")).not.toBeInTheDocument();
    });
  });

  it("pauses queue on Stop instead of auto-firing, and allows manual send afterwards", async () => {
    const sentPrompts: string[] = [];

    const client = createPreviewClient({
      ...configuredModelSeed(),
      sendChatResponder: async (input, onEvent, signal) => {
        sentPrompts.push(input.text);
        if (sentPrompts.length === 1) {
          await new Promise<void>((resolve) => {
            signal.addEventListener("abort", () => resolve(), { once: true });
          });
          onEvent({
            type: "done",
            reason: "aborted",
            totalUsage: {
              inputTokens: 5,
              outputTokens: 0,
              cacheReadTokens: 0,
              cacheWriteTokens: 0,
            },
            totalCost: { amountUsd: 0, status: "estimated", source: "catalog" },
          });
          return { assistantText: "", cancelled: true };
        }
        onEvent({
          type: "done",
          reason: "no-tool-call",
          totalUsage: { inputTokens: 5, outputTokens: 5, cacheReadTokens: 0, cacheWriteTokens: 0 },
          totalCost: { amountUsd: 0, status: "estimated", source: "catalog" },
        });
        return { assistantText: "Sent after pause." };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    const input = await screen.findByTestId("chat-input");
    fireEvent.change(input, { target: { value: "Long task" } });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("chat-stop-btn")).toBeInTheDocument();
    });

    fireEvent.change(input, { target: { value: "Queued follow-up" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(await screen.findByTestId("queued-messages-tray")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("chat-stop-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("chat-stop-btn")).not.toBeInTheDocument();
      expect(screen.getByTestId("queued-messages-status")).toHaveTextContent("Paused");
    });
    expect(sentPrompts).toEqual(["Long task"]);

    const sid = store.getState().activeSessionId;
    const pausedItem = sid ? store.getState().queuedMessagesBySession[sid]?.[0] : undefined;
    expect(pausedItem).toBeDefined();
    if (!pausedItem) {
      throw new Error("Expected paused queued item");
    }
    fireEvent.click(screen.getByTestId(`queued-msg-send-early-${pausedItem.id}`));

    await waitFor(() => {
      expect(sentPrompts).toEqual(["Long task", "Queued follow-up"]);
      expect(screen.queryByTestId("queued-messages-tray")).not.toBeInTheDocument();
    });
  });
});
