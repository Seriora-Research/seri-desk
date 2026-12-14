import {
  Blocks,
  Bot,
  ChevronDown,
  ChevronRight,
  Clock,
  Columns2,
  Folder,
  FolderOpen,
  FolderPlus,
  GitBranch,
  Globe,
  Infinity as InfinityIcon,
  Moon,
  Network,
  Plus,
  Settings,
  Sun,
  Swords,
  Terminal,
  Trash2,
  X,
  Zap,
} from "lucide-react";
import { memo, useState } from "react";
import type { SessionSummary } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { RelativeTime } from "../../lib/relativeTime";
import { useTheme } from "../../lib/theme";
import { useAppSelector } from "../../stores/appStore";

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

export const Sidebar = memo(function Sidebar() {
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const splitSessionId = useAppSelector((s) => s.splitSessionId);
  const activeStreamingSessionIds = useAppSelector((s) => s.activeStreamingSessionIds);
  const activeModeRunningIds = useAppSelector((s) => s.activeModeRunningIds);
  const activePendingInterruptSessionIds = useAppSelector(
    (s) => s.activePendingInterruptSessionIds,
  );
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);
  const updateCheckResult = useAppSelector((s) => s.updateCheckResult);
  const updateProgress = useAppSelector((s) => s.updateProgress);
  const updateInstalling = useAppSelector((s) => s.updateInstalling);
  const updateInstalledVersion = useAppSelector((s) => s.updateInstalledVersion);
  const updateDismissedVersion = useAppSelector((s) => s.updateDismissedVersion);
  const { resolved: resolvedTheme, toggle: toggleTheme } = useTheme();

  const selectProject = useAppSelector((s) => s.selectProject);
  const selectSession = useAppSelector((s) => s.selectSession);
  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);
  const startNewConversation = useAppSelector((s) => s.startNewConversation);
  const deleteSession = useAppSelector((s) => s.deleteSession);
  const openSettings = useAppSelector((s) => s.openSettings);
  const openReflexes = useAppSelector((s) => s.openReflexes);
  const openArena = useAppSelector((s) => s.openArena);
  const setNewProjectModalOpen = useAppSelector((s) => s.setNewProjectModalOpen);
  const setNewAgentModalOpen = useAppSelector((s) => s.setNewAgentModalOpen);
  const installAvailableUpdate = useAppSelector((s) => s.installAvailableUpdate);
  const relaunchApp = useAppSelector((s) => s.relaunchApp);
  const dismissUpdateBanner = useAppSelector((s) => s.dismissUpdateBanner);

  const [projectsSectionOpen, setProjectsSectionOpen] = useState(true);
  const [conversationsSectionOpen, setConversationsSectionOpen] = useState(true);
  const [collapsedProjects, setCollapsedProjects] = useState<Record<string, boolean>>({});
  const [expandedSwarms, setExpandedSwarms] = useState<Record<string, boolean>>({});

  const workspaceProjects = projects.filter((project) => project.kind === "workspace");
  const generalSessions = sessionsByProject[GENERAL_PROJECT_ID] ?? [];

  const availableUpdateVersion =
    updateCheckResult?.status === "available" ? updateCheckResult.latestVersion : null;
  const isUpdateUpdating =
    updateInstalling ||
    updateProgress?.stage === "downloading" ||
    updateProgress?.stage === "installing";
  const showUpdatePill =
    sidebarOpen &&
    (updateInstalledVersion != null ||
      isUpdateUpdating ||
      (availableUpdateVersion != null && availableUpdateVersion !== updateDismissedVersion));
  const updateProgressPercent =
    updateProgress?.stage === "downloading" ? (updateProgress.percent ?? null) : null;
  const isInstallingStage = updateProgress?.stage === "installing";

  const toggleProjectExpanded = (projectId: string) => {
    setCollapsedProjects((prev) => ({
      ...prev,
      [projectId]: !prev[projectId],
    }));
  };

  const handleProjectHeaderClick = (projectId: string) => {
    const isCollapsed = Boolean(collapsedProjects[projectId]);
    if (projectId !== activeProjectId) {
      if (isCollapsed) {
        setCollapsedProjects((prev) => ({ ...prev, [projectId]: false }));
      }
      void selectProject(projectId);
      return;
    }
    toggleProjectExpanded(projectId);
  };

  const iconRail = (
    <div className="flex h-full w-[50px] flex-col items-center justify-between py-2">
      <div className="flex w-full flex-col items-center gap-1">
        <button
          type="button"
          data-testid={!sidebarOpen ? "new-session-btn" : undefined}
          aria-label="New conversation"
          title="New Conversation (Ctrl+N)"
          onClick={() => void startNewConversation()}
          className="ds-focus-ring ds-border inline-flex h-8 w-8 items-center justify-center rounded-[6px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
        >
          <Plus className="h-4 w-4" strokeWidth={1.75} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "new-agent-session-btn" : undefined}
          aria-label="New agent session"
          title="New Agent Session"
          onClick={() => setNewAgentModalOpen(true)}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Bot className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-reflexes-btn" : undefined}
          aria-label="Reflexes"
          title="Reflexes (0-token procedures)"
          onClick={openReflexes}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Zap className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-arena-btn" : undefined}
          aria-label="Arena"
          title="Multi-Model Arena (/arena)"
          onClick={() => openArena()}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Swords className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-automations-btn" : undefined}
          aria-label="Automations"
          title="Automations"
          onClick={() => openSettings("automations")}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Clock className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-plugins-btn" : undefined}
          aria-label="Plugins"
          title="Plugins"
          onClick={() => openSettings("plugins")}
          className="ds-focus-ring inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Blocks className="h-4 w-4" strokeWidth={1.5} />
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
            data-testid={!sidebarOpen ? "new-project-btn" : undefined}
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
        <button
          type="button"
          data-testid={!sidebarOpen ? "theme-toggle-btn" : undefined}
          aria-label={resolvedTheme === "light" ? "Switch to dark theme" : "Switch to light theme"}
          title={resolvedTheme === "light" ? "Switch to Dark theme" : "Switch to Light theme"}
          onClick={toggleTheme}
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
          data-testid={!sidebarOpen ? "settings-btn" : undefined}
          aria-label="Settings"
          title="Settings (Ctrl+,)"
          onClick={() => openSettings(pendingReviewCount > 0 ? "review" : "projects")}
          className="ds-focus-ring relative inline-flex h-8 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Settings className="h-4 w-4" strokeWidth={1.5} />
          {pendingReviewCount > 0 && (
            <span
              data-testid={!sidebarOpen ? "settings-pending-badge" : undefined}
              className="absolute top-1.5 right-1.5 h-2 w-2 rounded-full bg-[var(--ds-accent)]"
            />
          )}
        </button>
      </div>
    </div>
  );

  const renderSessionRow = (session: SessionSummary, indented: boolean) => {
    const selected = session.id === activeSessionId;
    const isPinnedSplit = session.id === splitSessionId;
    const isWorking =
      Boolean(activeStreamingSessionIds[session.id]) ||
      session.agentState === "working" ||
      Boolean(activeModeRunningIds.arena[session.id]) ||
      Boolean(activeModeRunningIds.persistent[session.id]) ||
      Boolean(activeModeRunningIds.swarm[session.id]);
    const isArenaSession = session.title.startsWith("Arena · ");
    const isPersistentSession = session.title.startsWith("Persistent · ");
    const isSwarmSession = session.title.startsWith("Swarm · ");
    const isWaitingApproval =
      Boolean(activePendingInterruptSessionIds[session.id]) ||
      session.agentState === "waiting-human";
    const isError = session.agentState === "error";
    const unreadMail = session.unreadMailCount ?? 0;

    return (
      <li key={session.id} className="group relative flex items-center">
        <button
          type="button"
          aria-label={session.title}
          data-testid={`session-item-${session.id}`}
          onClick={() => void selectSession(session.id, session.projectId)}
          className={`ds-focus-ring flex w-full min-w-0 items-center justify-between gap-2 rounded-[6px] py-1.5 pr-2.5 text-left text-[12.5px] transition-colors duration-150 ${
            indented ? "pl-6" : "pl-2.5"
          } ${
            selected
              ? "bg-[var(--ds-bg-hover)] font-medium text-[var(--ds-text-primary)]"
              : isPinnedSplit
                ? "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          }`}
        >
          <span className="flex min-w-0 items-center gap-1.5 truncate">
            {isArenaSession && (
              <Swords
                aria-label="Arena session"
                className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.65}
              />
            )}
            {isPersistentSession && (
              <InfinityIcon
                aria-label="Persistent session"
                className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.65}
              />
            )}
            {isSwarmSession && (
              <Network
                aria-label="Swarm session"
                className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.65}
              />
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
              {session.agentName && session.title === `@${session.agentName}` ? "" : session.title}
            </span>
          </span>
          <span className="flex shrink-0 items-center gap-1.5 transition-opacity duration-150 group-focus-within:opacity-0 group-hover:opacity-0">
            {session.runtimeKind === "acp" && (
              <span
                data-testid={`session-acp-${session.id}`}
                title="Google Antigravity (ACP) session"
                className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[9px] font-medium text-[var(--ds-text-secondary)]"
              >
                <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-blue)]" />
                ACP
              </span>
            )}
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
            {isWaitingApproval ? (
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
          className={`pointer-events-none absolute top-0.5 right-1 bottom-0.5 flex items-center gap-0.5 rounded-r-[6px] pl-2 opacity-0 transition-opacity duration-150 focus-within:pointer-events-auto focus-within:opacity-100 group-hover:pointer-events-auto group-hover:opacity-100 ${
            selected ? "bg-[var(--ds-bg-hover)]" : "bg-[var(--ds-bg-hover)]"
          }`}
        >
          {!selected && (
            <button
              type="button"
              data-testid={`session-split-${session.id}`}
              aria-label={`Open ${session.title} in split view`}
              title={isPinnedSplit ? "Close split view" : "Open in split view"}
              onClick={(event) => {
                event.stopPropagation();
                void setSplitSessionId(isPinnedSplit ? null : session.id);
              }}
              className={`ds-focus-ring rounded-[4px] p-1 transition-colors hover:bg-[var(--ds-bg-active)] ${
                isPinnedSplit
                  ? "text-[var(--ds-accent)]"
                  : "text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <Columns2 className="h-3 w-3" strokeWidth={1.6} />
            </button>
          )}
          <button
            type="button"
            aria-label={`Delete ${session.title}`}
            onClick={(event) => {
              event.stopPropagation();
              void deleteSession(session.id);
            }}
            className="ds-focus-ring rounded-[4px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
          >
            <Trash2 className="h-3 w-3" strokeWidth={1.5} />
          </button>
        </div>
      </li>
    );
  };

  const renderSessionTree = (sessions: SessionSummary[], indented: boolean) => {
    const swarmParentIds = new Set(
      sessions.filter((s) => s.title.startsWith("Swarm · ")).map((s) => s.id),
    );
    const childrenBySwarm = new Map<string, SessionSummary[]>();
    const topLevel: SessionSummary[] = [];
    for (const session of sessions) {
      if (session.parentSessionId && swarmParentIds.has(session.parentSessionId)) {
        const list = childrenBySwarm.get(session.parentSessionId) ?? [];
        list.push(session);
        childrenBySwarm.set(session.parentSessionId, list);
      } else {
        topLevel.push(session);
      }
    }

    return topLevel.map((session) => {
      const children = childrenBySwarm.get(session.id) ?? [];
      if (children.length === 0) {
        return renderSessionRow(session, indented);
      }
      const isExpanded = Boolean(expandedSwarms[session.id]);
      return (
        <div key={session.id} className="flex flex-col">
          {renderSessionRow(session, indented)}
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
                {children.length} worker{children.length === 1 ? "" : "s"}
              </span>
            </button>
            {isExpanded && (
              <ul
                data-testid={`swarm-workers-list-${session.id}`}
                className="mt-0.5 ml-1.5 flex flex-col gap-0.5 border-l border-[var(--ds-border-color)] pl-2"
              >
                {children.map((child) => renderSessionRow(child, false))}
              </ul>
            )}
          </div>
        </div>
      );
    });
  };

  return (
    <aside
      aria-label={sidebarOpen ? "Workspace sidebar" : "Workspace icon rail"}
      data-testid={sidebarOpen ? "workspace-sidebar" : "sidebar-icon-rail"}
      data-state={sidebarOpen ? "open" : "collapsed"}
      className={`relative flex h-full shrink-0 flex-col overflow-hidden bg-[var(--ds-bg-canvas)] transition-[width] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
        sidebarOpen ? "w-[248px]" : "w-[50px]"
      }`}
      style={{ boxShadow: "inset -1px 0 0 0 var(--ds-border-color)" }}
    >
      {!sidebarOpen ? (
        iconRail
      ) : (
        <div className="flex h-full w-[248px] flex-col px-2 pt-2 pb-2">
          {/* Primary actions */}
          <div className="flex flex-col gap-0.5">
            <div className="mb-1.5 flex items-center gap-1">
              <button
                type="button"
                data-testid={sidebarOpen ? "new-session-btn" : undefined}
                onClick={() => void startNewConversation()}
                className="ds-focus-ring ds-border group flex h-8 min-w-0 flex-1 items-center justify-between rounded-[6px] bg-[var(--ds-bg-elevated)] px-2.5 text-[12.5px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
              >
                <span className="flex items-center gap-2 truncate">
                  <Plus
                    className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)] group-hover:text-[var(--ds-text-primary)]"
                    strokeWidth={1.75}
                  />
                  <span className="truncate">New Conversation</span>
                </span>
                <span className="shrink-0 rounded-[4px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-muted)]">
                  Ctrl+N
                </span>
              </button>
              <button
                type="button"
                data-testid={sidebarOpen ? "new-agent-session-btn" : undefined}
                aria-label="New agent session"
                title="New Agent Session (role, model & worktree)"
                onClick={() => setNewAgentModalOpen(true)}
                className="ds-focus-ring ds-border inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-[6px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <Bot className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>
            </div>

            <button
              type="button"
              data-testid={sidebarOpen ? "sidebar-reflexes-btn" : undefined}
              onClick={openReflexes}
              className="ds-focus-ring flex h-7 w-full items-center gap-2 rounded-[6px] px-2.5 text-[12.5px] font-normal text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Zap className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <span>Reflexes</span>
            </button>

            <button
              type="button"
              data-testid={sidebarOpen ? "sidebar-arena-btn" : undefined}
              onClick={() => openArena()}
              className="ds-focus-ring flex h-7 w-full items-center gap-2 rounded-[6px] px-2.5 text-[12.5px] font-normal text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Swords className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <span>Arena</span>
            </button>

            <button
              type="button"
              data-testid={sidebarOpen ? "sidebar-automations-btn" : undefined}
              onClick={() => openSettings("automations")}
              className="ds-focus-ring flex h-7 w-full items-center gap-2 rounded-[6px] px-2.5 text-[12.5px] font-normal text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Clock className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <span>Automations</span>
            </button>

            <button
              type="button"
              data-testid={sidebarOpen ? "sidebar-plugins-btn" : undefined}
              onClick={() => openSettings("plugins")}
              className="ds-focus-ring flex h-7 w-full items-center gap-2 rounded-[6px] px-2.5 text-[12.5px] font-normal text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Blocks className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <span>Plugins</span>
            </button>
          </div>

          {/* Scrollable Projects & Conversations tree */}
          <div className="mt-4 flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto pr-0.5">
            {/* Projects section */}
            <div className="flex flex-col gap-0.5">
              <div className="flex items-center justify-between px-2 py-0.5">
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
                <button
                  type="button"
                  data-testid={sidebarOpen ? "new-project-btn" : undefined}
                  aria-label="New project"
                  title="New Project"
                  onClick={() => setNewProjectModalOpen(true)}
                  className="ds-focus-ring inline-flex h-5 w-5 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <Plus className="h-3 w-3" strokeWidth={1.75} />
                </button>
              </div>

              {projectsSectionOpen && (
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
                    workspaceProjects.map((project) => {
                      const expanded = !collapsedProjects[project.id];
                      const projectSessions = sessionsByProject[project.id] ?? [];
                      const isActiveProject = project.id === activeProjectId;
                      return (
                        <div key={project.id} className="flex flex-col gap-0.5">
                          <div className="group flex items-center justify-between rounded-[6px] pr-1 hover:bg-[var(--ds-bg-hover)]">
                            <button
                              type="button"
                              data-testid={`sidebar-project-${project.id}`}
                              aria-expanded={expanded}
                              onClick={() => handleProjectHeaderClick(project.id)}
                              className={`flex min-w-0 flex-1 items-center gap-2 px-2 py-1 text-left text-[12px] transition-colors ${
                                isActiveProject
                                  ? "font-medium text-[var(--ds-text-primary)]"
                                  : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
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
                            </button>
                            <button
                              type="button"
                              data-testid={`sidebar-project-new-chat-${project.id}`}
                              aria-label={`New conversation in ${project.name}`}
                              title={`New conversation in ${project.name}`}
                              onClick={(event) => {
                                event.stopPropagation();
                                setCollapsedProjects((prev) => ({ ...prev, [project.id]: false }));
                                void startNewConversation(project.id);
                              }}
                              className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] opacity-0 transition-opacity hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)] focus:opacity-100 group-hover:opacity-100"
                            >
                              <Plus className="h-3 w-3" strokeWidth={1.75} />
                            </button>
                          </div>

                          {expanded && projectSessions.length > 0 && (
                            <ul
                              data-testid={`project-sessions-${project.id}`}
                              className="flex flex-col gap-0.5"
                            >
                              {renderSessionTree(projectSessions, true)}
                            </ul>
                          )}
                        </div>
                      );
                    })
                  )}
                </div>
              )}
            </div>

            {/* Conversations (General) section */}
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
                  {generalSessions.length === 0 ? (
                    <p className="px-2.5 py-1.5 text-[11.5px] text-[var(--ds-text-muted)]">
                      No conversations yet.
                    </p>
                  ) : (
                    <ul className="flex flex-col gap-0.5">
                      {renderSessionTree(generalSessions, false)}
                    </ul>
                  )}
                </div>
              )}
            </div>
          </div>

          {/* Minimalist Vercel Geist Update Pill */}
          {showUpdatePill && (
            <div
              data-testid="sidebar-update-pill"
              className="ds-border mt-2 flex flex-col gap-1.5 rounded-[8px] bg-[var(--ds-bg-elevated)] px-2.5 py-2"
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
                        !isInstallingStage && updateProgressPercent == null
                          ? "w-1/3 animate-pulse"
                          : ""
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
          )}

          {/* Bottom Settings & Theme controls */}
          <div className="mt-2 flex items-center gap-1 pt-1">
            <button
              type="button"
              data-testid={sidebarOpen ? "settings-btn" : undefined}
              title="Settings (Ctrl+,)"
              onClick={() => openSettings(pendingReviewCount > 0 ? "review" : "projects")}
              className="ds-focus-ring flex h-8 min-w-0 flex-1 items-center justify-between rounded-[6px] px-2.5 text-[12.5px] font-normal text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <span className="flex items-center gap-2">
                <Settings className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                <span>Settings</span>
              </span>
              {pendingReviewCount > 0 && (
                <span
                  data-testid={sidebarOpen ? "settings-pending-badge" : undefined}
                  title={`${pendingReviewCount} pending review proposals`}
                  className="inline-flex min-w-[16px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1.5 font-mono text-[10px] leading-4 font-medium text-[var(--ds-accent)]"
                >
                  {pendingReviewCount}
                </span>
              )}
            </button>

            <button
              type="button"
              data-testid={sidebarOpen ? "theme-toggle-btn" : undefined}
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
      )}
    </aside>
  );
});
