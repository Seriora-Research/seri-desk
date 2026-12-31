import {
  AtSign,
  ChevronDown,
  ChevronRight,
  Clock,
  Folder,
  FolderOpen,
  FolderPlus,
  GitBranch,
  GitPullRequest,
  Globe,
  Infinity as InfinityIcon,
  Layers,
  LayoutGrid,
  Moon,
  MoreVertical,
  Network,
  PenLine,
  Pin,
  Plus,
  Settings,
  SlidersHorizontal,
  Sun,
  Swords,
  Terminal,
  Trash2,
  X,
} from "lucide-react";
import {
  memo,
  type DragEvent as ReactDragEvent,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { Project, SessionSummary } from "../../bindings/tauri";
import { ConfirmDialog } from "../../components/ui";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { RelativeTime } from "../../lib/relativeTime";
import { useTheme } from "../../lib/theme";
import { useAppSelector } from "../../stores/appStore";
import { isScheduleRunning, scheduleNeedsAttention } from "../automations/scheduleHumanizer";
import {
  ConnectorIcon,
  getConnectorBrandTheme,
  SeriThreadGlyph,
} from "../connectors/ConnectorIcon";
import { CustomizeSidebarMenu } from "./CustomizeSidebarMenu";
import { SidebarContextMenu, type SidebarMenuState } from "./SidebarContextMenu";
import { HOVER_CARD_DELAY_MS, type HoverCardTarget, SidebarHoverCard } from "./SidebarHoverCard";
import {
  classifySessionStatusBucket,
  countActiveFilters,
  DEFAULT_SIDEBAR_FILTERS,
  DEFAULT_SIDEBAR_PREFERENCES,
  loadSidebarPreferences,
  matchesSidebarFilters,
  type SidebarPreferences,
  type SidebarStatusBucket,
  saveSidebarPreferences,
  sortTopLevelSessions,
} from "./sidebarPreferences";

const EMPTY_SESSIONS: readonly SessionSummary[] = [];
const EMPTY_STRING_SET: ReadonlySet<string> = new Set();

function parseIdKeySet(key: string): ReadonlySet<string> {
  if (key.length === 0) {
    return EMPTY_STRING_SET;
  }
  const ids = new Set<string>();
  let start = 0;
  for (let i = 0; i < key.length; i += 1) {
    if (key.charCodeAt(i) === 44) {
      if (i > start) {
        ids.add(key.slice(start, i));
      }
      start = i + 1;
    }
  }
  return ids;
}

function WorkingDotsIcon() {
  return (
    <span
      aria-hidden="true"
      className="inline-grid h-3 w-3 shrink-0 grid-cols-2 gap-[2px] text-[var(--ds-accent)]"
    >
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:0ms]" />
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:220ms]" />
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:440ms]" />
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:660ms]" />
    </span>
  );
}

interface PendingSessionDelete {
  session: SessionSummary;
  isWorking: boolean;
}

function buildDeleteSessionWarning(target: PendingSessionDelete): string {
  let message = `Are you sure you want to delete "${target.session.title}"? This action cannot be undone.`;
  if (target.session.workspaceMode === "worktree") {
    message += " Its isolated git worktree and branch will also be removed.";
  }
  if (target.isWorking) {
    message += " The active run will be stopped.";
  }
  return message;
}

interface SidebarSessionRowProps {
  session: SessionSummary;
  project: Project | null;
  indented: boolean;
  selected: boolean;
  isBranchActive?: boolean;
  isPinnedSplit: boolean;
  isWorking: boolean;
  isWaitingApproval: boolean;
  isError: boolean;
  unreadMail: number;
  isRenaming: boolean;
  isMenuOpen: boolean;
  projectBadge?: string | null;
  manualDraggable?: boolean;
  isDropTarget?: boolean;
  onManualDragStart?: (sessionId: string) => void;
  onManualDragOver?: (sessionId: string, event: ReactDragEvent<HTMLButtonElement>) => void;
  onManualDrop?: (targetSessionId: string) => void;
  onManualDragEnd?: () => void;
  integrationChildren?: readonly SessionSummary[];
  integrationExpanded?: boolean;
  onToggleIntegrationExpand?: (sessionId: string) => void;
  onAttachIntegration?: (sessionId: string) => void;
  onSelect: (sessionId: string, projectId: string) => Promise<void>;
  onOpenSessionMenu: (
    session: SessionSummary,
    project: Project | null,
    meta: { isPinnedSplit: boolean; isWorking: boolean; hasUnread: boolean },
    anchor: { x: number; y: number },
  ) => void;
  onCommitRename: (sessionId: string, title: string) => Promise<void>;
  onCancelRename: () => void;
  onHoverStart: (target: HoverCardTarget) => void;
  onHoverEnd: () => void;
}

