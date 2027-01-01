import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { App } from "../../App";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";

describe("Phase 12 Seri Reflex UI", () => {
  it("compiles a conversation into a Reflex, saves it, runs at 0 tokens, and surfaces self-heal review patch", async () => {
    const client = createPreviewClient({
      sessions: [
        {
          id: "sess-reflex-src",
          projectId: GENERAL_PROJECT_ID,
          parentSessionId: null,
          forkFromSeq: null,
          title: "Check workspace status",
          modelProvider: null,
          modelId: null,
          credentialKind: null,
          credentialId: null,
          reasoningEffort: null,
          agentName: null,
          systemPromptOverride: null,
          workspaceMode: "inherit",
          worktreePath: null,
          worktreeBranch: null,
          agentState: "idle",
          unreadMailCount: 0,
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
      messages: [
        {
          sessionId: "sess-reflex-src",
          projectId: GENERAL_PROJECT_ID,
          seq: 1,
          role: "user",
          text: "Check git status",
        },
        {
          sessionId: "sess-reflex-src",
          projectId: GENERAL_PROJECT_ID,
          seq: 2,
          role: "assistant",
          text: "All clean.",
          parts: [
            {
              type: "toolCall",
              id: "tc-1",
              name: "shell",
              argumentsJson: JSON.stringify({ command: "git status --short" }),
            },
            {
              type: "toolResult",
              toolCallId: "tc-1",
              content: "exit_code: 0\n",
              isError: false,
              diff: null,
              mcpApp: null,
            },
          ],
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    await act(async () => {
      await store.getState().selectSession("sess-reflex-src", GENERAL_PROJECT_ID);
    });

    // Open Reflexes from Settings -> Automations and compile the active conversation.
    fireEvent.click(screen.getByTestId("settings-btn"));
    const settingsModal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(settingsModal).getByTestId("settings-nav-automations"));
    fireEvent.click(await within(settingsModal).findByTestId("automations-open-reflexes-btn"));
    expect(await screen.findByTestId("reflex-modal")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("reflex-compile-current-btn"));
    expect(await screen.findByTestId("reflex-compile-view")).toBeInTheDocument();
    expect(screen.getByTestId("compile-step-step-1")).toHaveTextContent("Run command");
    expect(screen.getByTestId("compile-step-step-1")).toHaveTextContent("git status --short");

    // Save the compiled Reflex and run it deterministically at 0 tokens.
    fireEvent.click(screen.getByTestId("reflex-save-btn"));
    expect(await screen.findByTestId("reflex-run-btn")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("reflex-run-btn"));
    const liveRun = await screen.findByTestId("reflex-live-run");
    expect(liveRun).toHaveTextContent("0 tok");
    expect(liveRun).toHaveTextContent("Verified run complete");
    // Single unified step list — never duplicated during or after a run!
    expect(screen.getAllByTestId("reflex-step-row-step-1")).toHaveLength(1);

    // Simulate a failed run -> failure reason surfaces immediately inline without needing to expand
    const savedReflex = store.getState().reflexes[0];
    if (!savedReflex) throw new Error("Expected saved Reflex");

    act(() => {
      store.getState().handleReflexRunEvent({
        type: "run-completed",
        run: {
          id: "run-failed-1",
          reflexId: savedReflex.id,
          projectId: GENERAL_PROJECT_ID,
          status: "failed",
          paramValues: {},
          stepResults: [
            {
              stepId: "step-1",
              label: "Run shell",
              toolName: "shell",
              status: "failed",
              durationMs: 42,
              tokensUsed: 0,
              healed: false,
              healReason: null,
              repairedArgumentsJson: null,
              assertionSummary: "Tool returned an error",
              outputPreview: "permission denied",
              error: "Permission denied for workspace write",
            },
          ],
          totalDurationMs: 42,
          totalTokens: 0,
          healedSteps: 0,
          patchProposalId: null,
          startedAtMs: 1,
          finishedAtMs: 43,
        },
      });
    });

    expect(screen.getByTestId("reflex-step-error-step-1")).toHaveTextContent(
      "Permission denied for workspace write",
    );

    // Simulate a live Surgical Self-Healing event with a staged patch proposal -> Review patch CTA appears.
    act(() => {
      store.getState().handleReflexRunEvent({
        type: "run-completed",
        run: {
          id: "run-healed-1",
          reflexId: savedReflex.id,
          projectId: GENERAL_PROJECT_ID,
          status: "healed",
          paramValues: {},
          stepResults: [
            {
              stepId: "step-1",
              label: "Run shell",
              toolName: "shell",
              status: "healed",
              durationMs: 95,
              tokensUsed: 42,
              healed: true,
              healReason: "Updated deprecated CLI flag",
              repairedArgumentsJson: '{"command":"git status -s"}',
              assertionSummary: "Verified (exit=0)",
              outputPreview: "ok",
              error: null,
            },
          ],
          totalDurationMs: 95,
          totalTokens: 42,
          healedSteps: 1,
          patchProposalId: "prop-reflex-1",
          startedAtMs: 1,
          finishedAtMs: 96,
        },
      });
    });

    expect(screen.getByTestId("reflex-live-run")).toHaveTextContent(
      "Completed with Surgical Self-Healing",
    );
    expect(screen.getByTestId("reflex-live-run")).toHaveTextContent("Review patch");

    fireEvent.click(screen.getByTestId("reflex-delete-btn"));
    expect(screen.getByText("Cannot be undone.")).toBeInTheDocument();
    expect(store.getState().reflexes).toHaveLength(1);
    fireEvent.keyDown(screen.getByTestId("confirm-reflex-delete-btn"), { key: "Escape" });
    expect(screen.getByTestId("reflex-modal")).toBeInTheDocument();
    expect(screen.getByTestId("reflex-delete-btn")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("reflex-delete-btn"));
    fireEvent.click(screen.getByTestId("confirm-reflex-delete-btn"));
    await waitFor(() => {
      expect(store.getState().reflexes).toHaveLength(0);
    });
  });

  it("surfaces hot workflow suggestions with compile + dismiss and supports CoW Preview apply and discard", async () => {
    const client = createPreviewClient({
      sessions: [
        {
          id: "sess-hot-1",
          projectId: GENERAL_PROJECT_ID,
          parentSessionId: null,
          forkFromSeq: null,
          title: "Run repo checks",
          modelProvider: null,
          modelId: null,
          credentialKind: null,
          credentialId: null,
          reasoningEffort: null,
          agentName: null,
          systemPromptOverride: null,
          workspaceMode: "inherit",
          worktreePath: null,
          worktreeBranch: null,
          agentState: "idle",
          unreadMailCount: 0,
          createdAtMs: 1,
          updatedAtMs: 2,
        },
      ],
      messages: [
        {
          sessionId: "sess-hot-1",
          projectId: GENERAL_PROJECT_ID,
          seq: 1,
          role: "user",
          text: "Check files and run tests",
        },
        {
          sessionId: "sess-hot-1",
          projectId: GENERAL_PROJECT_ID,
          seq: 2,
          role: "assistant",
          text: "Done.",
          parts: [
            {
              type: "toolCall",
              id: "tc-a",
              name: "read_file",
              argumentsJson: JSON.stringify({ path: "README.md" }),
            },
            {
              type: "toolResult",
              toolCallId: "tc-a",
              content: "# README",
              isError: false,
              diff: null,
              mcpApp: null,
            },
            {
              type: "toolCall",
              id: "tc-b",
              name: "write_file",
              argumentsJson: JSON.stringify({ path: "README.md", content: "# Updated" }),
            },
            {
              type: "toolResult",
              toolCallId: "tc-b",
              content: "ok",
              isError: false,
              diff: null,
              mcpApp: null,
            },
          ],
        },
      ],
      reflexSuggestions: [
        {
          signature: "rx_hot_1",
          suggestedName: "Run repo checks",
          stepCount: 2,
          occurrenceCount: 3,
          toolNames: ["read_file", "write_file"],
          sampleSessionId: "sess-hot-1",
          sampleSessionTitle: "Run repo checks",
          lastSeenMs: 2_000,
        },
        {
          signature: "rx_hot_2",
          suggestedName: "Format & test",
          stepCount: 2,
          occurrenceCount: 2,
          toolNames: ["shell", "shell"],
          sampleSessionId: "sess-hot-1",
          sampleSessionTitle: "Format & test",
          lastSeenMs: 1_500,
        },
      ],
    });
    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("settings-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("settings-btn"));
    const settingsModal = await screen.findByTestId("settings-modal");
    fireEvent.click(within(settingsModal).getByTestId("settings-nav-automations"));
    fireEvent.click(await within(settingsModal).findByTestId("automations-open-reflexes-btn"));
    expect(await screen.findByTestId("reflex-suggestions-card")).toBeInTheDocument();
    expect(screen.getByTestId("reflex-suggestion-rx_hot_1")).toHaveTextContent("3× seen");
    expect(screen.getByTestId("reflex-suggestion-rx_hot_2")).toHaveTextContent("Format & test");

    // Dismiss the second suggestion
    fireEvent.click(screen.getByTestId("reflex-suggestion-dismiss-rx_hot_2"));
    await waitFor(() => {
      expect(screen.queryByTestId("reflex-suggestion-rx_hot_2")).not.toBeInTheDocument();
    });

    // 1-click Compile from the remaining suggestion -> opens compile draft & saves Reflex
    fireEvent.click(screen.getByTestId("reflex-suggestion-compile-rx_hot_1"));
    expect(await screen.findByTestId("reflex-compile-view")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("reflex-save-btn"));
    expect(await screen.findByTestId("reflex-isolation-cow")).toBeInTheDocument();

    // Switch to CoW Preview and run -> diff summary bar appears with Apply & Discard
    fireEvent.click(screen.getByTestId("reflex-isolation-cow"));
    fireEvent.click(screen.getByTestId("reflex-run-btn"));

    const summary = await screen.findByTestId("reflex-overlay-summary");
    expect(summary).toHaveTextContent("1 file");
    expect(summary).toHaveTextContent("+2");
    expect(summary).toHaveTextContent("-1");
    expect(screen.getByTestId("reflex-overlay-status")).toHaveTextContent("pending");

    // Expand unified diff preview
    fireEvent.click(screen.getByTestId("reflex-overlay-diff-toggle"));
    expect(screen.getByTestId("reflex-overlay-diff-preview")).toHaveTextContent("README.md");

    fireEvent.click(screen.getByTestId("reflex-overlay-discard-btn"));
    expect(screen.getByText("Discards staged edits.")).toBeInTheDocument();
    expect(screen.getByTestId("reflex-overlay-status")).toHaveTextContent("pending");
    fireEvent.keyDown(screen.getByTestId("confirm-reflex-overlay-discard-btn"), { key: "Escape" });
    expect(screen.getByTestId("reflex-modal")).toBeInTheDocument();
    expect(screen.getByTestId("reflex-overlay-status")).toHaveTextContent("pending");

    fireEvent.click(screen.getByTestId("reflex-overlay-discard-btn"));
    fireEvent.click(screen.getByTestId("confirm-reflex-overlay-discard-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("reflex-overlay-status")).toHaveTextContent("discarded");
      expect(screen.queryByTestId("reflex-overlay-apply-btn")).not.toBeInTheDocument();
    });

    // Run CoW Preview again and Apply Changes -> status transitions to applied
    fireEvent.click(screen.getByTestId("reflex-run-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("reflex-overlay-status")).toHaveTextContent("pending");
    });
    fireEvent.click(screen.getByTestId("reflex-overlay-apply-btn"));
    await waitFor(() => {
      expect(screen.getByTestId("reflex-overlay-status")).toHaveTextContent("applied");
      expect(screen.queryByTestId("reflex-overlay-apply-btn")).not.toBeInTheDocument();
    });
  });
});
