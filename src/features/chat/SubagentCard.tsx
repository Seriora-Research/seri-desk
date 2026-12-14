import { Check, ChevronDown, ChevronRight, Columns2, XCircle } from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import type { SessionSummary, SubagentStatus } from "../../bindings/tauri";
import { formatCostReport, formatTokenCount, type SubagentActivityItem } from "./chatModels";

const EMPTY_CHILD_SESSIONS: readonly SessionSummary[] = [];

export const SubagentDotsSpinner = memo(function SubagentDotsSpinner({
  className = "h-3 w-3",
}: {
  className?: string;
}) {
  return (
    <svg
      viewBox="0 0 12 12"
      fill="currentColor"
      aria-hidden="true"
      className={`shrink-0 text-[var(--ds-text-secondary)] ${className}`}
    >
      <circle cx="3.2" cy="3.2" r="1.45" className="seri-dot-1" />
      <circle cx="8.8" cy="3.2" r="1.45" className="seri-dot-2" />
      <circle cx="3.2" cy="8.8" r="1.45" className="seri-dot-4" />
      <circle cx="8.8" cy="8.8" r="1.45" className="seri-dot-3" />
    </svg>
  );
});

type UnifiedSubagentStatus = "running" | "waiting" | "done" | "error" | "cancelled";

interface UnifiedSubagentRow {
  key: string;
  label: string;
  handle: string | null;
  detail: string | null;
  status: UnifiedSubagentStatus;
  meta: string | null;
  sessionId: string | null;
  projectId: string | null;
}

function mapSubagentStatus(status: SubagentStatus): UnifiedSubagentStatus {
  switch (status) {
    case "started":
      return "running";
    case "succeeded":
      return "done";
    case "failed":
      return "error";
    case "cancelled":
    case "not-run":
      return "cancelled";
  }
}

function mapSessionAgentState(session: SessionSummary): UnifiedSubagentStatus {
  switch (session.agentState) {
    case "working":
      return "running";
    case "waiting-human":
      return "waiting";
    case "error":
      return "error";
    default:
      return "done";
  }
}

function StatusGlyph({ status }: { status: UnifiedSubagentStatus }) {
  if (status === "running") {
    return <SubagentDotsSpinner className="h-3 w-3 text-[var(--ds-text-secondary)]" />;
  }
  if (status === "waiting") {
    return (
      <span className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-[var(--ds-status-orange)]" />
    );
  }
  if (status === "done") {
    return (
      <Check className="h-3 w-3 shrink-0 text-[var(--ds-status-green-mid)]" strokeWidth={1.8} />
    );
  }
  if (status === "error") {
    return <XCircle className="h-3 w-3 shrink-0 text-[var(--ds-status-red)]" strokeWidth={1.6} />;
  }
  return <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--ds-text-muted)]" />;
}

export interface SubagentCardProps {
  subagent: SubagentActivityItem;
}

export const SubagentCard = memo(function SubagentCard({ subagent }: SubagentCardProps) {
  const status = mapSubagentStatus(subagent.status);
  const totalTokens = subagent.usage.inputTokens + subagent.usage.outputTokens;
  const formattedCost = formatCostReport(subagent.cost);

  return (
    <section
      data-testid="subagent-card"
      data-subagent-id={subagent.subagentId}
      aria-label={`Subagent ${subagent.role}`}
      className="flex flex-col gap-0.5 py-1 text-[12.5px]"
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <StatusGlyph status={status} />
          <span className="truncate font-medium text-[var(--ds-text-primary)]">
            {subagent.role}
          </span>
        </div>
        {(totalTokens > 0 || formattedCost) && (
          <div className="flex shrink-0 items-center gap-1.5 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
            {totalTokens > 0 && <span>{formatTokenCount(totalTokens)} tok</span>}
            {formattedCost && <span>{formattedCost}</span>}
          </div>
        )}
      </div>
      {subagent.summary.trim().length > 0 && (
        <p className="pl-5 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
          {subagent.summary}
        </p>
      )}
    </section>
  );
});

export interface SubagentActivityBarProps {
  subagents: readonly SubagentActivityItem[];
  childSessions?: readonly SessionSummary[];
  onOpenSession?: (sessionId: string, projectId: string) => void;
  onSplitSession?: (sessionId: string) => void;
}