const SidebarSessionRow = memo(function SidebarSessionRow({
  session,
  project,
  indented,
  selected,
  isBranchActive = false,
  isPinnedSplit,
  isWorking,
  isWaitingApproval,
  isError,
  unreadMail,
  isRenaming,
  isMenuOpen,
  projectBadge = null,
  manualDraggable = false,
  isDropTarget = false,
  onManualDragStart,
  onManualDragOver,
  onManualDrop,
  onManualDragEnd,
  integrationChildren,
  integrationExpanded = false,
  onToggleIntegrationExpand,
  onAttachIntegration,
  onSelect,
  onOpenSessionMenu,
  onCommitRename,
  onCancelRename,
  onHoverStart,
  onHoverEnd,
}: SidebarSessionRowProps) {
  const rowRef = useRef<HTMLLIElement>(null);
  const renameInputRef = useRef<HTMLInputElement>(null);
  const [renameDraft, setRenameDraft] = useState(session.title);
  const hasDraft = useAppSelector((s) => Boolean(s.hasDraftBySessionId[session.id]));

  useEffect(() => {
    if (isRenaming) {
      setRenameDraft(session.title);
      window.requestAnimationFrame(() => {
        renameInputRef.current?.focus();
        renameInputRef.current?.select();
      });
    }
  }, [isRenaming, session.title]);

  const isArenaSession = session.title.startsWith("Arena · ");
  const isPersistentSession = session.title.startsWith("Persistent · ");
  const isSwarmSession = session.title.startsWith("Swarm · ");
  const integrationMeta = session.integrationThread ?? null;
  const hasIntegrationChildren = Boolean(integrationChildren && integrationChildren.length > 0);
  const childUnreadTotal = integrationChildren
    ? integrationChildren.reduce((sum, ch) => sum + (ch.integrationThread?.unreadCount ?? 0), 0)
    : 0;
  const isRegularParent =
    !integrationMeta && !isArenaSession && !isPersistentSession && !isSwarmSession;
  const hasUnread =
    Boolean(session.markedUnread) ||
    unreadMail > 0 ||
    (integrationMeta?.unreadCount ?? 0) > 0 ||
    childUnreadTotal > 0;

  const openMenuAt = (x: number, y: number) => {
    onHoverEnd();
    onOpenSessionMenu(session, project, { isPinnedSplit, isWorking, hasUnread }, { x, y });
  };

  const handleContextMenu = (event: ReactMouseEvent<HTMLLIElement>) => {
    event.preventDefault();
    event.stopPropagation();
    openMenuAt(event.clientX, event.clientY);
  };

  const handleMouseEnter = () => {
    if (isRenaming || isMenuOpen) return;
    const rect = rowRef.current?.getBoundingClientRect();
    if (!rect) return;
    onHoverStart({
      session,
      project,
      anchorRect: {
        top: rect.top,
        bottom: rect.bottom,
        left: rect.left,
        right: rect.right,
      },
      integrationChildrenCount: integrationChildren?.length ?? 0,
      childUnreadTotal,
    });
  };

  const handleRenameKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      onCancelRename();
    } else if (event.key === "Enter") {
      event.preventDefault();
      void onCommitRename(session.id, renameDraft);
    }
  };

  return (
    <li
      ref={rowRef}
      onContextMenu={handleContextMenu}
      onMouseEnter={handleMouseEnter}
      onMouseLeave={onHoverEnd}
      onMouseDown={onHoverEnd}
      className="group relative flex items-center"
    >
      {isDropTarget && (
        <span
          aria-hidden="true"
          className="pointer-events-none absolute top-0 right-2 left-2 z-10 h-[2px] rounded-full bg-[var(--ds-accent)]"
        />
      )}
      {integrationMeta && selected && (
        <span
          aria-hidden="true"
          data-testid={`integration-rail-active-${session.id}`}
          style={{ backgroundColor: getConnectorBrandTheme(integrationMeta.connectorId).fg }}
          className="pointer-events-none absolute top-1 bottom-1 -left-[11.5px] w-[2px] rounded-full"
        />
      )}
      {isRenaming ? (
        <div
          className={`flex w-full min-w-0 items-center pr-1 ${
            integrationMeta ? "pl-1.5" : indented ? "pl-4" : "pl-2"
          }`}
        >
          <input
            ref={renameInputRef}
            type="text"
            data-testid={`session-rename-input-${session.id}`}
            aria-label={`Rename ${session.title}`}
            value={renameDraft}
            onChange={(event) => setRenameDraft(event.target.value)}
            onKeyDown={handleRenameKeyDown}
            onBlur={() => void onCommitRename(session.id, renameDraft)}
            className="ds-input h-7 w-full px-2 text-[12.5px]"
          />
        </div>
      ) : (
        <>
          <button
            type="button"
            aria-label={session.title}
            data-testid={`session-item-${session.id}`}
            draggable={manualDraggable}
            onDragStart={() => onManualDragStart?.(session.id)}
            onDragOver={(event) => onManualDragOver?.(session.id, event)}
            onDrop={(event) => {
              event.preventDefault();
              onManualDrop?.(session.id);
            }}
            onDragEnd={() => onManualDragEnd?.()}
            onClick={() => void onSelect(session.id, session.projectId)}
            className={`ds-focus-ring flex w-full min-w-0 items-center justify-between gap-2 rounded-[6px] pr-2 text-left transition-colors duration-150 ${
              manualDraggable ? "cursor-grab active:cursor-grabbing" : ""
            } ${
              integrationMeta
                ? "h-[26px] pl-1.5 text-[12px]"
                : indented
                  ? "py-1.5 pl-4 text-[12.5px]"
                  : "py-1.5 pl-2 text-[12.5px]"
            } ${
              selected || isMenuOpen
                ? integrationMeta
                  ? "bg-[var(--ds-bg-selected)] font-semibold text-[var(--ds-text-primary)]"
                  : "bg-[var(--ds-bg-selected)] font-medium text-[var(--ds-text-primary)]"
                : session.markedUnread
                  ? "font-medium text-[var(--ds-text-primary)] group-focus-within:bg-[var(--ds-bg-hover)] group-hover:bg-[var(--ds-bg-hover)]"
                  : isBranchActive
                    ? "font-medium text-[var(--ds-text-primary)] group-focus-within:bg-[var(--ds-bg-hover)] group-hover:bg-[var(--ds-bg-hover)]"
                    : isPinnedSplit
                      ? "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)] group-focus-within:bg-[var(--ds-bg-hover)] group-hover:bg-[var(--ds-bg-hover)]"
                      : "text-[var(--ds-text-secondary)] group-focus-within:bg-[var(--ds-bg-hover)] group-focus-within:text-[var(--ds-text-primary)] group-hover:bg-[var(--ds-bg-hover)] group-hover:text-[var(--ds-text-primary)]"
            }`}
          >
            <span className="flex min-w-0 items-center gap-1.5 truncate">
              {integrationMeta ? (
                <ConnectorIcon
                  iconKey={integrationMeta.connectorId}
                  variant="brand"
                  className="h-3.5 w-3.5 shrink-0"
                />
              ) : isArenaSession ? (
                <Swords
                  aria-label="Arena session"
                  className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.65}
                />
              ) : isPersistentSession ? (
                <InfinityIcon
                  aria-label="Persistent session"
                  className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.65}
                />
              ) : isSwarmSession ? (
                <Network
                  aria-label="Swarm session"
                  className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.65}
                />
              ) : (
                isRegularParent && (
                  <SeriThreadGlyph
                    className={`h-3.5 w-3.5 shrink-0 ${
                      selected || isBranchActive || session.markedUnread
                        ? "text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-muted)]"
                    }`}
                  />
                )
              )}
              {session.agentName && (
                <span
                  data-testid={`session-handle-${session.id}`}
                  className="shrink-0 font-mono text-[10.5px] text-[var(--ds-accent)]"
                >
                  @{session.agentName}
                </span>
              )}
              <span className="truncate">
                {session.agentName && session.title === `@${session.agentName}`
                  ? ""
                  : session.title}
              </span>
              {projectBadge && !integrationMeta && (
                <span className="shrink-0 rounded-[4px] bg-[var(--ds-bg-recessed)] px-1 py-0.5 text-[9.5px] font-normal text-[var(--ds-text-muted)]">
                  {projectBadge}
                </span>
              )}
            </span>
            <span
              className={`flex shrink-0 items-center gap-1.5 transition-opacity duration-150 ${
                isMenuOpen ? "opacity-0" : "group-focus-within:opacity-0 group-hover:opacity-0"
              }`}
            >
              {session.pinned && !integrationMeta && (
                <Pin
                  aria-hidden="true"
                  data-testid={`session-pinned-icon-${session.id}`}
                  className="h-2.5 w-2.5 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.8}
                />
              )}
              {hasIntegrationChildren && !integrationExpanded && (
                <span
                  data-testid={`integration-collapsed-dots-${session.id}`}
                  className="inline-flex items-center gap-0.5"
                >
                  {integrationChildren?.slice(0, 4).map((ch) => (
                    <span
                      key={ch.id}
                      className="h-[4.5px] w-[4.5px] rounded-full opacity-80"
                      style={{
                        backgroundColor: getConnectorBrandTheme(
                          ch.integrationThread?.connectorId ?? "",
                        ).fg,
                      }}
                    />
                  ))}
                </span>
              )}
              {hasIntegrationChildren && !integrationExpanded && childUnreadTotal > 0 && (
                <span
                  data-testid={`integration-parent-unread-${session.id}`}
                  className="inline-flex min-w-[15px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1 font-mono text-[9.5px] leading-4 font-semibold text-[var(--ds-accent)]"
                >
                  {childUnreadTotal}
                </span>
              )}
              {session.runtimeKind === "acp" &&
                (() => {
                  const isCodex = session.modelProvider === "codex-app-server";
                  const isGrok = session.modelProvider === "grok-acp";
                  return (
                    <span
                      data-testid={`session-acp-${session.id}`}
                      title={
                        isCodex
                          ? "ChatGPT (Codex App-Server) session"
                          : isGrok
                            ? "Grok Build (ACP) session"
                            : "Google Antigravity (ACP) session"
                      }
                      className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[9px] font-medium text-[var(--ds-text-secondary)]"
                    >
                      <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-blue)]" />
                      {isCodex ? "Codex" : "ACP"}
                    </span>
                  );
                })()}
              {session.workspaceMode === "worktree" && (
                <GitBranch
                  aria-label="Isolated worktree"
                  className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.6}
                />
              )}
              {unreadMail > 0 && (
                <span
                  data-testid={`session-unread-mail-${session.id}`}
                  title={`${unreadMail} unread mailbox message(s)`}
                  className="inline-flex min-w-[16px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1.5 font-mono text-[10px] leading-4 font-medium text-[var(--ds-accent)]"
                >
                  {unreadMail}
                </span>
              )}
              {session.markedUnread && (
                <span
                  data-testid={`session-unread-dot-${session.id}`}
                  aria-hidden="true"
                  title="Unread"
                  className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-accent)]"
                />
              )}
              {hasDraft && !selected ? (
                <span
                  data-testid={`session-draft-indicator-${session.id}`}
                  title="Unsent draft"
                  className="inline-flex items-center text-[var(--ds-text-muted)]"
                >
                  <PenLine className="h-3 w-3 shrink-0" strokeWidth={1.65} />
                </span>
              ) : integrationMeta && integrationMeta.unreadCount > 0 ? (
                <span
                  data-testid={`integration-unread-${session.id}`}
                  title={`${integrationMeta.unreadCount} unread integration update(s)`}
                  className="inline-flex min-w-[15px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1 font-mono text-[9.5px] leading-4 font-semibold text-[var(--ds-accent)]"
                >
                  {integrationMeta.unreadCount}
                </span>
              ) : isWaitingApproval ? (
                <span
                  data-testid={`session-waiting-${session.id}`}
                  title="Waiting for human approval"
                  className="inline-flex items-center text-[var(--ds-status-orange)]"
                >
                  <Terminal className="h-3 w-3 animate-pulse" strokeWidth={1.75} />
                </span>
              ) : isWorking ? (
                <span
                  data-testid={`session-working-${session.id}`}
                  title="Working..."
                  className="inline-flex items-center"
                >
                  <WorkingDotsIcon />
                </span>
              ) : isError ? (
                <span
                  data-testid={`session-error-${session.id}`}
                  title="Last background run failed"
                  className="h-2 w-2 rounded-full bg-[var(--ds-status-red)]"
                />
              ) : integrationMeta ? (
                <span className="inline-flex items-center gap-1.5">
                  {integrationMeta.watchIntervalMins ? (
                    <span className="rounded-[4px] bg-[var(--ds-bg-recessed)] px-1 py-0.5 font-mono text-[9.5px] leading-none text-[var(--ds-status-purple)]">
                      {integrationMeta.watchIntervalMins}m
                    </span>
                  ) : integrationMeta.readOnly ? (
                    <span className="rounded-[4px] bg-[var(--ds-bg-recessed)] px-1 py-0.5 font-mono text-[9.5px] leading-none text-[var(--ds-text-muted)]">
                      RO
                    </span>
                  ) : (
                    <RelativeTime
                      timestampMs={session.updatedAtMs}
                      variant="compact"
                      data-testid={`session-age-${session.id}`}
                      className="text-[10px] tabular-nums text-[var(--ds-text-muted)]"
                    />
                  )}
                  {integrationMeta.kind === "bridge" && (
                    <span
                      aria-hidden="true"
                      title="Live chat bridge"
                      className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-status-green-mid)]"
                    />
                  )}
                </span>
              ) : (
                <RelativeTime
                  timestampMs={session.updatedAtMs}
                  variant="compact"
                  data-testid={`session-age-${session.id}`}
                  className="text-[11px] tabular-nums text-[var(--ds-text-muted)]"
                />
              )}
            </span>
          </button>
          <div
            data-testid={`session-actions-${session.id}`}
            className={`absolute inset-y-0 right-0 flex items-center gap-0.5 rounded-r-[6px] pr-1 pl-2 transition-opacity duration-150 ${
              selected || isMenuOpen ? "bg-[var(--ds-bg-selected)]" : "bg-[var(--ds-bg-hover)]"
            } ${
              isMenuOpen
                ? "pointer-events-auto opacity-100"
                : "pointer-events-none opacity-0 focus-within:pointer-events-auto focus-within:opacity-100 group-hover:pointer-events-auto group-hover:opacity-100"
            }`}
          >
            {hasIntegrationChildren && onToggleIntegrationExpand && (
              <button
                type="button"
                data-testid={`integration-tree-toggle-${session.id}`}
                aria-expanded={integrationExpanded}
                aria-label={
                  integrationExpanded
                    ? `Collapse integrations for ${session.title}`
                    : `Expand integrations for ${session.title}`
                }
                title={integrationExpanded ? "Collapse integrations" : "Expand integrations"}
                onClick={(event) => {
                  event.stopPropagation();
                  onToggleIntegrationExpand(session.id);
                }}
                className="ds-focus-ring rounded-[4px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)]"
              >
                {integrationExpanded ? (
                  <ChevronDown className="h-3 w-3" strokeWidth={1.75} />
                ) : (
                  <ChevronRight className="h-3 w-3" strokeWidth={1.75} />
                )}
              </button>
            )}
            {!integrationMeta && !isSwarmSession && onAttachIntegration && (
              <button
                type="button"
                data-testid={`session-attach-integration-${session.id}`}
                aria-label={`Attach integration to ${session.title}`}
                title={`Attach integration to ${session.title}`}
                onClick={(event) => {
                  event.stopPropagation();
                  onAttachIntegration(session.id);
                }}
                className="ds-focus-ring rounded-[4px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)]"
              >
                <Plus className="h-3 w-3" strokeWidth={1.75} />
              </button>
            )}
            <button
              type="button"
              data-testid={`session-menu-btn-${session.id}`}
              aria-label={`More actions for ${session.title}`}
              aria-haspopup="menu"
              aria-expanded={isMenuOpen}
              onClick={(event) => {
                event.stopPropagation();
                const rect = event.currentTarget.getBoundingClientRect();
                openMenuAt(rect.right + 6, rect.top);
              }}
              className={`ds-focus-ring rounded-[4px] p-1 transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)] ${
                isMenuOpen
                  ? "bg-[var(--ds-bg-active)] text-[var(--ds-text-primary)]"
                  : "text-[var(--ds-text-muted)]"
              }`}
            >
              <MoreVertical className="h-3 w-3" strokeWidth={1.75} />
            </button>
          </div>
        </>
      )}
    </li>
  );
});

interface SidebarSessionTreeProps {
  projectId: string;
  project: Project | null;
  prefs: SidebarPreferences;
  indented: boolean;
  testId?: string;
  emptyFallback?: boolean;
  renamingSessionId: string | null;
  openMenuSessionId: string | null;
  onSelect: (sessionId: string, projectId: string) => Promise<void>;
  onOpenSessionMenu: SidebarSessionRowProps["onOpenSessionMenu"];
  onCommitRename: (sessionId: string, title: string) => Promise<void>;
  onCancelRename: () => void;
  onHoverStart: (target: HoverCardTarget) => void;
  onHoverEnd: () => void;
  onReorderSessions: (projectId: string, orderedSessionIds: string[]) => Promise<void>;
}

