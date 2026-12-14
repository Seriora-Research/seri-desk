import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { App } from "../../App";
import { createPreviewClient } from "../../lib/previewClient";
import { createAppStore } from "../../stores/appStore";
import { parseSessionMailBlocks } from "./sessionMail";

afterEach(() => {
  cleanup();
});

describe("Phase 8 Multi-Session, Mailbox, Worktree & Split View UI", () => {
  it("parses <session_mail> blocks cleanly including context_refs", () => {
    const raw = `<session_mail from="@lead" kind="task" hop="1">\nAudit token refresh.\ncontext_refs:\n- [file] oauth: src/oauth.rs:10-40\n</session_mail>`;
    const parsed = parseSessionMailBlocks(raw);
    expect(parsed.remainingText).toBe("");
    expect(parsed.mailBlocks).toHaveLength(1);
    expect(parsed.mailBlocks[0]).toEqual({
      from: "@lead",
      kind: "task",
      hop: 1,
      body: "Audit token refresh.",
      contextRefs: ["[file] oauth: src/oauth.rs:10-40"],
    });
  });

  it("spawns an agent session with worktree, applies/discards, routes @mention mail, and toggles Split View", async () => {
    const client = createPreviewClient();
    const project = await client.createProject({
      name: "MultiAgentRepo",
      roots: ["/workspace/multi-agent"],
    });
    const leadSession = await client.createSession({
      projectId: project.id,
      title: "Lead Thread",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(store.getState().projects.length).toBeGreaterThanOrEqual(2);
    });
    await act(async () => {
      await store.getState().selectSession(leadSession.id, project.id);
    });

    // 1. Open New Agent Session modal and create @reviewer with isolated git worktree.
    fireEvent.click(screen.getByTestId("new-agent-session-btn"));
    const modal = await screen.findByTestId("new-agent-modal");
    expect(modal).toBeTruthy();

    fireEvent.change(screen.getByTestId("new-agent-handle-input"), {
      target: { value: "reviewer" },
    });
    fireEvent.change(screen.getByTestId("new-agent-title-input"), {
      target: { value: "Security Reviewer" },
    });
    fireEvent.change(screen.getByTestId("new-agent-prompt-input"), {
      target: { value: "Audit diffs skeptically." },
    });
    fireEvent.click(screen.getByTestId("new-agent-worktree-toggle"));
    fireEvent.click(screen.getByTestId("new-agent-submit-btn"));

    const wtBar = await screen.findByTestId("worktree-header-bar");
    expect(wtBar).toBeTruthy();

    const reviewerSession = (store.getState().sessionsByProject[project.id] ?? []).find(
      (s) => s.agentName === "reviewer",
    );
    expect(reviewerSession).toBeTruthy();
    expect(reviewerSession?.workspaceMode).toBe("worktree");
    expect(screen.getByTestId(`session-handle-${reviewerSession?.id}`)).toHaveTextContent(
      "@reviewer",
    );

    // 2. Apply and Discard worktree cleanly from ChatHeader.
    fireEvent.click(screen.getByTestId("worktree-apply-btn"));
    expect(await screen.findByTestId("worktree-action-notice")).toHaveTextContent("Applied");

    await waitFor(
      () => {
        expect(screen.queryByTestId("worktree-discard-btn")).toBeTruthy();
      },
      { timeout: 4000 },
    );
    fireEvent.click(screen.getByTestId("worktree-discard-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("worktree-header-bar")).toBeNull();
    });

    // 3. Switch back to Lead Thread, open Split View, and send direct @reviewer mailbox task.
    await act(async () => {
      await store.getState().selectSession(leadSession.id, project.id);
    });
    fireEvent.click(screen.getByTestId("toggle-split-view-btn"));
    expect(await screen.findByTestId("split-session-pane")).toBeTruthy();

    const composer = screen.getByTestId("chat-input");
    fireEvent.change(composer, { target: { value: "@rev" } });
    expect(await screen.findByTestId("agent-mention-menu")).toBeTruthy();

    fireEvent.change(composer, { target: { value: "@reviewer Audit auth refresh path" } });
    fireEvent.keyDown(composer, { key: "Enter" });

    expect(await screen.findByTestId("composer-mail-sent-notice")).toHaveTextContent(
      "Sent to @reviewer",
    );
    expect(screen.getByTestId(`session-unread-mail-${reviewerSession?.id}`)).toHaveTextContent("1");

    // 4. Push event transitions sidebar indicator to waiting-human without polling.
    if (reviewerSession) {
      act(() => {
        store.getState().handleSessionStateChanged({
          sessionId: reviewerSession.id,
          projectId: project.id,
          agentState: "waiting-human",
          unreadMailCount: 0,
        });
      });
      expect(await screen.findByTestId(`session-waiting-${reviewerSession.id}`)).toBeTruthy();
    }

    // 5. Close split view cleanly.
    fireEvent.click(screen.getByTestId("close-split-pane-btn"));
    await waitFor(() => {
      expect(screen.queryByTestId("split-session-pane")).toBeNull();
    });

    // 6. Opening a working background agent session shows live streaming, never the empty welcome screen.
    if (reviewerSession) {
      await act(async () => {
        await store.getState().selectSession(reviewerSession.id, project.id);
        store.getState().handleSessionStateChanged({
          sessionId: reviewerSession.id,
          projectId: project.id,
          agentState: "working",
          unreadMailCount: 0,
        });
        store.getState().handleBackgroundTurnEvent({
          sessionId: reviewerSession.id,
          projectId: project.id,
          event: {
            type: "tool-call",
            callId: "bg-read-1",
            name: "read_file",
            argumentsJson: '{"path":"README.md"}',
          },
        });
      });
      expect(screen.getByTestId("chat-transcript").getAttribute("data-empty")).toBe("false");
    }
  });
});
