import { ChevronDown, ChevronRight, Mail } from "lucide-react";
import { memo, useState } from "react";
import type { MailboxMessageStatus, SessionMailRecord_Serialize } from "../../bindings/tauri";
import { RelativeTime } from "../../lib/relativeTime";

const DEFAULT_VISIBLE_ITEMS = 2;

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
        className: "text-[var(--ds-accent)]",
      };
    case "delivered":
      return {
        label: "Working",
        className: "text-[var(--ds-status-blue)]",
        pulse: true,
      };
    case "processed":
      return {
        label: outgoing ? "Delivered" : "Processed",
        className: "text-[var(--ds-text-muted)]",
      };
    case "dropped":
      return {
        label: "Failed",
        className: "text-[var(--ds-danger-text)]",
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
  const [showAll, setShowAll] = useState(false);

  if (items.length === 0) {
    return null;
  }

  const activeCount = items.filter(
    (item) => item.status === "unread" || item.status === "delivered",
  ).length;
  const hasWorking = items.some((item) => item.status === "delivered");
  const hasOverflow = items.length > DEFAULT_VISIBLE_ITEMS;
  const visibleItems =
    showAll || !hasOverflow ? items : items.slice(items.length - DEFAULT_VISIBLE_ITEMS);

  return (
    <section
      data-testid="chat-mailbox-strip"
      aria-label="Session mailbox activity"
      className="flex flex-col gap-1.5 border-t border-[var(--ds-border-color)]/50 pt-3"
    >
      <div className="flex items-center justify-between gap-2">
        <button
          type="button"
          data-testid="chat-mailbox-toggle"
          aria-expanded={expanded}
          onClick={() => setExpanded((prev) => !prev)}
          className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[5px] py-0.5 text-[11.5px] font-medium text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
        >
          <Mail className="h-3 w-3 shrink-0 opacity-80" strokeWidth={1.6} />
          <span>Mailbox · {items.length}</span>
          {activeCount > 0 && (
            <span className="inline-flex items-center gap-1 text-[10.5px] font-medium text-[var(--ds-status-blue)]">
              <span
                aria-hidden="true"
                className={`h-1.5 w-1.5 rounded-full bg-current ${hasWorking ? "animate-pulse" : ""}`}
              />
              <span>{hasWorking ? "Working" : `${activeCount} pending`}</span>
            </span>
          )}
          {expanded ? (
            <ChevronDown className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.6} />
          ) : (
            <ChevronRight className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.6} />
          )}
        </button>

        {expanded && hasOverflow && (
          <button
            type="button"
            data-testid="chat-mailbox-show-all"
            onClick={() => setShowAll((prev) => !prev)}
            className="ds-focus-ring rounded-[5px] px-1.5 py-0.5 text-[11px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
          >
            {showAll ? "Show less" : `Show all (${items.length})`}
          </button>
        )}
      </div>

      {expanded && (
        <div className="flex flex-col gap-1">
          {visibleItems.map((item) => {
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
                className="flex min-w-0 items-center gap-2 rounded-[6px] px-1.5 py-1 text-[12px] transition-colors hover:bg-[var(--ds-bg-subtle)]"
              >
                {peerSessionId ? (
                  <button
                    type="button"
                    data-testid={`chat-mailbox-jump-${item.id}`}
                    onClick={() => onOpenSession(peerSessionId, item.projectId)}
                    title={`Open ${peerLabel}`}
                    className="ds-focus-ring shrink-0 rounded-[4px] font-mono text-[11px] font-medium text-[var(--ds-accent)] transition-opacity hover:opacity-80"
                  >
                    {directionLabel}
                  </button>
                ) : (
                  <span className="shrink-0 font-mono text-[11px] font-medium text-[var(--ds-text-secondary)]">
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
                  className={`inline-flex shrink-0 items-center gap-1 text-[10.5px] font-medium ${badge.className}`}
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
