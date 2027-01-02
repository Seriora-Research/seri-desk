import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowLeft,
  ArrowRight,
  AtSign,
  Check,
  Clock,
  Columns2,
  Copy,
  Download,
  FolderPlus,
  GitBranch,
  GitFork,
  Globe,
  History,
  Layers,
  Minimize2,
  Minus,
  MoreVertical,
  PanelLeft,
  Plus,
  RotateCcw,
  Search,
  Settings,
  Sparkles,
  Square,
  Terminal,
  X,
  Zap,
} from "lucide-react";
import { type FormEvent, memo, useEffect, useMemo, useRef, useState } from "react";
import { SeriLogo } from "../../components/SeriLogo";
import { ConfirmDialog, Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { NEW_CONVERSATION_PARENT_SENTINEL } from "../../stores/slices/connectorsSlice";
import { BridgesHeaderPill } from "../connectors/BridgesHeaderPill";
import { ConnectedThreadsPopover } from "../connectors/ConnectedThreadsPopover";
import { ConnectorIcon } from "../connectors/ConnectorIcon";
import { effectiveContextWindow, formatTokenCount } from "./chatModels";

function hasTauriWindow(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export const ChatHeader = memo(function ChatHeader() {
  const activeMainView = useAppSelector((s) => s.activeMainView);
  const closeIntegrations = useAppSelector((s) => s.closeIntegrations);
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const schedules = useAppSelector((s) => s.schedules);
  const selectedAutomationId = useAppSelector((s) => s.selectedAutomationId);
  const sessions = useAppSelector((s) => s.sessionsByProject[s.activeProjectId]);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const splitSessionId = useAppSelector((s) => s.splitSessionId);
  const activeWorktreeStatus = useAppSelector((s) =>
    s.activeSessionId ? (s.worktreeStatusBySession[s.activeSessionId] ?? null) : null,
  );
  const activeBrowserUrl = useAppSelector((s) =>
    s.activeSessionId ? (s.activeBrowserUrlBySession[s.activeSessionId] ?? null) : null,
  );
  const browserSplitOpen = useAppSelector((s) => s.browserSplitOpen);
  const transcript = useAppSelector((s) =>
    s.activeSessionId ? s.transcriptsBySession[s.activeSessionId] : undefined,
  );
  const isStreaming = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.activeStreamingSessionIds[s.activeSessionId]) : false,
  );
  const isCompacting = useAppSelector((s) =>
    s.activeSessionId ? Boolean(s.compactingBySession[s.activeSessionId]) : false,
  );
  const checkpointCount = useAppSelector((s) =>
    s.activeSessionId ? (s.checkpointsBySession[s.activeSessionId]?.length ?? 0) : 0,
  );
  const checkpointsOpen = useAppSelector((s) => s.checkpointsOpen);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedContextWindow = useAppSelector((s) => s.selectedContextWindow);
  const navHistory = useAppSelector((s) => s.navHistory);
  const navIndex = useAppSelector((s) => s.navIndex);
  const recoveryTasks = useAppSelector((s) => s.recoveryTasks);
  const backgroundProcesses = useAppSelector((s) => s.backgroundProcesses);
  const terminals = useAppSelector((s) => s.terminals);
  const terminalSplitOpen = useAppSelector((s) => s.terminalSplitOpen);
  const wakeLockActive = useAppSelector((s) => s.wakeLockActive);

  const toggleSidebar = useAppSelector((s) => s.toggleSidebar);
  const runtimeMode = useAppSelector((s) => s.runtime);
  const pickFolders = useAppSelector((s) => s.pickFolders);
  const bindProjectLocalRoots = useAppSelector((s) => s.bindProjectLocalRoots);
  const toggleTerminalSplit = useAppSelector((s) => s.toggleTerminalSplit);
  const toggleQuickOverlayOpen = useAppSelector((s) => s.toggleQuickOverlayOpen);
  const openTerminalSplit = useAppSelector((s) => s.openTerminalSplit);
  const selectProject = useAppSelector((s) => s.selectProject);
  const selectSession = useAppSelector((s) => s.selectSession);
  const resumeRecoveryTask = useAppSelector((s) => s.resumeRecoveryTask);
  const dismissRecoveryTask = useAppSelector((s) => s.dismissRecoveryTask);
  const getBackgroundProcessLogs = useAppSelector((s) => s.getBackgroundProcessLogs);
  const stopBackgroundProcess = useAppSelector((s) => s.stopBackgroundProcess);
  const dismissBackgroundProcess = useAppSelector((s) => s.dismissBackgroundProcess);
  const setCommandPaletteOpen = useAppSelector((s) => s.setCommandPaletteOpen);
  const toggleCheckpointsOpen = useAppSelector((s) => s.toggleCheckpointsOpen);
  const goBackSession = useAppSelector((s) => s.goBackSession);
  const goForwardSession = useAppSelector((s) => s.goForwardSession);
  const openSettings = useAppSelector((s) => s.openSettings);
  const renameSession = useAppSelector((s) => s.renameSession);
  const compactActiveSession = useAppSelector((s) => s.compactActiveSession);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const exportMarkdown = useAppSelector((s) => s.exportMarkdown);
  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);
  const refreshWorktreeStatus = useAppSelector((s) => s.refreshWorktreeStatus);
  const applySessionWorktree = useAppSelector((s) => s.applySessionWorktree);
  const discardSessionWorktree = useAppSelector((s) => s.discardSessionWorktree);
  const closeSessionBrowser = useAppSelector((s) => s.closeSessionBrowser);
  const toggleBrowserSplit = useAppSelector((s) => s.toggleBrowserSplit);
  const compileSessionToReflex = useAppSelector((s) => s.compileSessionToReflex);
  const openCreateAutomationModal = useAppSelector((s) => s.openCreateAutomationModal);
  const setActiveMainView = useAppSelector((s) => s.setActiveMainView);
  const updateSessionAgentConfig = useAppSelector((s) => s.updateSessionAgentConfig);
  const openAttachIntegrationModal = useAppSelector((s) => s.openAttachIntegrationModal);
  const saveTreeBlueprintFromSession = useAppSelector((s) => s.saveTreeBlueprintFromSession);

  const activeProject = projects.find((project) => project.id === activeProjectId) ?? projects[0];
  const projectSessions = sessions ?? [];
  const activeSession = projectSessions.find((session) => session.id === activeSessionId) ?? null;
  const activeIntegrationMeta = activeSession?.integrationThread ?? null;
  const integrationParent = useMemo(() => {
    if (!activeIntegrationMeta || !activeSession?.parentSessionId) {
      return null;
    }
    return projectSessions.find((s) => s.id === activeSession.parentSessionId) ?? null;
  }, [activeIntegrationMeta, activeSession?.parentSessionId, projectSessions]);
  const rootIntegrationParent = integrationParent ?? activeSession;
  const attachedIntegrationChildren = useMemo(() => {
    if (!rootIntegrationParent) {
      return [];
    }
    return projectSessions.filter(
      (s) => s.integrationThread != null && s.parentSessionId === rootIntegrationParent.id,
    );
  }, [projectSessions, rootIntegrationParent]);

  const [editingTitle, setEditingTitle] = useState(false);
  const [titleDraft, setTitleDraft] = useState("");
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [compactStatus, setCompactStatus] = useState<string | null>(null);
  const [worktreeNotice, setWorktreeNotice] = useState<string | null>(null);
  const [worktreeBusy, setWorktreeBusy] = useState(false);
  const [discardWorktreeOpen, setDiscardWorktreeOpen] = useState(false);
  const [actionsMenuOpen, setActionsMenuOpen] = useState(false);
  const [recoveryMenuOpen, setRecoveryMenuOpen] = useState(false);
  const [recoveryBusyId, setRecoveryBusyId] = useState<string | null>(null);
  const [bgMenuOpen, setBgMenuOpen] = useState(false);
  const [bgBusyId, setBgBusyId] = useState<string | null>(null);
  const [expandedBgLogsId, setExpandedBgLogsId] = useState<string | null>(null);
  const [bgLogsById, setBgLogsById] = useState<Record<string, string>>({});
  const [roleModalOpen, setRoleModalOpen] = useState(false);
  const [roleHandleDraft, setRoleHandleDraft] = useState("");
  const [rolePromptDraft, setRolePromptDraft] = useState("");
  const [roleSaving, setRoleSaving] = useState(false);
  const [roleError, setRoleError] = useState<string | null>(null);
  const [blueprintModalOpen, setBlueprintModalOpen] = useState(false);
  const [blueprintNameDraft, setBlueprintNameDraft] = useState("");
  const [blueprintDescDraft, setBlueprintDescDraft] = useState("");
  const [blueprintSaving, setBlueprintSaving] = useState(false);
  const [blueprintError, setBlueprintError] = useState<string | null>(null);
  const [blueprintStatus, setBlueprintStatus] = useState<string | null>(null);
  const [isMaximized, setIsMaximized] = useState(false);
  const headerRef = useRef<HTMLElement>(null);
  const titleInputRef = useRef<HTMLInputElement>(null);
  const actionsMenuRef = useRef<HTMLDivElement>(null);
  const recoveryMenuRef = useRef<HTMLDivElement>(null);
  const bgMenuRef = useRef<HTMLDivElement>(null);
  const lastSessionIdRef = useRef<string | null>(activeSessionId);

  useEffect(() => {
    if (lastSessionIdRef.current !== activeSessionId) {
      lastSessionIdRef.current = activeSessionId;
      setEditingTitle(false);
      setExportStatus(null);
      setCompactStatus(null);
      setWorktreeNotice(null);
      setActionsMenuOpen(false);
      setRecoveryMenuOpen(false);
      setBgMenuOpen(false);
      setRoleModalOpen(false);
      setBlueprintModalOpen(false);
      setBlueprintStatus(null);
    }
  }, [activeSessionId]);

  useEffect(() => {
    if (backgroundProcesses.length === 0 && bgMenuOpen) {
      setBgMenuOpen(false);
    }
  }, [backgroundProcesses.length, bgMenuOpen]);

  useEffect(() => {
    if (!bgMenuOpen) {
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      if (
        bgMenuRef.current &&
        event.target instanceof Node &&
        !bgMenuRef.current.contains(event.target)
      ) {
        setBgMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setBgMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [bgMenuOpen]);

  useEffect(() => {
    if (recoveryTasks.length === 0 && recoveryMenuOpen) {
      setRecoveryMenuOpen(false);
    }
  }, [recoveryTasks.length, recoveryMenuOpen]);

  useEffect(() => {
    if (!recoveryMenuOpen) {
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      if (
        recoveryMenuRef.current &&
        event.target instanceof Node &&
        !recoveryMenuRef.current.contains(event.target)
      ) {
        setRecoveryMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setRecoveryMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [recoveryMenuOpen]);

  const activeWorktreeId = activeSession?.workspaceMode === "worktree" ? activeSession.id : null;
  const messageCount = transcript?.messages.length ?? 0;

  useEffect(() => {
    if (!activeWorktreeId) {
      setDiscardWorktreeOpen(false);
      return;
    }
    if (!isStreaming && messageCount >= 0) {
      void refreshWorktreeStatus(activeWorktreeId);
    }
  }, [activeWorktreeId, isStreaming, messageCount, refreshWorktreeStatus]);

  useEffect(() => {
    if (editingTitle) {
      titleInputRef.current?.focus();
      titleInputRef.current?.select();
    }
  }, [editingTitle]);

  useEffect(() => {
    if (!actionsMenuOpen) {
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      if (
        actionsMenuRef.current &&
        event.target instanceof Node &&
        !actionsMenuRef.current.contains(event.target)
      ) {
        setActionsMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setActionsMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [actionsMenuOpen]);

  useEffect(() => {
    if (!hasTauriWindow()) {
      return;
    }
    let mounted = true;
    let resizeTimer: number | null = null;
    const syncMaximized = async () => {
      try {
        const maximized = await getCurrentWindow().isMaximized();
        if (mounted) {
          setIsMaximized(maximized);
        }
      } catch {
        // Ignore in restricted environments.
      }
    };
    const handleResize = () => {
      if (resizeTimer !== null) {
        window.clearTimeout(resizeTimer);
      }
      resizeTimer = window.setTimeout(() => {
        resizeTimer = null;
        void syncMaximized();
      }, 150);
    };
    void syncMaximized();
    window.addEventListener("resize", handleResize);
    return () => {
      mounted = false;
      if (resizeTimer !== null) {
        window.clearTimeout(resizeTimer);
      }
      window.removeEventListener("resize", handleResize);
    };
  }, []);

  useEffect(() => {
    const header = headerRef.current;
    if (!header || !hasTauriWindow()) {
      return;
    }
    const handleMouseDown = (event: MouseEvent) => {
      if (event.button !== 0) {
        return;
      }
      const target = event.target instanceof Element ? event.target : null;
      if (target?.closest("button, input, textarea, select, a, [role='menu'], [role='menuitem']")) {
        return;
      }
      event.preventDefault();
      const win = getCurrentWindow();
      if (event.detail === 2) {
        void win
          .toggleMaximize()
          .then(() => win.isMaximized())
          .then(setIsMaximized)
          .catch(() => {});
      } else {
        void win.startDragging().catch(() => {});
      }
    };
    header.addEventListener("mousedown", handleMouseDown);
    return () => {
      header.removeEventListener("mousedown", handleMouseDown);
    };
  }, []);

  const handleMinimize = async () => {
    if (!hasTauriWindow()) return;
    try {
      await getCurrentWindow().minimize();
    } catch {
      // No-op outside desktop window.
    }
  };

  const handleToggleMaximize = async () => {
    if (!hasTauriWindow()) return;
    try {
      const win = getCurrentWindow();
      await win.toggleMaximize();
      setIsMaximized(await win.isMaximized());
    } catch {
      // No-op outside desktop window.
    }
  };

  const handleClose = async () => {
    if (!hasTauriWindow()) return;
    try {
      await getCurrentWindow().close();
    } catch {
      // No-op outside desktop window.
    }
  };

  const startTitleEdit = () => {
    if (!activeSession) return;
    setTitleDraft(activeSession.title);
    setEditingTitle(true);
  };

  const commitTitleEdit = async () => {
    if (!activeSession) {
      setEditingTitle(false);
      return;
    }
    const trimmed = titleDraft.trim();
    setEditingTitle(false);
    if (trimmed.length > 0 && trimmed !== activeSession.title) {
      await renameSession(activeSession.id, trimmed);
    }
  };

  const handleCompact = async () => {
    setActionsMenuOpen(false);
    const outcome = await compactActiveSession();
    if (!outcome) return;
    setCompactStatus(
      outcome.compacted
        ? `${formatTokenCount(outcome.tokensBefore)} → ${formatTokenCount(outcome.tokensAfter)}`
        : "Already compact",
    );
    window.setTimeout(() => setCompactStatus(null), 2500);
  };

  const handleForkLatest = async () => {
    setActionsMenuOpen(false);
    if (!activeSession) return;
    const messages = transcript?.messages ?? [];
    const lastSeq = messages[messages.length - 1]?.seq ?? 0;
    await forkFromMessage(activeSession.id, lastSeq, null);
  };

  const handleExportMarkdown = async () => {
    setActionsMenuOpen(false);
    if (!activeSession) return;
    const md = await exportMarkdown(activeSession.id);
    if (md === null) return;

    let copied = false;
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(md);
        copied = true;
      } catch {
        copied = false;
      }
    }

    if (typeof URL !== "undefined" && typeof URL.createObjectURL === "function") {
      try {
        const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
        const url = URL.createObjectURL(blob);
        const slug =
          activeSession.title
            .toLowerCase()
            .replace(/[^a-z0-9]+/g, "-")
            .replace(/^-|-$/g, "") || "session";
        const anchor = document.createElement("a");
        anchor.href = url;
        anchor.download = `${slug}.md`;
        document.body.appendChild(anchor);
        anchor.click();
        anchor.remove();
        URL.revokeObjectURL(url);
      } catch {
        // Fallback already handled by clipboard copy.
      }
    }

    setExportStatus(copied ? "Copied & exported" : "Exported");
    window.setTimeout(() => setExportStatus(null), 2000);
  };

  const handleApplyWorktree = async () => {
    if (!activeWorktreeId || worktreeBusy) return;
    setWorktreeBusy(true);
    try {
      const outcome = await applySessionWorktree(activeWorktreeId);
      if (outcome) {
        setWorktreeNotice(
          outcome.applied ? "Applied" : `Conflicts (${outcome.conflictFiles.length})`,
        );
        window.setTimeout(() => setWorktreeNotice(null), 3000);
      }
    } finally {
      setWorktreeBusy(false);
    }
  };

  const handleDiscardWorktree = async () => {
    if (!activeWorktreeId || worktreeBusy) return;
    setWorktreeBusy(true);
    try {
      await discardSessionWorktree(activeWorktreeId);
    } finally {
      setWorktreeBusy(false);
      setDiscardWorktreeOpen(false);
    }
  };

  const openRoleConfigModal = () => {
    setActionsMenuOpen(false);
    if (!activeSession) return;
    setRoleHandleDraft(activeSession.agentName ?? "");
    setRolePromptDraft(activeSession.systemPromptOverride ?? "");
    setRoleError(null);
    setRoleModalOpen(true);
  };

  const handleSaveRoleConfig = async (event: FormEvent) => {
    event.preventDefault();
    if (!activeSession || roleSaving) return;
    const rawHandle = roleHandleDraft.trim().replace(/^@/, "").toLowerCase();
    if (rawHandle.length > 0 && !/^[a-z0-9][a-z0-9_-]{0,31}$/.test(rawHandle)) {
      setRoleError("Handle must use a-z, 0-9, '-' or '_' (max 32 chars).");
      return;
    }
    setRoleSaving(true);
    setRoleError(null);
    try {
      const updated = await updateSessionAgentConfig({
        sessionId: activeSession.id,
        agentName: rawHandle.length > 0 ? rawHandle : null,
        systemPromptOverride: rolePromptDraft.trim().length > 0 ? rolePromptDraft.trim() : null,
        credentialId: activeSession.credentialId ?? null,
      });
      if (updated) {
        setRoleModalOpen(false);
      }
    } finally {
      setRoleSaving(false);
    }
  };

  const openSaveBlueprintModal = () => {
    setActionsMenuOpen(false);
    if (!rootIntegrationParent) return;
    setBlueprintNameDraft(rootIntegrationParent.title);
    setBlueprintDescDraft("");
    setBlueprintError(null);
    setBlueprintModalOpen(true);
  };

  const handleSaveBlueprint = async (event: FormEvent) => {
    event.preventDefault();
    if (!rootIntegrationParent || blueprintSaving) return;
    const trimmedName = blueprintNameDraft.trim();
    if (!trimmedName) {
      setBlueprintError("Enter a name for this blueprint.");
      return;
    }
    setBlueprintSaving(true);
    setBlueprintError(null);
    try {
      const saved = await saveTreeBlueprintFromSession({
        sessionId: rootIntegrationParent.id,
        name: trimmedName,
        description: blueprintDescDraft.trim() || null,
      });
      if (saved) {
        setBlueprintModalOpen(false);
        setBlueprintStatus("Blueprint saved");
        window.setTimeout(() => setBlueprintStatus(null), 2500);
      } else {
        setBlueprintError("Could not save blueprint.");
      }
    } finally {
      setBlueprintSaving(false);
    }
  };

  const isIntegrationsView = activeMainView === "integrations";
  const splitCandidate = projectSessions.find((s) => s.id !== activeSessionId) ?? null;

  const estimatedTokens = transcript?.estimatedWindowTokens ?? 0;
  const contextWindow = effectiveContextWindow(selectedModel, selectedContextWindow) ?? 128_000;
  const usageRatio = contextWindow > 0 ? Math.min(1, estimatedTokens / contextWindow) : 0;
  const usagePercent = Math.round(usageRatio * 100);
  const canGoBack = navIndex > 0;
  const canGoForward = navIndex >= 0 && navIndex < navHistory.length - 1;

  return (
    <header
      ref={headerRef}
      data-testid="app-titlebar"
      className="ds-header-shadow relative z-20 flex h-10 shrink-0 select-none items-center justify-between bg-[var(--ds-bg-canvas)] px-2"
    >
      {/* Left chrome cluster: Seri mark + sidebar toggle + history arrows + search */}
      <div className="flex h-full shrink-0 items-center gap-0.5 pl-1">
        <div className="mr-1.5 flex h-7 items-center gap-1.5 px-1.5" title="Seri Desktop">
          <SeriLogo width={48} height={11} className="shrink-0 text-[var(--ds-text-primary)]" />
        </div>

        <button
          type="button"
          data-testid={sidebarOpen ? "collapse-sidebar-btn" : "reopen-sidebar-btn"}
          aria-label={sidebarOpen ? "Collapse sidebar" : "Open sidebar"}
          title={sidebarOpen ? "Collapse sidebar (Ctrl+B)" : "Open sidebar (Ctrl+B)"}
          onClick={toggleSidebar}
          className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <PanelLeft className="h-[15px] w-[15px]" strokeWidth={1.6} />
        </button>

        <button
          type="button"
          data-testid="nav-back-btn"
          aria-label="Previous conversation"
          title="Back"
          disabled={!canGoBack}
          onClick={() => void goBackSession()}
          className="ds-focus-ring hidden h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-30 disabled:hover:bg-transparent disabled:hover:text-[var(--ds-text-secondary)] sm:inline-flex"
        >
          <ArrowLeft className="h-[15px] w-[15px]" strokeWidth={1.6} />
        </button>

        <button
          type="button"
          data-testid="nav-forward-btn"
          aria-label="Next conversation"
          title="Forward"
          disabled={!canGoForward}
          onClick={() => void goForwardSession()}
          className="ds-focus-ring hidden h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-30 disabled:hover:bg-transparent disabled:hover:text-[var(--ds-text-secondary)] sm:inline-flex"
        >
          <ArrowRight className="h-[15px] w-[15px]" strokeWidth={1.6} />
        </button>

        <button
          type="button"
          data-testid="command-palette-trigger"
          aria-label="Search conversations"
          title="Search conversations (Ctrl+K)"
          onClick={() => setCommandPaletteOpen(true, "conversations")}
          className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <Search className="h-[15px] w-[15px]" strokeWidth={1.6} />
        </button>
      </div>

      {/* Center breadcrumb + draggable window handle */}
      <div className="flex h-full min-w-0 flex-1 items-center gap-1.5 overflow-hidden pl-2 sm:pl-4">
        {isIntegrationsView ? (
          <>
            <button
              type="button"
              data-testid="integrations-back-to-chat-btn"
              onClick={closeIntegrations}
              className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[12px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <ArrowLeft className="h-3 w-3" strokeWidth={1.7} />
              <span>Chat</span>
            </button>
            <span className="shrink-0 text-[12px] text-[var(--ds-border-strong)]">/</span>
            <span className="shrink-0 truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
              Integrations
            </span>
            <div className="h-full min-w-6 flex-1" />
          </>
        ) : activeMainView === "automations" ? (
          <>
            <span
              data-testid="header-automations-breadcrumb"
              className="inline-flex shrink-0 items-center gap-1.5 text-[12px] font-medium text-[var(--ds-text-primary)]"
            >
              <Clock className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
              <span>Automations</span>
            </span>
            {selectedAutomationId &&
              (() => {
                const selected = schedules.find((s) => s.id === selectedAutomationId);
                return selected ? (
                  <>
                    <span className="shrink-0 text-[12px] text-[var(--ds-border-strong)]">/</span>
                    <span className="truncate text-[12px] text-[var(--ds-text-secondary)]">
                      {selected.name}
                    </span>
                  </>
                ) : null;
              })()}
            <button
              type="button"
              data-testid="header-back-to-chat-btn"
              onClick={() => setActiveMainView("chat")}
              className="ds-focus-ring ml-2 inline-flex shrink-0 items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <ArrowLeft className="h-3 w-3" strokeWidth={1.7} />
              <span>Back to Chat</span>
            </button>
            <div className="h-full min-w-6 flex-1" />
          </>
        ) : (
          <>
            <span
              data-testid={activeSession ? "workspace-project-name" : undefined}
              className="shrink-0 truncate text-[12px] font-medium text-[var(--ds-text-muted)]"
            >
              {activeProject?.name ?? "General"}
            </span>

            {activeProject &&
              activeProject.kind === "workspace" &&
              activeProject.roots.length === 0 &&
              runtimeMode !== "remote" && (
                <button
                  type="button"
                  data-testid="header-bind-project-folder-btn"
                  title="This project is chat-only on this computer. Choose a local folder to enable file tools."
                  onClick={async () => {
                    const picked = await pickFolders();
                    if (picked.length > 0) {
                      await bindProjectLocalRoots(activeProject.id, picked);
                    }
                  }}
                  className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <FolderPlus className="h-3 w-3" strokeWidth={1.6} />
                  <span>Choose folder</span>
                </button>
              )}

            {activeSession && (
              <>
                {integrationParent && (
                  <>
                    <span className="shrink-0 text-[12px] text-[var(--ds-border-strong)]">/</span>
                    <button
                      type="button"
                      data-testid="breadcrumb-parent-session"
                      title={`Back to ${integrationParent.title}`}
                      onClick={() =>
                        void selectSession(integrationParent.id, integrationParent.projectId)
                      }
                      className="ds-focus-ring max-w-[180px] truncate rounded-[6px] px-1.5 py-0.5 text-[12px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      {integrationParent.title}
                    </button>
                  </>
                )}
                <span className="shrink-0 text-[12px] text-[var(--ds-border-strong)]">/</span>
                {editingTitle ? (
                  <input
                    ref={titleInputRef}
                    type="text"
                    value={titleDraft}
                    data-testid="session-title-input"
                    aria-label="Session title"
                    onChange={(event) => setTitleDraft(event.target.value)}
                    onBlur={() => void commitTitleEdit()}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        void commitTitleEdit();
                      } else if (event.key === "Escape") {
                        setEditingTitle(false);
                      }
                    }}
                    className="ds-input h-6 w-56 max-w-full px-2 text-[12px]"
                  />
                ) : (
                  <button
                    type="button"
                    data-testid="active-session-title"
                    title="Click to rename conversation"
                    onClick={startTitleEdit}
                    className="ds-focus-ring flex min-w-0 items-center gap-1.5 rounded-[6px] px-1.5 py-0.5 text-left text-[12px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
                  >
                    {activeIntegrationMeta ? (
                      <ConnectorIcon
                        iconKey={activeIntegrationMeta.connectorId}
                        variant="brand"
                        className="h-3.5 w-3.5 shrink-0"
                      />
                    ) : (
                      activeSession.parentSessionId && (
                        <GitFork
                          className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                          strokeWidth={1.5}
                          aria-label="Forked session"
                        />
                      )
                    )}
                    {activeSession.agentName && (
                      <span
                        data-testid="active-session-handle"
                        className="shrink-0 font-mono text-[11px] text-[var(--ds-accent)]"
                      >
                        @{activeSession.agentName}
                      </span>
                    )}
                    <span className="truncate">{activeSession.title}</span>
                  </button>
                )}
                {activeIntegrationMeta && (
                  <span
                    data-testid="header-integration-badge"
                    className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 font-mono text-[9.5px] font-medium text-[var(--ds-text-secondary)]"
                  >
                    {activeIntegrationMeta.kind === "bridge" && (
                      <span
                        aria-hidden="true"
                        className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-green-mid)]"
                      />
                    )}
                    <span>
                      {activeIntegrationMeta.kind === "bridge"
                        ? "Live"
                        : activeIntegrationMeta.readOnly
                          ? "MCP · RO"
                          : "MCP"}
                    </span>
                  </span>
                )}
                {(activeSession.runtimeKind === "acp" ||
                  selectedModel?.providerId === "antigravity-acp" ||
                  selectedModel?.providerId === "grok-acp" ||
                  selectedModel?.providerId === "codex-app-server") &&
                  (() => {
                    const extProvider = activeSession.modelProvider ?? selectedModel?.providerId;
                    const isCodex = extProvider === "codex-app-server";
                    const isGrok = extProvider === "grok-acp";
                    return (
                      <span
                        data-testid="session-acp-badge"
                        title={
                          isCodex
                            ? "Powered by OpenAI Codex App-Server"
                            : isGrok
                              ? "Powered by Grok Build official ACP runtime"
                              : "Powered by Google Antigravity official ACP runtime"
                        }
                        className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 font-mono text-[9.5px] font-medium text-[var(--ds-text-secondary)]"
                      >
                        <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-blue)]" />
                        {isCodex ? "Codex" : "ACP"}
                      </span>
                    );
                  })()}
              </>
            )}

            <div className="h-full min-w-6 flex-1" />
          </>
        )}
      </div>

      {/* Right cluster: session controls + native window buttons */}
      <div className="flex shrink-0 items-center gap-0.5">
        {activeMainView === "chat" &&
          (rootIntegrationParent
            ? !rootIntegrationParent.title.startsWith("Swarm · ") && (
                <ConnectedThreadsPopover
                  parentSession={rootIntegrationParent}
                  activeSessionId={activeSessionId}
                  attachedChildren={attachedIntegrationChildren}
                  onSelectSession={selectSession}
                  onAttachIntegration={openAttachIntegrationModal}
                  onSaveBlueprint={openSaveBlueprintModal}
                />
              )
            : runtimeMode !== "remote" && (
                <button
                  type="button"
                  data-testid="connected-threads-attach-pill"
                  title="Start a conversation with an integration sub-thread"
                  onClick={() => openAttachIntegrationModal(NEW_CONVERSATION_PARENT_SENTINEL)}
                  className="ds-focus-ring mr-1.5 hidden cursor-pointer items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] sm:inline-flex"
                >
                  <Plus className="h-3 w-3" strokeWidth={1.8} />
                  <span>Integrations</span>
                </button>
              ))}
        <BridgesHeaderPill />
        {wakeLockActive &&
          (isStreaming ||
            recoveryTasks.some((t) => t.status === "resuming") ||
            backgroundProcesses.some((p) => p.status === "running")) && (
            <span
              data-testid="wake-lock-pill"
              title="Keeping system awake while Seri works"
              className="mr-1.5 inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10.5px] text-[var(--ds-text-muted)]"
            >
              <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-text-secondary)]" />
              <span>Awake</span>
            </span>
          )}
        {backgroundProcesses.length > 0 &&
          (() => {
            const runningCount = backgroundProcesses.filter((p) => p.status === "running").length;
            return (
              <div ref={bgMenuRef} className="relative mr-1.5">
                <button
                  type="button"
                  data-testid="bg-processes-pill"
                  aria-expanded={bgMenuOpen}
                  onClick={() => setBgMenuOpen((prev) => !prev)}
                  className="ds-focus-ring flex cursor-pointer items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
                >
                  <span
                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                      runningCount > 0
                        ? "animate-pulse bg-[var(--ds-text-primary)]"
                        : "bg-[var(--ds-text-muted)]"
                    }`}
                  />
                  <Terminal
                    className="h-3 w-3 shrink-0 text-[var(--ds-text-secondary)]"
                    strokeWidth={1.6}
                  />
                  <span>
                    {runningCount > 0
                      ? `${runningCount} running`
                      : `${backgroundProcesses.length} ${backgroundProcesses.length === 1 ? "task" : "tasks"}`}
                  </span>
                </button>
                {bgMenuOpen && (
                  <div
                    data-testid="bg-processes-popover"
                    className="ds-menu ds-animate-popover absolute right-0 top-full z-40 mt-1.5 w-[340px] rounded-[12px] bg-[var(--ds-bg-elevated)] p-2"
                  >
                    <div className="mb-1.5 flex items-center justify-between px-1.5">
                      <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
                        Background processes
                      </span>
                      <span className="font-mono text-[10px] text-[var(--ds-text-muted)]">
                        {runningCount > 0 ? `${runningCount} active` : backgroundProcesses.length}
                      </span>
                    </div>
                    <div className="flex max-h-[320px] flex-col gap-1.5 overflow-y-auto">
                      {backgroundProcesses.map((proc) => {
                        const isRunning = proc.status === "running";
                        const isBusy = bgBusyId === proc.id;
                        const isExpanded = expandedBgLogsId === proc.id;
                        const logText = bgLogsById[proc.id] ?? proc.tailPreview;
                        const statusLabel = isRunning
                          ? "Running"
                          : proc.status === "exited"
                            ? `Exit ${proc.exitCode ?? 0}`
                            : proc.status === "stopped"
                              ? "Stopped"
                              : `Failed (${proc.exitCode ?? -1})`;
                        return (
                          <div
                            key={proc.id}
                            data-testid={`bg-proc-${proc.id}`}
                            className="rounded-[8px] bg-[var(--ds-bg-surface)] px-2.5 py-2"
                          >
                            <div className="flex items-start justify-between gap-2">
                              <div className="min-w-0 flex-1">
                                <div className="truncate text-[11.5px] font-medium text-[var(--ds-text-primary)]">
                                  {proc.label}
                                </div>
                                <div className="mt-0.5 truncate font-mono text-[10px] text-[var(--ds-text-muted)]">
                                  {proc.command}
                                </div>
                              </div>
                              {!isRunning && (
                                <button
                                  type="button"
                                  data-testid={`bg-proc-dismiss-${proc.id}`}
                                  aria-label="Dismiss process"
                                  disabled={isBusy}
                                  onClick={() => {
                                    setBgBusyId(proc.id);
                                    void dismissBackgroundProcess(proc.id).finally(() =>
                                      setBgBusyId(null),
                                    );
                                  }}
                                  className="cursor-pointer rounded p-0.5 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                                >
                                  <X className="h-3 w-3" strokeWidth={1.7} />
                                </button>
                              )}
                            </div>
                            <div className="mt-2 flex items-center justify-between gap-1.5">
                              <span className="inline-flex items-center gap-1 text-[10px] text-[var(--ds-text-muted)]">
                                <span
                                  className={`h-1.5 w-1.5 rounded-full ${
                                    isRunning
                                      ? "animate-pulse bg-[var(--ds-text-primary)]"
                                      : "bg-[var(--ds-text-muted)]"
                                  }`}
                                />
                                {statusLabel}
                              </span>
                              <div className="flex items-center gap-1">
                                <button
                                  type="button"
                                  data-testid={`bg-proc-open-terminal-${proc.id}`}
                                  onClick={() => {
                                    setBgMenuOpen(false);
                                    openTerminalSplit(proc.id);
                                  }}
                                  className="cursor-pointer rounded-[6px] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                                >
                                  Open in Terminal
                                </button>
                                <button
                                  type="button"
                                  data-testid={`bg-proc-logs-btn-${proc.id}`}
                                  onClick={() => {
                                    if (isExpanded) {
                                      setExpandedBgLogsId(null);
                                      return;
                                    }
                                    setExpandedBgLogsId(proc.id);
                                    void getBackgroundProcessLogs(proc.id, 120).then((res) => {
                                      if (res) {
                                        setBgLogsById((prev) => ({ ...prev, [proc.id]: res.logs }));
                                      }
                                    });
                                  }}
                                  className="cursor-pointer rounded-[6px] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                                >
                                  {isExpanded ? "Hide logs" : "Logs"}
                                </button>
                                {isRunning && (
                                  <button
                                    type="button"
                                    data-testid={`bg-proc-stop-${proc.id}`}
                                    disabled={isBusy}
                                    onClick={() => {
                                      setBgBusyId(proc.id);
                                      void stopBackgroundProcess(proc.id).finally(() =>
                                        setBgBusyId(null),
                                      );
                                    }}
                                    className="cursor-pointer rounded-[6px] bg-[var(--ds-bg-inverted)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-50"
                                  >
                                    Stop
                                  </button>
                                )}
                              </div>
                            </div>
                            {isExpanded && (
                              <pre
                                data-testid={`bg-proc-logs-${proc.id}`}
                                className="ds-border mt-2 max-h-[140px] overflow-auto whitespace-pre-wrap break-all rounded-[6px] bg-[var(--ds-bg-canvas)] p-2 font-mono text-[10px] leading-relaxed text-[var(--ds-text-secondary)]"
                              >
                                {logText || "(no output yet)"}
                              </pre>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            );
          })()}
        {recoveryTasks.length > 0 && (
          <div ref={recoveryMenuRef} className="relative mr-1.5">
            <button
              type="button"
              data-testid="recovery-status-pill"
              aria-expanded={recoveryMenuOpen}
              onClick={() => setRecoveryMenuOpen((prev) => !prev)}
              className="ds-focus-ring flex cursor-pointer items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
            >
              <span
                className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                  recoveryTasks.some((t) => t.status === "resuming")
                    ? "animate-pulse bg-[var(--ds-text-primary)]"
                    : "bg-[var(--ds-text-muted)]"
                }`}
              />
              <RotateCcw
                className="h-3 w-3 shrink-0 text-[var(--ds-text-secondary)]"
                strokeWidth={1.6}
              />
              <span>
                {recoveryTasks.every((t) => t.status === "resuming")
                  ? `Resuming ${recoveryTasks.length}`
                  : `${recoveryTasks.length} interrupted`}
              </span>
            </button>
            {recoveryMenuOpen && (
              <div
                data-testid="recovery-popover"
                className="ds-menu ds-animate-popover absolute right-0 top-full z-40 mt-1.5 w-[310px] rounded-[12px] bg-[var(--ds-bg-elevated)] p-2"
              >
                <div className="mb-1.5 flex items-center justify-between px-1.5">
                  <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
                    Interrupted tasks
                  </span>
                  <span className="font-mono text-[10px] text-[var(--ds-text-muted)]">
                    {recoveryTasks.length}
                  </span>
                </div>
                <div className="flex max-h-[260px] flex-col gap-1.5 overflow-y-auto">
                  {recoveryTasks.map((task) => {
                    const isTaskBusy = recoveryBusyId === task.id;
                    const isResuming = task.status === "resuming";
                    return (
                      <div
                        key={task.id}
                        data-testid={`recovery-task-${task.id}`}
                        className="rounded-[8px] bg-[var(--ds-bg-surface)] px-2.5 py-2"
                      >
                        <div className="flex items-start justify-between gap-2">
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-[11.5px] font-medium text-[var(--ds-text-primary)]">
                              {task.sessionTitle}
                            </div>
                            <div className="mt-0.5 line-clamp-2 text-[11px] text-[var(--ds-text-secondary)]">
                              {task.reason ?? task.summary}
                            </div>
                          </div>
                          <button
                            type="button"
                            data-testid={`recovery-dismiss-${task.id}`}
                            aria-label="Dismiss interrupted task"
                            disabled={isTaskBusy}
                            onClick={() => {
                              setRecoveryBusyId(task.id);
                              void dismissRecoveryTask(task.id).finally(() =>
                                setRecoveryBusyId(null),
                              );
                            }}
                            className="cursor-pointer rounded p-0.5 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                          >
                            <X className="h-3 w-3" strokeWidth={1.7} />
                          </button>
                        </div>
                        <div className="mt-2 flex items-center justify-between gap-1.5">
                          <span className="inline-flex items-center gap-1 text-[10px] text-[var(--ds-text-muted)]">
                            <span
                              className={`h-1.5 w-1.5 rounded-full ${
                                isResuming
                                  ? "animate-pulse bg-[var(--ds-text-primary)]"
                                  : "bg-[var(--ds-text-muted)]"
                              }`}
                            />
                            {isResuming
                              ? "Resuming"
                              : task.status === "failed"
                                ? "Needs retry"
                                : "Awaiting confirm"}
                          </span>
                          <div className="flex items-center gap-1">
                            <button
                              type="button"
                              data-testid={`recovery-open-${task.id}`}
                              onClick={() => {
                                setRecoveryMenuOpen(false);
                                void selectProject(task.projectId).then(() =>
                                  selectSession(task.sessionId),
                                );
                              }}
                              className="cursor-pointer rounded-[6px] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                            >
                              Open
                            </button>
                            {!isResuming && (
                              <button
                                type="button"
                                data-testid={`recovery-resume-${task.id}`}
                                disabled={isTaskBusy}
                                onClick={() => {
                                  setRecoveryBusyId(task.id);
                                  void resumeRecoveryTask(task.id).finally(() =>
                                    setRecoveryBusyId(null),
                                  );
                                }}
                                className="cursor-pointer rounded-[6px] bg-[var(--ds-bg-inverted)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-50"
                              >
                                Resume
                              </button>
                            )}
                          </div>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}
          </div>
        )}
        {activeMainView === "chat" &&
          (() => {
            const relevantTerminals = terminals.filter(
              (t) =>
                t.projectId === activeProjectId &&
                (!activeSessionId || t.sessionId === activeSessionId || t.sessionId === null),
            );
            const hasAttention = relevantTerminals.some(
              (t) => t.lease.kind === "paused-for-input" || t.activity.kind === "awaiting-input",
            );
            const hasRunning = relevantTerminals.some(
              (t) => t.activity.kind === "running" || t.activity.kind === "alt-screen-tui",
            );
            return (
              <button
                type="button"
                data-testid="header-terminal-toggle-btn"
                aria-label={terminalSplitOpen ? "Hide terminal" : "Open terminal"}
                aria-pressed={terminalSplitOpen}
                title={
                  terminalSplitOpen
                    ? "Hide integrated terminal (Ctrl+`)"
                    : "Open integrated terminal (Ctrl+`)"
                }
                onClick={toggleTerminalSplit}
                className={`ds-focus-ring relative mr-0.5 inline-flex h-7 w-7 items-center justify-center rounded-[6px] transition-colors ${
                  terminalSplitOpen
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <Terminal className="h-3.5 w-3.5" strokeWidth={1.6} />
                {(hasAttention || hasRunning) && (
                  <span
                    aria-hidden="true"
                    data-testid="header-terminal-dot"
                    className={`absolute top-1 right-1 h-1.5 w-1.5 rounded-full ${
                      hasAttention
                        ? "bg-[var(--ds-status-orange)]"
                        : "animate-pulse bg-[var(--ds-status-green-mid)]"
                    }`}
                  />
                )}
              </button>
            );
          })()}

        {!isIntegrationsView && activeSession ? (
          <>
            {activeBrowserUrl !== null && (
              <div
                data-testid="browser-active-pill"
                title={`Active browser session: ${activeBrowserUrl}`}
                className={`mr-1.5 flex items-center gap-0.5 rounded-full py-0.5 pr-1 pl-1.5 text-[11px] transition-colors ${
                  browserSplitOpen
                    ? "bg-[var(--ds-bg-active)]"
                    : "bg-[var(--ds-bg-recessed)] hover:bg-[var(--ds-bg-hover)]"
                }`}
              >
                <button
                  type="button"
                  data-testid="browser-split-toggle-btn"
                  aria-pressed={browserSplitOpen}
                  title={
                    browserSplitOpen
                      ? "Hide live browser split view"
                      : "Show live browser split view"
                  }
                  onClick={toggleBrowserSplit}
                  className="ds-focus-ring flex cursor-pointer items-center gap-1.5 rounded-full px-1 py-0.5 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:opacity-85"
                >
                  <span className="h-2 w-2 shrink-0 rounded-full bg-[var(--ds-status-green-mid)]" />
                  <Globe
                    className="h-3 w-3 shrink-0 text-[var(--ds-text-secondary)]"
                    strokeWidth={1.6}
                  />
                  <span>Browser</span>
                </button>
                <button
                  type="button"
                  data-testid="browser-close-btn"
                  aria-label="Close session browser"
                  title="Close browser and remove ephemeral profile"
                  onClick={() => void closeSessionBrowser(activeSession.id)}
                  className="cursor-pointer rounded-full p-0.5 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <X className="h-3 w-3" strokeWidth={1.75} />
                </button>
              </div>
            )}
            {activeWorktreeId && (
              <div
                data-testid="worktree-header-bar"
                className="mr-1.5 flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[11px]"
              >
                <GitBranch className="h-3 w-3 shrink-0 text-[var(--ds-accent)]" strokeWidth={1.6} />
                <span
                  title={activeSession.worktreeBranch ?? "Isolated worktree"}
                  className="max-w-[110px] truncate font-mono text-[10.5px] text-[var(--ds-text-primary)]"
                >
                  {(activeSession.worktreeBranch ?? "worktree").replace(/^seri\//, "")}
                </span>
                {activeWorktreeStatus && (
                  <span className="hidden font-mono text-[10px] text-[var(--ds-text-muted)] sm:inline">
                    <span className="text-[var(--ds-diff-add-text)]">
                      +{activeWorktreeStatus.insertions}
                    </span>{" "}
                    <span className="text-[var(--ds-diff-del-text)]">
                      -{activeWorktreeStatus.deletions}
                    </span>
                  </span>
                )}
                {worktreeNotice ? (
                  <span
                    data-testid="worktree-action-notice"
                    className="font-mono text-[10px] text-[var(--ds-success-text)]"
                  >
                    {worktreeNotice}
                  </span>
                ) : (
                  <>
                    <button
                      type="button"
                      data-testid="worktree-apply-btn"
                      disabled={worktreeBusy || isStreaming}
                      title="Merge worktree changes into base branch"
                      onClick={() => void handleApplyWorktree()}
                      className="rounded-[4px] px-1.5 py-0.5 text-[10.5px] font-medium text-[var(--ds-success-text)] transition-colors hover:bg-[var(--ds-bg-hover)] disabled:opacity-40"
                    >
                      Apply
                    </button>
                    <button
                      type="button"
                      data-testid="worktree-discard-btn"
                      disabled={worktreeBusy || isStreaming}
                      title="Delete isolated worktree and branch"
                      onClick={() => setDiscardWorktreeOpen(true)}
                      className="rounded-[4px] px-1.5 py-0.5 text-[10.5px] font-medium text-[var(--ds-danger-text)] transition-colors hover:bg-[var(--ds-bg-hover)] disabled:opacity-40"
                    >
                      Discard
                    </button>
                  </>
                )}
              </div>
            )}

            {compactStatus && (
              <span
                data-testid="compact-status"
                className="mr-1 font-mono text-[10.5px] text-[var(--ds-text-secondary)]"
              >
                {compactStatus}
              </span>
            )}
            {exportStatus && (
              <span
                data-testid="export-md-status"
                className="mr-1 inline-flex items-center gap-1 font-mono text-[10.5px] text-[var(--ds-success-text)]"
              >
                <Check className="h-3 w-3" strokeWidth={1.75} />
                <span>{exportStatus}</span>
              </span>
            )}
            {blueprintStatus && (
              <span
                data-testid="blueprint-saved-status"
                className="mr-1 inline-flex items-center gap-1 font-mono text-[10.5px] text-[var(--ds-success-text)]"
              >
                <Check className="h-3 w-3" strokeWidth={1.75} />
                <span>{blueprintStatus}</span>
              </span>
            )}

            <div
              data-testid="context-usage-bar"
              title={`Estimated context window: ${estimatedTokens.toLocaleString()} / ${contextWindow.toLocaleString()} tokens (${usagePercent}%)`}
              className="mr-1 hidden items-center gap-1.5 md:flex"
            >
              <span className="font-mono text-[10px] text-[var(--ds-text-muted)]">
                {formatTokenCount(estimatedTokens)} / {formatTokenCount(contextWindow)}
              </span>
              <div className="h-1 w-10 overflow-hidden rounded-full bg-[var(--ds-bg-hover)]">
                <div
                  className="h-full transition-[width,background-color]"
                  style={{
                    width: `${usagePercent}%`,
                    backgroundColor:
                      usagePercent >= 80 ? "var(--ds-status-orange)" : "var(--ds-text-muted)",
                  }}
                />
              </div>
            </div>

            {(splitSessionId || splitCandidate) && (
              <button
                type="button"
                data-testid="toggle-split-view-btn"
                aria-label={splitSessionId ? "Close split view" : "Open split view"}
                title={splitSessionId ? "Close split view" : "Split view with another session"}
                onClick={() => {
                  if (splitSessionId) {
                    void setSplitSessionId(null);
                  } else if (splitCandidate) {
                    void setSplitSessionId(splitCandidate.id);
                  }
                }}
                className={`ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] transition-colors ${
                  splitSessionId
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <Columns2 className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>
            )}

            <button
              type="button"
              data-testid="header-checkpoints-btn"
              aria-label="Checkpoints"
              title="Inspect checkpoints and undo file changes"
              onClick={toggleCheckpointsOpen}
              className={`ds-focus-ring relative inline-flex h-7 items-center gap-1 rounded-[6px] px-1.5 text-[11px] transition-colors ${
                checkpointsOpen
                  ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                  : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <History className="h-3.5 w-3.5" strokeWidth={1.6} />
              {checkpointCount > 0 && (
                <span className="font-mono text-[10px] text-[var(--ds-text-secondary)]">
                  {checkpointCount}
                </span>
              )}
            </button>

            <div ref={actionsMenuRef} className="relative">
              <button
                type="button"
                data-testid="session-actions-menu-btn"
                aria-label="Conversation actions"
                aria-expanded={actionsMenuOpen}
                aria-haspopup="menu"
                title="Conversation actions"
                onClick={() => setActionsMenuOpen((prev) => !prev)}
                className={`ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] transition-colors ${
                  actionsMenuOpen
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <MoreVertical className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>

              {actionsMenuOpen && (
                <div
                  role="menu"
                  className="ds-menu ds-animate-popover absolute top-8 right-0 z-40 w-44 rounded-[12px] bg-[var(--ds-bg-elevated)] p-1"
                >
                  <button
                    type="button"
                    role="menuitem"
                    data-testid="session-agent-config-btn"
                    onClick={openRoleConfigModal}
                    className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  >
                    <AtSign className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                    <span>Session Role &amp; Handle</span>
                  </button>

                  {rootIntegrationParent && !rootIntegrationParent.title.startsWith("Swarm · ") && (
                    <button
                      type="button"
                      role="menuitem"
                      data-testid="save-tree-blueprint-btn"
                      onClick={openSaveBlueprintModal}
                      className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <Layers
                        className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                        strokeWidth={1.5}
                      />
                      <span>Save Tree as Blueprint</span>
                    </button>
                  )}

                  <button
                    type="button"
                    role="menuitem"
                    data-testid="automate-session-btn"
                    onClick={() => {
                      setActionsMenuOpen(false);
                      openCreateAutomationModal({
                        initialPrompt: activeSession ? activeSession.title : "",
                      });
                    }}
                    className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  >
                    <Clock className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={1.5} />
                    <span>Automate this task…</span>
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    data-testid="compile-reflex-btn"
                    disabled={isStreaming || messageCount === 0}
                    onClick={() => {
                      setActionsMenuOpen(false);
                      if (activeSession) {
                        void compileSessionToReflex(activeSession.id);
                      }
                    }}
                    className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-40"
                  >
                    <Zap
                      className="h-3.5 w-3.5 text-[var(--ds-status-green-mid)]"
                      strokeWidth={1.5}
                    />
                    <span>Compile to Reflex</span>
                  </button>

                  <button
                    type="button"
                    role="menuitem"
                    data-testid="compact-btn"
                    disabled={isStreaming || isCompacting || messageCount === 0}
                    onClick={() => void handleCompact()}
                    className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-40"
                  >
                    <Minimize2
                      className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                      strokeWidth={1.5}
                    />
                    <span>{isCompacting ? "Compacting…" : "Compact"}</span>
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    data-testid="header-fork-btn"
                    disabled={isStreaming || messageCount === 0}
                    onClick={() => void handleForkLatest()}
                    className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-40"
                  >
                    <GitFork
                      className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                      strokeWidth={1.5}
                    />
                    <span>Fork conversation</span>
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    data-testid="export-md-btn"
                    disabled={messageCount === 0}
                    onClick={() => void handleExportMarkdown()}
                    className="flex w-full items-center gap-2 rounded-[6px] px-2.5 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-40"
                  >
                    <Download
                      className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                      strokeWidth={1.5}
                    />
                    <span>Export Markdown</span>
                  </button>
                </div>
              )}
            </div>
          </>
        ) : (
          <button
            type="button"
            onClick={() => openSettings("projects")}
            title="Manage projects in Settings"
            className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <Settings className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        )}

        {runtimeMode !== "remote" && (
          <>
            <button
              type="button"
              data-testid="quick-capture-trigger-btn"
              aria-label="Quick Capture (Alt+Space)"
              title="Quick Capture (Alt+Space)"
              onClick={toggleQuickOverlayOpen}
              className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Sparkles className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>

            <div className="mx-1 h-3.5 w-px bg-[var(--ds-border-color)]" aria-hidden="true" />

            <button
              type="button"
              data-testid="window-minimize-btn"
              aria-label="Minimize window"
              onClick={() => void handleMinimize()}
              className="ds-focus-ring inline-flex h-7 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <Minus className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>

            <button
              type="button"
              data-testid="window-maximize-btn"
              aria-label={isMaximized ? "Restore window" : "Maximize window"}
              onClick={() => void handleToggleMaximize()}
              className="ds-focus-ring inline-flex h-7 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              {isMaximized ? (
                <Copy className="h-3 w-3" strokeWidth={1.6} />
              ) : (
                <Square className="h-3 w-3" strokeWidth={1.6} />
              )}
            </button>

            <button
              type="button"
              data-testid="window-close-btn"
              aria-label="Close window"
              onClick={() => void handleClose()}
              className="ds-focus-ring inline-flex h-7 w-8 items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-danger-solid)] hover:text-[var(--ds-on-danger)]"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>
          </>
        )}
      </div>

      <Modal
        open={roleModalOpen && Boolean(activeSession)}
        onClose={() => setRoleModalOpen(false)}
        ariaLabel="Session role and handle"
        testId="session-agent-config-modal"
        portal
        className="max-w-md"
      >
        <form onSubmit={(e) => void handleSaveRoleConfig(e)} className="flex flex-col gap-4 p-5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <AtSign className="h-4 w-4 text-[var(--ds-text-secondary)]" strokeWidth={1.6} />
              <h2 className="text-[14px] font-medium tracking-[-0.02em] text-[var(--ds-text-primary)]">
                Session Role &amp; Handle
              </h2>
            </div>
            <button
              type="button"
              aria-label="Close"
              onClick={() => setRoleModalOpen(false)}
              className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>
          </div>

          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
              Handle (optional)
            </span>
            <input
              type="text"
              data-testid="session-config-handle-input"
              placeholder="reviewer (leave blank for none)"
              value={roleHandleDraft}
              onChange={(e) => setRoleHandleDraft(e.target.value)}
              className="ds-input h-8 px-2.5 font-mono text-[12.5px]"
            />
          </label>

          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
              Role Prompt (optional)
            </span>
            <textarea
              rows={3}
              data-testid="session-config-prompt-input"
              placeholder="Persistent instructions applied to turns in this chat..."
              value={rolePromptDraft}
              onChange={(e) => setRolePromptDraft(e.target.value)}
              className="ds-input px-2.5 py-2 text-[12.5px]"
            />
          </label>

          {roleError && <p className="text-[11.5px] text-[var(--ds-danger-text)]">{roleError}</p>}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={() => setRoleModalOpen(false)}
              className="ds-focus-ring h-8 rounded-[6px] px-3 text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={roleSaving}
              data-testid="session-config-save-btn"
              className="ds-focus-ring h-8 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
            >
              {roleSaving ? "Saving..." : "Save"}
            </button>
          </div>
        </form>
      </Modal>
      <Modal
        open={blueprintModalOpen && Boolean(rootIntegrationParent)}
        onClose={() => setBlueprintModalOpen(false)}
        ariaLabel="Save tree as blueprint"
        testId="save-blueprint-modal"
        portal
        className="max-w-md"
      >
        <form onSubmit={(e) => void handleSaveBlueprint(e)} className="flex flex-col gap-4 p-5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Layers className="h-4 w-4 text-[var(--ds-text-secondary)]" strokeWidth={1.6} />
              <h2 className="text-[14px] font-medium tracking-[-0.02em] text-[var(--ds-text-primary)]">
                Save Tree as Blueprint
              </h2>
            </div>
            <button
              type="button"
              aria-label="Close"
              onClick={() => setBlueprintModalOpen(false)}
              className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>
          </div>

          <p className="text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
            Reuse this parent agent setup, subscription routing, and attached integration sub-chats
            in any project with one click.
          </p>

          {rootIntegrationParent && (
            <div
              data-testid="save-blueprint-preview"
              className="flex flex-col gap-2 rounded-[10px] bg-[var(--ds-bg-recessed)] p-3"
            >
              <div className="flex flex-wrap items-center gap-1.5 text-[12px] font-medium text-[var(--ds-text-primary)]">
                {rootIntegrationParent.agentName && (
                  <span className="font-mono text-[11px] text-[var(--ds-accent)]">
                    @{rootIntegrationParent.agentName}
                  </span>
                )}
                <span className="truncate">{rootIntegrationParent.title}</span>
                {rootIntegrationParent.workspaceMode === "worktree" && (
                  <span className="rounded-[4px] bg-[var(--ds-bg-hover)] px-1.5 py-0.5 font-mono text-[9.5px] font-normal text-[var(--ds-text-secondary)]">
                    worktree
                  </span>
                )}
                {rootIntegrationParent.modelId && (
                  <span className="rounded-[4px] bg-[var(--ds-bg-hover)] px-1.5 py-0.5 font-mono text-[9.5px] font-normal text-[var(--ds-text-muted)]">
                    {rootIntegrationParent.modelId}
                  </span>
                )}
              </div>
              {attachedIntegrationChildren.length > 0 ? (
                <div className="flex flex-wrap items-center gap-1.5">
                  {attachedIntegrationChildren.map((child) => {
                    const meta = child.integrationThread;
                    if (!meta) return null;
                    return (
                      <span
                        key={child.id}
                        className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2 py-1 text-[11px] text-[var(--ds-text-secondary)]"
                      >
                        <ConnectorIcon
                          iconKey={meta.connectorId}
                          variant="brand"
                          className="h-3 w-3 shrink-0"
                        />
                        <span className="max-w-[120px] truncate">{child.title}</span>
                        {meta.readOnly && (
                          <span className="font-mono text-[9.5px] text-[var(--ds-text-muted)]">
                            RO
                          </span>
                        )}
                        {meta.watchIntervalMins != null && (
                          <span className="font-mono text-[9.5px] text-[var(--ds-status-purple)]">
                            {meta.watchIntervalMins}m
                          </span>
                        )}
                        {!meta.routeInherited && (
                          <span className="font-mono text-[9.5px] text-[var(--ds-accent)]">
                            Pinned
                          </span>
                        )}
                      </span>
                    );
                  })}
                </div>
              ) : (
                <span className="text-[11px] text-[var(--ds-text-muted)]">
                  Parent session only (no attached integration children).
                </span>
              )}
            </div>
          )}

          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
              Blueprint name
            </span>
            <input
              type="text"
              data-testid="save-blueprint-name-input"
              placeholder="Incident Room"
              value={blueprintNameDraft}
              onChange={(e) => setBlueprintNameDraft(e.target.value)}
              className="ds-input h-8 px-2.5 text-[12.5px]"
            />
          </label>

          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
              Description (optional)
            </span>
            <input
              type="text"
              data-testid="save-blueprint-desc-input"
              placeholder="Triage alerts + Slack war room + Sentry watch"
              value={blueprintDescDraft}
              onChange={(e) => setBlueprintDescDraft(e.target.value)}
              className="ds-input h-8 px-2.5 text-[12.5px]"
            />
          </label>

          {blueprintError && (
            <p className="text-[11.5px] text-[var(--ds-danger-text)]">{blueprintError}</p>
          )}

          <div className="flex items-center justify-end gap-2 pt-1">
            <button
              type="button"
              onClick={() => setBlueprintModalOpen(false)}
              className="ds-focus-ring h-8 rounded-[6px] px-3 text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={blueprintSaving}
              data-testid="save-blueprint-confirm-btn"
              className="ds-focus-ring h-8 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
            >
              {blueprintSaving ? "Saving..." : "Save Blueprint"}
            </button>
          </div>
        </form>
      </Modal>
      <ConfirmDialog
        open={discardWorktreeOpen && Boolean(activeWorktreeId)}
        testId="discard-worktree-dialog"
        title="Discard Worktree"
        description={`Are you sure you want to discard "${activeSession?.worktreeBranch ?? "worktree"}"? Unapplied changes in this isolated worktree and branch will be lost. This action cannot be undone.`}
        confirmLabel="Discard"
        confirmAriaLabel={`Confirm discard ${activeSession?.worktreeBranch ?? "worktree"}`}
        busy={worktreeBusy}
        onCancel={() => setDiscardWorktreeOpen(false)}
        onConfirm={handleDiscardWorktree}
      />
    </header>
  );
});
