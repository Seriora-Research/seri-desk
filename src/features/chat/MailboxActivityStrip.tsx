import { ChevronDown, ChevronRight, Mail } from "lucide-react";
import { memo, useState } from "react";
import type { MailboxMessageStatus, SessionMailRecord_Serialize } from "../../bindings/tauri";
import { RelativeTime } from "../../lib/relativeTime";

export interface MailboxActivityStripProps {
  activeSessionId: string;
  items: readonly SessionMailRecord_Serialize[];
  onOpenSession: (sessionId: string, projectId: string) => void;
}

interface StatusPresentation {
  label: string;
  className: string;
  pulse?: boolean;
}

function presentMailStatus(status: MailboxMessageStatus, outgoing: boolean): StatusPresentation {
  switch (status) {
    case "unread":
      return {
        label: outgoing ? "Queued" : "Unread",
        className: "bg-[var(--ds-accent-soft)] text-[var(--ds-accent)]",
      };
    case "delivered":
      return {
        label: "Working",
        className: "bg-[var(--ds-accent-soft)] text-[var(--ds-status-blue)]",
        pulse: true,
      };
    case "processed":
      return {
        label: outgoing ? "Delivered" : "Processed",
        className: "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]",
      };
    case "dropped":
      return {
        label: "Failed",
        className: "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]",
      };
  }
}

function formatPeerLabel(
  agentName: string | null | undefined,
  sessionTitle: string | null | undefined,
  sessionId: string | null | undefined,
): string {
  if (agentName && agentName.trim().length > 0) {
    return `@${agentName.trim()}`;
  }
  if (sessionTitle && sessionTitle.trim().length > 0) {
    return sessionTitle.trim();
  }
  if (sessionId && sessionId.trim().length > 0) {
    return sessionId.trim();
  }
  return "user";
}

function previewBody(body: string): string {
  return body.replace(/\s+/g, " ").trim();
}

export const MailboxActivityStrip = memo(function MailboxActivityStrip({
  activeSessionId,
  items,
  onOpenSession,
}: MailboxActivityStripProps) {
  const [expanded, setExpanded] = useState(true);

  if (items.length === 0) {
    return null;
  }

  const activeCount = items.filter(
    (item) => item.status === "unread" || item.status === "delivered",
  ).length;
  const hasWorking = items.some((item) => item.status === "delivered");

  return (
    <section
      data-testid="chat-mailbox-strip"
      aria-label="Session mailbox activity"
      className="overflow-hidden rounded-[10px] border border-[var(--ds-border-color)] bg-[var(--ds-bg-subtle)]"
    >
      <button
        type="button"
        data-testid="chat-mailbox-toggle"
        aria-expanded={expanded}
        onClick={() => setExpanded((prev) => !prev)}
        className="ds-focus-ring flex w-full items-center justify-between gap-2 px-3 py-1.5 text-[11.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
      >
        <span className="flex min-w-0 items-center gap-2">
          <Mail className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <span className="text-[var(--ds-text-primary)]">Mailbox · {items.length}</span>
          {activeCount > 0 && (
            <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-accent-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--ds-accent)]">
              <span
                aria-hidden="true"
                className={`h-1.5 w-1.5 rounded-full bg-[var(--ds-status-blue)] ${
                  hasWorking ? "animate-pulse" : ""
                }`}
              />
              <span>{hasWorking ? "Working" : `${activeCount} pending`}</span>
            </span>
          )}
        </span>
        {expanded ? (
          <ChevronDown
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
            strokeWidth={1.6}
          />
        ) : (
          <ChevronRight
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
            strokeWidth={1.6}
          />
        )}
      </button>

      {expanded && (
        <div className="divide-y divide-[var(--ds-border-color)] border-t border-[var(--ds-border-color)]">
          {items.map((item) => {
            const outgoing = item.fromSessionId === activeSessionId;
            const peerLabel = outgoing
              ? formatPeerLabel(item.toAgentName, item.toSessionTitle, item.toSessionId)
              : formatPeerLabel(item.fromAgentName, item.fromSessionTitle, item.fromSessionId);
            const peerSessionId = outgoing ? item.toSessionId : item.fromSessionId;
            const directionLabel = outgoing ? `Sent -> ${peerLabel}` : `From ${peerLabel}`;
            const badge = presentMailStatus(item.status, outgoing);
            const snippet = previewBody(item.body);

            return (
              <div
                key={item.id}
                data-testid={`chat-mailbox-item-${item.id}`}
                className="flex min-w-0 items-center gap-2.5 px-3 py-1.5 text-[12px]"
              >
                {peerSessionId ? (
                  <button
                    type="button"
                    data-testid={`chat-mailbox-jump-${item.id}`}
                    onClick={() => onOpenSession(peerSessionId, item.projectId)}
                    title={`Open ${peerLabel}`}
                    className="ds-focus-ring shrink-0 rounded-[5px] px-1 py-0.5 font-mono text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-accent)]"
                  >
                    {directionLabel}
                  </button>
                ) : (
                  <span className="shrink-0 font-mono text-[11px] font-medium text-[var(--ds-text-primary)]">
                    {directionLabel}
                  </span>
                )}

                <span
                  title={item.body}
                  className="min-w-0 flex-1 truncate text-[12px] text-[var(--ds-text-secondary)]"
                >
                  {snippet}
                </span>

                {item.createdAtMs > 0 && (
                  <RelativeTime
                    timestampMs={item.createdAtMs}
                    className="hidden shrink-0 text-[10.5px] tabular-nums text-[var(--ds-text-muted)] sm:inline"
                  />
                )}

                <span
                  data-testid={`chat-mailbox-status-${item.id}`}
                  className={`inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[10.5px] font-medium ${badge.className}`}
                >
                  {badge.pulse && (
                    <span
                      aria-hidden="true"
                      className="h-1.5 w-1.5 animate-pulse rounded-full bg-current"
                    />
                  )}
                  <span>{badge.label}</span>
                </span>
              </div>
            );
          })}
        </div>
      )}
    </section>
  );
});
