import { AlertCircle, Folder, Globe } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef } from "react";
import { SeriLogo } from "../../components/SeriLogo";
import { useAppSelector } from "../../stores/appStore";
import { ArenaInlinePanel } from "../arena/ArenaInlinePanel";
import { PlanArtifactCard } from "../artifacts/PlanArtifactCard";
import { InterruptCard } from "../interrupts/InterruptCard";
import { PersistentInlinePanel } from "../persistent/PersistentInlinePanel";
import { SwarmInlinePanel } from "../swarm/SwarmInlinePanel";
import { ChatComposer } from "./ChatComposer";
import { CheckpointPanel } from "./CheckpointPanel";
import type { SelectedModel } from "./chatModels";
import { MessageBubble, OptimisticUserBubble, StreamingAssistantBubble } from "./MessageBubble";
import { SubagentActivityBar } from "./SubagentCard";
import { TodoBlock } from "./TodoBlock";
import { buildMergedTranscriptItems } from "./transcriptItems";

const EMPTY_TURN_META = {};
const EMPTY_ARRAY: never[] = [];

export function ChatView() {
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessions = useAppSelector((s) => s.sessionsByProject[s.activeProjectId] ?? EMPTY_ARRAY);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const transcript = useAppSelector((s) =>
    s.activeSessionId ? s.transcriptsBySession[s.activeSessionId] : undefined,
  );
  const streamState = useAppSelector((s) =>
    s.activeSessionId ? s.streamingBySession[s.activeSessionId] : undefined,
  );
  const sessionTurnMeta = useAppSelector((s) =>
    s.activeSessionId
      ? (s.turnMetaBySession[s.activeSessionId] ?? EMPTY_TURN_META)
      : EMPTY_TURN_META,
  );
  const pendingInterrupt = useAppSelector((s) =>
    s.activeSessionId ? (s.pendingInterruptBySession[s.activeSessionId] ?? null) : null,
  );
  const liveToolEvents = useAppSelector((s) =>
    s.activeSessionId ? (s.toolEventsBySession[s.activeSessionId] ?? EMPTY_ARRAY) : EMPTY_ARRAY,
  );
  const sessionPlansOverride = useAppSelector((s) =>
    s.activeSessionId ? s.plansBySession[s.activeSessionId] : undefined,
  );
  const sessionTodosOverride = useAppSelector((s) =>
    s.activeSessionId ? s.todosBySession[s.activeSessionId] : undefined,
  );
  const sessionSubagents = useAppSelector((s) =>
    s.activeSessionId ? (s.subagentsBySession[s.activeSessionId] ?? EMPTY_ARRAY) : EMPTY_ARRAY,
  );
  const activeArenaRun = useAppSelector((s) =>
    s.activeSessionId ? (s.arenaRunsBySession[s.activeSessionId] ?? null) : null,
  );
  const activeArenaLive = useAppSelector((s) =>
    s.activeSessionId ? (s.arenaLiveProgressBySession[s.activeSessionId] ?? null) : null,
  );
  const activeArenaRunning = useAppSelector((s) =>
    s.activeSessionId ? s.arenaRunningSessionId === s.activeSessionId : false,
  );
  const activeArenaDismissed = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.arenaPanelDismissedBySession[s.activeSessionId]) : false,
  );
  const hasInlineArena = activeArenaRunning || (Boolean(activeArenaRun) && !activeArenaDismissed);
  const activePersistentRun = useAppSelector((s) =>
    s.activeSessionId ? (s.persistentRunsBySession[s.activeSessionId] ?? null) : null,
  );
  const activePersistentLive = useAppSelector((s) =>
    s.activeSessionId ? (s.persistentLiveBySession[s.activeSessionId] ?? null) : null,
  );
  const hasInlinePersistent = Boolean(activePersistentRun);
  const activeSwarmRun = useAppSelector((s) =>
    s.activeSessionId ? (s.swarmRunsBySession[s.activeSessionId] ?? null) : null,
  );
  const activeSwarmLive = useAppSelector((s) =>
    s.activeSessionId ? (s.swarmLiveBySession[s.activeSessionId] ?? null) : null,
  );
  const hasInlineSwarm = Boolean(activeSwarmRun);
  const loading = useAppSelector((s) => s.loading);

  const checkpointsOpen = useAppSelector((s) => s.checkpointsOpen);
  const setCheckpointsOpen = useAppSelector((s) => s.setCheckpointsOpen);
  const openSettings = useAppSelector((s) => s.openSettings);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const undoToMessage = useAppSelector((s) => s.undoToMessage);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);
  const openPathInOs = useAppSelector((s) => s.openPathInOs);
  const selectSession = useAppSelector((s) => s.selectSession);
  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);
  const approveAndExecutePlan = useAppSelector((s) => s.approveAndExecutePlan);
  const requestPlanChanges = useAppSelector((s) => s.requestPlanChanges);
  const declinePlan = useAppSelector((s) => s.declinePlan);

  const activeProject = projects.find((project) => project.id === activeProjectId) ?? projects[0];
  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const childAgentSessions = useMemo(
    () =>
      activeSession ? sessions.filter((item) => item.parentSessionId === activeSession.id) : [],
    [activeSession, sessions],
  );
  const sessionPlans = activeSession
    ? (sessionPlansOverride ?? transcript?.plans ?? EMPTY_ARRAY)
    : EMPTY_ARRAY;
  const sessionTodos = activeSession
    ? (sessionTodosOverride ?? transcript?.todos ?? EMPTY_ARRAY)
    : EMPTY_ARRAY;

  const activeSid = activeSession?.id ?? null;
  const handleFork = useCallback(
    (upToSeq: number) => {
      if (activeSid) {
        void forkFromMessage(activeSid, upToSeq, null);
      }
    },
    [activeSid, forkFromMessage],
  );
  const handleUndo = useCallback(
    (messageSeq: number) => {
      if (activeSid) {
        void undoToMessage(activeSid, messageSeq);
      }
    },
    [activeSid, undoToMessage],
  );
  const handleForkAndRerun = useCallback(
    (upToSeq: number, model: SelectedModel) => {
      if (activeSid) {
        void forkFromMessage(activeSid, upToSeq, model);
      }
    },
    [activeSid, forkFromMessage],
  );
  const handleOpenFile = useCallback(
    (path: string) => {
      void openPathInOs(path);
    },
    [openPathInOs],
  );
  const handleOpenChildSession = useCallback(
    (sessionId: string, projectId: string) => {
      void selectSession(sessionId, projectId);
    },
    [selectSession],
  );
  const handleSplitChildSession = useCallback(
    (sessionId: string) => {
      void setSplitSessionId(sessionId);
    },
    [setSplitSessionId],
  );

  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const stickToBottomRef = useRef(true);
  const lastSessionIdRef = useRef<string | null>(activeSessionId);

  const messages = transcript?.messages ?? EMPTY_ARRAY;
  const compactWindowStart = transcript?.compactWindowStart ?? 0;

  const { visibleMessages, transcriptItems } = useMemo(
    () => buildMergedTranscriptItems(messages, sessionTurnMeta),
    [messages, sessionTurnMeta],
  );

  const handleScroll = useCallback(() => {
    const el = scrollContainerRef.current;
    if (!el) return;
    const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
    stickToBottomRef.current = distanceFromBottom < 80;
  }, []);

  const scrollTriggerKey = `${activeSessionId ?? ""}:${visibleMessages.length}:${streamState?.text.length ?? 0}:${streamState?.reasoning.length ?? 0}:${streamState?.turnActive ? 1 : 0}:${liveToolEvents.length}:${pendingInterrupt?.interruptId ?? ""}:${sessionPlans.length}:${sessionTodos.length}:${sessionSubagents.length}:${hasInlineArena ? 1 : 0}:${activeArenaLive?.phase ?? ""}:${activeArenaRun?.runId ?? ""}:${activeArenaRun?.graftPreview ? 1 : 0}:${activeArenaRun?.appliedLaneId ?? ""}:${hasInlinePersistent ? 1 : 0}:${activePersistentRun?.status ?? ""}:${activePersistentRun?.cycles.length ?? 0}:${activePersistentLive?.phase ?? ""}:${hasInlineSwarm ? 1 : 0}:${activeSwarmRun?.status ?? ""}:${activeSwarmRun?.boardMessages.length ?? 0}:${activeSwarmLive?.phase ?? ""}`;
  useEffect(() => {
    if (lastSessionIdRef.current !== activeSessionId) {
      lastSessionIdRef.current = activeSessionId;
      stickToBottomRef.current = true;
    }
    void scrollTriggerKey;
    const el = scrollContainerRef.current;
    if (!el || !stickToBottomRef.current) return;
    el.scrollTop = el.scrollHeight;
  }, [activeSessionId, scrollTriggerKey]);

  const isEmptyConversation =
    !activeSession ||
    (transcriptItems.length === 0 &&
      !streamState?.turnActive &&
      activeSession.agentState !== "working" &&
      activeSession.agentState !== "waiting-human" &&
      activeSession.unreadMailCount === 0 &&
      !pendingInterrupt &&
      sessionPlans.length === 0 &&
      sessionTodos.length === 0 &&
      sessionSubagents.length === 0 &&
      childAgentSessions.length === 0 &&
      !hasInlineArena &&
      !hasInlinePersistent &&
      !hasInlineSwarm &&
      !streamState?.errorMessage);

  const firstActiveWindowIdx =
    compactWindowStart > 0
      ? transcriptItems.findIndex((item) => item.firstSeq >= compactWindowStart)
      : -1;

  return (
    <main className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-tl-[12px] bg-[var(--ds-bg-canvas)]">
      {activeSession && (
        <CheckpointPanel
          sessionId={activeSession.id}
          open={checkpointsOpen}
          disabled={Boolean(streamState?.turnActive)}
          onClose={() => setCheckpointsOpen(false)}
        />
      )}

      <div
        ref={scrollContainerRef}
        onScroll={handleScroll}
        data-testid="chat-transcript"
        data-empty={isEmptyConversation ? "true" : "false"}
        className={`flex-1 px-6 ${
          isEmptyConversation
            ? "flex flex-col justify-end overflow-hidden pb-7"
            : "overflow-x-hidden overflow-y-auto py-6"
        }`}
      >
        {isEmptyConversation ? (
          <div
            data-testid="chat-empty-state"
            className="mx-auto flex w-full max-w-3xl flex-col items-center text-center"
          >
            <SeriLogo
              width={96}
              height={20}
              className="mb-4 text-[var(--ds-text-muted)] opacity-45"
            />

            <h1 className="text-[22px] font-semibold tracking-[-0.025em] text-[var(--ds-text-primary)]">
              {activeSession && activeSession.title !== "New session"
                ? activeSession.title
                : "Where should we pick up?"}
            </h1>

            <div className="mt-2.5 flex flex-wrap items-center justify-center gap-1.5">
              <span
                data-testid={!activeSession ? "workspace-project-name" : undefined}
                className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
              >
                {activeProject?.kind === "workspace" ? (
                  <Folder className="h-3 w-3 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                ) : (
                  <Globe className="h-3 w-3 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                )}
                <span>{activeProject?.name ?? "General"}</span>
              </span>

              {activeProject?.kind === "workspace" &&
                activeProject.roots.map((root) => (
                  <span
                    key={root}
                    className="max-w-xs truncate rounded-full bg-[var(--ds-bg-subtle)] px-2.5 py-0.5 font-mono text-[10.5px] text-[var(--ds-text-muted)]"
                  >
                    {root}
                  </span>
                ))}

              {activeProject?.kind === "workspace" && (
                <button
                  type="button"
                  onClick={() => openSettings("projects")}
                  className="ds-focus-ring rounded-[6px] px-1.5 py-0.5 text-[11px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                >
                  Manage in Settings
                </button>
              )}
            </div>
          </div>
        ) : (
          <div className="mx-auto flex w-full min-w-0 max-w-3xl flex-col gap-6">
            {transcriptItems.map((item, idx) => (
              <div key={item.key} className="flex min-w-0 flex-col gap-6">
                {idx === firstActiveWindowIdx && firstActiveWindowIdx > 0 && (
                  <div className="flex items-center gap-3 text-[11px] text-[var(--ds-text-muted)]">
                    <div className="h-px flex-1 bg-[var(--ds-border-color)]" />
                    <span className="font-mono">Compacted earlier messages</span>
                    <div className="h-px flex-1 bg-[var(--ds-border-color)]" />
                  </div>
                )}
                {item.kind === "user" ? (
                  <MessageBubble
                    message={item.message}
                    disabled={Boolean(streamState?.turnActive)}
                    onFork={handleFork}
                    onUndo={handleUndo}
                    onForkAndRerun={handleForkAndRerun}
                    onOpenFile={handleOpenFile}
                  />
                ) : (
                  <MessageBubble
                    message={item.primaryMessage}
                    turnMeta={item.turnMeta}
                    mergedToolActivities={item.mergedToolActivities}
                    mergedText={item.mergedText}
                    mergedImages={item.mergedImages}
                    workDurationMs={item.workDurationMs}
                    disabled={Boolean(streamState?.turnActive)}
                    onFork={handleFork}
                    onUndo={handleUndo}
                    onForkAndRerun={handleForkAndRerun}
                    onOpenFile={handleOpenFile}
                  />
                )}
              </div>
            ))}

            {streamState?.turnActive && (
              <>
                <OptimisticUserBubble
                  text={streamState.optimisticUserText}
                  attachments={streamState.optimisticAttachments}
                />
                <StreamingAssistantBubble
                  stream={streamState}
                  toolEvents={liveToolEvents}
                  onOpenFile={handleOpenFile}
                />
              </>
            )}

            {!streamState?.turnActive && activeSession?.agentState === "working" && (
              <div
                data-testid="chat-background-working"
                className="inline-flex items-center gap-2 py-1 text-[12px] text-[var(--ds-text-secondary)]"
              >
                <span className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-status-blue)]" />
                <span>Working on mailbox task…</span>
              </div>
            )}

            {(sessionSubagents.length > 0 || childAgentSessions.length > 0) && (
              <SubagentActivityBar
                subagents={sessionSubagents}
                childSessions={childAgentSessions}
                onOpenSession={handleOpenChildSession}
                onSplitSession={handleSplitChildSession}
              />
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

            {activeSession && hasInlineArena && <ArenaInlinePanel sessionId={activeSession.id} />}

            {activeSession && hasInlinePersistent && (
              <PersistentInlinePanel sessionId={activeSession.id} />
            )}

            {activeSession && hasInlineSwarm && <SwarmInlinePanel sessionId={activeSession.id} />}

            {!streamState?.turnActive && streamState?.errorMessage && (
              <div
                role="alert"
                className="ds-border flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
              >
                <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                <span>{streamState.errorMessage}</span>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="shrink-0 px-6 pb-5 pt-2">
        <div className="mx-auto flex w-full max-w-3xl flex-col gap-2.5">
          {!isEmptyConversation && sessionTodos.length > 0 && <TodoBlock items={sessionTodos} />}
          {loading && !activeSession ? (
            <p className="py-3 text-center text-xs text-[var(--ds-text-muted)]">
              Loading workspace...
            </p>
          ) : (
            <ChatComposer />
          )}
        </div>
      </div>

      <div
        aria-hidden="true"
        data-testid="chat-center-spacer"
        className={`pointer-events-none transition-[flex-grow] duration-500 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
          isEmptyConversation ? "flex-[1.15_1_0%]" : "flex-[0_0_0px]"
        }`}
      />
    </main>
  );
}