const SidebarSessionTree = memo(function SidebarSessionTree({
  projectId,
  project,
  prefs,
  indented,
  testId,
  emptyFallback = false,
  renamingSessionId,
  openMenuSessionId,
  onSelect,
  onOpenSessionMenu,
  onCommitRename,
  onCancelRename,
  onHoverStart,
  onHoverEnd,
  onReorderSessions,
}: SidebarSessionTreeProps) {
  const allSessions = useAppSelector((s) => s.sessionsByProject[projectId] ?? EMPTY_SESSIONS);
  const sessions = useMemo(
    () =>
      allSessions.filter((session) =>
        prefs.archivedOnly ? Boolean(session.archived) : !session.archived,
      ),
    [allSessions, prefs.archivedOnly],
  );
  const projectActiveSessionId = useAppSelector((s) =>
    s.activeSessionId && s.sessionsById[s.activeSessionId]?.projectId === projectId
      ? s.activeSessionId
      : null,
  );
  const projectSplitSessionId = useAppSelector((s) =>
    s.splitSessionId && s.sessionsById[s.splitSessionId]?.projectId === projectId
      ? s.splitSessionId
      : null,
  );
  const projectStreamingKey = useAppSelector((s) => {
    const list = s.sessionsByProject[projectId];
    if (!list || list.length === 0) return "";
    let key = "";
    for (let i = 0; i < list.length; i += 1) {
      const session = list[i];
      if (!session) continue;
      const id = session.id;
      if (
        s.activeStreamingSessionIds[id] ||
        s.activeModeRunningIds.arena[id] ||
        s.activeModeRunningIds.persistent[id] ||
        s.activeModeRunningIds.swarm[id]
      ) {
        key += `${id},`;
      }
    }
    return key;
  });
  const projectWaitingKey = useAppSelector((s) => {
    const list = s.sessionsByProject[projectId];
    if (!list || list.length === 0) return "";
    let key = "";
    for (let i = 0; i < list.length; i += 1) {
      const session = list[i];
      if (!session) continue;
      if (s.activePendingInterruptSessionIds[session.id]) {
        key += `${session.id},`;
      }
    }
    return key;
  });

  const [expandedSwarms, setExpandedSwarms] = useState<Record<string, boolean>>({});
  const [collapsedIntegrationParents, setCollapsedIntegrationParents] = useState<
    Record<string, boolean>
  >({});
  const [draggingSessionId, setDraggingSessionId] = useState<string | null>(null);
  const [dropTargetId, setDropTargetId] = useState<string | null>(null);
  const openAttachIntegrationModal = useAppSelector((s) => s.openAttachIntegrationModal);

  const streamingSet = useMemo(() => parseIdKeySet(projectStreamingKey), [projectStreamingKey]);
  const waitingSet = useMemo(() => parseIdKeySet(projectWaitingKey), [projectWaitingKey]);

  const handleToggleIntegrationExpand = useCallback((parentId: string) => {
    setCollapsedIntegrationParents((prev) => ({
      ...prev,
      [parentId]: !prev[parentId],
    }));
  }, []);

  const { topLevel, childrenBySwarm, integrationChildrenByParent } = useMemo(() => {
    if (sessions.length === 0) {
      return {
        topLevel: EMPTY_SESSIONS,
        childrenBySwarm: new Map<string, SessionSummary[]>(),
        integrationChildrenByParent: new Map<string, SessionSummary[]>(),
      };
    }
    const sessionIds = new Set<string>();
    const swarmParentIds = new Set<string>();
    for (const session of sessions) {
      sessionIds.add(session.id);
      if (session.title.startsWith("Swarm · ")) {
        swarmParentIds.add(session.id);
      }
    }
    const swarmChildren = new Map<string, SessionSummary[]>();
    const integrationChildren = new Map<string, SessionSummary[]>();
    const roots: SessionSummary[] = [];
    for (const session of sessions) {
      if (session.parentSessionId && swarmParentIds.has(session.parentSessionId)) {
        const list = swarmChildren.get(session.parentSessionId);
        if (list) list.push(session);
        else swarmChildren.set(session.parentSessionId, [session]);
      } else if (
        session.integrationThread &&
        session.parentSessionId &&
        sessionIds.has(session.parentSessionId)
      ) {
        const list = integrationChildren.get(session.parentSessionId);
        if (list) list.push(session);
        else integrationChildren.set(session.parentSessionId, [session]);
      } else {
        roots.push(session);
      }
    }
    const filtered = roots.filter((root) =>
      matchesSidebarFilters(
        root,
        integrationChildren.get(root.id) ?? EMPTY_SESSIONS,
        {
          isWorking: root.agentState === "working" || streamingSet.has(root.id),
          isWaitingApproval: root.agentState === "waiting-human" || waitingSet.has(root.id),
        },
        prefs.filters,
      ),
    );
    const sorted = sortTopLevelSessions(filtered, prefs.sortBy);
    return {
      topLevel: sorted,
      childrenBySwarm: swarmChildren,
      integrationChildrenByParent: integrationChildren,
    };
  }, [sessions, prefs.filters, prefs.sortBy, streamingSet, waitingSet]);

  const manualDragEnabled = prefs.sortBy === "manual" && topLevel.length > 1;

  const handleManualDragStart = useCallback(
    (sessionId: string) => {
      onHoverEnd();
      setDraggingSessionId(sessionId);
    },
    [onHoverEnd],
  );

  const handleManualDragOver = useCallback(
    (targetSessionId: string, event: ReactDragEvent<HTMLButtonElement>) => {
      if (!draggingSessionId || draggingSessionId === targetSessionId) return;
      event.preventDefault();
      if (dropTargetId !== targetSessionId) {
        setDropTargetId(targetSessionId);
      }
    },
    [draggingSessionId, dropTargetId],
  );

  const handleManualDragEnd = useCallback(() => {
    setDraggingSessionId(null);
    setDropTargetId(null);
  }, []);

  const handleManualDrop = useCallback(
    (targetSessionId: string) => {
      const sourceId = draggingSessionId;
      setDraggingSessionId(null);
      setDropTargetId(null);
      if (!sourceId || sourceId === targetSessionId) return;
      const ordered = topLevel.map((s) => s.id);
      const fromIdx = ordered.indexOf(sourceId);
      const toIdx = ordered.indexOf(targetSessionId);
      if (fromIdx === -1 || toIdx === -1) return;
      ordered.splice(fromIdx, 1);
      ordered.splice(toIdx, 0, sourceId);
      void onReorderSessions(projectId, ordered);
    },
    [draggingSessionId, onReorderSessions, projectId, topLevel],
  );

  if (topLevel.length === 0) {
    if (emptyFallback) {
      return (
        <p className="px-2.5 py-1.5 text-[11.5px] text-[var(--ds-text-muted)]">
          {prefs.archivedOnly ? "No archived conversations." : "No conversations yet."}
        </p>
      );
    }
    return null;
  }

  const renderRow = (
    session: SessionSummary,
    rowIndented: boolean,
    opts?: {
      isBranchActive?: boolean;
      integrationChildren?: readonly SessionSummary[];
      integrationExpanded?: boolean;
      allowDrag?: boolean;
    },
  ) => (
    <SidebarSessionRow
      key={session.id}
      session={session}
      project={project}
      indented={rowIndented}
      selected={session.id === projectActiveSessionId}
      isBranchActive={opts?.isBranchActive ?? false}
      isPinnedSplit={session.id === projectSplitSessionId}
      isWorking={session.agentState === "working" || streamingSet.has(session.id)}
      isWaitingApproval={session.agentState === "waiting-human" || waitingSet.has(session.id)}
      isError={session.agentState === "error"}
      unreadMail={session.unreadMailCount ?? 0}
      isRenaming={renamingSessionId === session.id}
      isMenuOpen={openMenuSessionId === session.id}
      manualDraggable={Boolean(opts?.allowDrag && manualDragEnabled)}
      isDropTarget={Boolean(opts?.allowDrag && dropTargetId === session.id)}
      onManualDragStart={opts?.allowDrag ? handleManualDragStart : undefined}
      onManualDragOver={opts?.allowDrag ? handleManualDragOver : undefined}
      onManualDrop={opts?.allowDrag ? handleManualDrop : undefined}
      onManualDragEnd={opts?.allowDrag ? handleManualDragEnd : undefined}
      integrationChildren={opts?.integrationChildren}
      integrationExpanded={opts?.integrationExpanded}
      onToggleIntegrationExpand={handleToggleIntegrationExpand}
      onAttachIntegration={openAttachIntegrationModal}
      onSelect={onSelect}
      onOpenSessionMenu={onOpenSessionMenu}
      onCommitRename={onCommitRename}
      onCancelRename={onCancelRename}
      onHoverStart={onHoverStart}
      onHoverEnd={onHoverEnd}
    />
  );

  return (
    <ul data-testid={testId} className="flex flex-col gap-0.5">
      {topLevel.map((session) => {
        const swarmKids = childrenBySwarm.get(session.id);
        const integrationKids = integrationChildrenByParent.get(session.id);

        if (integrationKids && integrationKids.length > 0) {
          const hasActiveChild = integrationKids.some((c) => c.id === projectActiveSessionId);
          const isBranchActive = session.id === projectActiveSessionId || hasActiveChild;
          const isExpanded = !collapsedIntegrationParents[session.id];
          return (
            <div key={session.id} className="flex flex-col">
              {renderRow(session, indented, {
                isBranchActive,
                integrationChildren: integrationKids,
                integrationExpanded: isExpanded,
                allowDrag: true,
              })}
              {isExpanded && (
                <ul
                  data-testid={`integration-children-rail-${session.id}`}
                  className={`mt-0.5 mb-1 flex flex-col gap-0.5 border-l-[1.5px] border-[var(--ds-border-color)] pl-2.5 ${
                    indented ? "ml-[22px]" : "ml-[14px]"
                  }`}
                >
                  {integrationKids.map((child) => renderRow(child, false))}
                </ul>
              )}
            </div>
          );
        }

        if (!swarmKids || swarmKids.length === 0) {
          return renderRow(session, indented, { allowDrag: true });
        }
        const isExpanded = Boolean(expandedSwarms[session.id]);
        return (
          <div key={session.id} className="flex flex-col">
            {renderRow(session, indented, { allowDrag: true })}
            <div className={indented ? "pl-7" : "pl-4"}>
              <button
                type="button"
                data-testid={`swarm-workers-toggle-${session.id}`}
                aria-expanded={isExpanded}
                onClick={() =>
                  setExpandedSwarms((prev) => ({ ...prev, [session.id]: !prev[session.id] }))
                }
                className="mt-0.5 flex cursor-pointer items-center gap-1 rounded-[4px] px-1.5 py-0.5 text-[10.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
              >
                {isExpanded ? (
                  <ChevronDown className="h-2.5 w-2.5" strokeWidth={1.8} />
                ) : (
                  <ChevronRight className="h-2.5 w-2.5" strokeWidth={1.8} />
                )}
                <span>
                  {swarmKids.length} worker{swarmKids.length === 1 ? "" : "s"}
                </span>
              </button>
              {isExpanded && (
                <ul
                  data-testid={`swarm-workers-list-${session.id}`}
                  className="mt-0.5 ml-1.5 flex flex-col gap-0.5 border-l border-[var(--ds-border-color)] pl-2"
                >
                  {swarmKids.map((child) => renderRow(child, false))}
                </ul>
              )}
            </div>
          </div>
        );
      })}
    </ul>
  );
});

interface SidebarProjectSectionProps {
  project: Project;
  prefs: SidebarPreferences;
  isActiveProject: boolean;
  expanded: boolean;
  renamingSessionId: string | null;
  openMenuSessionId: string | null;
  isProjectMenuOpen: boolean;
  onHeaderClick: (projectId: string) => void;
  onNewChat: (projectId: string) => void;
  onSelectSession: (sessionId: string, projectId: string) => Promise<void>;
  onOpenProjectMenu: (project: Project, anchor: { x: number; y: number }) => void;
  onOpenSessionMenu: SidebarSessionRowProps["onOpenSessionMenu"];
  onCommitRename: (sessionId: string, title: string) => Promise<void>;
  onCancelRename: () => void;
  onHoverStart: (target: HoverCardTarget) => void;
  onHoverEnd: () => void;
  onReorderSessions: (projectId: string, orderedSessionIds: string[]) => Promise<void>;
}

