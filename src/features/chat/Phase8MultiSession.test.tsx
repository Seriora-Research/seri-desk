import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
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

    // 1. Open New Agent Session modal via /agent slash command and create @reviewer with isolated git worktree.
    const initialComposer = screen.getByTestId("chat-input");
    fireEvent.change(initialComposer, { target: { value: "/agent" } });
    fireEvent.keyDown(initialComposer, { key: "Enter" });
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

  it("lists normal chats (Project and General) in @ autocomplete, excludes Swarm workers, targets peer.id, and edits Role & Handle in ChatHeader", async () => {
    const baseClient = createPreviewClient();
    const sendMailSpy = vi.spyOn(baseClient, "sendSessionMail");

    const project = await baseClient.createProject({
      name: "UnifiedCollab",
      roots: ["/workspace/unified"],
    });
    const activeProjChat = await baseClient.createSession({
      projectId: project.id,
      title: "Frontend Polish",
    });
    const peerProjChat = await baseClient.createSession({
      projectId: project.id,
      title: "Backend API Notes",
    });
    const swarmParent = await baseClient.createSession({
      projectId: project.id,
      title: "Swarm · Parallel refactor",
    });
    const swarmWorker = await baseClient.createAgentSession({
      projectId: project.id,
      agentName: "worker-api",
      title: "Worker API",
      parentSessionId: swarmParent.id,
    });
    const generalChatA = await baseClient.createSession({
      projectId: GENERAL_PROJECT_ID,
      title: "Daily Brainstorm",
    });
    const generalChatB = await baseClient.createSession({
      projectId: GENERAL_PROJECT_ID,
      title: "Paper Outline",
    });

    const store = createAppStore(baseClient);
    render(<App store={store} />);

    await waitFor(() => {
      expect(store.getState().projects.length).toBeGreaterThanOrEqual(2);
    });

    // Inside a Project: typing @ lists normal sibling chat and excludes internal Swarm worker.
    await act(async () => {
      await store.getState().selectSession(activeProjChat.id, project.id);
    });

    const composer = screen.getByTestId("chat-input");
    fireEvent.change(composer, { target: { value: "@" } });
    const menu = await screen.findByTestId("agent-mention-menu");
    expect(within(menu).getByTestId(`mention-option-${peerProjChat.id}`)).toHaveTextContent(
      "Backend API Notes",
    );
    expect(within(menu).queryByTestId(`mention-option-${swarmWorker.id}`)).not.toBeInTheDocument();

    // Select normal chat without agentName -> shows target chip and sends mail targeting peer.id.
    fireEvent.click(within(menu).getByTestId(`mention-option-${peerProjChat.id}`));
    expect(await screen.findByTestId("composer-mention-chip")).toHaveTextContent(
      "To: Backend API Notes",
    );

    fireEvent.change(composer, { target: { value: "Share the schema changes" } });
    fireEvent.keyDown(composer, { key: "Enter" });

    expect(await screen.findByTestId("composer-mail-sent-notice")).toHaveTextContent(
      "Sent to Backend API Notes",
    );
    expect(sendMailSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        projectId: project.id,
        fromSessionId: activeProjChat.id,
        target: peerProjChat.id,
        body: "Share the schema changes",
      }),
    );

    // Assign an optional @handle & Role Prompt to this existing normal chat via ChatHeader menu.
    fireEvent.click(screen.getByTestId("session-actions-menu-btn"));
    fireEvent.click(await screen.findByTestId("session-agent-config-btn"));
    const configModal = await screen.findByTestId("session-agent-config-modal");
    fireEvent.change(within(configModal).getByTestId("session-config-handle-input"), {
      target: { value: "frontend" },
    });
    fireEvent.change(within(configModal).getByTestId("session-config-prompt-input"), {
      target: { value: "Focus on minimalist Geist UI tokens." },
    });
    fireEvent.click(within(configModal).getByTestId("session-config-save-btn"));

    await waitFor(() => {
      expect(screen.queryByTestId("session-agent-config-modal")).not.toBeInTheDocument();
      expect(screen.getByTestId("active-session-handle")).toHaveTextContent("@frontend");
    });

    // Inside General: typing @ lists sibling normal chats in General and targets peer.id.
    await act(async () => {
      await store.getState().selectSession(generalChatA.id, GENERAL_PROJECT_ID);
    });
    fireEvent.change(screen.getByTestId("chat-input"), { target: { value: "@Paper" } });
    const generalMenu = await screen.findByTestId("agent-mention-menu");
    expect(within(generalMenu).getByTestId(`mention-option-${generalChatB.id}`)).toHaveTextContent(
      "Paper Outline",
    );
    fireEvent.click(within(generalMenu).getByTestId(`mention-option-${generalChatB.id}`));
    fireEvent.change(screen.getByTestId("chat-input"), {
      target: { value: "Add methodology section" },
    });
    fireEvent.keyDown(screen.getByTestId("chat-input"), { key: "Enter" });

    expect(await screen.findByTestId("composer-mail-sent-notice")).toHaveTextContent(
      "Sent to Paper Outline",
    );
    expect(sendMailSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        projectId: GENERAL_PROJECT_ID,
        fromSessionId: generalChatA.id,
        target: generalChatB.id,
        body: "Add methodology section",
      }),
    );
  });
});
