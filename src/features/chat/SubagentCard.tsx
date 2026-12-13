import { Check, ChevronDown, ChevronRight, Columns2, XCircle } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { SessionSummary, SubagentStatus } from "../../bindings/tauri";
import { formatCostReport, formatTokenCount, type SubagentActivityItem } from "./chatModels";

export function SubagentDotsSpinner({ className = "h-3 w-3" }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 12 12"
      fill="currentColor"
      aria-hidden="true"
      className={`shrink-0 text-[#A1A1AA] ${className}`}
    >
      <circle cx="3.2" cy="3.2" r="1.45" className="seri-dot-1" />
      <circle cx="8.8" cy="3.2" r="1.45" className="seri-dot-2" />
      <circle cx="3.2" cy="8.8" r="1.45" className="seri-dot-4" />
      <circle cx="8.8" cy="8.8" r="1.45" className="seri-dot-3" />
    </svg>
  );
}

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
    return <SubagentDotsSpinner className="h-3 w-3 text-[#A1A1AA]" />;
  }
  if (status === "waiting") {
    return <span className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-[#fcd34d]" />;
  }
  if (status === "done") {
    return <Check className="h-3 w-3 shrink-0 text-[#71717A]" strokeWidth={1.8} />;
  }
  if (status === "error") {
    return <XCircle className="h-3 w-3 shrink-0 text-[#fca5a5]" strokeWidth={1.6} />;
  }
  return <span className="h-1.5 w-1.5 shrink-0 rounded-full bg-[#52525B]" />;
}

export interface SubagentCardProps {
  subagent: SubagentActivityItem;
}

export function SubagentCard({ subagent }: SubagentCardProps) {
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
          <span className="truncate font-medium text-[#D4D4D8]">{subagent.role}</span>
        </div>
        {(totalTokens > 0 || formattedCost) && (
          <div className="flex shrink-0 items-center gap-1.5 font-mono text-[10.5px] text-[#52525B]">
            {totalTokens > 0 && <span>{formatTokenCount(totalTokens)} tok</span>}
            {formattedCost && <span>{formattedCost}</span>}
          </div>
        )}
      </div>
      {subagent.summary.trim().length > 0 && (
        <p className="pl-5 text-[12px] leading-relaxed text-[#71717A]">{subagent.summary}</p>
      )}
    </section>
  );
}

export interface SubagentActivityBarProps {
  subagents: readonly SubagentActivityItem[];
  childSessions?: readonly SessionSummary[];
  onOpenSession?: (sessionId: string, projectId: string) => void;
  onSplitSession?: (sessionId: string) => void;
}

export function SubagentActivityBar({
  subagents,
  childSessions = [],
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
            className="inline-flex h-6 w-6 items-center justify-center rounded text-[#71717A] transition-colors hover:bg-white/[0.08] hover:text-[#FAFAFA]"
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
            className="absolute bottom-full left-0 z-30 mb-1.5 w-[300px] max-w-[85vw] rounded-xl border border-white/[0.08] bg-[#141418] p-2 shadow-2xl"
          >
            <div className="px-2 pb-1.5 text-[11.5px] font-medium text-[#71717A]">Subagents</div>
            <ul className="flex flex-col gap-0.5">
              {rows.map((row) => {
                const clickable = Boolean(row.sessionId && onOpenSession && row.projectId);
                return (
                  <li key={row.key} className="group/sub flex items-center gap-1 rounded-lg">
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
                      className={`flex min-w-0 flex-1 items-center gap-2.5 rounded-lg px-2 py-1.5 text-left text-[12.5px] transition-colors ${
                        clickable
                          ? "hover:bg-white/[0.05] text-[#D4D4D8] hover:text-[#FAFAFA]"
                          : "cursor-default text-[#D4D4D8]"
                      }`}
                    >
                      <StatusGlyph status={row.status} />
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5 truncate">
                          {row.handle && (
                            <span className="shrink-0 font-mono text-[11px] text-[#93c5fd]">
                              {row.handle}
                            </span>
                          )}
                          <span className="truncate">{row.label}</span>
                        </div>
                        {row.detail && row.detail !== "Working…" && (
                          <div className="truncate text-[11px] text-[#71717A]">{row.detail}</div>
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
          className="inline-flex items-center gap-2 py-0.5 text-[12.5px] font-medium text-[#8E8E99] transition-colors hover:text-[#FAFAFA]"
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
        className="inline-flex items-center gap-1.5 py-0.5 text-[12.5px] font-medium text-[#71717A] transition-colors hover:text-[#E4E4E7]"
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
          className="mt-1 ml-1.5 flex flex-col gap-0.5 border-l border-white/[0.06] pl-3"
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
                    className={`flex min-w-0 flex-1 items-center gap-2 rounded-md py-1 text-left text-[12.5px] transition-colors ${
                      canOpen || hasExpandableDetail
                        ? "text-[#A1A1AA] hover:text-[#FAFAFA]"
                        : "cursor-default text-[#A1A1AA]"
                    }`}
                  >
                    <StatusGlyph status={row.status} />
                    {row.handle && (
                      <span className="shrink-0 font-mono text-[11px] text-[#93c5fd]">
                        {row.handle}
                      </span>
                    )}
                    <span className="min-w-0 truncate text-[#D4D4D8]">{row.label}</span>
                    {row.meta && (
                      <span className="shrink-0 font-mono text-[10.5px] text-[#52525B]">
                        {row.meta}
                      </span>
                    )}
                  </button>
                  {renderRowActions(row)}
                </div>
                {isDetailOpen && row.detail && (
                  <p className="mb-1.5 ml-5 text-[12px] leading-relaxed text-[#71717A]">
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
}