const SidebarProjectSection = memo(function SidebarProjectSection({
  project,
  prefs,
  isActiveProject,
  expanded,
  renamingSessionId,
  openMenuSessionId,
  isProjectMenuOpen,
  onHeaderClick,
  onNewChat,
  onSelectSession,
  onOpenProjectMenu,
  onOpenSessionMenu,
  onCommitRename,
  onCancelRename,
  onHoverStart,
  onHoverEnd,
  onReorderSessions,
}: SidebarProjectSectionProps) {
  const hasProjectUnread = useAppSelector((s) =>
    (s.sessionsByProject[project.id] ?? EMPTY_SESSIONS).some(
      (session) =>
        !session.archived &&
        (Boolean(session.markedUnread) ||
          (session.unreadMailCount ?? 0) > 0 ||
          (session.integrationThread?.unreadCount ?? 0) > 0),
    ),
  );

  return (
    <div className="flex flex-col gap-0.5">
      <div
        className={`group flex items-center justify-between rounded-[6px] pr-1 transition-colors hover:bg-[var(--ds-bg-hover)] ${
          isProjectMenuOpen ? "bg-[var(--ds-bg-hover)]" : ""
        }`}
      >
        <button
          type="button"
          data-testid={`sidebar-project-${project.id}`}
          aria-expanded={expanded}
          onClick={() => onHeaderClick(project.id)}
          onContextMenu={(event) => {
            event.preventDefault();
            event.stopPropagation();
            onHoverEnd();
            onOpenProjectMenu(project, { x: event.clientX, y: event.clientY });
          }}
          className={`flex min-w-0 flex-1 items-center gap-2 px-2 py-1 text-left text-[12px] transition-colors ${
            isActiveProject
              ? "font-medium text-[var(--ds-text-primary)]"
              : "text-[var(--ds-text-secondary)] group-focus-within:text-[var(--ds-text-primary)] group-hover:text-[var(--ds-text-primary)]"
          }`}
        >
          {expanded ? (
            <FolderOpen
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.5}
            />
          ) : (
            <Folder
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.5}
            />
          )}
          <span className="truncate">{project.name}</span>
          {project.pinned && (
            <Pin
              aria-hidden="true"
              data-testid={`project-pinned-icon-${project.id}`}
              className="h-2.5 w-2.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.8}
            />
          )}
          {hasProjectUnread && !expanded && (
            <span
              aria-hidden="true"
              className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-accent)]"
            />
          )}
        </button>
        <div
          className={`flex shrink-0 items-center gap-0.5 transition-opacity ${
            isProjectMenuOpen
              ? "opacity-100"
              : "opacity-0 focus-within:opacity-100 group-hover:opacity-100"
          }`}
        >
          <button
            type="button"
            data-testid={`sidebar-project-new-chat-${project.id}`}
            aria-label={`New conversation in ${project.name}`}
            title={`New conversation in ${project.name}`}
            onClick={(event) => {
              event.stopPropagation();
              onNewChat(project.id);
            }}
            className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)]"
          >
            <Plus className="h-3 w-3" strokeWidth={1.75} />
          </button>
          <button
            type="button"
            data-testid={`project-menu-btn-${project.id}`}
            aria-label={`More actions for ${project.name}`}
            aria-haspopup="menu"
            aria-expanded={isProjectMenuOpen}
            onClick={(event) => {
              event.stopPropagation();
              onHoverEnd();
              const rect = event.currentTarget.getBoundingClientRect();
              onOpenProjectMenu(project, { x: rect.right + 6, y: rect.top });
            }}
            className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)]"
          >
            <MoreVertical className="h-3 w-3" strokeWidth={1.75} />
          </button>
        </div>
      </div>

      {expanded && (
        <SidebarSessionTree
          projectId={project.id}
          project={project}
          prefs={prefs}
          indented
          testId={`project-sessions-${project.id}`}
          renamingSessionId={renamingSessionId}
          openMenuSessionId={openMenuSessionId}
          onSelect={onSelectSession}
          onOpenSessionMenu={onOpenSessionMenu}
          onCommitRename={onCommitRename}
          onCancelRename={onCancelRename}
          onHoverStart={onHoverStart}
          onHoverEnd={onHoverEnd}
          onReorderSessions={onReorderSessions}
        />
      )}
    </div>
  );
});

const STATUS_BUCKET_META: ReadonlyArray<{ key: SidebarStatusBucket; label: string }> = [
  { key: "active", label: "Active" },
  { key: "unread", label: "Unread" },
  { key: "idle", label: "Idle" },
];

interface SidebarGroupedSessionListProps {
  projects: readonly Project[];
  prefs: SidebarPreferences;
  renamingSessionId: string | null;
  openMenuSessionId: string | null;
  onSelect: (sessionId: string, projectId: string) => Promise<void>;
  onOpenSessionMenu: SidebarSessionRowProps["onOpenSessionMenu"];
  onCommitRename: (sessionId: string, title: string) => Promise<void>;
  onCancelRename: () => void;
  onHoverStart: (target: HoverCardTarget) => void;
  onHoverEnd: () => void;
}

const SidebarGroupedSessionList = memo(function SidebarGroupedSessionList({
  projects,
  prefs,
  renamingSessionId,
  openMenuSessionId,
  onSelect,
  onOpenSessionMenu,
  onCommitRename,
  onCancelRename,
  onHoverStart,
  onHoverEnd,
}: SidebarGroupedSessionListProps) {
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const splitSessionId = useAppSelector((s) => s.splitSessionId);
  const activeStreamingSessionIds = useAppSelector((s) => s.activeStreamingSessionIds);
  const activeModeRunningIds = useAppSelector((s) => s.activeModeRunningIds);
  const activePendingInterruptSessionIds = useAppSelector(
    (s) => s.activePendingInterruptSessionIds,
  );
  const openAttachIntegrationModal = useAppSelector((s) => s.openAttachIntegrationModal);
  const [collapsedIntegrationParents, setCollapsedIntegrationParents] = useState<
    Record<string, boolean>
  >({});

  const projectsById = useMemo(() => {
    const map = new Map<string, Project>();
    for (const p of projects) {
      map.set(p.id, p);
    }
    return map;
  }, [projects]);

  const handleToggleIntegrationExpand = useCallback((parentId: string) => {
    setCollapsedIntegrationParents((prev) => ({
      ...prev,
      [parentId]: !prev[parentId],
    }));
  }, []);

  const { topLevel, integrationChildrenByParent, liveMap } = useMemo(() => {
    const all: SessionSummary[] = [];
    for (const list of Object.values(sessionsByProject)) {
      for (const s of list) {
        if (prefs.archivedOnly ? Boolean(s.archived) : !s.archived) {
          all.push(s);
        }
      }
    }
    const allIds = new Set(all.map((s) => s.id));
    const swarmParentIds = new Set(
      all.filter((s) => s.title.startsWith("Swarm · ")).map((s) => s.id),
    );
    const integrationChildren = new Map<string, SessionSummary[]>();
    const roots: SessionSummary[] = [];
    const live = new Map<string, { isWorking: boolean; isWaitingApproval: boolean }>();

    for (const s of all) {
      const isWorking = Boolean(
        s.agentState === "working" ||
          activeStreamingSessionIds[s.id] ||
          activeModeRunningIds.arena[s.id] ||
          activeModeRunningIds.persistent[s.id] ||
          activeModeRunningIds.swarm[s.id],
      );
      const isWaitingApproval = Boolean(
        s.agentState === "waiting-human" || activePendingInterruptSessionIds[s.id],
      );
      live.set(s.id, { isWorking, isWaitingApproval });

      if (s.parentSessionId && swarmParentIds.has(s.parentSessionId)) {
        continue;
      }
      if (s.integrationThread && s.parentSessionId && allIds.has(s.parentSessionId)) {
        const list = integrationChildren.get(s.parentSessionId);
        if (list) list.push(s);
        else integrationChildren.set(s.parentSessionId, [s]);
      } else {
        roots.push(s);
      }
    }

    const filtered = roots.filter((root) =>
      matchesSidebarFilters(
        root,
        integrationChildren.get(root.id) ?? EMPTY_SESSIONS,
        live.get(root.id) ?? { isWorking: false, isWaitingApproval: false },
        prefs.filters,
      ),
    );
    return {
      topLevel: sortTopLevelSessions(filtered, prefs.sortBy),
      integrationChildrenByParent: integrationChildren,
      liveMap: live,
    };
  }, [
    sessionsByProject,
    prefs.archivedOnly,
    prefs.filters,
    prefs.sortBy,
    activeStreamingSessionIds,
    activeModeRunningIds,
    activePendingInterruptSessionIds,
  ]);

  const renderBranch = (session: SessionSummary) => {
    const project = projectsById.get(session.projectId) ?? null;
    const integrationKids = integrationChildrenByParent.get(session.id);
    const live = liveMap.get(session.id) ?? { isWorking: false, isWaitingApproval: false };
    const hasActiveChild = Boolean(integrationKids?.some((c) => c.id === activeSessionId));
    const isExpanded = !collapsedIntegrationParents[session.id];
    const projectBadge = project && project.id !== GENERAL_PROJECT_ID ? project.name : null;

    const parentEl = (
      <SidebarSessionRow
        key={session.id}
        session={session}
        project={project}
        indented={false}
        selected={session.id === activeSessionId}
        isBranchActive={session.id === activeSessionId || hasActiveChild}
        isPinnedSplit={session.id === splitSessionId}
        isWorking={live.isWorking}
        isWaitingApproval={live.isWaitingApproval}
        isError={session.agentState === "error"}
        unreadMail={session.unreadMailCount ?? 0}
        isRenaming={renamingSessionId === session.id}
        isMenuOpen={openMenuSessionId === session.id}
        projectBadge={projectBadge}
        integrationChildren={integrationKids}
        integrationExpanded={isExpanded}
        onToggleIntegrationExpand={handleToggleIntegrationExpand}
        onAttachIntegration={openAttachIntegrationModal}
        onSelect={onSelect}
        onOpenSessionMenu={onOpenSessionMenu}
        onCommitRename={onCommitRename}
        onCancelRename={onCancelRename}
        onHoverStart={onHoverStart}
        onHoverEnd={onHoverEnd}
      />
    );

    if (!integrationKids || integrationKids.length === 0) {
      return parentEl;
    }

    return (
      <div key={session.id} className="flex flex-col">
        {parentEl}
        {isExpanded && (
          <ul
            data-testid={`integration-children-rail-${session.id}`}
            className="mt-0.5 mb-1 ml-[14px] flex flex-col gap-0.5 border-l-[1.5px] border-[var(--ds-border-color)] pl-2.5"
          >
            {integrationKids.map((child) => {
              const childLive = liveMap.get(child.id) ?? {
                isWorking: false,
                isWaitingApproval: false,
              };
              return (
                <SidebarSessionRow
                  key={child.id}
                  session={child}
                  project={project}
                  indented={false}
                  selected={child.id === activeSessionId}
                  isPinnedSplit={child.id === splitSessionId}
                  isWorking={childLive.isWorking}
                  isWaitingApproval={childLive.isWaitingApproval}
                  isError={child.agentState === "error"}
                  unreadMail={child.unreadMailCount ?? 0}
                  isRenaming={renamingSessionId === child.id}
                  isMenuOpen={openMenuSessionId === child.id}
                  onSelect={onSelect}
                  onOpenSessionMenu={onOpenSessionMenu}
                  onCommitRename={onCommitRename}
                  onCancelRename={onCancelRename}
                  onHoverStart={onHoverStart}
                  onHoverEnd={onHoverEnd}
                />
              );
            })}
          </ul>
        )}
      </div>
    );
  };

  if (topLevel.length === 0) {
    return (
      <p className="px-2.5 py-2 text-[11.5px] text-[var(--ds-text-muted)]">
        {prefs.archivedOnly ? "No archived conversations." : "No matching conversations."}
      </p>
    );
  }

  if (prefs.groupBy === "none") {
    return (
      <ul data-testid="sidebar-flat-list" className="flex flex-col gap-0.5">
        {topLevel.map(renderBranch)}
      </ul>
    );
  }

  const buckets: Record<SidebarStatusBucket, SessionSummary[]> = {
    active: [],
    unread: [],
    idle: [],
  };
  for (const session of topLevel) {
    const bucket = classifySessionStatusBucket(
      session,
      integrationChildrenByParent.get(session.id) ?? EMPTY_SESSIONS,
      liveMap.get(session.id) ?? { isWorking: false, isWaitingApproval: false },
    );
    buckets[bucket].push(session);
  }

  return (
    <div data-testid="sidebar-status-groups" className="flex flex-col gap-3">
      {STATUS_BUCKET_META.map(({ key, label }) => {
        const list = buckets[key];
        if (list.length === 0) return null;
        return (
          <div
            key={key}
            data-testid={`sidebar-status-group-${key}`}
            className="flex flex-col gap-0.5"
          >
            <div className="flex items-center justify-between px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-muted)]">
              <span>{label}</span>
              <span className="font-mono text-[10px] opacity-75">{list.length}</span>
            </div>
            <ul className="flex flex-col gap-0.5">{list.map(renderBranch)}</ul>
          </div>
        );
      })}
    </div>
  );
});

