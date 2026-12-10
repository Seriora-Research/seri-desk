import { ArrowUp, GitBranch, Maximize2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import { InterruptCard } from "../interrupts/InterruptCard";
import { MessageBubble, StreamingAssistantBubble } from "./MessageBubble";

export function SplitSessionPane({ sessionId }: { sessionId: string }) {
  const session = useAppSelector((s) => {
    for (const list of Object.values(s.sessionsByProject)) {
      const hit = list.find((item) => item.id === sessionId);
      if (hit) return hit;
    }
    return null;
  });
  const transcript = useAppSelector((s) => s.transcriptsBySession[sessionId]);
  const streamState = useAppSelector((s) => s.streamingBySession[sessionId]);
  const liveToolEvents = useAppSelector((s) => s.toolEventsBySession[sessionId]);
  const pendingInterrupt = useAppSelector((s) => s.pendingInterruptBySession[sessionId] ?? null);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);

  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);
  const selectSession = useAppSelector((s) => s.selectSession);
  const sendSessionMail = useAppSelector((s) => s.sendSessionMail);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const openPathInOs = useAppSelector((s) => s.openPathInOs);

  const [quickDraft, setQuickDraft] = useState("");
  const [sending, setSending] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  const messages = transcript?.messages ?? [];
  const lastMsgCount = messages.length;
  const streamLen = streamState?.text.length ?? 0;

  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    void lastMsgCount;
    void streamLen;
    el.scrollTop = el.scrollHeight;
  }, [lastMsgCount, streamLen]);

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
      aria-label={`Split session ${session.title}`}
      data-testid="split-session-pane"
      className="flex h-full w-[42%] min-w-[320px] max-w-[540px] shrink-0 flex-col overflow-hidden bg-[#0c0c0f]"
    >
      <div className="flex h-9 shrink-0 items-center justify-between gap-2 bg-[#111115] px-3">
        <div className="flex min-w-0 items-center gap-2">
          {session.agentName && (
            <span className="shrink-0 font-mono text-[11px] font-medium text-[#93c5fd]">
              @{session.agentName}
            </span>
          )}
          <span className="truncate text-[12px] font-medium text-[#E4E4E7]">{session.title}</span>
          {session.worktreeBranch && (
            <span
              title={session.worktreeBranch}
              className="hidden items-center gap-1 rounded bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#8E8E99] lg:inline-flex"
            >
              <GitBranch className="h-2.5 w-2.5" strokeWidth={1.6} />
              <span className="max-w-[96px] truncate">{session.worktreeBranch}</span>
            </span>
          )}
          {session.agentState === "working" && (
            <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#93c5fd]" title="Working" />
          )}
          {session.agentState === "waiting-human" && (
            <span
              className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#fcd34d]"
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
            className="inline-flex h-6 w-6 items-center justify-center rounded text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <Maximize2 className="h-3 w-3" strokeWidth={1.6} />
          </button>
          <button
            type="button"
            data-testid="close-split-pane-btn"
            title="Close split view"
            aria-label="Close split view"
            onClick={() => void setSplitSessionId(null)}
            className="inline-flex h-6 w-6 items-center justify-center rounded text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>
      </div>

      <div ref={scrollRef} className="flex-1 overflow-x-hidden overflow-y-auto px-4 py-4">
        {messages.length === 0 && !streamState?.turnActive && !pendingInterrupt ? (
          <p className="py-8 text-center text-[12px] text-[#52525B]">
            No messages yet. Send a mailbox task below to wake this session.
          </p>
        ) : (
          <div className="flex min-w-0 flex-col gap-4">
            {messages
              .filter((m) => m.role !== "tool")
              .map((msg) => (
                <MessageBubble
                  key={`${sessionId}-${msg.seq}`}
                  message={msg}
                  disabled={Boolean(streamState?.turnActive)}
                  onFork={(upToSeq) => void forkFromMessage(sessionId, upToSeq, null)}
                  onForkAndRerun={(upToSeq, model) =>
                    void forkFromMessage(sessionId, upToSeq, model)
                  }
                  onOpenFile={(path) => void openPathInOs(path)}
                />
              ))}
            {streamState?.turnActive && (
              <StreamingAssistantBubble
                stream={streamState}
                toolEvents={liveToolEvents ?? []}
                onOpenFile={(path) => void openPathInOs(path)}
              />
            )}
            {!streamState?.turnActive && session.agentState === "working" && (
              <div
                data-testid="split-pane-background-working"
                className="inline-flex items-center gap-2 py-1 text-[12px] text-[#8E8E99]"
              >
                <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#93c5fd]" />
                <span>Working on mailbox task…</span>
              </div>
            )}
            {pendingInterrupt && (
              <InterruptCard
                request={pendingInterrupt}
                onResolve={(interruptId, response) =>
                  resolveInterrupt(sessionId, interruptId, response)
                }
              />
            )}
          </div>
        )}
      </div>

      <form
        onSubmit={(e) => void handleSendMail(e)}
        className="flex shrink-0 items-center gap-2 bg-[#111115] px-3 py-2"
      >
        <input
          type="text"
          data-testid="split-pane-mail-input"
          placeholder={`Message ${session.agentName ? `@${session.agentName}` : session.title}...`}
          value={quickDraft}
          onChange={(e) => setQuickDraft(e.target.value)}
          className="h-8 flex-1 rounded-lg bg-white/[0.04] px-2.5 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:outline-none focus:ring-1 focus:ring-white/20"
        />
        <button
          type="submit"
          disabled={!quickDraft.trim() || sending}
          data-testid="split-pane-mail-send"
          aria-label="Send mailbox task"
          title="Send to session mailbox"
          className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-white/[0.08] text-[#FAFAFA] transition-colors hover:bg-white/[0.14] disabled:opacity-35"
        >
          <ArrowUp className="h-3.5 w-3.5" strokeWidth={1.8} />
        </button>
      </form>
    </section>
  );
}
