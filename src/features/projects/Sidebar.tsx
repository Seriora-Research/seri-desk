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
  Network,
  Plus,
  Settings,
  Swords,
  Terminal,
  Trash2,
  Zap,
} from "lucide-react";
import { useMemo, useState } from "react";
import type { SessionSummary } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import {
  formatExactLocalTime,
  formatRelativeCompact,
  useRelativeTimeNow,
} from "../../lib/relativeTime";
import { useAppSelector } from "../../stores/appStore";

function WorkingDotsIcon() {
  return (
    <span
      aria-hidden="true"
      className="inline-grid h-3 w-3 shrink-0 grid-cols-2 gap-[2px] text-[#A1A1AA]"
    >
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:0ms]" />
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:220ms]" />
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:440ms]" />
      <span className="h-[4px] w-[4px] animate-pulse rounded-full bg-current [animation-delay:660ms]" />
    </span>
  );
}

export function Sidebar() {
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const splitSessionId = useAppSelector((s) => s.splitSessionId);
  const arenaRunningSessionId = useAppSelector((s) => s.arenaRunningSessionId);
  const persistentActiveKey = useAppSelector((s) =>
    Object.entries(s.persistentRunsBySession)
      .filter(
        ([, run]) =>
          run.status === "planning" ||
          run.status === "working" ||
          run.status === "verifying" ||
          run.status === "auditing" ||
          run.status === "resting",
      )
      .map(([id]) => id)
      .sort()
      .join(","),
  );
  const persistentActiveIds = useMemo(
    () => new Set(persistentActiveKey ? persistentActiveKey.split(",") : []),
    [persistentActiveKey],
  );
  const swarmActiveKey = useAppSelector((s) =>
    Object.entries(s.swarmRunsBySession)
      .filter(
        ([, run]) =>
          run.status === "planning" ||
          run.status === "running" ||
          run.status === "integrating" ||
          run.status === "verifying",
      )
      .map(([id]) => id)
      .sort()
      .join(","),
  );
  const swarmActiveIds = useMemo(
    () => new Set(swarmActiveKey ? swarmActiveKey.split(",") : []),
    [swarmActiveKey],
  );
  const activeStreamingKey = useAppSelector((s) =>
    Object.entries(s.streamingBySession)
      .filter(([, value]) => value.turnActive)
      .map(([id]) => id)
      .sort()
      .join(","),
  );
  const pendingInterruptKey = useAppSelector((s) =>
    Object.entries(s.pendingInterruptBySession)
      .filter(([, value]) => value !== null)
      .map(([id]) => id)
      .sort()
      .join(","),
  );
  const activeStreamingIds = useMemo(
    () => new Set(activeStreamingKey ? activeStreamingKey.split(",") : []),
    [activeStreamingKey],
  );
  const pendingInterruptIds = useMemo(
    () => new Set(pendingInterruptKey ? pendingInterruptKey.split(",") : []),
    [pendingInterruptKey],
  );
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);
  const nowMs = useRelativeTimeNow();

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

  const [projectsSectionOpen, setProjectsSectionOpen] = useState(true);
  const [conversationsSectionOpen, setConversationsSectionOpen] = useState(true);
  const [collapsedProjects, setCollapsedProjects] = useState<Record<string, boolean>>({});
  const [expandedSwarms, setExpandedSwarms] = useState<Record<string, boolean>>({});

  const workspaceProjects = projects.filter((project) => project.kind === "workspace");
  const generalSessions = sessionsByProject[GENERAL_PROJECT_ID] ?? [];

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
    <div
      aria-hidden={sidebarOpen}
      inert={sidebarOpen}
      className={`absolute inset-y-0 left-0 flex w-[50px] flex-col items-center justify-between py-2 transition-[opacity,transform] duration-200 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
        sidebarOpen
          ? "pointer-events-none -translate-x-1 opacity-0"
          : "translate-x-0 opacity-100 delay-75"
      }`}
    >
      <div className="flex w-full flex-col items-center gap-1">
        <button
          type="button"
          data-testid={!sidebarOpen ? "new-session-btn" : undefined}
          aria-label="New conversation"
          title="New Conversation (Ctrl+N)"
          onClick={() => void startNewConversation()}
          className="inline-flex h-8 w-8 items-center justify-center rounded-lg bg-[#1A1A20] text-[#E4E4E7] transition-colors hover:bg-[#23232B] hover:text-[#FAFAFA]"
        >
          <Plus className="h-4 w-4" strokeWidth={1.75} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "new-agent-session-btn" : undefined}
          aria-label="New agent session"
          title="New Agent Session"
          onClick={() => setNewAgentModalOpen(true)}
          className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-[#8E8E99] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
        >
          <Bot className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-reflexes-btn" : undefined}
          aria-label="Reflexes"
          title="Reflexes (0-token procedures)"
          onClick={openReflexes}
          className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-[#8E8E99] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
        >
          <Zap className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-arena-btn" : undefined}
          aria-label="Arena"
          title="Multi-Model Arena (/arena)"
          onClick={() => openArena()}
          className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-[#8E8E99] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
        >
          <Swords className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-automations-btn" : undefined}
          aria-label="Automations"
          title="Automations"
          onClick={() => openSettings("automations")}
          className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-[#8E8E99] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
        >
          <Clock className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <button
          type="button"
          data-testid={!sidebarOpen ? "sidebar-plugins-btn" : undefined}
          aria-label="Plugins"
          title="Plugins"
          onClick={() => openSettings("plugins")}
          className="inline-flex h-8 w-8 items-center justify-center rounded-lg text-[#8E8E99] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
        >
          <Blocks className="h-4 w-4" strokeWidth={1.5} />
        </button>

        <div className="my-1.5 h-px w-5 bg-white/[0.06]" aria-hidden="true" />

        <div className="flex max-h-[calc(100vh-220px)] w-full flex-col items-center gap-1 overflow-y-auto px-1">
          <button
            type="button"
            aria-label="General"
            title="General"
            onClick={() => void selectProject(GENERAL_PROJECT_ID)}
            className={`inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg transition-colors ${
              activeProjectId === GENERAL_PROJECT_ID
                ? "bg-white/[0.08] text-[#FAFAFA]"
                : "text-[#71717A] hover:bg-white/[0.05] hover:text-[#D4D4D8]"
            }`}
          >
            <Globe className="h-4 w-4" strokeWidth={1.5} />
          </button>

          {workspaceProjects.map((project) => {
            const isActive = project.id === activeProjectId;
            const isWorking = (sessionsByProject[project.id] ?? []).some((s) =>
              activeStreamingIds.has(s.id),
            );
            return (
              <button
                key={project.id}
                type="button"
                aria-label={project.name}
                title={project.name}
                onClick={() => void selectProject(project.id)}
                className={`relative inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg transition-colors ${
                  isActive
                    ? "bg-white/[0.08] text-[#FAFAFA]"
                    : "text-[#71717A] hover:bg-white/[0.05] hover:text-[#D4D4D8]"
                }`}
              >
                <Folder className="h-4 w-4" strokeWidth={1.5} />
                {isWorking && (
                  <span className="absolute top-1.5 right-1.5 h-1.5 w-1.5 animate-pulse rounded-full bg-[#A1A1AA]" />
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
            className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-[#71717A] transition-colors hover:bg-white/[0.05] hover:text-[#FAFAFA]"
          >
            <FolderPlus className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </div>
      </div>

      <button
        type="button"
        data-testid={!sidebarOpen ? "settings-btn" : undefined}
        aria-label="Settings"
        title="Settings (Ctrl+,)"
        onClick={() => openSettings(pendingReviewCount > 0 ? "review" : "projects")}
        className="relative inline-flex h-8 w-8 items-center justify-center rounded-lg text-[#8E8E99] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
      >
        <Settings className="h-4 w-4" strokeWidth={1.5} />
        {pendingReviewCount > 0 && (
          <span
            data-testid={!sidebarOpen ? "settings-pending-badge" : undefined}
            className="absolute top-1.5 right-1.5 h-1.5 w-1.5 rounded-full bg-[#93c5fd]"
          />
        )}
      </button>
    </div>
  );

  const renderSessionRow = (session: SessionSummary, indented: boolean) => {
    const selected = session.id === activeSessionId;
    const isPinnedSplit = session.id === splitSessionId;
    const isWorking =
      activeStreamingIds.has(session.id) ||
      session.agentState === "working" ||
      arenaRunningSessionId === session.id ||
      persistentActiveIds.has(session.id) ||
      swarmActiveIds.has(session.id);
    const isArenaSession = session.title.startsWith("Arena · ");
    const isPersistentSession = session.title.startsWith("Persistent · ");
    const isSwarmSession = session.title.startsWith("Swarm · ");
    const isWaitingApproval =
      pendingInterruptIds.has(session.id) || session.agentState === "waiting-human";
    const isError = session.agentState === "error";
    const unreadMail = session.unreadMailCount ?? 0;
    const ageLabel = formatRelativeCompact(session.updatedAtMs, nowMs);
    const exactTime = formatExactLocalTime(session.updatedAtMs);

    return (
      <li key={session.id} className="group relative flex items-center">
        <button
          type="button"
          aria-label={session.title}
          data-testid={`session-item-${session.id}`}
          onClick={() => void selectSession(session.id, session.projectId)}
          className={`flex w-full min-w-0 items-center justify-between gap-2 rounded-lg py-1.5 pr-2.5 text-left text-[12.5px] transition-colors duration-150 ${
            indented ? "pl-6" : "pl-2.5"
          } ${
            selected
              ? "bg-white/[0.07] font-medium text-[#FAFAFA]"
              : isPinnedSplit
                ? "bg-white/[0.04] text-[#E4E4E7]"
                : "text-[#B4B4BE] hover:bg-white/[0.04] hover:text-[#FAFAFA]"
          }`}
        >
          <span className="flex min-w-0 items-center gap-1.5 truncate">
            {isArenaSession && (
              <Swords
                aria-label="Arena session"
                className="h-3 w-3 shrink-0 text-[#8E8E99]"
                strokeWidth={1.65}
              />
            )}
            {isPersistentSession && (
              <InfinityIcon
                aria-label="Persistent session"
                className="h-3 w-3 shrink-0 text-[#8E8E99]"
                strokeWidth={1.65}
              />
            )}
            {isSwarmSession && (
              <Network
                aria-label="Swarm session"
                className="h-3 w-3 shrink-0 text-[#8E8E99]"
                strokeWidth={1.65}
              />
            )}
            {session.agentName && (
              <span
                data-testid={`session-handle-${session.id}`}
                className="shrink-0 font-mono text-[10.5px] text-[#93c5fd]"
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
                className="rounded bg-[#141e33] px-1 py-0.5 font-mono text-[9px] font-medium text-[#93c5fd]"
              >
                ACP
              </span>
            )}
            {session.workspaceMode === "worktree" && (
              <GitBranch
                aria-label="Isolated worktree"
                className="h-3 w-3 shrink-0 text-[#71717A]"
                strokeWidth={1.6}
              />
            )}
            {unreadMail > 0 && (
              <span
                data-testid={`session-unread-mail-${session.id}`}
                title={`${unreadMail} unread mailbox message(s)`}
                className="inline-flex min-w-[15px] items-center justify-center rounded-full bg-white/[0.09] px-1 font-mono text-[10px] leading-4 text-[#93c5fd]"
              >
                {unreadMail}
              </span>
            )}
            {isWaitingApproval ? (
              <span
                data-testid={`session-waiting-${session.id}`}
                title="Waiting for human approval"
                className="inline-flex items-center text-[#fcd34d]"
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
                className="h-1.5 w-1.5 rounded-full bg-[#fca5a5]"
              />
            ) : (
              <span
                data-testid={`session-age-${session.id}`}
                title={exactTime}
                className="text-[11px] tabular-nums text-[#71717A]"
              >
                {ageLabel}
              </span>
            )}
          </span>
        </button>
        <div
          className={`pointer-events-none absolute top-0.5 right-1 bottom-0.5 flex items-center gap-0.5 rounded-r-lg bg-gradient-to-l pl-3 opacity-0 transition-opacity duration-150 focus-within:pointer-events-auto focus-within:opacity-100 group-hover:pointer-events-auto group-hover:opacity-100 ${
            selected
              ? "from-[#1d1d22] via-[#1d1d22]/95 to-transparent"
              : "from-[#17171b] via-[#17171b]/95 to-transparent"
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
              className={`rounded p-1 transition-colors hover:bg-white/[0.08] ${
                isPinnedSplit ? "text-[#93c5fd]" : "text-[#71717A] hover:text-[#FAFAFA]"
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
            className="rounded p-1 text-[#71717A] transition-colors hover:bg-white/[0.08] hover:text-[#fca5a5]"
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
              className="mt-0.5 flex cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] text-[#52525B] transition-colors hover:text-[#A1A1AA]"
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
                className="mt-0.5 ml-1.5 flex flex-col gap-0.5 border-l border-white/[0.06] pl-2"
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
      className={`relative flex h-full shrink-0 flex-col overflow-hidden bg-[var(--bg-surface)] transition-[width] duration-250 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
        sidebarOpen ? "w-[248px]" : "w-[50px]"
      }`}
    >
      {iconRail}

      <div
        aria-hidden={!sidebarOpen}
        inert={!sidebarOpen}
        className={`absolute inset-y-0 left-0 flex h-full w-[248px] flex-col px-2 pt-1.5 pb-2 transition-[opacity,transform] duration-200 ease-[cubic-bezier(0.22,1,0.36,1)] motion-reduce:transition-none ${
          sidebarOpen
            ? "translate-x-0 opacity-100 delay-50"
            : "pointer-events-none -translate-x-2 opacity-0"
        }`}
      >
        {/* Primary actions */}
        <div className="flex flex-col gap-0.5">
          <div className="mb-1 flex items-center gap-1">
            <button
              type="button"
              data-testid={sidebarOpen ? "new-session-btn" : undefined}
              onClick={() => void startNewConversation()}
              className="group flex h-8 min-w-0 flex-1 items-center justify-between rounded-lg bg-[#1A1A20] px-2.5 text-[12.5px] font-medium text-[#EAEAEF] transition-colors hover:bg-[#22222A] hover:text-[#FAFAFA]"
            >
              <span className="flex items-center gap-2 truncate">
                <Plus
                  className="h-3.5 w-3.5 shrink-0 text-[#A1A1AA] group-hover:text-[#FAFAFA]"
                  strokeWidth={1.75}
                />
                <span className="truncate">New Conversation</span>
              </span>
              <span className="shrink-0 rounded bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#71717A]">
                Ctrl+N
              </span>
            </button>
            <button
              type="button"
              data-testid={sidebarOpen ? "new-agent-session-btn" : undefined}
              aria-label="New agent session"
              title="New Agent Session (role, model & worktree)"
              onClick={() => setNewAgentModalOpen(true)}
              className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-[#1A1A20] text-[#A1A1AA] transition-colors hover:bg-[#22222A] hover:text-[#FAFAFA]"
            >
              <Bot className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>
          </div>

          <button
            type="button"
            data-testid={sidebarOpen ? "sidebar-reflexes-btn" : undefined}
            onClick={openReflexes}
            className="flex h-7 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] font-medium text-[#B4B4BE] transition-colors hover:bg-white/[0.04] hover:text-[#FAFAFA]"
          >
            <Zap className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
            <span>Reflexes</span>
          </button>

          <button
            type="button"
            data-testid={sidebarOpen ? "sidebar-arena-btn" : undefined}
            onClick={() => openArena()}
            className="flex h-7 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] font-medium text-[#B4B4BE] transition-colors hover:bg-white/[0.04] hover:text-[#FAFAFA]"
          >
            <Swords className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
            <span>Arena</span>
          </button>

          <button
            type="button"
            data-testid={sidebarOpen ? "sidebar-automations-btn" : undefined}
            onClick={() => openSettings("automations")}
            className="flex h-7 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] font-medium text-[#B4B4BE] transition-colors hover:bg-white/[0.04] hover:text-[#FAFAFA]"
          >
            <Clock className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
            <span>Automations</span>
          </button>

          <button
            type="button"
            data-testid={sidebarOpen ? "sidebar-plugins-btn" : undefined}
            onClick={() => openSettings("plugins")}
            className="flex h-7 w-full items-center gap-2 rounded-lg px-2.5 text-[12.5px] font-medium text-[#B4B4BE] transition-colors hover:bg-white/[0.04] hover:text-[#FAFAFA]"
          >
            <Blocks className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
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
                className="flex items-center gap-1 text-[11px] font-medium text-[#71717A] transition-colors hover:text-[#D4D4D8]"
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
                className="inline-flex h-5 w-5 items-center justify-center rounded text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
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
                    className="px-2.5 py-1.5 text-left text-[11.5px] text-[#52525B] transition-colors hover:text-[#A1A1AA]"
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
                        <div className="group flex items-center justify-between rounded-lg pr-1 hover:bg-white/[0.03]">
                          <button
                            type="button"
                            data-testid={`sidebar-project-${project.id}`}
                            aria-expanded={expanded}
                            onClick={() => handleProjectHeaderClick(project.id)}
                            className={`flex min-w-0 flex-1 items-center gap-2 px-2 py-1 text-left text-[12px] transition-colors ${
                              isActiveProject
                                ? "font-medium text-[#E4E4E7]"
                                : "text-[#8E8E99] hover:text-[#D4D4D8]"
                            }`}
                          >
                            {expanded ? (
                              <FolderOpen
                                className="h-3.5 w-3.5 shrink-0 text-[#71717A]"
                                strokeWidth={1.5}
                              />
                            ) : (
                              <Folder
                                className="h-3.5 w-3.5 shrink-0 text-[#71717A]"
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
                            className="inline-flex h-5 w-5 shrink-0 items-center justify-center rounded text-[#71717A] opacity-0 transition-opacity hover:bg-white/[0.08] hover:text-[#FAFAFA] focus:opacity-100 group-hover:opacity-100"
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
                    ? "text-[#A1A1AA] hover:text-[#FAFAFA]"
                    : "text-[#71717A] hover:text-[#D4D4D8]"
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
                className="inline-flex h-5 w-5 items-center justify-center rounded text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
              >
                <Plus className="h-3 w-3" strokeWidth={1.75} />
              </button>
            </div>

            {conversationsSectionOpen && (
              <div data-testid="session-list">
                {generalSessions.length === 0 ? (
                  <p className="px-2.5 py-1.5 text-[11.5px] text-[#52525B]">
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

        {/* Bottom Settings link */}
        <div className="mt-2 pt-1">
          <button
            type="button"
            data-testid={sidebarOpen ? "settings-btn" : undefined}
            title="Settings (Ctrl+,)"
            onClick={() => openSettings(pendingReviewCount > 0 ? "review" : "projects")}
            className="flex h-8 w-full items-center justify-between rounded-lg px-2.5 text-[12.5px] font-medium text-[#B4B4BE] transition-colors hover:bg-white/[0.04] hover:text-[#FAFAFA]"
          >
            <span className="flex items-center gap-2">
              <Settings className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
              <span>Settings</span>
            </span>
            {pendingReviewCount > 0 && (
              <span
                data-testid={sidebarOpen ? "settings-pending-badge" : undefined}
                title={`${pendingReviewCount} pending review proposals`}
                className="inline-flex min-w-[16px] items-center justify-center rounded-full bg-white/[0.08] px-1.5 font-mono text-[10px] leading-4 font-medium text-[#93c5fd]"
              >
                {pendingReviewCount}
              </span>
            )}
          </button>
        </div>
      </div>
    </aside>
  );
}