const SidebarUpdatePill = memo(function SidebarUpdatePill() {
  const updateCheckResult = useAppSelector((s) => s.updateCheckResult);
  const updateProgress = useAppSelector((s) => s.updateProgress);
  const updateInstalling = useAppSelector((s) => s.updateInstalling);
  const updateInstalledVersion = useAppSelector((s) => s.updateInstalledVersion);
  const updateDismissedVersion = useAppSelector((s) => s.updateDismissedVersion);
  const installAvailableUpdate = useAppSelector((s) => s.installAvailableUpdate);
  const relaunchApp = useAppSelector((s) => s.relaunchApp);
  const dismissUpdateBanner = useAppSelector((s) => s.dismissUpdateBanner);

  const availableUpdateVersion =
    updateCheckResult?.status === "available" ? updateCheckResult.latestVersion : null;
  const isUpdateUpdating =
    updateInstalling ||
    updateProgress?.stage === "downloading" ||
    updateProgress?.stage === "installing";
  const showUpdatePill =
    updateInstalledVersion != null ||
    isUpdateUpdating ||
    (availableUpdateVersion != null && availableUpdateVersion !== updateDismissedVersion);

  if (!showUpdatePill) {
    return null;
  }

  const updateProgressPercent =
    updateProgress?.stage === "downloading" ? (updateProgress.percent ?? null) : null;
  const isInstallingStage = updateProgress?.stage === "installing";

  return (
    <div
      data-testid="sidebar-update-pill"
      className="mt-2 flex flex-col gap-1.5 rounded-[10px] bg-[var(--ds-bg-elevated)] px-2.5 py-2"
    >
      {updateInstalledVersion != null ? (
        <div className="flex items-center justify-between gap-2">
          <span className="flex min-w-0 items-center gap-1.5 truncate text-[11.5px] font-medium text-[var(--ds-text-primary)]">
            <span
              aria-hidden="true"
              className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-status-green-mid)]"
            />
            <span className="truncate">v{updateInstalledVersion} ready</span>
          </span>
          <button
            type="button"
            data-testid="sidebar-update-restart-btn"
            onClick={() => void relaunchApp()}
            className="ds-focus-ring shrink-0 rounded-[5px] bg-[var(--ds-bg-inverted)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
          >
            Restart
          </button>
        </div>
      ) : isUpdateUpdating ? (
        <>
          <div className="flex items-center justify-between gap-2">
            <span className="flex min-w-0 items-center gap-1.5 truncate text-[11.5px] font-medium text-[var(--ds-text-primary)]">
              <span
                aria-hidden="true"
                className="h-1.5 w-1.5 shrink-0 animate-pulse rounded-full bg-[var(--ds-accent)]"
              />
              <span className="truncate">
                {isInstallingStage
                  ? "Installing..."
                  : updateProgressPercent != null
                    ? `Downloading ${updateProgressPercent}%...`
                    : "Downloading..."}
              </span>
            </span>
          </div>
          <div className="h-[2px] w-full overflow-hidden rounded-full bg-[var(--ds-bg-recessed)]">
            <div
              className={`h-full rounded-full bg-[var(--ds-accent)] transition-[width] duration-150 ${
                !isInstallingStage && updateProgressPercent == null ? "w-1/3 animate-pulse" : ""
              }`}
              style={
                isInstallingStage
                  ? { width: "100%" }
                  : updateProgressPercent != null
                    ? { width: `${Math.min(100, Math.max(0, updateProgressPercent))}%` }
                    : undefined
              }
            />
          </div>
        </>
      ) : (
        availableUpdateVersion != null && (
          <div className="flex items-center justify-between gap-1.5">
            <span className="flex min-w-0 items-center gap-1.5 truncate text-[11.5px] font-medium text-[var(--ds-text-primary)]">
              <span
                aria-hidden="true"
                className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-accent)]"
              />
              <span className="truncate">Update v{availableUpdateVersion}</span>
            </span>
            <div className="flex shrink-0 items-center gap-1">
              <button
                type="button"
                data-testid="sidebar-update-install-btn"
                onClick={() => void installAvailableUpdate()}
                className="ds-focus-ring shrink-0 rounded-[5px] bg-[var(--ds-bg-inverted)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
              >
                Install
              </button>
              <button
                type="button"
                data-testid="sidebar-update-dismiss-btn"
                aria-label="Dismiss update notification"
                title="Dismiss"
                onClick={() => dismissUpdateBanner(availableUpdateVersion)}
                className="ds-focus-ring inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3 w-3" strokeWidth={1.6} />
              </button>
            </div>
          </div>
        )
      )}
    </div>
  );
});

interface SidebarIconRailProps {
  workspaceProjects: readonly Project[];
  activeProjectId: string;
  activeMainView: "chat" | "integrations" | "automations";
  connectorAttentionCount: number;
  pendingReviewCount: number;
  resolvedTheme: "light" | "dark";
  onToggleTheme: () => void;
}

const SidebarIconRail = memo(function SidebarIconRail({
  workspaceProjects,
  activeProjectId,
  activeMainView,
  connectorAttentionCount,
  pendingReviewCount,
  resolvedTheme,
  onToggleTheme,
}: SidebarIconRailProps) {
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeStreamingSessionIds = useAppSelector((s) => s.activeStreamingSessionIds);
  const schedules = useAppSelector((s) => s.schedules);
  const seenAutomationRunAtById = useAppSelector((s) => s.seenAutomationRunAtById);
  const selectProject = useAppSelector((s) => s.selectProject);
  const startNewConversation = useAppSelector((s) => s.startNewConversation);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);
  const openSettings = useAppSelector((s) => s.openSettings);
  const openAutomationsHub = useAppSelector((s) => s.openAutomationsHub);
  const openArena = useAppSelector((s) => s.openArena);
  const setNewProjectModalOpen = useAppSelector((s) => s.setNewProjectModalOpen);

  const automationRunning = schedules.some((s) => isScheduleRunning(s));
  const automationAttention = schedules.some((s) => scheduleNeedsAttention(s));
  const automationUnread = schedules.some(
    (s) => s.lastRunAtMs !== null && (seenAutomationRunAtById[s.id] ?? 0) < s.lastRunAtMs,
  );

  return (
    <div className="flex h-full w-[50px] flex-col items-center justify-between py-2">
      <div className="flex w-full flex-col items-center gap-1">
        <button
          type="button"
          data-testid="new-session-btn"
          aria-label="New conversation"
          title="New Conversation (Ctrl+N)"
          onClick={() => void startNewConversation()}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
        >
          <Plus className="h-4 w-4" strokeWidth={1.75} />
        </button>

        <button
          type="button"
          data-testid="sidebar-arena-btn"
          aria-label="Arena"
          title="Multi-Model Arena (/arena)"
          onClick={() => openArena()}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Swords className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid="sidebar-automations-btn"
          aria-label="Automations"
          aria-current={activeMainView === "automations" ? "page" : undefined}
          title="Automations"
          onClick={() => openAutomationsHub()}
          className={`ds-focus-ring relative inline-flex h-8 w-8 items-center justify-center rounded-[6px] transition-colors ${
            activeMainView === "automations"
              ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
              : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          }`}
        >
          <Clock className="h-4 w-4" strokeWidth={1.5} />
          {(automationRunning || automationAttention || automationUnread) && (
            <span
              className={`absolute top-1.5 right-1.5 h-2 w-2 rounded-full ${
                automationRunning
                  ? "animate-pulse bg-[var(--ds-status-blue)]"
                  : automationAttention
                    ? "bg-[var(--ds-status-orange)]"
                    : "bg-[var(--ds-accent)]"
              }`}
            />
          )}
        </button>

        <button
          type="button"
          data-testid="sidebar-integrations-btn"
          aria-label="Integrations"
          aria-current={activeMainView === "integrations" ? "page" : undefined}
          title="Integrations, Chat Bridges & Custom MCP"
          onClick={() => openIntegrations({ tab: "catalog" })}
          className={`ds-focus-ring relative inline-flex h-8 w-8 items-center justify-center rounded-[6px] transition-colors ${
            activeMainView === "integrations"
              ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
              : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          }`}
        >
          <LayoutGrid className="h-4 w-4" strokeWidth={1.5} />
          {connectorAttentionCount > 0 && (
            <span
              data-testid="sidebar-integrations-attention"
              className="absolute top-1.5 right-1.5 h-2 w-2 rounded-full bg-[var(--ds-status-orange)]"
            />
          )}
        </button>

        <div className="my-2 h-px w-4 bg-[var(--ds-border-color)]" aria-hidden="true" />

        <div className="flex max-h-[calc(100vh-240px)] w-full flex-col items-center gap-1 overflow-y-auto px-1">
          <button
            type="button"
            aria-label="General"
            title="General"
            onClick={() => void selectProject(GENERAL_PROJECT_ID)}
            className={`ds-focus-ring inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[6px] transition-colors ${
              activeProjectId === GENERAL_PROJECT_ID
                ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            <Globe className="h-4 w-4" strokeWidth={1.5} />
          </button>

          {workspaceProjects.map((project) => {
            const isActive = project.id === activeProjectId;
            const isWorking = (sessionsByProject[project.id] ?? []).some((s) =>
              Boolean(activeStreamingSessionIds[s.id]),
            );
            return (
              <button
                key={project.id}
                type="button"
                aria-label={project.name}
                title={project.name}
                onClick={() => void selectProject(project.id)}
                className={`ds-focus-ring relative inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[6px] transition-colors ${
                  isActive
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <Folder className="h-4 w-4" strokeWidth={1.5} />
                {isWorking && (
                  <span className="absolute top-1.5 right-1.5 h-2 w-2 animate-pulse rounded-full bg-[var(--ds-accent)]" />
                )}
              </button>
            );
          })}

          <button
            type="button"
            data-testid="new-project-btn"
            aria-label="New project"
            title="New Project"
            onClick={() => setNewProjectModalOpen(true)}
            className="ds-focus-ring inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <FolderPlus className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </div>
      </div>

      <div className="flex flex-col items-center gap-1">
        {pendingReviewCount > 0 && (
          <button
            type="button"
            data-testid="sidebar-review-pill-btn"
            aria-label={`Review (${pendingReviewCount})`}
            title={`Review (${pendingReviewCount})`}
            onClick={() => openSettings("review")}
            className="ds-focus-ring relative inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-accent)] transition-colors hover:bg-[var(--ds-bg-hover)]"
          >
            <GitPullRequest className="h-4 w-4" strokeWidth={1.5} />
            <span
              data-testid="settings-pending-badge"
              className="absolute top-1.5 right-1.5 h-2 w-2 rounded-full bg-[var(--ds-accent)]"
            />
          </button>
        )}

        <button
          type="button"
          data-testid="theme-toggle-btn"
          aria-label={resolvedTheme === "light" ? "Switch to dark theme" : "Switch to light theme"}
          title={resolvedTheme === "light" ? "Switch to Dark theme" : "Switch to Light theme"}
          onClick={onToggleTheme}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          {resolvedTheme === "light" ? (
            <Moon className="h-4 w-4" strokeWidth={1.5} />
          ) : (
            <Sun className="h-4 w-4" strokeWidth={1.5} />
          )}
        </button>

        <button
          type="button"
          data-testid="settings-btn"
          aria-label="Settings"
          title="Settings (Ctrl+,)"
          onClick={() => openSettings("general")}
          className="ds-focus-ring relative inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Settings className="h-4 w-4" strokeWidth={1.5} />
        </button>
      </div>
    </div>
  );
});

