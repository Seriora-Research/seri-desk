import { AlertCircle, Folder, Globe, Plus } from "lucide-react";
import { lazy, memo, Suspense, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  InterruptResponse_Deserialize,
  SessionAgentState,
  SessionMailRecord_Serialize,
} from "../../bindings/tauri";
import { SeriLogo } from "../../components/SeriLogo";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import {
  useActiveLiveStreamStore,
  useAppSelector,
  useLiveStreamSelector,
} from "../../stores/appStore";
import { NEW_CONVERSATION_PARENT_SENTINEL } from "../../stores/slices/connectorsSlice";
import { ChatComposer } from "./ChatComposer";
import { buildChatTurnRailEntries, ChatTurnRail } from "./ChatTurnRail";
import type { SelectedModel } from "./chatModels";
import { MailboxActivityStrip } from "./MailboxActivityStrip";
import {
  FrozenLiveAssistantSegment,
  MessageBubble,
  OptimisticUserBubble,
  StreamingAssistantBubble,
} from "./MessageBubble";
import { QueuedMessagesTray } from "./QueuedMessagesTray";
import { SubagentActivityBar } from "./SubagentCard";
import { TodoBlock } from "./TodoBlock";
import { buildMergedTranscriptItems, type TranscriptRenderItem } from "./transcriptItems";

const ArenaInlinePanel = lazy(() =>
  import("../arena/ArenaInlinePanel").then((m) => ({ default: m.ArenaInlinePanel })),
);
const PlanArtifactCard = lazy(() =>
  import("../artifacts/PlanArtifactCard").then((m) => ({ default: m.PlanArtifactCard })),
);
const InterruptCard = lazy(() =>
  import("../interrupts/InterruptCard").then((m) => ({ default: m.InterruptCard })),
);
const PersistentInlinePanel = lazy(() =>
  import("../persistent/PersistentInlinePanel").then((m) => ({ default: m.PersistentInlinePanel })),
);
const SwarmInlinePanel = lazy(() =>
  import("../swarm/SwarmInlinePanel").then((m) => ({ default: m.SwarmInlinePanel })),
);
const CheckpointPanel = lazy(() =>
  import("./CheckpointPanel").then((m) => ({ default: m.CheckpointPanel })),
);

const EMPTY_TURN_META = {};
const EMPTY_ARRAY: never[] = [];

interface LiveTurnRegionProps {
  sessionId: string;
  agentState?: SessionAgentState;
  onOpenFile: (path: string) => void;
  onLiveContentChange: () => void;
}

const LiveTurnRegion = memo(function LiveTurnRegion({
  sessionId,
  agentState,
  onOpenFile,
  onLiveContentChange,
}: LiveTurnRegionProps) {
  const streamState = useLiveStreamSelector((s) => s.streamingBySession[sessionId]);
  const liveToolEvents = useLiveStreamSelector(
    (s) => s.toolEventsBySession[sessionId] ?? EMPTY_ARRAY,
  );
  const arenaLivePhase = useLiveStreamSelector(
    (s) => s.arenaLiveProgressBySession[sessionId]?.phase ?? "",
  );
  const persistentLivePhase = useLiveStreamSelector(
    (s) => s.persistentLiveBySession[sessionId]?.phase ?? "",
  );
  const swarmLivePhase = useLiveStreamSelector((s) => s.swarmLiveBySession[sessionId]?.phase ?? "");

  const liveTriggerKey = `${streamState?.text.length ?? 0}:${streamState?.reasoning.length ?? 0}:${streamState?.turnActive ? 1 : 0}:${liveToolEvents.length}:${streamState?.injectedSegments.length ?? 0}:${arenaLivePhase}:${persistentLivePhase}:${swarmLivePhase}`;
  const prevTriggerRef = useRef(liveTriggerKey);

  useEffect(() => {
    if (prevTriggerRef.current !== liveTriggerKey) {
      prevTriggerRef.current = liveTriggerKey;
      onLiveContentChange();
    }
  }, [liveTriggerKey, onLiveContentChange]);

  return (
    <>
      {streamState?.turnActive && (
        <>
          <OptimisticUserBubble
            text={streamState.optimisticUserText}
            attachments={streamState.optimisticAttachments}
          />
          {streamState.injectedSegments.map((segment) => (
            <div key={segment.id} className="flex min-w-0 flex-col gap-6">
              <FrozenLiveAssistantSegment
                text={segment.precedingAssistantText}
                reasoning={segment.precedingReasoning}
                toolEvents={segment.precedingToolEvents}
                durationMs={segment.precedingDurationMs}
                onOpenFile={onOpenFile}
              />
              <OptimisticUserBubble
                text={segment.userText}
                attachments={segment.userAttachments}
                badge="Sent early"
              />
            </div>
          ))}
          <StreamingAssistantBubble
            stream={streamState}
            toolEvents={liveToolEvents}
            onOpenFile={onOpenFile}
            onContentGrowth={onLiveContentChange}
          />
        </>
      )}

      {!streamState?.turnActive && agentState === "working" && (
        <div
          data-testid="chat-background-working"
          className="inline-flex items-center gap-2 py-1 text-[12px] text-[var(--ds-text-secondary)]"
        >
          <span className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-status-blue)]" />
          <span>Working on mailbox task…</span>
        </div>
      )}

      {!streamState?.turnActive && streamState?.errorMessage && (
        <div
          role="alert"
          className="ds-border flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{streamState.errorMessage}</span>
        </div>
      )}
    </>
  );
});