export const SubagentActivityBar = memo(function SubagentActivityBar({
  subagents,
  childSessions = EMPTY_CHILD_SESSIONS,
  onOpenSession,
  onSplitSession,
}: SubagentActivityBarProps) {
  const [popoverOpen, setPopoverOpen] = useState(false);
  const [popoverPinned, setPopoverPinned] = useState(false);
  const [completedExpanded, setCompletedExpanded] = useState(false);
  const [expandedDetailKey, setExpandedDetailKey] = useState<string | null>(null);
  const containerRef = useRef<HTMLDivElement>(null);

  const rows = useMemo<UnifiedSubagentRow[]>(() => {
    const list: UnifiedSubagentRow[] = [];

    for (const sub of subagents) {
      const totalTokens = sub.usage.inputTokens + sub.usage.outputTokens;
      const formattedCost = formatCostReport(sub.cost);
      const metaParts: string[] = [];
      if (totalTokens > 0) metaParts.push(`${formatTokenCount(totalTokens)} tok`);
      if (formattedCost) metaParts.push(formattedCost);

      list.push({
        key: `sub-${sub.subagentId}`,
        label: sub.role,
        handle: null,
        detail: sub.summary.trim() || null,
        status: mapSubagentStatus(sub.status),
        meta: metaParts.length > 0 ? metaParts.join(" · ") : null,
        sessionId: null,
        projectId: null,
      });
    }

    for (const session of childSessions) {
      const handle = session.agentName ? `@${session.agentName}` : null;
      list.push({
        key: `sess-${session.id}`,
        label: session.title || handle || "Subagent",
        handle,
        detail:
          session.agentState === "working"
            ? "Working…"
            : session.agentState === "waiting-human"
              ? "Waiting for approval"
              : session.agentState === "error"
                ? "Error"
                : null,
        status: mapSessionAgentState(session),
        meta: null,
        sessionId: session.id,
        projectId: session.projectId,
      });
    }

    return list;
  }, [childSessions, subagents]);

  useEffect(() => {
    if (!popoverPinned) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (
        containerRef.current &&
        event.target instanceof Node &&
        !containerRef.current.contains(event.target)
      ) {
        setPopoverPinned(false);
        setPopoverOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    return () => window.removeEventListener("mousedown", handlePointerDown);
  }, [popoverPinned]);

  if (rows.length === 0) {
    return null;
  }

  const activeRows = rows.filter((r) => r.status === "running" || r.status === "waiting");
  const isRunning = activeRows.length > 0;
  const totalCount = rows.length;

  const renderRowActions = (row: UnifiedSubagentRow) => {
    if (!row.sessionId) return null;
    return (
      <div className="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover/sub:opacity-100">
        {onSplitSession && (
          <button
            type="button"
            data-testid={`subagent-split-${row.sessionId}`}
            title="Watch in Split View"
            aria-label={`Open ${row.handle ?? row.label} in Split View`}
            onClick={(event) => {
              event.stopPropagation();
              onSplitSession(row.sessionId as string);
              setPopoverPinned(false);
              setPopoverOpen(false);
            }}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <Columns2 className="h-3 w-3" strokeWidth={1.6} />
          </button>
        )}
      </div>
    );
  };

  if (isRunning) {
    const runningLabel =
      activeRows.length === 1 ? "1 subagent running" : `${activeRows.length} subagents running`;

    return (
      <section
        ref={containerRef}
        aria-label="Running subagents"
        data-testid="subagent-activity-bar"
        className="relative inline-flex w-fit flex-col"
        onMouseEnter={() => setPopoverOpen(true)}
        onMouseLeave={() => {
          if (!popoverPinned) setPopoverOpen(false);
        }}
      >
        {(popoverOpen || popoverPinned) && (
          <section
            data-testid="subagents-popover"
            aria-label="Subagents"
            className="ds-menu ds-animate-popover absolute bottom-full left-0 z-30 mb-1.5 w-[300px] max-w-[85vw] rounded-[12px] bg-[var(--ds-bg-elevated)] p-2"
          >
            <div className="px-2 pb-1.5 text-[11.5px] font-medium text-[var(--ds-text-muted)]">
              Subagents
            </div>
            <ul className="flex flex-col gap-0.5">
              {rows.map((row) => {
                const clickable = Boolean(row.sessionId && onOpenSession && row.projectId);
                return (
                  <li key={row.key} className="group/sub flex items-center gap-1 rounded-[6px]">
                    <button
                      type="button"
                      disabled={!clickable}
                      onClick={() => {
                        if (row.sessionId && row.projectId && onOpenSession) {
                          onOpenSession(row.sessionId, row.projectId);
                          setPopoverPinned(false);
                          setPopoverOpen(false);
                        }
                      }}
                      className={`ds-focus-ring flex min-w-0 flex-1 items-center gap-2.5 rounded-[6px] px-2 py-1.5 text-left text-[12.5px] transition-colors ${
                        clickable
                          ? "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                          : "cursor-default text-[var(--ds-text-secondary)]"
                      }`}
                    >
                      <StatusGlyph status={row.status} />
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5 truncate">
                          {row.handle && (
                            <span className="shrink-0 font-mono text-[11px] text-[var(--ds-accent)]">
                              {row.handle}
                            </span>
                          )}
                          <span className="truncate">{row.label}</span>
                        </div>
                        {row.detail && row.detail !== "Working…" && (
                          <div className="truncate text-[11px] text-[var(--ds-text-muted)]">
                            {row.detail}
                          </div>
                        )}
                      </div>
                    </button>
                    {renderRowActions(row)}
                  </li>
                );
              })}
            </ul>
          </section>
        )}

        <button
          type="button"
          data-testid="subagents-running-trigger"
          aria-expanded={popoverOpen || popoverPinned}
          onClick={() => {
            setPopoverPinned((prev) => {
              const next = !prev;
              setPopoverOpen(next);
              return next;
            });
          }}
          className="ds-focus-ring inline-flex items-center gap-2 rounded-[6px] py-0.5 text-[12.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
        >
          <SubagentDotsSpinner className="h-3 w-3" />
          <span className="animate-pulse">{runningLabel}</span>
        </button>
      </section>
    );
  }

  const completedLabel =
    totalCount === 1 ? "Started 1 subagent" : `Started ${totalCount} subagents`;

  return (
    <div data-testid="subagent-activity-bar" className="w-full">
      <button
        type="button"
        data-testid="subagents-completed-toggle"
        aria-expanded={completedExpanded}
        onClick={() => setCompletedExpanded((prev) => !prev)}
        className="ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] py-0.5 text-[12.5px] font-medium text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
      >
        <span>{completedLabel}</span>
        {completedExpanded ? (
          <ChevronDown className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        ) : (
          <ChevronRight className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.75} />
        )}
      </button>

      {completedExpanded && (
        <ul
          data-testid="subagents-completed-list"
          className="mt-1 ml-1.5 flex flex-col gap-0.5 border-l border-[var(--ds-border-color)] pl-3"
        >
          {rows.map((row) => {
            const canOpen = Boolean(row.sessionId && row.projectId && onOpenSession);
            const hasExpandableDetail = Boolean(!canOpen && row.detail);
            const isDetailOpen = expandedDetailKey === row.key;

            return (
              <li key={row.key} className="group/sub flex flex-col">
                <div className="flex items-center gap-1">
                  <button
                    type="button"
                    disabled={!canOpen && !hasExpandableDetail}
                    onClick={() => {
                      if (canOpen && row.sessionId && row.projectId && onOpenSession) {
                        onOpenSession(row.sessionId, row.projectId);
                      } else if (hasExpandableDetail) {
                        setExpandedDetailKey((prev) => (prev === row.key ? null : row.key));
                      }
                    }}
                    className={`ds-focus-ring flex min-w-0 flex-1 items-center gap-2 rounded-[6px] py-1 text-left text-[12.5px] transition-colors ${
                      canOpen || hasExpandableDetail
                        ? "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                        : "cursor-default text-[var(--ds-text-secondary)]"
                    }`}
                  >
                    <StatusGlyph status={row.status} />
                    {row.handle && (
                      <span className="shrink-0 font-mono text-[11px] text-[var(--ds-accent)]">
                        {row.handle}
                      </span>
                    )}
                    <span className="min-w-0 truncate text-[var(--ds-text-primary)]">
                      {row.label}
                    </span>
                    {row.meta && (
                      <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                        {row.meta}
                      </span>
                    )}
                  </button>
                  {renderRowActions(row)}
                </div>
                {isDetailOpen && row.detail && (
                  <p className="mb-1.5 ml-5 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
                    {row.detail}
                  </p>
                )}
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
});
