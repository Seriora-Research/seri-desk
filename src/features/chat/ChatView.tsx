import { AlertCircle, Folder, Globe } from "lucide-react";
import { useEffect, useMemo, useRef } from "react";
import type { ChatMessageView_Serialize, MessagePartView_Serialize } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import { PlanArtifactCard } from "../artifacts/PlanArtifactCard";
import { InterruptCard } from "../interrupts/InterruptCard";
import { ChatComposer } from "./ChatComposer";
import { CheckpointPanel } from "./CheckpointPanel";
import type { ToolActivityItem, TurnMetadata } from "./chatModels";
import { MessageBubble, OptimisticUserBubble, StreamingAssistantBubble } from "./MessageBubble";
import { SubagentCard } from "./SubagentCard";
import { TodoBlock } from "./TodoBlock";

type TranscriptRenderItem =
  | {
      kind: "user";
      key: string;
      firstSeq: number;
      message: ChatMessageView_Serialize;
    }
  | {
      kind: "assistant-turn";
      key: string;
      firstSeq: number;
      primaryMessage: ChatMessageView_Serialize;
      mergedText: string;
      mergedImages: { sha256: string; mime: string; url: string }[];
      mergedToolActivities: ToolActivityItem[];
      turnMeta?: TurnMetadata;
      workDurationMs: number | null;
    };

function extractToolActivitiesFromMessages(
  group: readonly ChatMessageView_Serialize[],
  toolResultsByCallId: ReadonlyMap<
    string,
    Extract<MessagePartView_Serialize, { type: "toolResult" }>
  >,
): ToolActivityItem[] {
  const items: ToolActivityItem[] = [];
  for (const msg of group) {
    for (const part of msg.parts) {
      if (part.type === "toolCall") {
        const result = toolResultsByCallId.get(part.id);
        const isDenied =
          Boolean(result?.isError) &&
          Boolean(result?.content && /^Permission denied|^User denied/i.test(result.content));
        items.push({
          callId: part.id,
          name: part.name,
          argumentsJson: part.argumentsJson,
          status: !result ? "ok" : isDenied ? "denied" : result.isError ? "error" : "ok",
          outputPreview: result ? (result.content.split("\n")[0] ?? result.content) : null,
          outputContent: result?.content ?? null,
          diff: result?.diff ?? null,
          denialKind: null,
          denialReason: isDenied ? (result?.content ?? null) : null,
        });
      } else if (msg.role === "tool" && part.type === "toolResult") {
        items.push({
          callId: part.toolCallId,
          name: "tool",
          argumentsJson: "{}",
          status: part.isError ? "error" : "ok",
          outputPreview: part.content.split("\n")[0] ?? part.content,
          outputContent: part.content,
          diff: part.diff ?? null,
          denialKind: null,
          denialReason: null,
        });
      }
    }
  }
  return items;
}

