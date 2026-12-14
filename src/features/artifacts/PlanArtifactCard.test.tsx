import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type {
  InterruptRequest_Deserialize,
  InterruptResponse_Deserialize,
  PlanRecord_Serialize,
  SendChatInput_Deserialize,
} from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { InterruptCard } from "../interrupts/InterruptCard";
import { PlanArtifactCard } from "./PlanArtifactCard";

const SAMPLE_PLAN: PlanRecord_Serialize = {
  id: "plan-1",
  sessionId: "sess-1",
  projectId: GENERAL_PROJECT_ID,
  title: "Migrate session persistence",
  markdown: "## Steps\n- Add index\n- Verify migrations",
  status: "pending",
  feedback: null,
  createdAtMs: 1_700_000_000_000,
  updatedAtMs: 1_700_000_000_000,
};

describe("PlanArtifactCard, Question InterruptCards, and Plan Mode ChatView flow", () => {
  it("handles PlanArtifactCard approve, request-changes with feedback, and decline", async () => {
    const onApprove = vi.fn(async () => {});
    const onRequestChanges = vi.fn(async () => {});
    const onDecline = vi.fn(async () => {});

    const { rerender } = render(
      <PlanArtifactCard
        plan={SAMPLE_PLAN}
        onApprove={onApprove}
        onRequestChanges={onRequestChanges}
        onDecline={onDecline}
      />,
    );

    const card = screen.getByTestId("plan-artifact-card");
    expect(card).toHaveTextContent("Migrate session persistence");
    expect(card).toHaveTextContent("Pending");

    fireEvent.click(screen.getByTestId("plan-changes-btn"));
    const textarea = screen.getByTestId("plan-feedback-input");
    fireEvent.change(textarea, { target: { value: "Include rollback instructions." } });
    fireEvent.click(screen.getByTestId("plan-feedback-submit"));

    await waitFor(() => {
      expect(onRequestChanges).toHaveBeenCalledWith(SAMPLE_PLAN, "Include rollback instructions.");
    });

    fireEvent.click(screen.getByTestId("plan-approve-btn"));
    await waitFor(() => {
      expect(onApprove).toHaveBeenCalledWith(SAMPLE_PLAN);
    });

    fireEvent.click(screen.getByTestId("plan-decline-btn"));
    await waitFor(() => {
      expect(onDecline).toHaveBeenCalledWith(SAMPLE_PLAN);
    });

    rerender(
      <PlanArtifactCard
        plan={{ ...SAMPLE_PLAN, status: "approved" }}
        onApprove={onApprove}
        onRequestChanges={onRequestChanges}
        onDecline={onDecline}
      />,
    );
    expect(screen.getByTestId("plan-artifact-card")).toHaveTextContent("Approved");
    expect(screen.queryByTestId("plan-approve-btn")).not.toBeInTheDocument();
  });

  it("handles AskUser and PlanQuestions inline InterruptCards", async () => {
    const resolved: Array<{ id: string; response: InterruptResponse_Deserialize }> = [];
    const onResolve = vi.fn(async (id: string, response: InterruptResponse_Deserialize) => {
      resolved.push({ id, response });
    });

    const askUserReq: InterruptRequest_Deserialize = {
      kind: "ask-user",
      interruptId: "int-ask-1",
      question: "Which cache store should we use?",
      options: ["SQLite", "In-memory"],
      allowOther: true,
      multiSelect: false,
    };

    const { rerender } = render(<InterruptCard request={askUserReq} onResolve={onResolve} />);
    const askCard = screen.getByTestId("ask-user-card");
    expect(askCard).toHaveTextContent("Which cache store should we use?");
    expect(screen.getByTestId("ask-user-submit")).toBeDisabled();

    fireEvent.click(within(askCard).getByRole("button", { name: "SQLite" }));
    expect(screen.getByTestId("ask-user-submit")).not.toBeDisabled();
    fireEvent.click(screen.getByTestId("ask-user-submit"));

    await waitFor(() => {
      expect(resolved).toHaveLength(1);
    });
    expect(resolved[0]).toEqual({
      id: "int-ask-1",
      response: {
        kind: "ask-user-answer",
        selected: ["SQLite"],
        otherText: null,
        cancelled: false,
      },
    });

    const planQuestionsReq: InterruptRequest_Deserialize = {
      kind: "plan-questions",
      interruptId: "int-pq-1",
      questions: [
        {
          id: "q1",
          question: "Target runtime?",
          options: ["Desktop", "CLI"],
          allowOther: true,
          multiSelect: false,
        },
        {
          id: "q2",
          question: "Features to include?",
          options: ["Metrics", "Tracing"],
          allowOther: true,
          multiSelect: true,
        },
      ],
    };

    rerender(<InterruptCard request={planQuestionsReq} onResolve={onResolve} />);
    const pqCard = screen.getByTestId("plan-questions-card");
    expect(screen.getByTestId("plan-questions-submit")).toBeDisabled();

    fireEvent.click(
      within(screen.getByTestId("plan-question-q1")).getByRole("button", { name: "Desktop" }),
    );
    fireEvent.click(
      within(screen.getByTestId("plan-question-q2")).getByRole("button", { name: "Metrics" }),
    );
    fireEvent.change(screen.getByTestId("plan-question-other-q2"), {
      target: { value: "Custom logs" },
    });

    expect(screen.getByTestId("plan-questions-submit")).not.toBeDisabled();
    fireEvent.click(screen.getByTestId("plan-questions-submit"));

    await waitFor(() => {
      expect(resolved).toHaveLength(2);
    });
    expect(resolved[1]).toEqual({
      id: "int-pq-1",
      response: {
        kind: "plan-questions-answer",
        answers: [
          { id: "q1", selected: ["Desktop"], otherText: null },
          { id: "q2", selected: ["Metrics"], otherText: "Custom logs" },
        ],
        cancelled: false,
      },
    });

    expect(pqCard).toBeInTheDocument();
  });

  it("toggles Plan Mode, renders streamed PlanArtifact, TodoBlock, and SubagentCard, and executes on approve", async () => {
    const sentInputs: SendChatInput_Deserialize[] = [];
    const client = createPreviewClient({
      providerKeys: { anthropic: "sk-ant-test-key-123456" },
      sessions: [
        {
          id: "sess-plan-1",
          projectId: GENERAL_PROJECT_ID,
          parentSessionId: null,
          forkFromSeq: null,
          title: "Architecture planning",
          modelProvider: "anthropic",
          modelId: "claude-sonnet-4-5",
          credentialKind: "apiKey",
          reasoningEffort: "medium",
          createdAtMs: 1_700_000_000_000,
          updatedAtMs: 1_700_000_000_000,
        },
      ],
      sendChatResponder: async (input, onEvent) => {
        sentInputs.push(input);
        if (input.planMode) {
          onEvent({
            type: "todo-updated",
            items: [
              { id: "t1", content: "Inspect existing modules", status: "done" },
              { id: "t2", content: "Draft implementation plan", status: "in_progress" },
            ],
          });
          onEvent({
            type: "subagent-event",
            subagentId: "call-1:0",
            role: "explore",
            status: "succeeded",
            summary: "Located 4 files in src-tauri/src",
            usage: {
              inputTokens: 120,
              outputTokens: 45,
              cacheReadTokens: 0,
              cacheWriteTokens: 0,
            },
            cost: { amountUsd: 0.001, status: "estimated", source: "catalog" },
          });
          onEvent({
            type: "plan-artifact",
            plan: {
              ...SAMPLE_PLAN,
              id: "plan-live-1",
              sessionId: input.sessionId,
              title: "Add Phase 5 wiring",
              markdown: "## Scope\n- Wire extensions\n- Build UI",
            },
          });
          onEvent({
            type: "done",
            reason: "plan-submitted",
            totalUsage: {
              inputTokens: 200,
              outputTokens: 80,
              cacheReadTokens: 0,
              cacheWriteTokens: 0,
            },
            totalCost: { amountUsd: 0.002, status: "estimated", source: "catalog" },
          });
          return { assistantText: "Submitted plan for review." };
        }
        onEvent({ type: "text-delta", text: "Executing approved plan now." });
        return { assistantText: "Executing approved plan now." };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });
    expect(screen.queryByTestId("active-plan-indicator")).not.toBeInTheDocument();

    // Toggle Plan Mode via keyboard shortcut Ctrl+Shift+P.
    fireEvent.keyDown(window, { key: "P", ctrlKey: true, shiftKey: true });
    expect(screen.getByTestId("active-plan-indicator")).toHaveTextContent("Plan");

    fireEvent.change(screen.getByTestId("chat-input"), {
      target: { value: "Plan Phase 5 integration" },
    });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("plan-artifact-card")).toBeInTheDocument();
    });
    expect(screen.getByTestId("todo-block")).toHaveTextContent("Inspect existing modules");
    expect(screen.getByTestId("subagents-completed-toggle")).toHaveTextContent(
      "Started 1 subagent",
    );
    fireEvent.click(screen.getByTestId("subagents-completed-toggle"));
    fireEvent.click(within(screen.getByTestId("subagents-completed-list")).getByRole("button"));
    expect(screen.getByTestId("subagents-completed-list")).toHaveTextContent(
      "Located 4 files in src-tauri/src",
    );
    expect(sentInputs[0]?.planMode).toBe(true);

    // Approve & Execute marks plan approved, turns Plan Mode OFF, and starts execution turn.
    fireEvent.click(screen.getByTestId("plan-approve-btn"));

    await waitFor(() => {
      expect(sentInputs).toHaveLength(2);
    });
    expect(sentInputs[1]?.planMode).toBe(false);
    expect(sentInputs[1]?.text).toContain("Add Phase 5 wiring");
    expect(screen.queryByTestId("active-plan-indicator")).not.toBeInTheDocument();
    expect(screen.getByTestId("plan-artifact-card")).toHaveTextContent("Approved");
  });
});
