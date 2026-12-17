import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type {
  FileDiff_Serialize,
  InterruptRequest_Deserialize,
  InterruptResponse_Deserialize,
} from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { DiffViewer } from "../artifacts/DiffViewer";
import { InterruptCard } from "../interrupts/InterruptCard";
import {
  createEmptyStreamState,
  FILE_DIFF_PREVIEW_MARKER,
  type ToolActivityItem,
} from "./chatModels";
import { StreamingAssistantBubble } from "./MessageBubble";
import { SubagentActivityBar } from "./SubagentCard";
import { TodoBlock } from "./TodoBlock";
import { ToolActivityCard, ToolActivityGroup, TurnWorkDisclosure } from "./ToolActivityCard";

const SAMPLE_MULTI_HUNK_DIFF: FileDiff_Serialize = {
  path: "/workspace/alpha/src/main.rs",
  added: 3,
  removed: 1,
  hunks: [
    {
      header: "@@ -1,3 +1,4 @@",
      lines: [
        { kind: "context", oldLine: 1, newLine: 1, text: "fn main() {" },
        { kind: "del", oldLine: 2, newLine: null, text: '    println!("old");' },
        { kind: "add", oldLine: null, newLine: 2, text: '    println!("new");' },
        { kind: "add", oldLine: null, newLine: 3, text: "    run();" },
        { kind: "context", oldLine: 3, newLine: 4, text: "}" },
      ],
    },
    {
      header: "@@ -20,2 +21,3 @@",
      lines: [
        { kind: "context", oldLine: 20, newLine: 21, text: "fn helper() {}" },
        { kind: "add", oldLine: null, newLine: 22, text: "fn run() {}" },
      ],
    },
  ],
};

