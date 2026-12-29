import {
  ArrowRight,
  Check,
  ChevronDown,
  ChevronUp,
  Image as ImageIcon,
  Loader2,
  Pencil,
  Trash2,
  X,
} from "lucide-react";
import { type KeyboardEvent, memo, useEffect, useMemo, useRef, useState } from "react";
import type { QueuedMessage } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";

const EMPTY_QUEUED: readonly QueuedMessage[] = [];

function parseSwarmMentionPrefix(text: string): { handle: string; body: string } | null {
  const match = /^@([a-zA-Z0-9_-]+)\s+([\s\S]+)$/.exec(text.trim());
  if (!match?.[1] || !match[2]) return null;
  return { handle: match[1], body: match[2].trim() };
}

interface QueuedMessageRowProps {
  item: QueuedMessage;
  sessionBusy: boolean;
  blockedByInterrupt: boolean;
  isSwarmContext: boolean;
  onSendEarly: (messageId: string) => void;
  onEditSave: (messageId: string, text: string) => Promise<void>;
  onDelete: (messageId: string) => void;
}

const QueuedMessageRow = memo(function QueuedMessageRow({
  item,
  sessionBusy,
  blockedByInterrupt,
  isSwarmContext,
  onSendEarly,
  onEditSave,
  onDelete,
}: QueuedMessageRowProps) {
  const [editing, setEditing] = useState(false);
  const [editText, setEditText] = useState(item.text);
  const [saving, setSaving] = useState(false);
  const editRef = useRef<HTMLTextAreaElement>(null);

  const isSendingEarly = item.status === "sending-early";

  useEffect(() => {
    if (!editing) {
      setEditText(item.text);
    }
  }, [editing, item.text]);

  useEffect(() => {
    if (editing && editRef.current) {
      editRef.current.focus();
      const len = editRef.current.value.length;
      editRef.current.setSelectionRange(len, len);
    }
  }, [editing]);

  const swarmMention = isSwarmContext ? parseSwarmMentionPrefix(item.text) : null;

  const commitEdit = async () => {
    const trimmed = editText.trim();
    if (trimmed.length === 0 && item.attachments.length === 0) {
      return;
    }
    if (trimmed === item.text.trim()) {
      setEditing(false);
      return;
    }
    setSaving(true);
    try {
      await onEditSave(item.id, trimmed);
      setEditing(false);
    } finally {
      setSaving(false);
    }
  };

  const handleEditKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      setEditText(item.text);
      setEditing(false);
      return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void commitEdit();
    }
  };

  if (editing) {
    return (
      <div
        data-testid={`queued-message-item-${item.id}`}
        className="flex items-start gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-2.5 py-2"
      >
        <textarea
          ref={editRef}
          rows={1}
          value={editText}
          disabled={saving}
          data-testid={`queued-msg-edit-input-${item.id}`}
          aria-label="Edit queued message text"
          onChange={(event) => setEditText(event.target.value)}
          onKeyDown={handleEditKeyDown}
          className="min-h-[22px] max-h-[120px] flex-1 resize-none overflow-y-auto bg-transparent text-[13px] leading-[1.45] text-[var(--ds-text-primary)] [field-sizing:content] focus:outline-none"
        />
        <div className="flex shrink-0 items-center gap-0.5 pt-0.5">
          <button
            type="button"
            disabled={saving || (editText.trim().length === 0 && item.attachments.length === 0)}
            data-testid={`queued-msg-edit-save-${item.id}`}
            aria-label="Save edit"
            title="Save (Enter)"
            onClick={() => void commitEdit()}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-success-text)] transition-colors hover:bg-[var(--ds-bg-hover)] disabled:pointer-events-none disabled:opacity-40"
          >
            <Check className="h-3.5 w-3.5" strokeWidth={2} />
          </button>
          <button
            type="button"
            disabled={saving}
            data-testid={`queued-msg-edit-cancel-${item.id}`}
            aria-label="Cancel edit"
            title="Cancel (Esc)"
            onClick={() => {
              setEditText(item.text);
              setEditing(false);
            }}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.75} />
          </button>
        </div>
      </div>
    );
  }

  return (
    <div
      data-testid={`queued-message-item-${item.id}`}
      data-status={item.status}
      className="group/qrow flex items-center justify-between gap-3 rounded-[8px] px-1.5 py-1 transition-colors hover:bg-[var(--ds-bg-subtle)]"
    >
      <div className="flex min-w-0 flex-1 items-center gap-2">
        {swarmMention && (
          <span className="shrink-0 rounded-full bg-[var(--ds-accent-soft)] px-2 py-0.5 font-mono text-[11px] font-medium text-[var(--ds-accent)]">
            @{swarmMention.handle}
          </span>
        )}
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium leading-[1.45] text-[var(--ds-text-primary)]">
          {swarmMention ? swarmMention.body : item.text || "(Image attachment)"}
        </span>
        {item.attachments.length > 0 && (
          <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 text-[10.5px] text-[var(--ds-text-muted)]">
            <ImageIcon className="h-2.5 w-2.5" strokeWidth={1.75} />
            <span>{item.attachments.length}</span>
          </span>
        )}
        {isSendingEarly && (
          <span
            data-testid={`queued-msg-injecting-${item.id}`}
            className="inline-flex shrink-0 items-center gap-1 text-[11px] text-[var(--ds-accent)]"
          >
            <Loader2 className="h-3 w-3 animate-spin" strokeWidth={2} />
            <span>Injecting…</span>
          </span>
        )}
      </div>

      <div className="flex shrink-0 items-center gap-0.5">
        <button
          type="button"
          disabled={isSendingEarly || blockedByInterrupt}
          data-testid={`queued-msg-send-early-${item.id}`}
          aria-label={sessionBusy ? "Send early" : "Send now"}
          title={
            blockedByInterrupt
              ? "Resolve the pending approval or prompt first"
              : isSendingEarly
                ? "Injecting into active run…"
                : sessionBusy
                  ? "Send early (inject into current run without dropping ongoing work)"
                  : "Send now"
          }
          onClick={() => onSendEarly(item.id)}
          className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-40"
        >
          <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.65} />
        </button>

        <button
          type="button"
          disabled={isSendingEarly}
          data-testid={`queued-msg-edit-${item.id}`}
          aria-label="Edit queued message"
          title="Edit message"
          onClick={() => setEditing(true)}
          className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:pointer-events-none disabled:opacity-40"
        >
          <Pencil className="h-3.5 w-3.5" strokeWidth={1.6} />
        </button>

        <button
          type="button"
          data-testid={`queued-msg-delete-${item.id}`}
          aria-label="Delete queued message"
          title="Remove from queue"
          onClick={() => onDelete(item.id)}
          className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-danger-text)]"
        >
          <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} />
        </button>
      </div>
    </div>
  );
});

