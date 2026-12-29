import { ArrowUp, GitBranch, Maximize2, X } from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  ChatMessageView_Serialize,
  InterruptResponse_Deserialize,
  SessionAgentState,
} from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import {
  useActiveLiveStreamStore,
  useAppSelector,
  useLiveStreamSelector,
} from "../../stores/appStore";
import { InterruptCard } from "../interrupts/InterruptCard";
import type { SelectedModel, ToolActivityItem, TurnMetadata } from "./chatModels";
import { MessageBubble, StreamingAssistantBubble } from "./MessageBubble";
import { QueuedMessagesTray } from "./QueuedMessagesTray";
import { buildFallbackMailRoute } from "./sessionMail";
import { clampSplitPaneWidth } from "./splitPaneBounds";
import { buildMergedTranscriptItems, type TranscriptRenderItem } from "./transcriptItems";

const SPLIT_WIDTH_STORAGE_KEY = "seri.splitPaneWidthPx";
const DEFAULT_SPLIT_WIDTH_PX = 440;
const MIN_SPLIT_WIDTH_PX = 300;
const MAX_SPLIT_VIEWPORT_RATIO = 0.65;

const EMPTY_MESSAGES: readonly ChatMessageView_Serialize[] = [];
const EMPTY_TURN_META: Readonly<Record<number, TurnMetadata>> = {};
const EMPTY_TOOL_EVENTS: readonly ToolActivityItem[] = [];

function loadStoredSplitWidth(): number {
  if (typeof window === "undefined") return DEFAULT_SPLIT_WIDTH_PX;
  try {
    const raw = window.localStorage.getItem(SPLIT_WIDTH_STORAGE_KEY);
    const parsed = raw ? Number.parseInt(raw, 10) : Number.NaN;
    if (Number.isFinite(parsed) && parsed >= MIN_SPLIT_WIDTH_PX) {
      return clampSplitPaneWidth(parsed, MIN_SPLIT_WIDTH_PX, MAX_SPLIT_VIEWPORT_RATIO);
    }
  } catch {
    // Ignore storage unavailability.
  }
  return clampSplitPaneWidth(DEFAULT_SPLIT_WIDTH_PX, MIN_SPLIT_WIDTH_PX, MAX_SPLIT_VIEWPORT_RATIO);
}

interface SplitLiveTurnRegionProps {
  sessionId: string;
  agentState?: SessionAgentState;
  onOpenFile: (path: string) => void;
  onLiveContentChange: () => void;
}

const SplitLiveTurnRegion = memo(function SplitLiveTurnRegion({
  sessionId,
  agentState,
  onOpenFile,
  onLiveContentChange,
}: SplitLiveTurnRegionProps) {
  const streamState = useLiveStreamSelector((s) => s.streamingBySession[sessionId]);
  const liveToolEvents = useLiveStreamSelector(
    (s) => s.toolEventsBySession[sessionId] ?? EMPTY_TOOL_EVENTS,
  );

  const liveKey = `${streamState?.text.length ?? 0}:${streamState?.reasoning.length ?? 0}:${streamState?.turnActive ? 1 : 0}:${liveToolEvents.length}`;
  const prevKeyRef = useRef(liveKey);

  useEffect(() => {
    if (prevKeyRef.current !== liveKey) {
      prevKeyRef.current = liveKey;
      onLiveContentChange();
    }
  }, [liveKey, onLiveContentChange]);

  return (
    <>
      {streamState?.turnActive && (
        <StreamingAssistantBubble
          stream={streamState}
          toolEvents={liveToolEvents}
          onOpenFile={onOpenFile}
          onContentGrowth={onLiveContentChange}
        />
      )}
      {!streamState?.turnActive && agentState === "working" && (
        <div
          data-testid="split-pane-background-working"
          className="inline-flex items-center gap-2 py-1 text-[12px] text-[var(--ds-text-secondary)]"
        >
          <span className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-status-blue)]" />
          <span>Working on mailbox task…</span>
        </div>
      )}
    </>
  );
});