describe("Phase 4 Tools, Interrupts, DiffViewer, and Checkpoints UI", () => {
  it("handles InterruptCard approvals, shell prefix grants, and Enter/Esc keyboard shortcuts", async () => {
    const resolved: Array<{ id: string; response: InterruptResponse_Deserialize }> = [];
    const onResolve = vi.fn(async (id: string, response: InterruptResponse_Deserialize) => {
      resolved.push({ id, response });
    });

    const writeRequest: InterruptRequest_Deserialize = {
      kind: "permission-approval",
      interruptId: "int-write-1",
      callId: "call-1",
      toolName: "write_file",
      category: "project-write",
      summary: "Create src/hello.ts",
      detail: "/workspace/alpha/src/hello.ts",
      allowProjectGrant: true,
      suggestedShellPrefix: null,
    };

    const { rerender } = render(<InterruptCard request={writeRequest} onResolve={onResolve} />);

    expect(screen.getByTestId("interrupt-card")).toHaveTextContent("Create src/hello.ts");
    expect(screen.getByTestId("interrupt-card")).not.toHaveTextContent("write_file");
    expect(screen.getByTestId("interrupt-allow-project")).toHaveTextContent("Allow for project");
    expect(screen.queryByTestId("interrupt-allow-prefix")).not.toBeInTheDocument();
    expect(screen.queryByTestId("interrupt-note-input")).not.toBeInTheDocument();
    expect(screen.queryByTestId("interrupt-permissions-settings-btn")).not.toBeInTheDocument();

    const onOpenPermissions = vi.fn();
    rerender(
      <InterruptCard
        request={writeRequest}
        onResolve={onResolve}
        isGeneralWorkspace
        onOpenPermissions={onOpenPermissions}
      />,
    );
    expect(screen.getByTestId("interrupt-allow-project")).toHaveTextContent("Always allow");
    fireEvent.click(screen.getByTestId("interrupt-permissions-settings-btn"));
    expect(onOpenPermissions).toHaveBeenCalledTimes(1);

    fireEvent.click(screen.getByTestId("interrupt-add-note-btn"));
    fireEvent.change(screen.getByTestId("interrupt-note-input"), {
      target: { value: "looks safe" },
    });
    fireEvent.click(screen.getByTestId("interrupt-allow-project"));

    await waitFor(() => {
      expect(resolved).toHaveLength(1);
    });
    expect(resolved[0]).toEqual({
      id: "int-write-1",
      response: {
        kind: "permission-decision",
        decision: "allow-project",
        note: "looks safe",
        grantedPrefix: null,
      },
    });

    const shellRequest: InterruptRequest_Deserialize = {
      kind: "permission-approval",
      interruptId: "int-shell-2",
      callId: "call-2",
      toolName: "shell",
      category: "shell",
      summary: "Run cargo test --workspace",
      detail: "cargo test --workspace",
      allowProjectGrant: false,
      suggestedShellPrefix: "cargo test",
    };

    rerender(<InterruptCard request={shellRequest} onResolve={onResolve} />);

    expect(screen.queryByTestId("interrupt-allow-project")).not.toBeInTheDocument();
    expect(screen.getByTestId("interrupt-allow-prefix")).toHaveTextContent("cargo test");

    fireEvent.keyDown(window, { key: "Enter" });
    await waitFor(() => {
      expect(resolved).toHaveLength(2);
    });
    expect(resolved[1]?.response).toEqual({
      kind: "permission-decision",
      decision: "allow-once",
      note: null,
      grantedPrefix: null,
    });

    const denyRequest: InterruptRequest_Deserialize = {
      ...shellRequest,
      interruptId: "int-shell-3",
    };
    rerender(<InterruptCard request={denyRequest} onResolve={onResolve} />);

    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(resolved).toHaveLength(3);
    });
    expect(resolved[2]?.response).toEqual({
      kind: "permission-decision",
      decision: "deny",
      note: null,
      grantedPrefix: null,
    });
  });

  it("renders multi-hunk DiffViewer and collapsible ToolActivityCard with Denied badge", () => {
    const onOpenFile = vi.fn();
    render(<DiffViewer diff={SAMPLE_MULTI_HUNK_DIFF} onOpenFile={onOpenFile} />);

    expect(screen.getByTestId("diff-viewer")).toBeInTheDocument();
    expect(screen.getByTestId("diff-stats")).toHaveTextContent("+3-1");
    expect(screen.getAllByTestId("diff-hunk")).toHaveLength(2);
    fireEvent.click(screen.getByTestId("diff-open-file"));
    expect(onOpenFile).toHaveBeenCalledWith("/workspace/alpha/src/main.rs");

    const editActivity: ToolActivityItem = {
      callId: "call-edit-1",
      name: "edit",
      argumentsJson: JSON.stringify({ path: "/workspace/alpha/src/main.rs" }),
      status: "ok",
      outputPreview: "Edited src/main.rs (+3 -1)",
      outputContent: null,
      diff: SAMPLE_MULTI_HUNK_DIFF,
      denialKind: null,
      denialReason: null,
    };

    const deniedActivity: ToolActivityItem = {
      callId: "call-shell-deny",
      name: "shell",
      argumentsJson: JSON.stringify({ command: "rm -rf /" }),
      status: "denied",
      outputPreview: "Blocked catastrophic command",
      outputContent: null,
      diff: null,
      denialKind: "blocked",
      denialReason: "Blocked catastrophic command",
    };

    const { rerender } = render(<ToolActivityCard item={editActivity} onOpenFile={onOpenFile} />);
    expect(screen.getByTestId("tool-activity-card")).toHaveTextContent("Edited");
    expect(screen.getByTestId("tool-activity-card")).toHaveTextContent("main.rs");
    expect(screen.getAllByTestId("diff-viewer").length).toBeGreaterThanOrEqual(1);

    rerender(<ToolActivityCard item={deniedActivity} />);
    expect(screen.getByTestId("tool-denied-badge")).toHaveTextContent("Denied");
    expect(screen.getByTestId("tool-activity-card")).toHaveTextContent(
      "Blocked catastrophic command",
    );

    const groupItems: ToolActivityItem[] = [
      {
        callId: "g-1",
        name: "glob",
        argumentsJson: JSON.stringify({ path: "C:\\Projects\\ml-kb", pattern: "**/*" }),
        status: "ok",
        outputPreview: "README.md",
        outputContent: null,
        diff: null,
        denialKind: null,
        denialReason: null,
      },
      {
        callId: "g-2",
        name: "read_file",
        argumentsJson: JSON.stringify({
          path: "C:\\Projects\\ml-kb\\README.md",
          start_line: 1,
          end_line: 40,
        }),
        status: "ok",
        outputPreview: "# ML KB",
        outputContent: "# ML KB",
        diff: null,
        denialKind: null,
        denialReason: null,
      },
      {
        callId: "g-3",
        name: "shell",
        argumentsJson: JSON.stringify({ command: "cargo test" }),
        status: "ok",
        outputPreview: "ok",
        outputContent: "ok",
        diff: null,
        denialKind: null,
        denialReason: null,
      },
    ];
    rerender(<ToolActivityGroup items={groupItems} />);
    const groupToggle = screen.getByTestId("tool-activity-group-toggle");
    expect(groupToggle).toHaveTextContent("Explored 2 files, ran command");
    expect(screen.queryByTestId("tool-activity-group-list")).not.toBeInTheDocument();

    fireEvent.click(groupToggle);
    const groupList = screen.getByTestId("tool-activity-group-list");
    expect(groupList).toHaveTextContent("README.md #L1-40");
    expect(groupList).toHaveTextContent("cargo test");

    rerender(
      <TurnWorkDisclosure
        items={groupItems}
        reasoning="Checking files first."
        durationMs={31_000}
      />,
    );
    const workToggle = screen.getByTestId("turn-work-toggle");
    expect(workToggle).toHaveTextContent("Worked for 31s");
    expect(screen.queryByTestId("turn-work-body")).not.toBeInTheDocument();

    fireEvent.click(workToggle);
    expect(screen.getByTestId("turn-work-body")).toBeInTheDocument();
    // Flattened minimalist disclosure: tool rows appear directly without an extra middle chevron.
    expect(screen.queryByTestId("tool-activity-group-toggle")).not.toBeInTheDocument();
    expect(screen.getByTestId("tool-activity-group-list")).toHaveTextContent("README.md #L1-40");
    expect(screen.getByTestId("tool-activity-group-list")).toHaveTextContent("cargo test");
  });

  it("hides redundant raw JSON args by default and renders AGY-style SubagentActivityBar", () => {
    const browserOpenItem: ToolActivityItem = {
      callId: "b-open-1",
      name: "browser_open",
      argumentsJson: JSON.stringify({ url: "https://github.com/lzvxck" }),
      status: "ok",
      outputPreview: "Opened: https://github.com/lzvxck",
      outputContent: "Opened: https://github.com/lzvxck",
      diff: null,
      denialKind: null,
      denialReason: null,
    };
    const spawnItem: ToolActivityItem = {
      callId: "spawn-1",
      name: "create_agent_session",
      argumentsJson: JSON.stringify({
        agent_name: "seri-agent-readme",
        title: "Review README",
      }),
      status: "running",
      outputPreview: null,
      outputContent: null,
      diff: null,
      denialKind: null,
      denialReason: null,
    };

    const { rerender } = render(<ToolActivityCard item={browserOpenItem} />);
    expect(screen.getByTestId("tool-activity-card")).toHaveTextContent("Opened");
    expect(screen.getByTestId("tool-activity-card")).toHaveTextContent("github.com/lzvxck");
    fireEvent.click(screen.getByTestId("tool-activity-toggle"));
    expect(screen.getByTestId("tool-activity-card")).toHaveTextContent(
      "Opened: https://github.com/lzvxck",
    );
    expect(screen.getByTestId("tool-activity-card")).not.toHaveTextContent('"url"');
    fireEvent.click(screen.getByTestId("tool-raw-input-toggle"));
    expect(screen.getByTestId("tool-activity-card")).toHaveTextContent('"url"');

    rerender(<TurnWorkDisclosure items={[spawnItem]} durationMs={4_000} streaming={true} />);
    expect(screen.getByTestId("turn-work-toggle")).toHaveTextContent(
      /Working for 4s\s*· Spawned @seri-agent-readme/,
    );

    const onOpen = vi.fn();
    const onSplit = vi.fn();
    rerender(
      <SubagentActivityBar
        subagents={[
          {
            subagentId: "sub-1",
            role: "Security & Feature Auditor",
            status: "started",
            summary: "Audit MCP gates",
            usage: { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0 },
            cost: { amountUsd: null, status: "unknown", source: "none" },
          },
        ]}
        childSessions={[
          {
            id: "sess-child-1",
            projectId: GENERAL_PROJECT_ID,
            title: "Revisión README de seri-agent",
            createdAtMs: 1,
            updatedAtMs: 2,
            modelProvider: null,
            modelId: null,
            credentialKind: null,
            credentialId: null,
            reasoningEffort: null,
            agentName: "seri-agent-readme",
            systemPromptOverride: null,
            parentSessionId: "sess-parent",
            workspaceMode: "inherit",
            worktreePath: null,
            worktreeBranch: null,
            agentState: "working",
            unreadMailCount: 0,
          },
        ]}
        onOpenSession={onOpen}
        onSplitSession={onSplit}
      />,
    );

    expect(screen.getByTestId("subagents-running-trigger")).toHaveTextContent(
      "2 subagents running",
    );
    fireEvent.click(screen.getByTestId("subagents-running-trigger"));
    const popover = screen.getByTestId("subagents-popover");
    expect(popover).toHaveTextContent("Security & Feature Auditor");
    expect(popover).toHaveTextContent("@seri-agent-readme");
    fireEvent.click(screen.getByTestId("subagent-split-sess-child-1"));
    expect(onSplit).toHaveBeenCalledWith("sess-child-1");

    rerender(
      <SubagentActivityBar
        subagents={[
          {
            subagentId: "sub-1",
            role: "Security & Feature Auditor",
            status: "succeeded",
            summary: "All checks passed.",
            usage: {
              inputTokens: 1200,
              outputTokens: 300,
              cacheReadTokens: 0,
              cacheWriteTokens: 0,
            },
            cost: { amountUsd: 0.01, status: "estimated", source: "catalog" },
          },
        ]}
        childSessions={[]}
      />,
    );
    expect(screen.getByTestId("subagents-completed-toggle")).toHaveTextContent(
      "Started 1 subagent",
    );
    expect(screen.queryByTestId("subagents-completed-list")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("subagents-completed-toggle"));
    expect(screen.getByTestId("subagents-completed-list")).toHaveTextContent(
      "Security & Feature Auditor",
    );

    rerender(
      <TodoBlock
        items={[
          { id: "1", content: "Inspect wiring", status: "done" },
          { id: "2", content: "Implement fix", status: "in_progress" },
          { id: "3", content: "Verify tests", status: "pending" },
        ]}
      />,
    );
    expect(screen.getByTestId("todo-block")).toHaveTextContent("Implement fix");
    expect(screen.queryByTestId("todo-block-toggle")).not.toBeInTheDocument();

    rerender(
      <TodoBlock
        items={[
          { id: "1", content: "Inspect wiring", status: "done" },
          { id: "2", content: "Implement fix", status: "done" },
          { id: "3", content: "Verify tests", status: "done" },
        ]}
      />,
    );
    expect(screen.getByTestId("todo-block-toggle")).toHaveTextContent("Completed 3 steps");
    expect(screen.getByTestId("todo-block")).not.toHaveTextContent("Verify tests");
    fireEvent.click(screen.getByTestId("todo-block-toggle"));
    expect(screen.getByTestId("todo-block")).toHaveTextContent("Verify tests");
  });

  it("streams inline InterruptCard and live ToolActivityCard with DiffViewer inside ChatView", async () => {
    let releaseApproval: (() => void) | undefined;
    const approvalGate = new Promise<void>((resolve) => {
      releaseApproval = resolve;
    });

    const client = createPreviewClient({
      providerKeys: { anthropic: "sk-ant-test-key-1234567890" },
      sessions: [
        {
          id: "sess-live-1",
          projectId: GENERAL_PROJECT_ID,
          parentSessionId: null,
          forkFromSeq: null,
          title: "Live tool session",
          modelProvider: "anthropic",
          modelId: "claude-sonnet-4-5",
          credentialKind: "apiKey",
          reasoningEffort: "medium",
          createdAtMs: 1_000,
          updatedAtMs: 1_000,
        },
      ],
      onResolveInterrupt: () => {
        releaseApproval?.();
      },
      sendChatResponder: async (_input, onEvent) => {
        onEvent({
          type: "tool-call",
          callId: "call-live-edit",
          name: "edit",
          argumentsJson: JSON.stringify({ path: "/workspace/alpha/src/main.rs" }),
        });
        onEvent({
          type: "interrupt-requested",
          request: {
            kind: "permission-approval",
            interruptId: "int-live-1",
            callId: "call-live-edit",
            toolName: "edit",
            category: "project-write",
            summary: "Edit src/main.rs",
            detail: "/workspace/alpha/src/main.rs",
            allowProjectGrant: true,
            suggestedShellPrefix: null,
          },
        });
        await approvalGate;
        onEvent({ type: "interrupt-resolved", interruptId: "int-live-1" });
        onEvent({
          type: "tool-result",
          callId: "call-live-edit",
          name: "edit",
          outputPreview: `Edited src/main.rs (+3 -1)${FILE_DIFF_PREVIEW_MARKER}${JSON.stringify(SAMPLE_MULTI_HUNK_DIFF)}`,
          isError: false,
        });
        return { assistantText: "Updated main.rs cleanly." };
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("chat-input")).toBeInTheDocument();
    });

    fireEvent.change(screen.getByTestId("chat-input"), {
      target: { value: "Update main.rs" },
    });
    fireEvent.click(screen.getByTestId("chat-send-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("interrupt-card")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("interrupt-allow-once"));

    await waitFor(() => {
      expect(screen.queryByTestId("interrupt-card")).not.toBeInTheDocument();
      expect(screen.getByText("Updated main.rs cleanly.")).toBeInTheDocument();
    });
  });

  it("previews restore plans with Restore, Delete, and Write-Ledger Preserved files and supports Undo", async () => {
    const client = createPreviewClient({
      providerKeys: { anthropic: "sk-ant-test-key-1234567890" },
      sessions: [
        {
          id: "sess-cp-1",
          projectId: GENERAL_PROJECT_ID,
          parentSessionId: null,
          forkFromSeq: null,
          title: "Checkpoint session",
          modelProvider: "anthropic",
          modelId: "claude-sonnet-4-5",
          credentialKind: "apiKey",
          reasoningEffort: "medium",
          createdAtMs: 1_000,
          updatedAtMs: 1_000,
        },
      ],
      checkpointsBySession: {
        "sess-cp-1": [
          {
            id: "cp-1",
            sessionId: "sess-cp-1",
            projectId: GENERAL_PROJECT_ID,
            seq: 1,
            kind: "mutation",
            toolName: "edit",
            summary: "edit src/main.rs",
            createdAtMs: Date.now() - 30_000,
          },
        ],
      },
      restorePlansByCheckpoint: {
        "cp-1": {
          targetCheckpointId: "cp-1",
          entries: [
            {
              path: "/workspace/alpha/src/main.rs",
              action: "restore",
              reason: "restore modified file",
            },
            {
              path: "/workspace/alpha/src/generated.ts",
              action: "delete",
              reason: "delete file created by Seri after checkpoint",
            },
            {
              path: "/workspace/alpha/notes-by-user.md",
              action: "preserve",
              reason: "externally created or modified outside Seri",
            },
          ],
        },
      },
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(screen.getByTestId("header-checkpoints-btn")).toBeInTheDocument();
    });

    fireEvent.click(screen.getByTestId("header-checkpoints-btn"));

    const panel = await screen.findByTestId("checkpoint-panel");
    expect(within(panel).getByText("edit src/main.rs")).toBeInTheDocument();

    fireEvent.click(within(panel).getByTestId("preview-restore-btn"));

    const preview = await screen.findByTestId("checkpoint-restore-preview");
    expect(within(preview).getByTestId("restore-entry-restore")).toHaveTextContent("src/main.rs");
    expect(within(preview).getByTestId("restore-entry-delete")).toHaveTextContent(
      "src/generated.ts",
    );
    expect(within(preview).getByTestId("restore-entry-preserve")).toHaveTextContent(
      "notes-by-user.md",
    );
    expect(within(preview).getByTestId("restore-entry-preserve")).toHaveTextContent(
      "externally created or modified outside Seri",
    );

    fireEvent.click(within(preview).getByTestId("confirm-restore-btn"));

    await waitFor(() => {
      expect(screen.getByTestId("checkpoint-outcome")).toHaveTextContent(
        "1 restored · 1 deleted · 1 preserved",
      );
      expect(within(panel).getAllByTestId("checkpoint-item")).toHaveLength(2);
    });

    fireEvent.click(within(panel).getByTestId("undo-last-btn"));
    await waitFor(() => {
      expect(within(panel).getAllByTestId("checkpoint-item")).toHaveLength(3);
    });
  });

  it("preserves live working elapsed timer from stream.startedAtMs across conversation switches", () => {
    const startedAtMs = Date.now() - 25_000;
    const stream = {
      ...createEmptyStreamState(),
      turnActive: true,
      startedAtMs,
    };
    const tools: ToolActivityItem[] = [
      {
        callId: "call-timer-1",
        name: "browser_open",
        argumentsJson: '{"url":"https://example.com"}',
        status: "running",
        outputPreview: null,
        outputContent: null,
        diff: null,
        denialKind: null,
        denialReason: null,
      },
    ];

    const first = render(<StreamingAssistantBubble stream={stream} toolEvents={tools} />);
    expect(screen.getByTestId("turn-work-toggle")).toHaveTextContent("Working for 25s");

    // Simulate switching away to another conversation and switching back (unmount + remount).
    first.unmount();
    render(<StreamingAssistantBubble stream={stream} toolEvents={tools} />);
    expect(screen.getByTestId("turn-work-toggle")).toHaveTextContent("Working for 25s");
  });

  it("window-virtualizes large DiffViewer diffs (>120 lines) while preserving stats and hunk headers", () => {
    const largeLines = Array.from({ length: 240 }, (_, i) => ({
      kind: (i % 3 === 0 ? "add" : i % 3 === 1 ? "del" : "context") as "add" | "del" | "context",
      oldLine: i % 3 === 0 ? null : i + 1,
      newLine: i % 3 === 1 ? null : i + 1,
      text: `const line_${i} = ${i};`,
    }));
    const largeDiff: FileDiff_Serialize = {
      path: "/workspace/alpha/src/large.ts",
      added: 80,
      removed: 80,
      hunks: [{ header: "@@ -1,160 +1,160 @@", lines: largeLines }],
    };

    render(<DiffViewer diff={largeDiff} />);

    expect(screen.getByTestId("diff-stats")).toHaveTextContent("+80-80");
    const scroller = screen.getByTestId("diff-virtual-scroll");
    expect(scroller).toBeInTheDocument();
    expect(screen.getByTestId("diff-hunk")).toHaveTextContent("@@ -1,160 +1,160 @@");
    const initialRows = within(scroller).getAllByTestId("diff-row");
    // Only the visible viewport + overscan slice is mounted (far fewer than all 240 lines).
    expect(initialRows.length).toBeGreaterThan(0);
    expect(initialRows.length).toBeLessThan(100);
    expect(scroller).toHaveTextContent("const line_0 = 0;");
    expect(scroller).not.toHaveTextContent("const line_239 = 239;");
  });
});
