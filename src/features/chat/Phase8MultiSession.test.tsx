import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { SessionMailRecord_Serialize } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { createPreviewClient } from "../../lib/previewClient";
import { AppStoreContext, createAppStore } from "../../stores/appStore";
import { MailboxActivityStrip } from "./MailboxActivityStrip";
import { MessageBubble } from "./MessageBubble";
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

  it("renders MailboxActivityStrip sent/received items with status badges and jumps to peer session", () => {
    const onOpenSession = vi.fn();
    const outgoingItem: SessionMailRecord_Serialize = {
      id: "mail-out-1",
      projectId: "proj-1",
      fromSessionId: "sess-lead",
      fromAgentName: "lead",
      fromSessionTitle: "Lead Thread",
      toSessionId: "sess-auditor",
      toAgentName: "auditor",
      toSessionTitle: "Swarm · Auditor",
      kind: "task",
      hopDepth: 0,
      correlationId: "corr-1",
      body: "Audit mode_runner fallback routing",
      contextRefs: [],
      status: "delivered",
      createdAtMs: 1_700_000_000_000,
      deliveredAtMs: 1_700_000_001_000,
      processedAtMs: null,
    };
    const incomingItem: SessionMailRecord_Serialize = {
      id: "mail-in-2",
      projectId: "proj-1",
      fromSessionId: "sess-lead",
      fromAgentName: "lead",
      fromSessionTitle: "Lead Thread",
      toSessionId: "sess-current",
      toAgentName: "auditor",
      toSessionTitle: "Auditor",
      kind: "task",
      hopDepth: 0,
      correlationId: "corr-2",
      body: "Check status events",
      contextRefs: [],
      status: "processed",
      createdAtMs: 1_700_000_002_000,
      deliveredAtMs: 1_700_000_002_500,
      processedAtMs: 1_700_000_003_000,
    };

    const { rerender } = render(
      <MailboxActivityStrip
        activeSessionId="sess-lead"
        items={[outgoingItem]}
        onOpenSession={onOpenSession}
      />,
    );

    expect(screen.getByTestId("chat-mailbox-strip")).toHaveTextContent("Mailbox · 1");
    expect(screen.getByTestId("chat-mailbox-item-mail-out-1")).toHaveTextContent(
      "Sent -> @auditor",
    );
    expect(screen.getByTestId("chat-mailbox-item-mail-out-1")).toHaveTextContent(
      "Audit mode_runner fallback routing",
    );
    expect(screen.getByTestId("chat-mailbox-status-mail-out-1")).toHaveTextContent("Working");

    fireEvent.click(screen.getByTestId("chat-mailbox-jump-mail-out-1"));
    expect(onOpenSession).toHaveBeenCalledWith("sess-auditor", "proj-1");

    rerender(
      <MailboxActivityStrip
        activeSessionId="sess-current"
        items={[incomingItem]}
        onOpenSession={onOpenSession}
      />,
    );

    expect(screen.getByTestId("chat-mailbox-item-mail-in-2")).toHaveTextContent("From @lead");
    expect(screen.getByTestId("chat-mailbox-status-mail-in-2")).toHaveTextContent("Processed");

    fireEvent.click(screen.getByTestId("chat-mailbox-jump-mail-in-2"));
    expect(onOpenSession).toHaveBeenCalledWith("sess-lead", "proj-1");
  });

  it("renders <session_mail> user messages cleanly without raw XML tags", () => {
    const store = createAppStore(createPreviewClient());
    render(
      <AppStoreContext.Provider value={store}>
        <MessageBubble
          message={{
            seq: 1,
            role: "user",
            createdAtMs: 1_700_000_000_000,
            parts: [
              {
                type: "text",
                text: '<session_mail from="@lead" kind="task" hop="0">\nCheck mode_runner\n</session_mail>',
              },
            ],
          }}
          onFork={vi.fn()}
          onForkAndRerun={vi.fn()}
        />
      </AppStoreContext.Provider>,
    );

    const block = screen.getByTestId("session-mail-block");
    expect(screen.getByTestId("session-mail-header")).toHaveTextContent("Mailbox · from @lead");
    expect(screen.getByTestId("session-mail-body")).toHaveTextContent("Check mode_runner");
    expect(block.textContent).not.toContain("<session_mail");
    expect(block.textContent).not.toContain("</session_mail>");
  });

  it("passes composer fallback model route on @mention sendSessionMail and shows persistent mailbox strip", async () => {
    const client = createPreviewClient({
      providerKeys: { anthropic: "sk-ant-test-key" },
    });
    const sendMailSpy = vi.spyOn(client, "sendSessionMail");
    const project = await client.createProject({
      name: "FallbackRouteRepo",
      roots: ["/workspace/fallback"],
    });
    const sender = await client.createSession({
      projectId: project.id,
      title: "Main Thread",
    });
    const auditor = await client.createAgentSession({
      projectId: project.id,
      agentName: "auditor",
      title: "Swarm · Auditor",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(store.getState().selectedModel).not.toBeNull();
    });

    await act(async () => {
      await store.getState().selectSession(sender.id, project.id);
    });

    const selectedModel = store.getState().selectedModel;
    expect(selectedModel).not.toBeNull();
    if (!selectedModel) return;
    const composer = screen.getByTestId("chat-input");
    fireEvent.change(composer, { target: { value: "@auditor Check mode_runner" } });
    fireEvent.keyDown(composer, { key: "Enter" });

    expect(await screen.findByTestId("chat-mailbox-strip")).toHaveTextContent("Sent -> @auditor");
    expect(screen.getByTestId("chat-transcript").getAttribute("data-empty")).toBe("false");

    expect(sendMailSpy).toHaveBeenCalledWith(
      expect.objectContaining({
        projectId: project.id,
        fromSessionId: sender.id,
        target: "@auditor",
        body: "Check mode_runner",
        fallbackProviderId: selectedModel.providerId,
        fallbackModelId: selectedModel.modelId,
        fallbackCredentialKind: selectedModel.credentialKind,
      }),
    );

    // Switching to @auditor shows the incoming mailbox strip too.
    await act(async () => {
      await store.getState().selectSession(auditor.id, project.id);
    });
    expect(await screen.findByTestId("chat-mailbox-strip")).toHaveTextContent("From Main Thread");
  });

  it("auto-creates a sender conversation when sending @mention from a new draft chat and caps MailboxActivityStrip to 2 items by default", async () => {
    const client = createPreviewClient({
      providerKeys: { anthropic: "sk-ant-test-key" },
    });
    const project = await client.createProject({
      name: "DraftMentionRepo",
      roots: ["/workspace/draft-mention"],
    });
    await client.createAgentSession({
      projectId: project.id,
      agentName: "auditor",
      title: "Audit Target",
    });

    const store = createAppStore(client);
    render(<App store={store} />);

    await waitFor(() => {
      expect(store.getState().selectedModel).not.toBeNull();
    });

    await act(async () => {
      await store.getState().selectProject(project.id);
      store.getState().startNewConversation();
    });
    expect(store.getState().activeSessionId).toBeNull();

    const composer = screen.getByTestId("chat-input");
    fireEvent.change(composer, { target: { value: "@auditor Check overlay recovery" } });
    fireEvent.keyDown(composer, { key: "Enter" });

    expect(await screen.findByTestId("chat-mailbox-strip")).toHaveTextContent("Sent -> @auditor");
    const createdSenderId = store.getState().activeSessionId;
    expect(createdSenderId).not.toBeNull();

    // Send 2 more messages so there are 3 total -> only 2 shown by default until Show all is clicked.
    fireEvent.change(composer, { target: { value: "@auditor Second check" } });
    fireEvent.keyDown(composer, { key: "Enter" });
    fireEvent.change(composer, { target: { value: "@auditor Third check" } });
    fireEvent.keyDown(composer, { key: "Enter" });

    const showAllBtn = await screen.findByTestId("chat-mailbox-show-all");
    expect(showAllBtn).toHaveTextContent("Show all (3)");
    expect(screen.getAllByTestId(/^chat-mailbox-item-/)).toHaveLength(2);

    fireEvent.click(showAllBtn);
    expect(screen.getAllByTestId(/^chat-mailbox-item-/)).toHaveLength(3);
  });
});