function buildTranscriptItems(
  visibleMessages: readonly ChatMessageView_Serialize[],
  toolResultsByCallId: ReadonlyMap<
    string,
    Extract<MessagePartView_Serialize, { type: "toolResult" }>
  >,
  sessionTurnMeta: Readonly<Record<number, TurnMetadata>>,
): TranscriptRenderItem[] {
  const out: TranscriptRenderItem[] = [];
  let pendingAssistantRun: ChatMessageView_Serialize[] = [];
  let prevUserTimestampMs: number | null = null;

  const flushAssistantRun = () => {
    if (pendingAssistantRun.length === 0) return;
    const first = pendingAssistantRun[0];
    const last = pendingAssistantRun[pendingAssistantRun.length - 1];
    if (!first || !last) {
      pendingAssistantRun = [];
      return;
    }

    const textChunks: string[] = [];
    const images: { sha256: string; mime: string; url: string }[] = [];
    let mergedMeta: TurnMetadata | undefined;
    const reasoningParts: string[] = [];

    for (const msg of pendingAssistantRun) {
      for (const part of msg.parts) {
        if (part.type === "text" && part.text.trim().length > 0) {
          textChunks.push(part.text);
        } else if (part.type === "artifactImage") {
          images.push(part);
        }
      }
      const meta = sessionTurnMeta[msg.seq];
      if (meta) {
        mergedMeta = meta;
        if (meta.reasoning.trim().length > 0) {
          reasoningParts.push(meta.reasoning.trim());
        }
      }
    }

    if (mergedMeta && reasoningParts.length > 1) {
      mergedMeta = { ...mergedMeta, reasoning: reasoningParts.join("\n\n") };
    }

    const startMs =
      prevUserTimestampMs !== null && last.createdAtMs >= prevUserTimestampMs
        ? prevUserTimestampMs
        : first.createdAtMs;
    const wallSpanMs = last.createdAtMs > startMs ? last.createdAtMs - startMs : 0;
    const metaLatencyMs = mergedMeta?.latencyMs ?? 0;
    const workDurationMs = Math.max(wallSpanMs, metaLatencyMs) || null;

    out.push({
      kind: "assistant-turn",
      key: `turn-${first.seq}-${last.seq}`,
      firstSeq: first.seq,
      primaryMessage: last,
      mergedText: textChunks.join("\n\n"),
      mergedImages: images,
      mergedToolActivities: extractToolActivitiesFromMessages(
        pendingAssistantRun,
        toolResultsByCallId,
      ),
      turnMeta: mergedMeta,
      workDurationMs,
    });
    pendingAssistantRun = [];
  };

  for (const msg of visibleMessages) {
    if (msg.role === "user") {
      flushAssistantRun();
      prevUserTimestampMs = msg.createdAtMs;
      out.push({
        kind: "user",
        key: `user-${msg.seq}`,
        firstSeq: msg.seq,
        message: msg,
      });
    } else {
      pendingAssistantRun.push(msg);
    }
  }
  flushAssistantRun();
  return out;
}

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

  const checkpointsOpen = useAppSelector((s) => s.checkpointsOpen);
  const setCheckpointsOpen = useAppSelector((s) => s.setCheckpointsOpen);
  const openSettings = useAppSelector((s) => s.openSettings);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const undoToMessage = useAppSelector((s) => s.undoToMessage);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);
  const openPathInOs = useAppSelector((s) => s.openPathInOs);
  const approveAndExecutePlan = useAppSelector((s) => s.approveAndExecutePlan);
  const requestPlanChanges = useAppSelector((s) => s.requestPlanChanges);
  const declinePlan = useAppSelector((s) => s.declinePlan);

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

  const transcriptItems = useMemo(
    () => buildTranscriptItems(visibleMessages, toolResultsByCallId, sessionTurnMeta),
    [visibleMessages, toolResultsByCallId, sessionTurnMeta],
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
      !pendingInterrupt &&
      sessionPlans.length === 0 &&
      sessionTodos.length === 0 &&
      sessionSubagents.length === 0 &&
      !streamState?.errorMessage);

  const firstActiveWindowIdx =
    compactWindowStart > 0
      ? transcriptItems.findIndex((item) => item.firstSeq >= compactWindowStart)
      : -1;

  return (
    <main className="flex min-w-0 flex-1 flex-col overflow-hidden rounded-tl-xl bg-[var(--bg-primary)]">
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
            <svg
              width="30"
              height="30"
              viewBox="0 0 24 24"
              fill="none"
              aria-hidden="true"
              className="mb-4 text-white/20"
            >
              <path
                d="M12 3.2C8.4 3.2 5.7 5.4 5.7 8.4c0 2.7 2.2 4.1 5.6 4.9l1.4.33c2.4.57 3.6 1.25 3.6 2.55 0 1.6-1.6 2.62-4.1 2.62-2.2 0-3.9-.86-4.7-2.2l-2.1 1.45C6.7 20.1 9.1 21.2 12.2 21.2c3.9 0 6.7-2.2 6.7-5.3 0-2.8-2.1-4.2-5.7-5.05l-1.4-.33c-2.2-.52-3.5-1.15-3.5-2.32 0-1.45 1.4-2.4 3.7-2.4 1.9 0 3.3.7 4.1 1.85l2.05-1.42C16.9 4.2 14.8 3.2 12 3.2Z"
                fill="currentColor"
              />
            </svg>

            <h1 className="text-[22px] font-semibold tracking-[-0.024em] text-[#FAFAFA]">
              {activeSession && activeSession.title !== "New session"
                ? activeSession.title
                : "Where should we pick up?"}
            </h1>

            <div className="mt-2.5 flex flex-wrap items-center justify-center gap-1.5">
              <span
                data-testid={!activeSession ? "workspace-project-name" : undefined}
                className="inline-flex items-center gap-1.5 rounded-full bg-white/[0.045] px-2.5 py-0.5 text-[11.5px] font-medium text-[#A1A1AA]"
              >
                {activeProject?.kind === "workspace" ? (
                  <Folder className="h-3 w-3 text-[#71717A]" strokeWidth={1.6} />
                ) : (
                  <Globe className="h-3 w-3 text-[#71717A]" strokeWidth={1.6} />
                )}
                <span>{activeProject?.name ?? "General"}</span>
              </span>

              {activeProject?.kind === "workspace" &&
                activeProject.roots.map((root) => (
                  <span
                    key={root}
                    className="max-w-xs truncate rounded-full bg-white/[0.03] px-2.5 py-0.5 font-mono text-[10.5px] text-[#71717A]"
                  >
                    {root}
                  </span>
                ))}

              {activeProject?.kind === "workspace" && (
                <button
                  type="button"
                  onClick={() => openSettings("projects")}
                  className="px-1.5 py-0.5 text-[11px] text-[#71717A] transition-colors hover:text-[#D4D4D8]"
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
                  <div className="flex items-center gap-3 text-[11px] text-[var(--text-muted)]">
                    <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                    <span className="font-mono">Compacted earlier messages</span>
                    <div className="h-px flex-1 bg-[var(--border-hairline)]" />
                  </div>
                )}
                {item.kind === "user" ? (
                  <MessageBubble
                    message={item.message}
                    disabled={Boolean(streamState?.turnActive)}
                    onFork={(upToSeq) => void forkFromMessage(activeSession.id, upToSeq, null)}
                    onUndo={(messageSeq) => void undoToMessage(activeSession.id, messageSeq)}
                    onForkAndRerun={(upToSeq, model) =>
                      void forkFromMessage(activeSession.id, upToSeq, model)
                    }
                    onOpenFile={(path) => void openPathInOs(path)}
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
                    onFork={(upToSeq) => void forkFromMessage(activeSession.id, upToSeq, null)}
                    onUndo={(messageSeq) => void undoToMessage(activeSession.id, messageSeq)}
                    onForkAndRerun={(upToSeq, model) =>
                      void forkFromMessage(activeSession.id, upToSeq, model)
                    }
                    onOpenFile={(path) => void openPathInOs(path)}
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
                  onOpenFile={(path) => void openPathInOs(path)}
                />
              </>
            )}

            {!streamState?.turnActive && activeSession?.agentState === "working" && (
              <div
                data-testid="chat-background-working"
                className="inline-flex items-center gap-2 py-1 text-[12px] text-[#8E8E99]"
              >
                <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#93c5fd]" />
                <span>Working on mailbox task…</span>
              </div>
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
                className="flex items-center gap-2 rounded-lg bg-[#241316] px-3 py-2 text-xs text-[#fca5a5]"
              >
                <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                <span>{streamState.errorMessage}</span>
              </div>
            )}
          </div>
        )}
      </div>

      <div className="shrink-0 px-6 pb-5 pt-2">
        <div className="mx-auto w-full max-w-3xl">
          {loading && !activeSession ? (
            <p className="py-3 text-center text-xs text-[#71717A]">Loading workspace...</p>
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