export const Sidebar = memo(function Sidebar() {
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const activeMainView = useAppSelector((s) => s.activeMainView);
  const connectorAttentionCount = useAppSelector(
    (s) =>
      s.connectorAccounts.filter((a) => a.status === "error" || a.status === "reauth-required")
        .length,
  );
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);
  const { resolved: resolvedTheme, toggle: toggleTheme } = useTheme();

  const selectProject = useAppSelector((s) => s.selectProject);
  const selectSession = useAppSelector((s) => s.selectSession);
  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);
  const startNewConversation = useAppSelector((s) => s.startNewConversation);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);
  const deleteSession = useAppSelector((s) => s.deleteSession);
  const renameSession = useAppSelector((s) => s.renameSession);
  const updateProject = useAppSelector((s) => s.updateProject);
  const updateSessionMetadata = useAppSelector((s) => s.updateSessionMetadata);
  const markSessionRead = useAppSelector((s) => s.markSessionRead);
  const markProjectRead = useAppSelector((s) => s.markProjectRead);
  const markAllSessionsRead = useAppSelector((s) => s.markAllSessionsRead);
  const reorderSessions = useAppSelector((s) => s.reorderSessions);
  const setIncludeArchived = useAppSelector((s) => s.setIncludeArchived);
  const forkSessionLatest = useAppSelector((s) => s.forkSessionLatest);
  const openSettings = useAppSelector((s) => s.openSettings);
  const openAutomationsHub = useAppSelector((s) => s.openAutomationsHub);
  const schedules = useAppSelector((s) => s.schedules);
  const seenAutomationRunAtById = useAppSelector((s) => s.seenAutomationRunAtById);
  const openArena = useAppSelector((s) => s.openArena);
  const setNewProjectModalOpen = useAppSelector((s) => s.setNewProjectModalOpen);
  const setNewAgentModalOpen = useAppSelector((s) => s.setNewAgentModalOpen);
  const treeBlueprints = useAppSelector((s) => s.treeBlueprints);
  const loadTreeBlueprints = useAppSelector((s) => s.loadTreeBlueprints);
  const instantiateTreeBlueprint = useAppSelector((s) => s.instantiateTreeBlueprint);
  const deleteTreeBlueprint = useAppSelector((s) => s.deleteTreeBlueprint);

  const automationRunningCount = useMemo(
    () => schedules.filter((s) => isScheduleRunning(s)).length,
    [schedules],
  );
  const automationAttentionCount = useMemo(
    () => schedules.filter((s) => scheduleNeedsAttention(s)).length,
    [schedules],
  );
  const automationUnreadCount = useMemo(
    () =>
      schedules.filter(
        (s) => s.lastRunAtMs !== null && (seenAutomationRunAtById[s.id] ?? 0) < s.lastRunAtMs,
      ).length,
    [schedules, seenAutomationRunAtById],
  );

  const [prefs, setPrefs] = useState<SidebarPreferences>(loadSidebarPreferences);
  const [newConvMenuOpen, setNewConvMenuOpen] = useState(false);
  const [instantiatingBlueprintId, setInstantiatingBlueprintId] = useState<string | null>(null);
  const newConvMenuRef = useRef<HTMLDivElement>(null);
  const [customizeAnchor, setCustomizeAnchor] = useState<{
    top: number;
    bottom: number;
    left: number;
    right: number;
  } | null>(null);
  const [projectsSectionOpen, setProjectsSectionOpen] = useState(true);
  const [conversationsSectionOpen, setConversationsSectionOpen] = useState(true);
  const [collapsedProjects, setCollapsedProjects] = useState<Record<string, boolean>>({});
  const [pendingDelete, setPendingDelete] = useState<PendingSessionDelete | null>(null);
  const [activeMenu, setActiveMenu] = useState<SidebarMenuState | null>(null);
  const [renamingSessionId, setRenamingSessionId] = useState<string | null>(null);
  const [hoverTarget, setHoverTarget] = useState<HoverCardTarget | null>(null);
  const [copyToast, setCopyToast] = useState<string | null>(null);

  const hoverTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const copyToastTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearHoverCard = useCallback(() => {
    if (hoverTimerRef.current !== null) {
      globalThis.clearTimeout(hoverTimerRef.current);
      hoverTimerRef.current = null;
    }
    setHoverTarget(null);
  }, []);

  const scheduleHoverCard = useCallback((target: HoverCardTarget) => {
    if (hoverTimerRef.current !== null) {
      globalThis.clearTimeout(hoverTimerRef.current);
    }
    setHoverTarget(null);
    hoverTimerRef.current = globalThis.setTimeout(() => {
      hoverTimerRef.current = null;
      setHoverTarget(target);
    }, HOVER_CARD_DELAY_MS);
  }, []);

  const navDismissKey = `${activeMainView}|${activeProjectId}|${activeSessionId ?? ""}|${sidebarOpen}`;
  const lastNavDismissKeyRef = useRef(navDismissKey);
  useEffect(() => {
    if (lastNavDismissKeyRef.current !== navDismissKey) {
      lastNavDismissKeyRef.current = navDismissKey;
      setNewConvMenuOpen(false);
    }
  }, [navDismissKey]);

  useEffect(() => {
    if (!newConvMenuOpen) return;
    void loadTreeBlueprints();
    const handlePointerDown = (event: MouseEvent) => {
      if (
        newConvMenuRef.current &&
        event.target instanceof Node &&
        !newConvMenuRef.current.contains(event.target)
      ) {
        setNewConvMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setNewConvMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [newConvMenuOpen, loadTreeBlueprints]);

  useEffect(() => {
    return () => {
      if (hoverTimerRef.current !== null) {
        globalThis.clearTimeout(hoverTimerRef.current);
      }
      if (copyToastTimerRef.current !== null) {
        globalThis.clearTimeout(copyToastTimerRef.current);
      }
    };
  }, []);

  const handleOpenSessionMenu = useCallback<SidebarSessionRowProps["onOpenSessionMenu"]>(
    (session, project, meta, anchor) => {
      clearHoverCard();
      setActiveMenu({
        kind: "session",
        session,
        project,
        isPinnedSplit: meta.isPinnedSplit,
        isWorking: meta.isWorking,
        hasUnread: meta.hasUnread,
        anchor,
      });
    },
    [clearHoverCard],
  );

  const handleOpenProjectMenu = useCallback(
    (project: Project, anchor: { x: number; y: number }) => {
      clearHoverCard();
      setActiveMenu({
        kind: "project",
        project,
        anchor,
      });
    },
    [clearHoverCard],
  );

  const handleCloseMenu = useCallback(() => {
    setActiveMenu(null);
  }, []);

  const handleStartRename = useCallback((session: SessionSummary) => {
    setRenamingSessionId(session.id);
  }, []);

  const handleCancelRename = useCallback(() => {
    setRenamingSessionId(null);
  }, []);

  const handleCommitRename = useCallback(
    async (sessionId: string, rawTitle: string) => {
      setRenamingSessionId(null);
      const trimmed = rawTitle.trim();
      if (trimmed.length === 0) return;
      await renameSession(sessionId, trimmed);
    },
    [renameSession],
  );

  const handleCopyText = useCallback((label: string, value: string) => {
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(value).catch(() => {});
    }
    setCopyToast(`Copied ${label}`);
    if (copyToastTimerRef.current !== null) {
      globalThis.clearTimeout(copyToastTimerRef.current);
    }
    copyToastTimerRef.current = globalThis.setTimeout(() => {
      copyToastTimerRef.current = null;
      setCopyToast(null);
    }, 1600);
  }, []);

  const handleTogglePinSession = useCallback(
    (session: SessionSummary) => {
      void updateSessionMetadata(session.id, { pinned: !session.pinned });
    },
    [updateSessionMetadata],
  );

  const handleTogglePinProject = useCallback(
    (project: Project) => {
      void updateProject(project.id, { pinned: !project.pinned });
    },
    [updateProject],
  );

  const handleToggleReadSession = useCallback(
    (session: SessionSummary, currentlyUnread: boolean) => {
      if (currentlyUnread) {
        void markSessionRead(session.id, true);
      } else {
        void updateSessionMetadata(session.id, { markedUnread: true });
      }
    },
    [markSessionRead, updateSessionMetadata],
  );

  const handleMarkProjectRead = useCallback(
    (project: Project) => {
      void markProjectRead(project.id);
    },
    [markProjectRead],
  );

  const handleForkSession = useCallback(
    (session: SessionSummary) => {
      void forkSessionLatest(session.id);
    },
    [forkSessionLatest],
  );

  const handleToggleSplitSession = useCallback(
    (session: SessionSummary, currentlySplit: boolean) => {
      void setSplitSessionId(currentlySplit ? null : session.id);
    },
    [setSplitSessionId],
  );

  const handleToggleArchiveSession = useCallback(
    (session: SessionSummary) => {
      void updateSessionMetadata(session.id, { archived: !session.archived });
    },
    [updateSessionMetadata],
  );

  const handleToggleArchiveProject = useCallback(
    (project: Project) => {
      void updateProject(project.id, { archived: !project.archived });
    },
    [updateProject],
  );

  const handleRequestDeleteSession = useCallback((session: SessionSummary, isWorking: boolean) => {
    setPendingDelete({ session, isWorking });
  }, []);

  const generalProject = useMemo(
    () => projects.find((project) => project.id === GENERAL_PROJECT_ID) ?? null,
    [projects],
  );

  const handleConfirmDeleteSession = useCallback(async () => {
    if (!pendingDelete) {
      return;
    }
    try {
      await deleteSession(pendingDelete.session.id);
    } finally {
      setPendingDelete(null);
    }
  }, [deleteSession, pendingDelete]);

  const activeProjectIdRef = useRef(activeProjectId);
  activeProjectIdRef.current = activeProjectId;
  const collapsedProjectsRef = useRef(collapsedProjects);
  collapsedProjectsRef.current = collapsedProjects;

  const handleChangePrefs = useCallback(
    (next: SidebarPreferences) => {
      setPrefs((prev) => {
        if (prev.archivedOnly !== next.archivedOnly) {
          void setIncludeArchived(next.archivedOnly);
        }
        return next;
      });
      saveSidebarPreferences(next);
    },
    [setIncludeArchived],
  );

  const handleResetSidebarView = useCallback(() => {
    const resetPrefs: SidebarPreferences = {
      ...DEFAULT_SIDEBAR_PREFERENCES,
      filters: { ...DEFAULT_SIDEBAR_FILTERS },
    };
    handleChangePrefs(resetPrefs);
  }, [handleChangePrefs]);

  const handleMarkAllRead = useCallback(() => {
    void markAllSessionsRead();
  }, [markAllSessionsRead]);

  const workspaceProjects = useMemo(
    () =>
      projects.filter(
        (project) =>
          project.kind === "workspace" && (prefs.archivedOnly ? true : !project.archived),
      ),
    [projects, prefs.archivedOnly],
  );

  const handleExpandAllProjects = useCallback(() => {
    setCollapsedProjects({});
  }, []);

  const handleCollapseAllProjects = useCallback(() => {
    const next: Record<string, boolean> = {};
    for (const p of workspaceProjects) {
      next[p.id] = true;
    }
    setCollapsedProjects(next);
  }, [workspaceProjects]);

  const activeFilterCount = countActiveFilters(prefs.filters);
  const hasCustomIndicator =
    prefs.archivedOnly ||
    activeFilterCount > 0 ||
    prefs.groupBy !== "project" ||
    prefs.sortBy !== "updated";

  const handleProjectHeaderClick = useCallback(
    (projectId: string) => {
      const isCollapsed = Boolean(collapsedProjectsRef.current[projectId]);
      if (projectId !== activeProjectIdRef.current) {
        if (isCollapsed) {
          setCollapsedProjects((prev) => ({ ...prev, [projectId]: false }));
        }
        void selectProject(projectId);
        return;
      }
      setCollapsedProjects((prev) => ({
        ...prev,
        [projectId]: !prev[projectId],
      }));
    },
    [selectProject],
  );

  const handleProjectNewChat = useCallback(
    (projectId: string) => {
      setCollapsedProjects((prev) => (prev[projectId] ? { ...prev, [projectId]: false } : prev));
      void startNewConversation(projectId);
    },
    [startNewConversation],
  );

  return (
    <aside
      aria-label={sidebarOpen ? "Workspace sidebar" : "Workspace icon rail"}
      data-testid={sidebarOpen ? "workspace-sidebar" : "sidebar-icon-rail"}
      data-state={sidebarOpen ? "open" : "collapsed"}
      className={`relative flex h-full shrink-0 flex-col overflow-hidden bg-[var(--ds-bg-surface)] transition-[width] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
        sidebarOpen
          ? "w-[248px] max-md:fixed max-md:inset-y-0 max-md:left-0 max-md:z-40 max-md:w-[272px] max-md:shadow-2xl"
          : "w-[50px] max-md:pointer-events-none max-md:w-0"
      }`}
    >
      {!sidebarOpen ? (
        <SidebarIconRail
          workspaceProjects={workspaceProjects}
          activeProjectId={activeProjectId}
          activeMainView={activeMainView}
          connectorAttentionCount={connectorAttentionCount}
          pendingReviewCount={pendingReviewCount}
          resolvedTheme={resolvedTheme}
          onToggleTheme={toggleTheme}
        />
      ) : (
        <div className="flex h-full w-[248px] flex-col px-2 pt-2 pb-2">
          {/* Primary actions */}
          <div className="flex flex-col gap-0.5">
            <div ref={newConvMenuRef} className="relative mb-1.5 flex items-stretch gap-1">
              <button
                type="button"
                data-testid="new-session-btn"
                onClick={() => void startNewConversation()}
                className="ds-focus-ring group flex h-8 min-w-0 flex-1 items-center justify-between rounded-[7px] bg-[var(--ds-bg-recessed)] px-2.5 text-[12.5px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
              >
                <span className="flex items-center gap-2 truncate">
                  <Plus
                    className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)] group-hover:text-[var(--ds-text-primary)]"
                    strokeWidth={1.75}
                  />
                  <span className="truncate">New Conversation</span>
                </span>
                <span className="shrink-0 rounded-[4px] bg-[var(--ds-bg-canvas)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-muted)]">
                  Ctrl+N
                </span>
              </button>
              <button
                type="button"
                data-testid="new-conversation-menu-btn"
                aria-label="New agent session or tree blueprint"
                aria-haspopup="menu"
                aria-expanded={newConvMenuOpen}
                title="New Agent Session or Tree Blueprint"
                onClick={() => setNewConvMenuOpen((prev) => !prev)}
                className={`ds-focus-ring inline-flex h-8 w-7 shrink-0 items-center justify-center rounded-[7px] transition-colors ${
                  newConvMenuOpen
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <ChevronDown
                  className={`h-3.5 w-3.5 transition-transform duration-150 ${
                    newConvMenuOpen ? "rotate-180" : ""
                  }`}
                  strokeWidth={1.75}
                />
              </button>

              {newConvMenuOpen && (
                <div
                  role="menu"
                  data-testid="new-conversation-menu"
                  className="ds-menu ds-animate-popover absolute top-full right-0 left-0 z-40 mt-1 rounded-[10px] bg-[var(--ds-bg-elevated)] p-1.5"
                >
                  <button
                    type="button"
                    role="menuitem"
                    data-testid="new-agent-session-menu-btn"
                    onClick={() => {
                      setNewConvMenuOpen(false);
                      setNewAgentModalOpen(true);
                    }}
                    className="ds-focus-ring flex w-full items-start gap-2 rounded-[7px] px-2 py-1.5 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
                  >
                    <AtSign
                      className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]"
                      strokeWidth={1.75}
                    />
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
                        New Agent Session
                      </span>
                      <span className="block truncate text-[10.5px] text-[var(--ds-text-muted)]">
                        @handle, role prompt &amp; worktree
                      </span>
                    </span>
                  </button>

                  <div className="my-1.5 h-px bg-[var(--ds-bg-hover)]" aria-hidden="true" />

                  <div className="mb-1 flex items-center justify-between px-2">
                    <span className="inline-flex items-center gap-1 text-[10.5px] font-medium text-[var(--ds-text-muted)]">
                      <Layers className="h-3 w-3" strokeWidth={1.6} />
                      <span>Tree Blueprints</span>
                    </span>
                    {treeBlueprints.length > 0 && (
                      <span className="font-mono text-[10px] text-[var(--ds-text-muted)]">
                        {treeBlueprints.length}
                      </span>
                    )}
                  </div>

                  {treeBlueprints.length === 0 ? (
                    <p
                      data-testid="blueprints-empty-hint"
                      className="px-2 py-1.5 text-[11px] leading-snug text-[var(--ds-text-muted)]"
                    >
                      Save any parent + integration tree from the header menu to launch it here in 1
                      click.
                    </p>
                  ) : (
                    <div className="flex max-h-[220px] flex-col gap-0.5 overflow-y-auto">
                      {treeBlueprints.map((bp) => {
                        const isBusy = instantiatingBlueprintId === bp.id;
                        return (
                          <div
                            key={bp.id}
                            className="group/bp flex items-center gap-1 rounded-[7px] transition-colors hover:bg-[var(--ds-bg-hover)]"
                          >
                            <button
                              type="button"
                              role="menuitem"
                              data-testid={`blueprint-instantiate-btn-${bp.id}`}
                              disabled={isBusy}
                              onClick={() => {
                                setInstantiatingBlueprintId(bp.id);
                                void instantiateTreeBlueprint({
                                  blueprintId: bp.id,
                                  projectId: activeProjectId,
                                }).finally(() => {
                                  setInstantiatingBlueprintId(null);
                                  setNewConvMenuOpen(false);
                                });
                              }}
                              className="ds-focus-ring flex min-w-0 flex-1 flex-col gap-0.5 px-2 py-1.5 text-left disabled:opacity-50"
                            >
                              <span className="flex min-w-0 items-center gap-1.5">
                                {bp.agentName && (
                                  <span className="shrink-0 font-mono text-[10px] text-[var(--ds-accent)]">
                                    @{bp.agentName}
                                  </span>
                                )}
                                <span className="truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
                                  {bp.name}
                                </span>
                              </span>
                              <span className="flex items-center gap-1.5 text-[10px] text-[var(--ds-text-muted)]">
                                {bp.children.length > 0 ? (
                                  <>
                                    <span className="inline-flex items-center gap-1">
                                      {bp.children.slice(0, 4).map((ch) => (
                                        <ConnectorIcon
                                          key={`${bp.id}-${ch.connectorId}-${ch.scopeLabel}-${ch.accountId ?? "none"}`}
                                          iconKey={ch.connectorId}
                                          variant="brand"
                                          className="h-3 w-3 shrink-0"
                                        />
                                      ))}
                                    </span>
                                    <span className="truncate">
                                      {bp.children.length}{" "}
                                      {bp.children.length === 1 ? "sub-chat" : "sub-chats"}
                                    </span>
                                  </>
                                ) : (
                                  <span>Parent template</span>
                                )}
                              </span>
                            </button>
                            <button
                              type="button"
                              data-testid={`blueprint-delete-btn-${bp.id}`}
                              aria-label={`Delete blueprint ${bp.name}`}
                              title="Delete blueprint"
                              onClick={(e) => {
                                e.stopPropagation();
                                void deleteTreeBlueprint(bp.id);
                              }}
                              className="mr-1 inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] opacity-0 transition-opacity hover:bg-[var(--ds-bg-recessed)] hover:text-[var(--ds-danger-text)] group-hover/bp:opacity-100 focus:opacity-100"
                            >
                              <Trash2 className="h-3 w-3" strokeWidth={1.6} />
                            </button>
                          </div>
                        );
                      })}
                    </div>
                  )}
                </div>
              )}
            </div>

            <button
              type="button"
              data-testid="sidebar-arena-btn"
              onClick={() => openArena()}
              className="ds-focus-ring flex h-7 w-full items-center gap-2 rounded-[6px] px-2.5 text-[12.5px] font-normal text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Swords className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <span>Arena</span>
            </button>

            <button
              type="button"
              data-testid="sidebar-automations-btn"
              aria-current={activeMainView === "automations" ? "page" : undefined}
              onClick={() => openAutomationsHub()}
              className={`ds-focus-ring flex h-7 w-full items-center justify-between gap-2 rounded-[6px] px-2.5 text-[12.5px] transition-colors ${
                activeMainView === "automations"
                  ? "bg-[var(--ds-bg-hover)] font-medium text-[var(--ds-text-primary)]"
                  : "font-normal text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <span className="flex items-center gap-2 truncate">
                <Clock
                  className={`h-3.5 w-3.5 shrink-0 ${
                    activeMainView === "automations"
                      ? "text-[var(--ds-text-primary)]"
                      : "text-[var(--ds-text-muted)]"
                  }`}
                  strokeWidth={1.5}
                />
                <span className="truncate">Automations</span>
              </span>
              {automationRunningCount > 0 ? (
                <span
                  data-testid="sidebar-automations-badge"
                  className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-accent-soft)] px-1.5 py-0.5 font-mono text-[9.5px] font-medium text-[var(--ds-accent)]"
                >
                  <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[var(--ds-status-blue)]" />
                  {automationRunningCount}
                </span>
              ) : automationAttentionCount > 0 ? (
                <span
                  data-testid="sidebar-automations-badge"
                  title={`${automationAttentionCount} automation(s) need attention`}
                  className="inline-flex min-w-[16px] items-center justify-center rounded-full bg-[var(--ds-warning-bg)] px-1.5 font-mono text-[9.5px] font-semibold text-[var(--ds-warning-text)]"
                >
                  {automationAttentionCount}
                </span>
              ) : automationUnreadCount > 0 ? (
                <span
                  data-testid="sidebar-automations-badge"
                  className="inline-flex min-w-[16px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1.5 font-mono text-[9.5px] font-semibold text-[var(--ds-accent)]"
                >
                  {automationUnreadCount}
                </span>
              ) : null}
            </button>

            <button
              type="button"
              data-testid="sidebar-integrations-btn"
              aria-current={activeMainView === "integrations" ? "page" : undefined}
              onClick={() => openIntegrations({ tab: "catalog" })}
              className={`ds-focus-ring flex h-7 w-full items-center justify-between gap-2 rounded-[6px] px-2.5 text-[12.5px] transition-colors ${
                activeMainView === "integrations"
                  ? "bg-[var(--ds-bg-hover)] font-medium text-[var(--ds-text-primary)]"
                  : "font-normal text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <span className="flex items-center gap-2 truncate">
                <LayoutGrid
                  className={`h-3.5 w-3.5 shrink-0 ${
                    activeMainView === "integrations"
                      ? "text-[var(--ds-text-primary)]"
                      : "text-[var(--ds-text-muted)]"
                  }`}
                  strokeWidth={1.5}
                />
                <span className="truncate">Integrations</span>
              </span>
              {connectorAttentionCount > 0 && (
                <span
                  data-testid="sidebar-integrations-attention"
                  className="h-2 w-2 shrink-0 rounded-full bg-[var(--ds-status-orange)]"
                />
              )}
            </button>
          </div>

          {/* Scrollable Projects & Conversations tree */}
          <div
            onScroll={clearHoverCard}
            className="mt-4 flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto pr-0.5"
          >
            {/* Header strip with Customize Sidebar & New Project */}
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between px-2 py-0.5">
                {prefs.groupBy === "project" ? (
                  <button
                    type="button"
                    data-testid="sidebar-projects-toggle"
                    aria-expanded={projectsSectionOpen}
                    onClick={() => setProjectsSectionOpen((prev) => !prev)}
                    className="flex items-center gap-1 text-[11px] font-medium text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                  >
                    <span>Projects</span>
                    {projectsSectionOpen ? (
                      <ChevronDown className="h-3 w-3 opacity-60" strokeWidth={1.75} />
                    ) : (
                      <ChevronRight className="h-3 w-3 opacity-80" strokeWidth={1.75} />
                    )}
                  </button>
                ) : (
                  <span className="text-[11px] font-medium text-[var(--ds-text-muted)]">
                    {prefs.groupBy === "none" ? "All Conversations" : "By Status"}
                  </span>
                )}
                <div className="flex items-center gap-0.5">
                  <button
                    type="button"
                    data-testid="new-project-btn"
                    aria-label="New project"
                    title="New Project"
                    onClick={() => setNewProjectModalOpen(true)}
                    className="ds-focus-ring inline-flex h-5 w-5 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  >
                    <Plus className="h-3 w-3" strokeWidth={1.75} />
                  </button>
                  <button
                    type="button"
                    data-testid="customize-sidebar-btn"
                    aria-label="Customize sidebar"
                    aria-haspopup="menu"
                    aria-expanded={customizeAnchor !== null}
                    title="Customize sidebar"
                    onClick={(event) => {
                      event.stopPropagation();
                      clearHoverCard();
                      if (customizeAnchor !== null) {
                        setCustomizeAnchor(null);
                        return;
                      }
                      const rect = event.currentTarget.getBoundingClientRect();
                      setCustomizeAnchor({
                        top: rect.top,
                        bottom: rect.bottom,
                        left: rect.left,
                        right: rect.right,
                      });
                    }}
                    className={`ds-focus-ring relative inline-flex h-5 w-5 items-center justify-center rounded-[4px] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] ${
                      customizeAnchor !== null || hasCustomIndicator
                        ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-muted)]"
                    }`}
                  >
                    <SlidersHorizontal className="h-3 w-3" strokeWidth={1.75} />
                    {hasCustomIndicator && (
                      <span
                        aria-hidden="true"
                        className="absolute top-0.5 right-0.5 h-1.5 w-1.5 rounded-full bg-[var(--ds-accent)]"
                      />
                    )}
                  </button>
                </div>
              </div>

              {(prefs.archivedOnly || activeFilterCount > 0) && (
                <div className="flex flex-wrap items-center gap-1 px-1.5">
                  {prefs.archivedOnly && (
                    <span
                      data-testid="sidebar-archived-banner"
                      className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)]"
                    >
                      <span>Archived only</span>
                      <button
                        type="button"
                        data-testid="sidebar-exit-archived-btn"
                        onClick={() => handleChangePrefs({ ...prefs, archivedOnly: false })}
                        className="text-[var(--ds-accent)] hover:underline"
                      >
                        Exit
                      </button>
                    </span>
                  )}
                  {activeFilterCount > 0 && (
                    <span
                      data-testid="sidebar-filters-banner"
                      className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-accent-soft)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-accent)]"
                    >
                      <span>
                        {activeFilterCount} filter{activeFilterCount === 1 ? "" : "s"}
                      </span>
                      <button
                        type="button"
                        data-testid="sidebar-clear-filters-btn"
                        onClick={() =>
                          handleChangePrefs({
                            ...prefs,
                            filters: { ...DEFAULT_SIDEBAR_FILTERS },
                          })
                        }
                        className="opacity-80 hover:opacity-100"
                      >
                        ×
                      </button>
                    </span>
                  )}
                </div>
              )}

              {prefs.groupBy === "project" && projectsSectionOpen && (
                <div data-testid="sidebar-projects-list" className="flex flex-col gap-1">
                  {workspaceProjects.length === 0 ? (
                    <button
                      type="button"
                      onClick={() => setNewProjectModalOpen(true)}
                      className="px-2.5 py-1.5 text-left text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                    >
                      Add a project folder…
                    </button>
                  ) : (
                    workspaceProjects.map((project) => (
                      <SidebarProjectSection
                        key={project.id}
                        project={project}
                        prefs={prefs}
                        isActiveProject={project.id === activeProjectId}
                        expanded={!collapsedProjects[project.id]}
                        renamingSessionId={renamingSessionId}
                        openMenuSessionId={
                          activeMenu?.kind === "session" ? activeMenu.session.id : null
                        }
                        isProjectMenuOpen={
                          activeMenu?.kind === "project" && activeMenu.project.id === project.id
                        }
                        onHeaderClick={handleProjectHeaderClick}
                        onNewChat={handleProjectNewChat}
                        onSelectSession={selectSession}
                        onOpenProjectMenu={handleOpenProjectMenu}
                        onOpenSessionMenu={handleOpenSessionMenu}
                        onCommitRename={handleCommitRename}
                        onCancelRename={handleCancelRename}
                        onHoverStart={scheduleHoverCard}
                        onHoverEnd={clearHoverCard}
                        onReorderSessions={reorderSessions}
                      />
                    ))
                  )}
                </div>
              )}
            </div>

            {prefs.groupBy === "project" ? (
              <div className="flex flex-col gap-0.5">
                <div className="flex items-center justify-between px-2 py-0.5">
                  <button
                    type="button"
                    data-testid="sidebar-conversations-toggle"
                    aria-expanded={conversationsSectionOpen}
                    onClick={() => {
                      if (activeProjectId !== GENERAL_PROJECT_ID && conversationsSectionOpen) {
                        void selectProject(GENERAL_PROJECT_ID);
                        return;
                      }
                      setConversationsSectionOpen((prev) => !prev);
                    }}
                    className={`flex items-center gap-1 text-[11px] font-medium transition-colors ${
                      activeProjectId === GENERAL_PROJECT_ID
                        ? "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                        : "text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    <span>Conversations</span>
                    {conversationsSectionOpen ? (
                      <ChevronDown className="h-3 w-3 opacity-60" strokeWidth={1.75} />
                    ) : (
                      <ChevronRight className="h-3 w-3 opacity-80" strokeWidth={1.75} />
                    )}
                  </button>
                  <button
                    type="button"
                    data-testid="new-general-session-btn"
                    aria-label="New general conversation"
                    title="New general conversation"
                    onClick={() => {
                      setConversationsSectionOpen(true);
                      void startNewConversation(GENERAL_PROJECT_ID);
                    }}
                    className="ds-focus-ring inline-flex h-5 w-5 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  >
                    <Plus className="h-3 w-3" strokeWidth={1.75} />
                  </button>
                </div>

                {conversationsSectionOpen && (
                  <div data-testid="session-list">
                    <SidebarSessionTree
                      projectId={GENERAL_PROJECT_ID}
                      project={generalProject}
                      prefs={prefs}
                      indented={false}
                      emptyFallback
                      renamingSessionId={renamingSessionId}
                      openMenuSessionId={
                        activeMenu?.kind === "session" ? activeMenu.session.id : null
                      }
                      onSelect={selectSession}
                      onOpenSessionMenu={handleOpenSessionMenu}
                      onCommitRename={handleCommitRename}
                      onCancelRename={handleCancelRename}
                      onHoverStart={scheduleHoverCard}
                      onHoverEnd={clearHoverCard}
                      onReorderSessions={reorderSessions}
                    />
                  </div>
                )}
              </div>
            ) : (
              <SidebarGroupedSessionList
                projects={projects}
                prefs={prefs}
                renamingSessionId={renamingSessionId}
                openMenuSessionId={activeMenu?.kind === "session" ? activeMenu.session.id : null}
                onSelect={selectSession}
                onOpenSessionMenu={handleOpenSessionMenu}
                onCommitRename={handleCommitRename}
                onCancelRename={handleCancelRename}
                onHoverStart={scheduleHoverCard}
                onHoverEnd={clearHoverCard}
              />
            )}
          </div>

          {copyToast && (
            <div
              role="status"
              data-testid="sidebar-copy-toast"
              className="mt-1.5 rounded-[7px] bg-[var(--ds-bg-elevated)] px-2.5 py-1 text-center text-[11px] font-medium text-[var(--ds-text-secondary)]"
            >
              {copyToast}
            </div>
          )}

          <SidebarUpdatePill />

          {/* Bottom Settings, Review Pill & Theme controls */}
          <div className="mt-2 flex flex-col gap-1 pt-1">
            {pendingReviewCount > 0 && (
              <button
                type="button"
                data-testid="sidebar-review-pill-btn"
                title={`${pendingReviewCount} pending review proposals`}
                onClick={() => openSettings("review")}
                className="ds-focus-ring flex h-7 w-full items-center justify-between rounded-[6px] bg-[var(--ds-accent-soft)] px-2.5 text-[11.5px] font-medium text-[var(--ds-accent)] transition-colors hover:bg-[var(--ds-bg-hover)]"
              >
                <span className="flex items-center gap-1.5 truncate">
                  <GitPullRequest className="h-3 w-3 shrink-0" strokeWidth={1.6} />
                  <span className="truncate">Review ({pendingReviewCount})</span>
                </span>
                <span data-testid="settings-pending-badge" className="font-mono text-[10px]">
                  {pendingReviewCount}
                </span>
              </button>
            )}

            <div className="flex items-center gap-1">
              <button
                type="button"
                data-testid="settings-btn"
                title="Settings (Ctrl+,)"
                onClick={() => openSettings("general")}
                className="ds-focus-ring flex h-8 min-w-0 flex-1 items-center gap-2 rounded-[6px] px-2.5 text-[12.5px] font-normal text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <Settings className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                <span>Settings</span>
              </button>

              <button
                type="button"
                data-testid="theme-toggle-btn"
                aria-label={
                  resolvedTheme === "light" ? "Switch to dark theme" : "Switch to light theme"
                }
                title={resolvedTheme === "light" ? "Switch to Dark theme" : "Switch to Light theme"}
                onClick={toggleTheme}
                className="ds-focus-ring inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                {resolvedTheme === "light" ? (
                  <Moon className="h-3.5 w-3.5" strokeWidth={1.5} />
                ) : (
                  <Sun className="h-3.5 w-3.5" strokeWidth={1.5} />
                )}
              </button>
            </div>
          </div>
        </div>
      )}

      <CustomizeSidebarMenu
        open={customizeAnchor !== null}
        anchorRect={customizeAnchor}
        prefs={prefs}
        onClose={() => setCustomizeAnchor(null)}
        onChangePrefs={handleChangePrefs}
        onMarkAllRead={handleMarkAllRead}
        onExpandAllProjects={handleExpandAllProjects}
        onCollapseAllProjects={handleCollapseAllProjects}
        onResetView={handleResetSidebarView}
      />

      <SidebarContextMenu
        menu={activeMenu}
        onClose={handleCloseMenu}
        onStartRename={handleStartRename}
        onTogglePinSession={handleTogglePinSession}
        onTogglePinProject={handleTogglePinProject}
        onToggleReadSession={handleToggleReadSession}
        onMarkProjectRead={handleMarkProjectRead}
        onCopyText={handleCopyText}
        onForkSession={handleForkSession}
        onToggleSplitSession={handleToggleSplitSession}
        onToggleArchiveSession={handleToggleArchiveSession}
        onToggleArchiveProject={handleToggleArchiveProject}
        onRequestDeleteSession={handleRequestDeleteSession}
        onNewProjectChat={(project) => handleProjectNewChat(project.id)}
      />

      <SidebarHoverCard target={activeMenu || customizeAnchor ? null : hoverTarget} />

      <ConfirmDialog
        open={pendingDelete !== null}
        testId="delete-conversation-dialog"
        title="Delete Conversation"
        description={pendingDelete ? buildDeleteSessionWarning(pendingDelete) : ""}
        confirmLabel="Delete"
        confirmAriaLabel={
          pendingDelete
            ? `Confirm delete ${pendingDelete.session.title}`
            : "Confirm delete conversation"
        }
        onCancel={() => setPendingDelete(null)}
        onConfirm={handleConfirmDeleteSession}
      />
    </aside>
  );
});