export const QueuedMessagesTray = memo(function QueuedMessagesTray({
  sessionId,
}: {
  sessionId: string | null;
}) {
  const items = useAppSelector((s) =>
    sessionId ? (s.queuedMessagesBySession[sessionId] ?? EMPTY_QUEUED) : EMPTY_QUEUED,
  );
  const turnActive = useAppSelector((s) =>
    sessionId ? Boolean(s.activeStreamingSessionIds[sessionId]) : false,
  );
  const activeSessionAgentWorking = useAppSelector((s) =>
    sessionId ? s.sessionsById[sessionId]?.agentState === "working" : false,
  );
  const pendingInterrupt = useAppSelector((s) =>
    sessionId ? Boolean(s.pendingInterruptBySession[sessionId]) : false,
  );
  const queuePaused = useAppSelector((s) =>
    sessionId ? Boolean(s.queuePausedBySession[sessionId]) : false,
  );
  const activePersistentRunning = useAppSelector((s) =>
    sessionId ? Boolean(s.activeModeRunningIds.persistent[sessionId]) : false,
  );
  const persistentCycle = useAppSelector((s) =>
    sessionId ? (s.persistentRunsBySession[sessionId]?.currentCycle ?? 0) : 0,
  );
  const activeSwarmRunning = useAppSelector((s) =>
    sessionId ? Boolean(s.activeModeRunningIds.swarm[sessionId]) : false,
  );
  const activeArenaRunning = useAppSelector((s) =>
    sessionId ? Boolean(s.activeModeRunningIds.arena[sessionId]) : false,
  );
  const backgroundProcesses = useAppSelector((s) => s.backgroundProcesses);

  const updateQueuedMessage = useAppSelector((s) => s.updateQueuedMessage);
  const removeQueuedMessage = useAppSelector((s) => s.removeQueuedMessage);
  const sendQueuedMessageEarly = useAppSelector((s) => s.sendQueuedMessageEarly);

  const [collapsed, setCollapsed] = useState(false);

  const runningBgTasks = useMemo(() => {
    if (!sessionId || backgroundProcesses.length === 0) return [];
    return backgroundProcesses.filter(
      (proc) => proc.sessionId === sessionId && proc.status === "running",
    );
  }, [backgroundProcesses, sessionId]);

  if (!sessionId || items.length === 0) {
    return null;
  }

  const sessionBusy =
    turnActive ||
    activeSessionAgentWorking ||
    activePersistentRunning ||
    activeSwarmRunning ||
    activeArenaRunning;

  let statusSubtitle: string;
  if (pendingInterrupt) {
    statusSubtitle = "Waiting for your response";
  } else if (runningBgTasks.length > 0) {
    const firstLabel = runningBgTasks[0]?.label ?? "background task";
    statusSubtitle =
      runningBgTasks.length === 1
        ? `Waiting on 1 background task: ${firstLabel}`
        : `Waiting on ${runningBgTasks.length} background tasks: ${firstLabel}`;
  } else if (activePersistentRunning) {
    statusSubtitle = `Sends on Cycle ${persistentCycle + 1}`;
  } else if (activeSwarmRunning) {
    statusSubtitle = "Queues for Swarm · click → to steer workers";
  } else if (activeArenaRunning) {
    statusSubtitle = "Sends after Arena finishes";
  } else if (sessionBusy) {
    statusSubtitle = "Sends after agent finishes working";
  } else if (queuePaused) {
    statusSubtitle = "Paused · click → to send or edit";
  } else {
    statusSubtitle = "Ready to send";
  }

  return (
    <section
      data-testid="queued-messages-tray"
      aria-label="Queued messages"
      className="ds-border overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)]"
    >
      <div className="flex items-center justify-between gap-2 px-3.5 py-2">
        <button
          type="button"
          data-testid="queued-messages-header"
          aria-expanded={!collapsed}
          onClick={() => setCollapsed((prev) => !prev)}
          className="ds-focus-ring flex min-w-0 flex-1 items-center gap-2 rounded-[6px] text-left"
        >
          <span className="shrink-0 text-[12.5px] font-medium text-[var(--ds-text-primary)]">
            Queued Messages
          </span>
          <span
            data-testid="queued-messages-count"
            className="inline-flex h-[18px] min-w-[18px] shrink-0 items-center justify-center rounded-full bg-[var(--ds-bg-active)] px-1.5 text-[11px] font-medium tabular-nums text-[var(--ds-text-secondary)]"
          >
            {items.length}
          </span>
          <span
            data-testid="queued-messages-status"
            className="min-w-0 truncate text-[12px] text-[var(--ds-text-muted)]"
          >
            {statusSubtitle}
          </span>
        </button>

        <button
          type="button"
          data-testid="queued-messages-toggle"
          aria-label={collapsed ? "Expand queued messages" : "Collapse queued messages"}
          aria-expanded={!collapsed}
          onClick={() => setCollapsed((prev) => !prev)}
          className={`ds-focus-ring inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] ${
            collapsed ? "ds-border bg-[var(--ds-bg-recessed)]" : ""
          }`}
        >
          {collapsed ? (
            <ChevronUp className="h-3.5 w-3.5" strokeWidth={1.75} />
          ) : (
            <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.75} />
          )}
        </button>
      </div>

      {!collapsed && (
        <div data-testid="queued-messages-list" className="flex flex-col gap-0.5 px-2 pb-2">
          {items.map((item) => (
            <QueuedMessageRow
              key={item.id}
              item={item}
              sessionBusy={sessionBusy}
              blockedByInterrupt={pendingInterrupt}
              isSwarmContext={activeSwarmRunning}
              onSendEarly={(id) => void sendQueuedMessageEarly(sessionId, id)}
              onEditSave={async (id, nextText) => {
                await updateQueuedMessage(sessionId, id, nextText);
              }}
              onDelete={(id) => void removeQueuedMessage(sessionId, id)}
            />
          ))}
        </div>
      )}
    </section>
  );
});
