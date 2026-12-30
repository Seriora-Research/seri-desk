import { Archive, ChevronRight, Clock, Folder, Globe, PenLine, Terminal } from "lucide-react";
import { memo, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Project, SessionSummary } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon, formatIntegrationDisplayName } from "../connectors/ConnectorIcon";

export const HOVER_CARD_DELAY_MS = 1000;

export interface HoverCardTarget {
  session: SessionSummary;
  project: Project | null;
  anchorRect: { top: number; bottom: number; left: number; right: number };
  integrationChildrenCount: number;
  childUnreadTotal: number;
}

function formatHoverUpdatedTime(timestampMs: number): string {
  const date = new Date(timestampMs);
  if (Number.isNaN(date.getTime())) return "Updated recently";
  const now = new Date();
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();

  const timeStr = date.toLocaleTimeString(undefined, {
    hour: "numeric",
    minute: "2-digit",
  });
  if (sameDay) {
    return `Updated ${timeStr}`;
  }
  const dateStr = date.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
  });
  return `Updated ${dateStr}, ${timeStr}`;
}

export const SidebarHoverCard = memo(function SidebarHoverCard({
  target,
}: {
  target: HoverCardTarget | null;
}) {
  const cardRef = useRef<HTMLDivElement>(null);
  const [coords, setCoords] = useState<{ top: number; left: number } | null>(null);

  const sessionId = target?.session.id ?? null;
  const isWorking = useAppSelector((s) =>
    sessionId
      ? Boolean(
          s.sessionsById[sessionId]?.agentState === "working" ||
            s.activeStreamingSessionIds[sessionId] ||
            s.activeModeRunningIds.arena[sessionId] ||
            s.activeModeRunningIds.persistent[sessionId] ||
            s.activeModeRunningIds.swarm[sessionId],
        )
      : false,
  );
  const isWaitingApproval = useAppSelector((s) =>
    sessionId
      ? Boolean(
          s.sessionsById[sessionId]?.agentState === "waiting-human" ||
            s.activePendingInterruptSessionIds[sessionId],
        )
      : false,
  );
  const runningSubagents = useAppSelector((s) => {
    if (!sessionId) return 0;
    const list = s.subagentsBySession[sessionId];
    if (!list || list.length === 0) return 0;
    let count = 0;
    for (const item of list) {
      if (item.status === "started") count += 1;
    }
    return count;
  });
  const queuedCount = useAppSelector((s) =>
    sessionId ? (s.queuedMessagesBySession[sessionId]?.length ?? 0) : 0,
  );
  const hasDraft = useAppSelector((s) =>
    sessionId ? Boolean(s.hasDraftBySessionId[sessionId]) : false,
  );

  useLayoutEffect(() => {
    if (!target) {
      setCoords(null);
      return;
    }
    const cardHeight = cardRef.current?.offsetHeight ?? 136;
    const cardWidth = cardRef.current?.offsetWidth ?? 268;
    const pad = 12;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;

    let left = target.anchorRect.right + 10;
    if (left + cardWidth + pad > vw) {
      left = Math.max(pad, target.anchorRect.left - cardWidth - 10);
    }
    const idealTop = target.anchorRect.top - 6;
    const top = Math.max(pad, Math.min(idealTop, vh - cardHeight - pad));
    setCoords({ top, left });
  }, [target]);

  if (!target || typeof document === "undefined") {
    return null;
  }

  const { session, project, integrationChildrenCount, childUnreadTotal } = target;
  const projectLabel =
    project?.name ?? (session.projectId === GENERAL_PROJECT_ID ? "General" : session.projectId);
  const isGeneral = project?.kind === "general" || session.projectId === GENERAL_PROJECT_ID;
  const integrationMeta = session.integrationThread ?? null;

  const statusLines: Array<{ key: string; label: string; tone?: "accent" | "warning" | "muted" }> =
    [];

  if (isWaitingApproval) {
    statusLines.push({
      key: "waiting",
      label: "Waiting for approval",
      tone: "warning",
    });
  } else if (runningSubagents > 0) {
    statusLines.push({
      key: "subagents",
      label: `${runningSubagents} ${runningSubagents === 1 ? "task" : "tasks"} running`,
      tone: "accent",
    });
  } else if (isWorking) {
    statusLines.push({
      key: "working",
      label: "Working…",
      tone: "accent",
    });
  }

  if (queuedCount > 0) {
    statusLines.push({
      key: "queued",
      label: `${queuedCount} queued ${queuedCount === 1 ? "message" : "messages"}`,
      tone: "muted",
    });
  }

  if (integrationChildrenCount > 0) {
    const base = `${integrationChildrenCount} ${integrationChildrenCount === 1 ? "integration" : "integrations"} synced`;
    statusLines.push({
      key: "children",
      label: childUnreadTotal > 0 ? `${base} · ${childUnreadTotal} unread` : base,
      tone: childUnreadTotal > 0 ? "accent" : "muted",
    });
  }

  if (hasDraft) {
    statusLines.push({
      key: "draft",
      label: "Unsent draft",
      tone: "muted",
    });
  }

  if (session.markedUnread) {
    statusLines.push({
      key: "unread",
      label: "Marked unread",
      tone: "accent",
    });
  }

  if (session.archived) {
    statusLines.push({
      key: "archived",
      label: "Archived",
      tone: "muted",
    });
  }

  return createPortal(
    <div
      ref={cardRef}
      role="tooltip"
      data-testid={`sidebar-hover-card-${session.id}`}
      style={{
        top: coords?.top ?? target.anchorRect.top,
        left: coords?.left ?? target.anchorRect.right + 10,
      }}
      className="ds-menu ds-animate-popover pointer-events-none fixed z-[80] w-[268px] rounded-[12px] bg-[var(--ds-bg-elevated)] px-3.5 py-3 text-left"
    >
      <div className="flex items-start justify-between gap-2">
        <p className="line-clamp-2 text-[13.5px] leading-snug font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
          {session.title}
        </p>
        {session.agentName && (
          <span className="shrink-0 rounded-[5px] bg-[var(--ds-accent-soft)] px-1.5 py-0.5 font-mono text-[10px] font-medium text-[var(--ds-accent)]">
            @{session.agentName}
          </span>
        )}
      </div>

      <div className="mt-2 flex flex-col gap-1.5 text-[12px] text-[var(--ds-text-secondary)]">
        <div className="flex items-center gap-2 truncate">
          {isGeneral ? (
            <Globe className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          ) : (
            <Folder
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
          )}
          <span className="truncate">{projectLabel}</span>
        </div>

        <div className="flex items-center gap-2">
          <Clock className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <span className="tabular-nums">{formatHoverUpdatedTime(session.updatedAtMs)}</span>
        </div>

        {integrationMeta && (
          <div className="flex items-center gap-2 truncate">
            <ConnectorIcon
              iconKey={integrationMeta.connectorId}
              variant="brand"
              className="h-3.5 w-3.5 shrink-0"
            />
            <span className="truncate">
              {formatIntegrationDisplayName(integrationMeta.connectorId)} ·{" "}
              {integrationMeta.kind === "bridge" ? "Live bridge" : "Scoped MCP"}
              {integrationMeta.unreadCount > 0 ? ` · ${integrationMeta.unreadCount} unread` : ""}
            </span>
          </div>
        )}

        {statusLines.map((line) => (
          <div
            key={line.key}
            className={`flex items-center gap-2 ${
              line.tone === "warning"
                ? "text-[var(--ds-status-orange)]"
                : line.tone === "accent"
                  ? "text-[var(--ds-text-primary)]"
                  : "text-[var(--ds-text-secondary)]"
            }`}
          >
            {line.key === "waiting" ? (
              <Terminal className="h-3.5 w-3.5 shrink-0" strokeWidth={1.7} />
            ) : line.key === "draft" ? (
              <PenLine
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.6}
              />
            ) : line.key === "archived" ? (
              <Archive
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.6}
              />
            ) : line.key === "unread" ? (
              <span
                aria-hidden="true"
                className="mx-1 h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-accent)]"
              />
            ) : (
              <ChevronRight
                className={`h-3.5 w-3.5 shrink-0 ${
                  line.tone === "accent" ? "text-[var(--ds-accent)]" : "text-[var(--ds-text-muted)]"
                }`}
                strokeWidth={1.8}
              />
            )}
            <span className="truncate">{line.label}</span>
          </div>
        ))}
      </div>
    </div>,
    document.body,
  );
});