export function ChatView() {
  const liveStreamStore = useActiveLiveStreamStore();
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessions = useAppSelector((s) => s.sessionsByProject[s.activeProjectId] ?? EMPTY_ARRAY);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const activeSession = useAppSelector((s) =>
    s.activeSessionId ? (s.sessionsById[s.activeSessionId] ?? null) : null,
  );
  const transcript = useAppSelector((s) =>
    s.activeSessionId ? s.transcriptsBySession[s.activeSessionId] : undefined,
  );
  const turnActive = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.activeStreamingSessionIds[s.activeSessionId]) : false,
  );
  const hasStreamError = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.streamErrorBySession[s.activeSessionId]) : false,
  );
  const sessionTurnMeta = useAppSelector((s) =>
    s.activeSessionId
      ? (s.turnMetaBySession[s.activeSessionId] ?? EMPTY_TURN_META)
      : EMPTY_TURN_META,
  );
  const pendingInterrupt = useAppSelector((s) =>
    s.activeSessionId ? (s.pendingInterruptBySession[s.activeSessionId] ?? null) : null,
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
  const sessionMail = useAppSelector((s) =>
    s.activeSessionId ? (s.sessionMailBySession[s.activeSessionId] ?? EMPTY_ARRAY) : EMPTY_ARRAY,
  );
  const sessionCheckpoints = useAppSelector((s) =>
    s.activeSessionId ? (s.checkpointsBySession[s.activeSessionId] ?? EMPTY_ARRAY) : EMPTY_ARRAY,
  );
  const splitSessionOpen = useAppSelector((s) => Boolean(s.splitSessionId));
  const activeArenaRun = useAppSelector((s) =>
    s.activeSessionId ? (s.arenaRunsBySession[s.activeSessionId] ?? null) : null,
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
  const hasInlinePersistent = Boolean(activePersistentRun);
  const activeSwarmRun = useAppSelector((s) =>
    s.activeSessionId ? (s.swarmRunsBySession[s.activeSessionId] ?? null) : null,
  );
  const hasInlineSwarm = Boolean(activeSwarmRun);
  const loading = useAppSelector((s) => s.loading);

  const checkpointsOpen = useAppSelector((s) => s.checkpointsOpen);
  const setCheckpointsOpen = useAppSelector((s) => s.setCheckpointsOpen);
  const openSettings = useAppSelector((s) => s.openSettings);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const undoToMessage = useAppSelector((s) => s.undoToMessage);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);
  const openCodeFile = useAppSelector((s) => s.openCodeFile);
  const selectSession = useAppSelector((s) => s.selectSession);
  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);
  const openBrowserSplit = useAppSelector((s) => s.openBrowserSplit);
  const approveAndExecutePlan = useAppSelector((s) => s.approveAndExecutePlan);
  const requestPlanChanges = useAppSelector((s) => s.requestPlanChanges);
  const declinePlan = useAppSelector((s) => s.declinePlan);
  const openAttachIntegrationModal = useAppSelector((s) => s.openAttachIntegrationModal);

  const activeProject = useMemo(
    () => projects.find((project) => project.id === activeProjectId) ?? projects[0],
    [projects, activeProjectId],
  );
  const childAgentSessions = useMemo(() => {
    if (!activeSession) {
      return EMPTY_ARRAY;
    }
    const children = sessions.filter(
      (item) => item.parentSessionId === activeSession.id && !item.integrationThread,
    );
    return children.length === 0 ? EMPTY_ARRAY : children;
  }, [activeSession, sessions]);
  const hasIntegrationChildren = useMemo(() => {
    if (!activeSession || activeSession.integrationThread) {
      return false;
    }
    return sessions.some(
      (item) => item.parentSessionId === activeSession.id && Boolean(item.integrationThread),
    );
  }, [activeSession, sessions]);
  const sessionPlans = activeSession
    ? (sessionPlansOverride ?? transcript?.plans ?? EMPTY_ARRAY)
    : EMPTY_ARRAY;
  const sessionTodos = activeSession
    ? (sessionTodosOverride ?? transcript?.todos ?? EMPTY_ARRAY)
    : EMPTY_ARRAY;

  const activeSid = activeSession?.id ?? null;
  const handleCloseCheckpoints = useCallback(() => {
    setCheckpointsOpen(false);
  }, [setCheckpointsOpen]);
  const handleOpenProjectsSettings = useCallback(() => {
    openSettings("projects");
  }, [openSettings]);
  const handleFork = useCallback(
    (upToSeq: number) => {
      if (!activeSid || liveStreamStore.getState().streamingBySession[activeSid]?.turnActive) {
        return;
      }
      void forkFromMessage(activeSid, upToSeq, null);
    },
    [activeSid, forkFromMessage, liveStreamStore],
  );
  const handleUndo = useCallback(
    (messageSeq: number) => {
      if (!activeSid || liveStreamStore.getState().streamingBySession[activeSid]?.turnActive) {
        return;
      }
      void undoToMessage(activeSid, messageSeq);
    },
    [activeSid, liveStreamStore, undoToMessage],
  );
  const handleForkAndRerun = useCallback(
    (upToSeq: number, model: SelectedModel) => {
      if (!activeSid || liveStreamStore.getState().streamingBySession[activeSid]?.turnActive) {
        return;
      }
      void forkFromMessage(activeSid, upToSeq, model);
    },
    [activeSid, forkFromMessage, liveStreamStore],
  );
  const handleOpenFile = useCallback(
    (path: string) => {
      openCodeFile(path);
    },
    [openCodeFile],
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
  const handleResolveInterrupt = useCallback(
    (interruptId: string, response: InterruptResponse_Deserialize) => {
      if (!activeSid) return Promise.resolve();
      return resolveInterrupt(activeSid, interruptId, response);
    },
    [activeSid, resolveInterrupt],
  );

  const scrollContainerRef = useRef<HTMLDivElement>(null);
  const [scrollContentEl, setScrollContentEl] = useState<HTMLDivElement | null>(null);
  const stickToBottomRef = useRef(true);
  const programmaticScrollRef = useRef(false);
  const lastScrollTopRef = useRef(0);
  const lastScrollHeightRef = useRef(0);
  const lastSessionIdRef = useRef<string | null>(activeSessionId);
  const prevTurnActiveRef = useRef(turnActive);
  const scrollWriteRafRef = useRef<number | null>(null);
  const scrollSettleRafRef = useRef<number | null>(null);
  const scrollReadRafRef = useRef<number | null>(null);

  const prevTranscriptRef = useRef<{
    sessionId: string | null;
    items: TranscriptRenderItem[];
  }>({ sessionId: null, items: [] });

  const messages = transcript?.messages ?? EMPTY_ARRAY;
  const compactWindowStart = transcript?.compactWindowStart ?? 0;

  const { visibleMessages, transcriptItems } = useMemo(() => {
    const prevItems =
      prevTranscriptRef.current.sessionId === activeSessionId
        ? prevTranscriptRef.current.items
        : undefined;
    const built = buildMergedTranscriptItems(messages, sessionTurnMeta, prevItems);
    prevTranscriptRef.current = { sessionId: activeSessionId, items: built.transcriptItems };
    return built;
  }, [activeSessionId, messages, sessionTurnMeta]);

  const cancelScheduledScroll = useCallback(() => {
    if (scrollWriteRafRef.current !== null) {
      window.cancelAnimationFrame(scrollWriteRafRef.current);
      scrollWriteRafRef.current = null;
    }
    if (scrollSettleRafRef.current !== null) {
      window.cancelAnimationFrame(scrollSettleRafRef.current);
      scrollSettleRafRef.current = null;
    }
  }, []);

  const detachAutoScroll = useCallback(() => {
    stickToBottomRef.current = false;
    programmaticScrollRef.current = false;
    cancelScheduledScroll();
  }, [cancelScheduledScroll]);

  const applyScrollToBottom = useCallback(() => {
    const el = scrollContainerRef.current;
    if (!el || !stickToBottomRef.current) return;
    programmaticScrollRef.current = true;
    el.scrollTop = el.scrollHeight;
    lastScrollTopRef.current = el.scrollTop;
    lastScrollHeightRef.current = el.scrollHeight;
  }, []);

  const scheduleScrollToBottom = useCallback(
    (settleExtraFrame = false) => {
      if (!stickToBottomRef.current) {
        return;
      }
      if (scrollWriteRafRef.current === null) {
        scrollWriteRafRef.current = window.requestAnimationFrame(() => {
          scrollWriteRafRef.current = null;
          applyScrollToBottom();
          if (settleExtraFrame && stickToBottomRef.current) {
            if (scrollSettleRafRef.current !== null) {
              window.cancelAnimationFrame(scrollSettleRafRef.current);
            }
            scrollSettleRafRef.current = window.requestAnimationFrame(() => {
              scrollSettleRafRef.current = null;
              applyScrollToBottom();
            });
          }
        });
      } else if (settleExtraFrame) {
        if (scrollSettleRafRef.current !== null) {
          window.cancelAnimationFrame(scrollSettleRafRef.current);
        }
        scrollSettleRafRef.current = window.requestAnimationFrame(() => {
          scrollSettleRafRef.current = null;
          applyScrollToBottom();
        });
      }
    },
    [applyScrollToBottom],
  );

  const handleWheel = useCallback(
    (event: React.WheelEvent<HTMLDivElement>) => {
      if (event.deltaY < 0) {
        detachAutoScroll();
      } else if (event.deltaY > 0) {
        const el = scrollContainerRef.current;
        if (el) {
          const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
          if (distanceFromBottom <= 24) {
            stickToBottomRef.current = true;
          }
        }
      }
    },
    [detachAutoScroll],
  );

  const handlePointerDownScrollArea = useCallback(
    (event: React.PointerEvent<HTMLDivElement>) => {
      const el = scrollContainerRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      // Clicking or dragging the native vertical scrollbar detaches auto-scroll immediately.
      if (event.clientX >= rect.left + el.clientWidth) {
        detachAutoScroll();
      }
    },
    [detachAutoScroll],
  );

  const touchStartYRef = useRef<number | null>(null);
  const handleTouchStartScrollArea = useCallback((event: React.TouchEvent<HTMLDivElement>) => {
    touchStartYRef.current = event.touches[0]?.clientY ?? null;
  }, []);

  const handleTouchMoveScrollArea = useCallback(
    (event: React.TouchEvent<HTMLDivElement>) => {
      const startY = touchStartYRef.current;
      const currentY = event.touches[0]?.clientY;
      if (startY !== null && currentY !== undefined && currentY - startY > 6) {
        detachAutoScroll();
      }
    },
    [detachAutoScroll],
  );

  const handleScroll = useCallback(() => {
    if (scrollReadRafRef.current !== null) {
      return;
    }
    scrollReadRafRef.current = window.requestAnimationFrame(() => {
      scrollReadRafRef.current = null;
      const el = scrollContainerRef.current;
      if (!el) return;
      const currentTop = el.scrollTop;
      const currentHeight = el.scrollHeight;
      const distanceFromBottom = currentHeight - currentTop - el.clientHeight;
      const heightChanged = currentHeight !== lastScrollHeightRef.current;
      if (programmaticScrollRef.current) {
        programmaticScrollRef.current = false;
        lastScrollTopRef.current = currentTop;
        lastScrollHeightRef.current = currentHeight;
        return;
      }
      const scrolledDown = currentTop > lastScrollTopRef.current + 1;
      const scrolledUp = currentTop < lastScrollTopRef.current - 1;
      if (scrolledUp && !heightChanged) {
        detachAutoScroll();
      } else if (scrolledDown && distanceFromBottom <= 16) {
        stickToBottomRef.current = true;
      }
      lastScrollTopRef.current = currentTop;
      lastScrollHeightRef.current = currentHeight;
    });
  }, [detachAutoScroll]);

  useEffect(() => {
    return () => {
      cancelScheduledScroll();
      if (scrollReadRafRef.current !== null) {
        window.cancelAnimationFrame(scrollReadRafRef.current);
        scrollReadRafRef.current = null;
      }
    };
  }, [cancelScheduledScroll]);

  const handleJumpToTurn = useCallback((seq: number) => {
    const container = scrollContainerRef.current;
    if (!container) return;
    const target = container.querySelector<HTMLElement>(`[data-turn-seq="${seq}"]`);
    if (!target) return;

    stickToBottomRef.current = false;
    target.scrollIntoView({ behavior: "smooth", block: "start" });
  }, []);

  const visibleSessionMail = useMemo(() => {
    if (!activeSession || sessionMail.length === 0) {
      return EMPTY_ARRAY as readonly SessionMailRecord_Serialize[];
    }
    const swarmWorkerIds = new Set<string>();
    if (activeSwarmRun) {
      for (const worker of activeSwarmRun.workers) {
        swarmWorkerIds.add(worker.sessionId);
      }
    }
    const isSwarmHost = Boolean(activeSwarmRun) || activeSession.title.startsWith("Swarm · ");
    if (isSwarmHost) {
      for (const child of childAgentSessions) {
        swarmWorkerIds.add(child.id);
      }
    }
    if (swarmWorkerIds.size === 0) {
      return sessionMail;
    }
    return sessionMail.filter((mail) => {
      const peerId =
        mail.fromSessionId === activeSession.id ? mail.toSessionId : mail.fromSessionId;
      return !peerId || !swarmWorkerIds.has(peerId);
    });
  }, [activeSession, activeSwarmRun, childAgentSessions, sessionMail]);

  const scrollTriggerKey = `${activeSessionId ?? ""}:${visibleMessages.length}:${turnActive ? 1 : 0}:${pendingInterrupt?.interruptId ?? ""}:${sessionPlans.length}:${sessionTodos.length}:${sessionSubagents.length}:${visibleSessionMail.length}:${hasInlineArena ? 1 : 0}:${activeArenaRun?.runId ?? ""}:${activeArenaRun?.graftPreview ? 1 : 0}:${activeArenaRun?.appliedLaneId ?? ""}:${hasInlinePersistent ? 1 : 0}:${activePersistentRun?.status ?? ""}:${activePersistentRun?.cycles.length ?? 0}:${hasInlineSwarm ? 1 : 0}:${activeSwarmRun?.status ?? ""}:${activeSwarmRun?.boardMessages.length ?? 0}`;
  const prevScrollKeyRef = useRef<string | null>(null);
  useEffect(() => {
    if (lastSessionIdRef.current !== activeSessionId) {
      lastSessionIdRef.current = activeSessionId;
      stickToBottomRef.current = true;
    }
    const turnStarted = !prevTurnActiveRef.current && turnActive;
    const turnEnded = prevTurnActiveRef.current && !turnActive;
    prevTurnActiveRef.current = turnActive;

    if (turnStarted) {
      stickToBottomRef.current = true;
    }

    if (prevScrollKeyRef.current === scrollTriggerKey && !turnStarted && !turnEnded) {
      return;
    }
    prevScrollKeyRef.current = scrollTriggerKey;

    if (turnEnded && stickToBottomRef.current) {
      applyScrollToBottom();
      scheduleScrollToBottom(true);
      return;
    }
    scheduleScrollToBottom(turnStarted);
  }, [activeSessionId, applyScrollToBottom, scheduleScrollToBottom, scrollTriggerKey, turnActive]);

  const isEmptyConversation =
    !activeSession ||
    (transcriptItems.length === 0 &&
      !turnActive &&
      activeSession.agentState !== "working" &&
      activeSession.agentState !== "waiting-human" &&
      activeSession.unreadMailCount === 0 &&
      visibleSessionMail.length === 0 &&
      !pendingInterrupt &&
      sessionPlans.length === 0 &&
      sessionTodos.length === 0 &&
      sessionSubagents.length === 0 &&
      childAgentSessions.length === 0 &&
      !hasInlineArena &&
      !hasInlinePersistent &&
      !hasInlineSwarm &&
      !hasStreamError);

  useEffect(() => {
    if (!scrollContentEl || typeof ResizeObserver === "undefined") {
      return;
    }
    const observer = new ResizeObserver(() => {
      if (stickToBottomRef.current) {
        scheduleScrollToBottom();
      }
    });
    observer.observe(scrollContentEl);
    return () => observer.disconnect();
  }, [scheduleScrollToBottom, scrollContentEl]);

  const firstActiveWindowIdx =
    compactWindowStart > 0
      ? transcriptItems.findIndex((item) => item.firstSeq >= compactWindowStart)
      : -1;

  const turnRailEntries = useMemo(
    () => buildChatTurnRailEntries(transcriptItems, sessionCheckpoints),
    [sessionCheckpoints, transcriptItems],
  );
  const showTurnRail = !isEmptyConversation && !splitSessionOpen && turnRailEntries.length >= 2;

  const hasInlineMode = hasInlineArena || hasInlinePersistent || hasInlineSwarm;
  const modeSplitIndex = hasInlineMode
    ? Math.min(transcriptItems.length, 2)
    : transcriptItems.length;
  const preModeItems = hasInlineMode ? transcriptItems.slice(0, modeSplitIndex) : transcriptItems;
  const postModeItems = hasInlineMode ? transcriptItems.slice(modeSplitIndex) : EMPTY_ARRAY;

  const renderTranscriptRow = (item: TranscriptRenderItem, idx: number) => {
    const useContainment = idx < transcriptItems.length - 2;
    return (
      <div
        key={item.key}
        data-turn-seq={item.kind === "user" ? item.firstSeq : undefined}
        className={`${useContainment ? "ds-transcript-row " : ""}flex min-w-0 flex-col gap-6 scroll-mt-4`}
      >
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
            onFork={handleFork}
            onUndo={handleUndo}
            onForkAndRerun={handleForkAndRerun}
            onOpenFile={handleOpenFile}
          />
        )}
      </div>
    );
  };

  return (
    <main className="flex min-w-[340px] flex-1 flex-col overflow-hidden rounded-tl-[12px] bg-[var(--ds-bg-canvas)]">
      {activeSession && checkpointsOpen && (
        <Suspense fallback={null}>
          <CheckpointPanel
            sessionId={activeSession.id}
            open={checkpointsOpen}
            disabled={turnActive}
            onClose={handleCloseCheckpoints}
          />
        </Suspense>
      )}

      <div className="relative flex min-h-0 flex-1 overflow-hidden">
        {showTurnRail && (
          <ChatTurnRail
            entries={turnRailEntries}
            scrollContainerRef={scrollContainerRef}
            onJumpToTurn={handleJumpToTurn}
          />
        )}

        <div
          ref={scrollContainerRef}
          onScroll={handleScroll}
          onWheel={handleWheel}
          onPointerDown={handlePointerDownScrollArea}
          onTouchStart={handleTouchStartScrollArea}
          onTouchMove={handleTouchMoveScrollArea}
          data-testid="chat-transcript"
          data-empty={isEmptyConversation ? "true" : "false"}
          data-streaming={turnActive ? "true" : "false"}
          className={`flex-1 px-6 ${showTurnRail ? "lg:pl-10" : ""} ${
            isEmptyConversation
              ? "flex flex-col justify-end overflow-hidden pb-7"
              : "overflow-x-hidden overflow-y-auto py-6 [overflow-anchor:none]"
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
                    onClick={handleOpenProjectsSettings}
                    className="ds-focus-ring rounded-[6px] px-1.5 py-0.5 text-[11px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                  >
                    Manage in Settings
                  </button>
                )}
              </div>

              {(!activeSession ||
                (!activeSession.integrationThread &&
                  !hasIntegrationChildren &&
                  !activeSession.title.startsWith("Swarm · "))) && (
                <button
                  type="button"
                  data-testid="empty-attach-integration-btn"
                  onClick={() =>
                    openAttachIntegrationModal(
                      activeSession?.id ?? NEW_CONVERSATION_PARENT_SENTINEL,
                    )
                  }
                  className="ds-border ds-focus-ring mt-4 inline-flex cursor-pointer items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-3 py-1 text-[11.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <Plus className="h-3.5 w-3.5" strokeWidth={1.8} />
                  <span>Attach integration</span>
                </button>
              )}
            </div>
          ) : (
            <div
              ref={setScrollContentEl}
              className="mx-auto flex w-full min-w-0 max-w-3xl flex-col gap-6"
            >
              {preModeItems.map((item, idx) => renderTranscriptRow(item, idx))}

              {activeSession && hasInlineArena && (
                <Suspense fallback={null}>
                  <ArenaInlinePanel sessionId={activeSession.id} />
                </Suspense>
              )}

              {activeSession && hasInlinePersistent && (
                <Suspense fallback={null}>
                  <PersistentInlinePanel sessionId={activeSession.id} />
                </Suspense>
              )}

              {activeSession && hasInlineSwarm && (
                <Suspense fallback={null}>
                  <SwarmInlinePanel sessionId={activeSession.id} />
                </Suspense>
              )}

              {postModeItems.map((item, idx) => renderTranscriptRow(item, modeSplitIndex + idx))}

              {activeSession && (
                <LiveTurnRegion
                  sessionId={activeSession.id}
                  agentState={activeSession.agentState}
                  onOpenFile={handleOpenFile}
                  onLiveContentChange={scheduleScrollToBottom}
                />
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
                <Suspense fallback={null}>
                  <div className="flex flex-col gap-3">
                    {sessionPlans.map((plan) => (
                      <PlanArtifactCard
                        key={plan.id}
                        plan={plan}
                        disabled={turnActive}
                        onApprove={approveAndExecutePlan}
                        onRequestChanges={requestPlanChanges}
                        onDecline={declinePlan}
                      />
                    ))}
                  </div>
                </Suspense>
              )}

              {pendingInterrupt && (
                <Suspense fallback={null}>
                  <InterruptCard
                    request={pendingInterrupt}
                    onResolve={handleResolveInterrupt}
                    isGeneralWorkspace={
                      (activeSession?.projectId ?? activeProjectId) === GENERAL_PROJECT_ID
                    }
                    onOpenPermissions={() => openSettings("permissions")}
                    onFocusBrowser={openBrowserSplit}
                  />
                </Suspense>
              )}

              {activeSession && visibleSessionMail.length > 0 && (
                <MailboxActivityStrip
                  activeSessionId={activeSession.id}
                  items={visibleSessionMail}
                  onOpenSession={handleOpenChildSession}
                />
              )}
            </div>
          )}
        </div>
      </div>

      <div className="shrink-0 px-6 pb-5 pt-2">
        <div className="mx-auto flex w-full max-w-3xl flex-col gap-2">
          {!isEmptyConversation && sessionTodos.length > 0 && <TodoBlock items={sessionTodos} />}
          <QueuedMessagesTray sessionId={activeSession?.id ?? null} />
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
        className={`pointer-events-none ${
          isEmptyConversation ? "flex-[1.15_1_0%]" : "flex-[0_0_0px]"
        }`}
      />
    </main>
  );
}
