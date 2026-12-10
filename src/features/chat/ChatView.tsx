import { AlertCircle, Folder, Globe } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { MessagePartView_Serialize } from "../../bindings/tauri";
import { Badge } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { PlanArtifactCard } from "../artifacts/PlanArtifactCard";
import { InterruptCard } from "../interrupts/InterruptCard";
import { ChatComposer } from "./ChatComposer";
import { ChatHeader } from "./ChatHeader";
import { CheckpointPanel } from "./CheckpointPanel";
import { MessageBubble, OptimisticUserBubble, StreamingAssistantBubble } from "./MessageBubble";
import { SubagentCard } from "./SubagentCard";
import { TodoBlock } from "./TodoBlock";

export function ChatView() {
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const transcriptsBySession = useAppSelector((s) => s.transcriptsBySession);
  const streamingBySession = useAppSelector((s) => s.streamingBySession);
  const turnMetaBySession = useAppSelector((s) => s.turnMetaBySession);
  const pendingInterruptBySession = useAppSelector((s) => s.pendingInterruptBySession);
  const toolEventsBySession = useAppSelector((s) => s.toolEventsBySession);
  const plansBySession = useAppSelector((s) => s.plansBySession);
  const todosBySession = useAppSelector((s) => s.todosBySession);
  const subagentsBySession = useAppSelector((s) => s.subagentsBySession);
  const loading = useAppSelector((s) => s.loading);

  const openSettings = useAppSelector((s) => s.openSettings);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);
  const openPathInOs = useAppSelector((s) => s.openPathInOs);
  const approveAndExecutePlan = useAppSelector((s) => s.approveAndExecutePlan);
  const requestPlanChanges = useAppSelector((s) => s.requestPlanChanges);
  const declinePlan = useAppSelector((s) => s.declinePlan);

  const [checkpointsOpen, setCheckpointsOpen] = useState(false);

  const activeProject = projects.find((project) => project.id === activeProjectId) ?? projects[0];
  const sessions = sessionsByProject[activeProjectId] ?? [];
  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const transcript = activeSession ? transcriptsBySession[activeSession.id] : undefined;
  const streamState = activeSession ? streamingBySession[activeSession.id] : undefined;
  const sessionTurnMeta = activeSession ? (turnMetaBySession[activeSession.id] ?? {}) : {};
  const pendingInterrupt = activeSession
    ? (pendingInterruptBySession[activeSession.id] ?? null)
    : null;
  const liveToolEvents = activeSession ? (toolEventsBySession[activeSession.id] ?? []) : [];
  const sessionPlans = activeSession
    ? (plansBySession[activeSession.id] ?? transcript?.plans ?? [])
    : [];
  const sessionTodos = activeSession
    ? (todosBySession[activeSession.id] ?? transcript?.todos ?? [])
    : [];
  const sessionSubagents = activeSession ? (subagentsBySession[activeSession.id] ?? []) : [];

  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const stickToBottomRef = useRef(true);
  const lastSessionIdRef = useRef<string | null>(activeSessionId);

  const messages = transcript?.messages ?? [];
  const compactWindowStart = transcript?.compactWindowStart ?? 0;

  const { pairedCallIds, toolResultsByCallId } = useMemo(() => {
    const callIds = new Set<string>();
    const results = new Map<string, Extract<MessagePartView_Serialize, { type: "toolResult" }>>();
    for (const msg of messages) {
      for (const part of msg.parts) {
        if (part.type === "toolCall") {
          callIds.add(part.id);
        } else if (part.type === "toolResult") {
          results.set(part.toolCallId, part);
        }
      }
    }
    return { pairedCallIds: callIds, toolResultsByCallId: results };
  }, [messages]);

  const visibleMessages = useMemo(
    () =>
      messages.filter((msg) => {
        if (msg.role !== "tool") return true;
        return msg.parts.some(
          (part) => part.type !== "toolResult" || !pairedCallIds.has(part.toolCallId),
        );
      }),
    [messages, pairedCallIds],
  );

  const handleScroll = () => {
    const el = scrollContainerRef.current;
    if (!el) return;
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    stickToBottomRef.current = distanceFromBottom < 80;
  };

  const scrollTriggerKey = `${activeSessionId ?? ""}:${visibleMessages.length}:${streamState?.text.length ?? 0}:${streamState?.reasoning.length ?? 0}:${streamState?.turnActive ? 1 : 0}:${liveToolEvents.length}:${pendingInterrupt?.interruptId ?? ""}:${sessionPlans.length}:${sessionTodos.length}:${sessionSubagents.length}`;
  useEffect(() => {
    if (lastSessionIdRef.current !== activeSessionId) {
      lastSessionIdRef.current = activeSessionId;
      stickToBottomRef.current = true;
      setCheckpointsOpen(false);
    }
    void scrollTriggerKey;
    const el = scrollContainerRef.current;
    if (!el || !stickToBottomRef.current) return;
    el.scrollTop = el.scrollHeight;
  }, [activeSessionId, scrollTriggerKey]);

  if (!activeSession) {
    return (
      <main className="flex min-w-0 flex-1 flex-col bg-[var(--bg-primary)]">
        <ChatHeader />
        <div className="flex flex-1 flex-col items-center justify-center overflow-y-auto px-6 py-10">
          <div className="flex w-full max-w-2xl flex-col gap-6">
            <div className="flex flex-col gap-3">
              <div className="flex items-center gap-2.5">
                <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-secondary)]">
                  {activeProject?.kind === "workspace" ? (
                    <Folder className="h-4 w-4" strokeWidth={1.5} />
                  ) : (
                    <Globe className="h-4 w-4" strokeWidth={1.5} />
                  )}
                </div>
                <div className="flex min-w-0 items-center gap-2">
                  <h1
                    data-testid="workspace-project-name"
                    className="truncate text-lg font-semibold tracking-[-0.014em] text-[var(--text-primary)]"
                  >
                    {activeProject?.name ?? "General"}
                  </h1>
                  <Badge variant="default">
                    {activeProject?.kind === "workspace" ? "Workspace" : "General"}
                  </Badge>
                </div>
              </div>

              {activeProject?.kind === "workspace" ? (
                <div className="flex flex-wrap items-center gap-1.5">
                  {activeProject.roots.length > 0 ? (
                    activeProject.roots.map((root) => (
                      <span
                        key={root}
                        className="max-w-full truncate rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2 py-1 font-mono text-[11px] text-[var(--text-secondary)]"
                      >
                        {root}
                      </span>
                    ))
                  ) : (
                    <span className="text-xs text-[var(--text-muted)]">
                      No folders mounted to this workspace.
                    </span>
                  )}
                  <button
                    type="button"
                    onClick={() => openSettings("projects")}
                    className="px-1.5 py-1 text-xs text-[var(--text-secondary)] underline-offset-4 transition-colors hover:text-[var(--text-primary)] hover:underline"
                  >
                    Manage in Settings
                  </button>
                </div>
              ) : (
                <p className="text-xs leading-relaxed text-[var(--text-secondary)]">
                  Local-first conversations in {activeProject?.name ?? "General"}. Send a message
                  below to start a new thread.
                </p>
              )}
            </div>

            {loading ? (
              <p className="text-xs text-[var(--text-muted)]">Loading workspace...</p>
            ) : (
              <ChatComposer />
            )}
          </div>
        </div>
      </main>
    );
  }

  const firstActiveWindowIdx =
    compactWindowStart > 0 ? visibleMessages.findIndex((msg) => msg.seq >= compactWindowStart) : -1;

  return (
    <main className="flex min-w-0 flex-1 flex-col bg-[var(--bg-primary)]">
      <ChatHeader
        checkpointsOpen={checkpointsOpen}
        onToggleCheckpoints={() => setCheckpointsOpen((prev) => !prev)}
      />

      <CheckpointPanel
        sessionId={activeSession.id}
        open={checkpointsOpen}
        disabled={Boolean(streamState?.turnActive)}
        onClose={() => setCheckpointsOpen(false)}
      />

      <div
        ref={scrollContainerRef}
        onScroll={handleScroll}
        data-testid="chat-transcript"
        className="flex-1 overflow-y-auto px-6 py-6"
      >
        <div className="mx-auto flex w-full max-w-3xl flex-col gap-6">
          {visibleMessages.length === 0 && !streamState?.turnActive ? (
            <div className="flex flex-col items-center justify-center py-20 text-center">
              <p className="text-sm font-semibold tracking-[-0.014em] text-[var(--text-primary)]">
                {activeSession.title}
              </p>
              <p className="mt-1 text-xs text-[var(--text-muted)]">
                Ask anything or attach an image to begin.
              </p>
            </div>
          ) : (
            visibleMessages.map((message, idx) => (
              <div key={message.seq} className="flex flex-col gap-6">
                {idx === firstActiveWindowIdx && firstActiveWindowIdx > 0 && (
                  <div className="flex items-center gap-3 text-[11px] text-[var(--text-muted)]">
                    <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                    <span className="font-mono">Compacted earlier messages</span>
                    <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                  </div>
                )}
                <MessageBubble
                  message={message}
                  turnMeta={sessionTurnMeta[message.seq]}
                  toolResultsByCallId={toolResultsByCallId}
                  disabled={Boolean(streamState?.turnActive)}
                  onFork={(upToSeq) => void forkFromMessage(activeSession.id, upToSeq, null)}
                  onForkAndRerun={(upToSeq, model) =>
                    void forkFromMessage(activeSession.id, upToSeq, model)
                  }
                  onOpenFile={(path) => void openPathInOs(path)}
                />
              </div>
            ))
          )}

          {streamState?.turnActive && (
            <>
              <OptimisticUserBubble
                text={streamState.optimisticUserText}
                attachments={streamState.optimisticAttachments}
              />
              <StreamingAssistantBubble
                stream={streamState}
                toolEvents={liveToolEvents}
                onOpenFile={(path) => void openPathInOs(path)}
              />
            </>
          )}

          {sessionTodos.length > 0 && <TodoBlock items={sessionTodos} />}

          {sessionSubagents.length > 0 && (
            <div className="flex flex-col gap-2">
              {sessionSubagents.map((sub) => (
                <SubagentCard key={sub.subagentId} subagent={sub} />
              ))}
            </div>
          )}

          {sessionPlans.length > 0 && (
            <div className="flex flex-col gap-3">
              {sessionPlans.map((plan) => (
                <PlanArtifactCard
                  key={plan.id}
                  plan={plan}
                  disabled={Boolean(streamState?.turnActive)}
                  onApprove={approveAndExecutePlan}
                  onRequestChanges={requestPlanChanges}
                  onDecline={declinePlan}
                />
              ))}
            </div>
          )}

          {pendingInterrupt && (
            <InterruptCard
              request={pendingInterrupt}
              onResolve={(interruptId, response) =>
                resolveInterrupt(activeSession.id, interruptId, response)
              }
            />
          )}

          {!streamState?.turnActive && streamState?.errorMessage && (
            <div
              role="alert"
              className="flex items-center gap-2 rounded-lg border border-[#3f2226] bg-[#1a1113] px-3 py-2 text-xs text-[#fca5a5]"
            >
              <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
              <span>{streamState.errorMessage}</span>
            </div>
          )}
        </div>
      </div>

      <div className="shrink-0 px-6 pb-5 pt-2">
        <div className="mx-auto w-full max-w-3xl">
          <ChatComposer />
        </div>
      </div>
    </main>
  );
}
