import { Check, ChevronDown, Layers, Plus } from "lucide-react";
import { memo, useEffect, useRef, useState } from "react";
import type { SessionSummary } from "../../bindings/tauri";
import { RelativeTime } from "../../lib/relativeTime";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon, formatIntegrationDisplayName } from "./ConnectorIcon";

interface ConnectedThreadsPopoverProps {
  parentSession: SessionSummary;
  activeSessionId: string | null;
  attachedChildren: readonly SessionSummary[];
  onSelectSession: (sessionId: string, projectId: string) => Promise<void>;
  onAttachIntegration: (parentSessionId: string) => void;
  onSaveBlueprint?: () => void;
}

export const ConnectedThreadsPopover = memo(function ConnectedThreadsPopover({
  parentSession,
  activeSessionId,
  attachedChildren,
  onSelectSession,
  onAttachIntegration,
  onSaveBlueprint,
}: ConnectedThreadsPopoverProps) {
  const descriptors = useAppSelector((s) => s.connectorDescriptors);
  const [open, setOpen] = useState(false);
  const containerRef = useRef<HTMLDivElement>(null);
  const lastActiveSessionIdRef = useRef(activeSessionId);

  useEffect(() => {
    if (lastActiveSessionIdRef.current !== activeSessionId) {
      lastActiveSessionIdRef.current = activeSessionId;
      setOpen(false);
    }
  }, [activeSessionId]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (
        containerRef.current &&
        event.target instanceof Node &&
        !containerRef.current.contains(event.target)
      ) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  if (attachedChildren.length === 0) {
    return (
      <button
        type="button"
        data-testid="connected-threads-attach-pill"
        title={`Attach an integration sub-thread to ${parentSession.title}`}
        onClick={() => onAttachIntegration(parentSession.id)}
        className="ds-focus-ring mr-1.5 inline-flex cursor-pointer items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
      >
        <Plus className="h-3 w-3" strokeWidth={1.8} />
        <span>Integrations</span>
      </button>
    );
  }

  const totalUnread = attachedChildren.reduce(
    (sum, child) => sum + (child.integrationThread?.unreadCount ?? 0),
    0,
  );
  const workingCount = attachedChildren.filter((child) => child.agentState === "working").length;
  const previewIconKeys: string[] = [];
  for (const child of attachedChildren) {
    const key = child.integrationThread?.connectorId ?? "";
    if (!previewIconKeys.includes(key)) {
      previewIconKeys.push(key);
      if (previewIconKeys.length === 3) break;
    }
  }

  return (
    <div ref={containerRef} className="relative mr-1.5">
      <button
        type="button"
        data-testid="connected-threads-pill"
        aria-expanded={open}
        aria-haspopup="menu"
        title={
          workingCount > 0
            ? `${workingCount} integration sub-thread(s) working — click to view all ${attachedChildren.length}`
            : `View ${attachedChildren.length} connected integration sub-thread(s)`
        }
        onClick={() => setOpen((prev) => !prev)}
        className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
      >
        <span
          aria-hidden="true"
          data-testid="connected-threads-status-dot"
          className={`h-1.5 w-1.5 shrink-0 rounded-full ${
            workingCount > 0
              ? "animate-pulse bg-[var(--ds-status-blue)]"
              : "bg-[var(--ds-status-green-mid)]"
          }`}
        />
        <span className="inline-flex items-center gap-1">
          {previewIconKeys.map((iconKey) => (
            <ConnectorIcon
              key={iconKey}
              iconKey={iconKey}
              variant="brand"
              className="h-3 w-3 shrink-0"
            />
          ))}
        </span>
        <span>{attachedChildren.length} synced</span>
        {totalUnread > 0 && (
          <span
            data-testid="connected-threads-unread"
            className="inline-flex min-w-[15px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1 font-mono text-[9.5px] leading-4 font-semibold text-[var(--ds-accent)]"
          >
            {totalUnread}
          </span>
        )}
        <ChevronDown
          className={`h-3 w-3 shrink-0 text-[var(--ds-text-muted)] transition-transform duration-150 ${
            open ? "rotate-180" : ""
          }`}
          strokeWidth={1.7}
        />
      </button>

      {open && (
        <div
          data-testid="connected-threads-popover"
          className="ds-menu ds-animate-popover absolute top-full right-0 z-40 mt-1.5 w-[336px] rounded-[12px] bg-[var(--ds-bg-elevated)] p-2"
        >
          <div className="mb-1.5 flex items-center justify-between gap-2 px-1.5">
            <span className="truncate text-[11px] font-medium text-[var(--ds-text-secondary)]">
              Synced with {parentSession.title}
            </span>
            <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[var(--ds-success-bg)] px-1.5 py-0.5 text-[9.5px] font-medium text-[var(--ds-success-text)]">
              <Check className="h-2.5 w-2.5" strokeWidth={2.2} />
              Auto-aware
            </span>
          </div>

          <div className="flex max-h-[280px] flex-col gap-1 overflow-y-auto">
            {attachedChildren.map((child) => {
              const meta = child.integrationThread;
              if (!meta) return null;
              const isSelected = child.id === activeSessionId;
              const connectorName = formatIntegrationDisplayName(meta.connectorId, descriptors);
              const digestText =
                meta.digestSummary.trim() ||
                (meta.kind === "bridge"
                  ? `Live ${connectorName} bridge — messages auto-visible in parent`
                  : meta.scopedToolsOnly
                    ? `Scoped ${connectorName} sub-chat — digest refreshes after turns`
                    : `${connectorName} sub-chat (all project tools)`);
              return (
                <button
                  key={child.id}
                  type="button"
                  data-testid={`connected-thread-row-${child.id}`}
                  onClick={() => {
                    setOpen(false);
                    void onSelectSession(child.id, child.projectId);
                  }}
                  className={`ds-focus-ring flex w-full cursor-pointer items-start gap-2.5 rounded-[8px] px-2.5 py-2 text-left transition-colors ${
                    isSelected ? "bg-[var(--ds-bg-hover)]" : "hover:bg-[var(--ds-bg-recessed)]"
                  }`}
                >
                  <ConnectorIcon
                    iconKey={meta.connectorId}
                    variant="brand"
                    className="mt-0.5 h-3.5 w-3.5 shrink-0"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex items-center justify-between gap-2">
                      <div className="flex min-w-0 items-center gap-1.5">
                        <span className="truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
                          {child.title}
                        </span>
                        <span className="shrink-0 rounded-[4px] bg-[var(--ds-bg-recessed)] px-1 py-0.5 font-mono text-[9px] leading-none text-[var(--ds-text-muted)]">
                          {meta.kind === "bridge" ? "Live" : meta.readOnly ? "RO" : "MCP"}
                        </span>
                        {child.agentState === "working" && (
                          <span
                            aria-hidden="true"
                            data-testid={`connected-thread-working-${child.id}`}
                            title={`${child.title} working`}
                            className="h-1.5 w-1.5 shrink-0 animate-pulse rounded-full bg-[var(--ds-status-blue)]"
                          />
                        )}
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {meta.unreadCount > 0 && (
                          <span className="inline-flex min-w-[15px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1 font-mono text-[9.5px] leading-4 font-semibold text-[var(--ds-accent)]">
                            {meta.unreadCount}
                          </span>
                        )}
                        <RelativeTime
                          timestampMs={
                            meta.digestUpdatedAtMs > 0 ? meta.digestUpdatedAtMs : child.updatedAtMs
                          }
                          variant="compact"
                          className="text-[10px] tabular-nums text-[var(--ds-text-muted)]"
                        />
                      </div>
                    </div>
                    <p className="mt-0.5 truncate text-[11px] text-[var(--ds-text-muted)]">
                      {digestText}
                    </p>
                  </div>
                </button>
              );
            })}
          </div>

          <div className="mt-1.5 flex flex-col gap-1 pt-1">
            <button
              type="button"
              data-testid="connected-threads-popover-attach"
              onClick={() => {
                setOpen(false);
                onAttachIntegration(parentSession.id);
              }}
              className="ds-focus-ring flex w-full cursor-pointer items-center justify-center gap-1.5 rounded-[8px] bg-[var(--ds-bg-recessed)] px-2.5 py-1.5 text-[11.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Plus className="h-3.5 w-3.5" strokeWidth={1.8} />
              <span>Attach integration to {parentSession.title}</span>
            </button>
            {onSaveBlueprint && (
              <button
                type="button"
                data-testid="connected-threads-save-blueprint-btn"
                onClick={() => {
                  setOpen(false);
                  onSaveBlueprint();
                }}
                className="ds-focus-ring flex w-full cursor-pointer items-center justify-center gap-1.5 rounded-[8px] px-2.5 py-1.5 text-[11.5px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <Layers className="h-3.5 w-3.5" strokeWidth={1.65} />
                <span>Save tree as blueprint</span>
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
});