export function SplitSessionPane({ sessionId }: { sessionId: string }) {
  const liveStreamStore = useActiveLiveStreamStore();
  const session = useAppSelector((s) => s.sessionsById[sessionId] ?? null);
  const transcript = useAppSelector((s) => s.transcriptsBySession[sessionId]);
  const turnActive = useAppSelector((s) => Boolean(s.activeStreamingSessionIds[sessionId]));
  const sessionTurnMeta = useAppSelector((s) => s.turnMetaBySession[sessionId] ?? EMPTY_TURN_META);
  const pendingInterrupt = useAppSelector((s) => s.pendingInterruptBySession[sessionId] ?? null);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedEffort = useAppSelector((s) => s.selectedEffort);

  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);
  const selectSession = useAppSelector((s) => s.selectSession);
  const sendSessionMail = useAppSelector((s) => s.sendSessionMail);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const openCodeFile = useAppSelector((s) => s.openCodeFile);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [quickDraft, setQuickDraft] = useState("");
  const [sending, setSending] = useState(false);
  const [paneWidthPx, setPaneWidthPx] = useState<number>(loadStoredSplitWidth);
  const [resizing, setResizing] = useState(false);
  const sectionRef = useRef<HTMLElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [scrollContentEl, setScrollContentEl] = useState<HTMLDivElement | null>(null);
  const stickToBottomRef = useRef(true);
  const programmaticScrollRef = useRef(false);
  const lastScrollTopRef = useRef(0);
  const lastScrollHeightRef = useRef(0);
  const scrollRafRef = useRef<number | null>(null);
  const scrollSettleRafRef = useRef<number | null>(null);
  const scrollReadRafRef = useRef<number | null>(null);
  const prevTurnActiveRef = useRef(turnActive);
  const latestWidthRef = useRef(paneWidthPx);
  latestWidthRef.current = paneWidthPx;

  const prevTranscriptRef = useRef<{
    sessionId: string;
    items: TranscriptRenderItem[];
  }>({ sessionId, items: [] });

  const messages = transcript?.messages ?? EMPTY_MESSAGES;
  const { transcriptItems } = useMemo(() => {
    const prevItems =
      prevTranscriptRef.current.sessionId === sessionId
        ? prevTranscriptRef.current.items
        : undefined;
    const built = buildMergedTranscriptItems(messages, sessionTurnMeta, prevItems);
    prevTranscriptRef.current = { sessionId, items: built.transcriptItems };
    return built;
  }, [messages, sessionId, sessionTurnMeta]);

  const cancelScheduledScroll = useCallback(() => {
    if (scrollRafRef.current !== null) {
      window.cancelAnimationFrame(scrollRafRef.current);
      scrollRafRef.current = null;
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
    const el = scrollRef.current;
    if (!el || !stickToBottomRef.current) return;
    programmaticScrollRef.current = true;
    el.scrollTop = el.scrollHeight;
    lastScrollTopRef.current = el.scrollTop;
    lastScrollHeightRef.current = el.scrollHeight;
  }, []);

  const scheduleScrollToBottom = useCallback(
    (settleExtraFrame = false) => {
      if (!stickToBottomRef.current) return;
      if (scrollRafRef.current === null) {
        scrollRafRef.current = window.requestAnimationFrame(() => {
          scrollRafRef.current = null;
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
        const el = scrollRef.current;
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
      const el = scrollRef.current;
      if (!el) return;
      const rect = el.getBoundingClientRect();
      if (event.clientX >= rect.left + el.clientWidth) {
        detachAutoScroll();
      }
    },
    [detachAutoScroll],
  );

  const handleScroll = useCallback(() => {
    if (scrollReadRafRef.current !== null) return;
    scrollReadRafRef.current = window.requestAnimationFrame(() => {
      scrollReadRafRef.current = null;
      const el = scrollRef.current;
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

  const lastItemCount = transcriptItems.length;
  useEffect(() => {
    const turnStarted = !prevTurnActiveRef.current && turnActive;
    const turnEnded = prevTurnActiveRef.current && !turnActive;
    prevTurnActiveRef.current = turnActive;
    void lastItemCount;
    if (turnStarted) {
      stickToBottomRef.current = true;
    }
    if (turnEnded && stickToBottomRef.current) {
      applyScrollToBottom();
      scheduleScrollToBottom(true);
      return;
    }
    scheduleScrollToBottom(turnStarted);
  }, [applyScrollToBottom, lastItemCount, scheduleScrollToBottom, turnActive]);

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

  useEffect(() => {
    void sidebarOpen;
    const reclamp = () => {
      const containerW = sectionRef.current?.parentElement?.clientWidth ?? window.innerWidth;
      setPaneWidthPx((prev) =>
        clampSplitPaneWidth(prev, MIN_SPLIT_WIDTH_PX, MAX_SPLIT_VIEWPORT_RATIO, containerW),
      );
    };
    const raf = window.requestAnimationFrame(reclamp);
    window.addEventListener("resize", reclamp);
    return () => {
      window.cancelAnimationFrame(raf);
      window.removeEventListener("resize", reclamp);
    };
  }, [sidebarOpen]);

  useEffect(() => {
    if (!resizing) return;
    const handlePointerMove = (event: PointerEvent) => {
      const containerW = sectionRef.current?.parentElement?.clientWidth ?? window.innerWidth;
      const next = clampSplitPaneWidth(
        window.innerWidth - event.clientX,
        MIN_SPLIT_WIDTH_PX,
        MAX_SPLIT_VIEWPORT_RATIO,
        containerW,
      );
      latestWidthRef.current = next;
      sectionRef.current?.style.setProperty("--split-pane-width", `${next}px`);
    };
    const handlePointerUp = () => {
      setResizing(false);
      const finalWidth = latestWidthRef.current;
      setPaneWidthPx(finalWidth);
      sectionRef.current?.style.removeProperty("--split-pane-width");
      try {
        window.localStorage.setItem(SPLIT_WIDTH_STORAGE_KEY, String(finalWidth));
      } catch {
        // Ignore storage errors.
      }
    };
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);
    return () => {
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
    };
  }, [resizing]);

  const handleFork = useCallback(
    (upToSeq: number) => {
      if (liveStreamStore.getState().streamingBySession[sessionId]?.turnActive) return;
      void forkFromMessage(sessionId, upToSeq, null);
    },
    [forkFromMessage, liveStreamStore, sessionId],
  );

  const handleForkAndRerun = useCallback(
    (upToSeq: number, model: SelectedModel) => {
      if (liveStreamStore.getState().streamingBySession[sessionId]?.turnActive) return;
      void forkFromMessage(sessionId, upToSeq, model);
    },
    [forkFromMessage, liveStreamStore, sessionId],
  );

  const handleOpenFile = useCallback(
    (path: string) => {
      openCodeFile(path);
    },
    [openCodeFile],
  );

  const handleResolveInterrupt = useCallback(
    (interruptId: string, response: InterruptResponse_Deserialize) =>
      resolveInterrupt(sessionId, interruptId, response),
    [resolveInterrupt, sessionId],
  );

  if (!session) {
    return null;
  }

  const handleSendMail = async (event: React.FormEvent) => {
    event.preventDefault();
    const trimmed = quickDraft.trim();
    if (!trimmed || sending) return;
    setSending(true);
    try {
      const target = session.agentName ? `@${session.agentName}` : session.id;
      const res = await sendSessionMail({
        projectId: session.projectId,
        fromSessionId: activeSessionId,
        target,
        body: trimmed,
        kind: "task",
        contextRefs: [],
        wake: true,
        ...buildFallbackMailRoute(selectedModel, selectedEffort),
      });
      if (res) {
        setQuickDraft("");
      }
    } finally {
      setSending(false);
    }
  };

  return (
    <section
      ref={sectionRef}
      aria-label={`Split session ${session.title}`}
      data-testid="split-session-pane"
      style={{ width: `var(--split-pane-width, ${paneWidthPx}px)` }}
      className="relative flex h-full min-w-[300px] max-w-[65vw] shrink-0 flex-col overflow-hidden border-l border-[var(--ds-border-color)] bg-[var(--ds-bg-canvas)]"
    >
      <button
        type="button"
        aria-label="Resize split view"
        data-testid="split-pane-resize-handle"
        onPointerDown={(event) => {
          event.preventDefault();
          setResizing(true);
        }}
        onKeyDown={(event) => {
          const maxPx = Math.max(
            MIN_SPLIT_WIDTH_PX,
            Math.round(window.innerWidth * MAX_SPLIT_VIEWPORT_RATIO),
          );
          if (event.key === "ArrowLeft") {
            event.preventDefault();
            setPaneWidthPx((prev) => Math.min(maxPx, prev + 24));
          } else if (event.key === "ArrowRight") {
            event.preventDefault();
            setPaneWidthPx((prev) => Math.max(MIN_SPLIT_WIDTH_PX, prev - 24));
          }
        }}
        className="group absolute top-0 bottom-0 left-0 z-20 w-1.5 cursor-col-resize bg-transparent p-0 focus:outline-none"
      >
        <span
          aria-hidden="true"
          className={`block h-full w-px transition-colors duration-150 ${
            resizing
              ? "bg-[var(--ds-accent)]"
              : "bg-transparent group-hover:bg-[var(--ds-border-strong)]"
          }`}
        />
      </button>

      <div className="ds-header-shadow flex h-9 shrink-0 items-center justify-between gap-2 bg-[var(--ds-bg-elevated)] px-3">
        <div className="flex min-w-0 items-center gap-2">
          {session.agentName && (
            <span className="shrink-0 font-mono text-[11px] font-medium text-[var(--ds-accent)]">
              @{session.agentName}
            </span>
          )}
          <span className="truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
            {session.title}
          </span>
          {session.worktreeBranch && (
            <span
              title={session.worktreeBranch}
              className="hidden items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 font-mono text-[10px] text-[var(--ds-text-secondary)] lg:inline-flex"
            >
              <GitBranch className="h-2.5 w-2.5" strokeWidth={1.6} />
              <span className="max-w-[96px] truncate">{session.worktreeBranch}</span>
            </span>
          )}
          {session.agentState === "working" && (
            <span
              className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-status-blue)]"
              title="Working"
            />
          )}
          {session.agentState === "waiting-human" && (
            <span
              className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-status-orange)]"
              title="Waiting for human approval"
            />
          )}
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            title="Focus in main view"
            aria-label="Focus split session in main view"
            onClick={() => {
              void selectSession(session.id, session.projectId);
              void setSplitSessionId(null);
            }}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <Maximize2 className="h-3 w-3" strokeWidth={1.6} />
          </button>
          <button
            type="button"
            data-testid="close-split-pane-btn"
            title="Close split view"
            aria-label="Close split view"
            onClick={() => void setSplitSessionId(null)}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>
      </div>

      <div
        ref={scrollRef}
        onScroll={handleScroll}
        onWheel={handleWheel}
        onPointerDown={handlePointerDownScrollArea}
        data-streaming={turnActive ? "true" : "false"}
        className="flex-1 overflow-x-hidden overflow-y-auto px-4 py-4 [overflow-anchor:none]"
      >
        {transcriptItems.length === 0 &&
        !turnActive &&
        session.agentState !== "working" &&
        session.agentState !== "waiting-human" &&
        !pendingInterrupt ? (
          <p className="py-8 text-center text-[12px] text-[var(--ds-text-muted)]">
            No messages yet.
          </p>
        ) : (
          <div ref={setScrollContentEl} className="flex min-w-0 flex-col gap-5">
            {transcriptItems.map((item, idx) => (
              <div
                key={`${sessionId}-${item.key}`}
                className={`${idx < transcriptItems.length - 2 ? "ds-transcript-row " : ""}flex min-w-0 flex-col`}
              >
                {item.kind === "user" ? (
                  <MessageBubble
                    message={item.message}
                    onFork={handleFork}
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
                    onForkAndRerun={handleForkAndRerun}
                    onOpenFile={handleOpenFile}
                  />
                )}
              </div>
            ))}
            <SplitLiveTurnRegion
              sessionId={sessionId}
              agentState={session.agentState}
              onOpenFile={handleOpenFile}
              onLiveContentChange={scheduleScrollToBottom}
            />
            {pendingInterrupt && (
              <InterruptCard
                request={pendingInterrupt}
                onResolve={handleResolveInterrupt}
                isGeneralWorkspace={session.projectId === GENERAL_PROJECT_ID}
                onOpenPermissions={() => openSettings("permissions")}
              />
            )}
          </div>
        )}
      </div>

      <div className="shrink-0 px-3 pb-2">
        <QueuedMessagesTray sessionId={sessionId} />
      </div>

      <form
        onSubmit={(e) => void handleSendMail(e)}
        className="flex shrink-0 items-center gap-2 border-t border-[var(--ds-border-color)] bg-[var(--ds-bg-elevated)] px-3 py-2"
      >
        <input
          type="text"
          data-testid="split-pane-mail-input"
          placeholder={`Message ${session.agentName ? `@${session.agentName}` : session.title}...`}
          value={quickDraft}
          onChange={(e) => setQuickDraft(e.target.value)}
          className="ds-input h-8 flex-1 px-2.5 text-[12.5px]"
        />
        <button
          type="submit"
          disabled={!quickDraft.trim() || sending}
          data-testid="split-pane-mail-send"
          aria-label="Send mailbox task"
          title="Send to session mailbox"
          className="ds-focus-ring inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[6px] bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:pointer-events-none disabled:bg-[var(--ds-bg-recessed)] disabled:text-[var(--ds-text-muted)]"
        >
          <ArrowUp className="h-3.5 w-3.5" strokeWidth={1.8} />
        </button>
      </form>
    </section>
  );
}
