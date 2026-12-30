import {
  Activity,
  Bot,
  Check,
  ChevronDown,
  Clock,
  Cpu,
  Download,
  Folder,
  GitPullRequest,
  Globe,
  History,
  Infinity as InfinityIcon,
  Layers,
  LayoutGrid,
  type LucideIcon,
  MessageSquare,
  MessageSquarePlus,
  Mic,
  Network,
  RotateCcw,
  Settings,
  Shield,
  SlidersHorizontal,
  Sparkles,
  Swords,
  Terminal,
  Wrench,
  Zap,
} from "lucide-react";
import {
  type KeyboardEvent as ReactKeyboardEvent,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { MessageSearchHit } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";
import { RelativeTime } from "../../lib/relativeTime";
import { type SearchModalCategory, useAppSelector } from "../../stores/appStore";
import {
  formatAccountRoutePill,
  formatShortRouteBadge,
  getAvailableCatalogModels,
  modelKey,
  routePillClassName,
  subscriptionServiceName,
  toSelectedModel,
} from "../chat/chatModels";

type PaletteGroup = "Conversations" | "History" | "Projects" | "Actions" | "Models" | "Settings";

interface PaletteItem {
  id: string;
  group: PaletteGroup;
  label: string;
  subtitle?: string;
  projectLabel?: string;
  badge?: string;
  timestampMs?: number;
  isWorking?: boolean;
  isWaitingApproval?: boolean;
  routePill?: {
    label: string;
    className: string;
  };
  keywords: string;
  icon: LucideIcon;
  onSelect: () => void;
}

const GROUP_ORDER: readonly PaletteGroup[] = [
  "Conversations",
  "History",
  "Actions",
  "Projects",
  "Models",
  "Settings",
];

const CATEGORY_OPTIONS: readonly { id: SearchModalCategory; label: string; placeholder: string }[] =
  [
    {
      id: "all",
      label: "All",
      placeholder: "Search conversations, projects, commands, or models...",
    },
    { id: "conversations", label: "Conversations", placeholder: "Search for conversations..." },
    { id: "projects", label: "Projects", placeholder: "Search for projects..." },
    { id: "commands", label: "Commands", placeholder: "Search for commands or models..." },
    { id: "settings", label: "Settings", placeholder: "Search settings..." },
  ];

function sanitizeIdSegment(value: string): string {
  return value.replace(/[^a-zA-Z0-9._-]/g, "-");
}

function matchesQuery(item: PaletteItem, normalizedQuery: string): boolean {
  if (normalizedQuery.length === 0) {
    return true;
  }
  const haystack =
    `${item.label} ${item.subtitle ?? ""} ${item.projectLabel ?? ""} ${item.keywords}`.toLowerCase();
  return normalizedQuery
    .split(/\s+/)
    .filter(Boolean)
    .every((token) => haystack.includes(token));
}

function groupAllowedInCategory(group: PaletteGroup, category: SearchModalCategory): boolean {
  switch (category) {
    case "all":
      return true;
    case "conversations":
      return group === "Conversations" || group === "History";
    case "projects":
      return group === "Projects";
    case "commands":
      return group === "Actions" || group === "Models";
    case "settings":
      return group === "Settings";
  }
}

export function CommandPalette() {
  const open = useAppSelector((s) => s.commandPaletteOpen);
  const category = useAppSelector((s) => s.commandPaletteCategory);
  const projects = useAppSelector((s) => s.projects);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeStreamingSessionIds = useAppSelector((s) => s.activeStreamingSessionIds);
  const activePendingInterruptSessionIds = useAppSelector(
    (s) => s.activePendingInterruptSessionIds,
  );
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const checkpointsBySession = useAppSelector((s) => s.checkpointsBySession);
  const planMode = useAppSelector((s) => s.planMode);
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const selectedModel = useAppSelector((s) => s.selectedModel);

  const setCommandPaletteOpen = useAppSelector((s) => s.setCommandPaletteOpen);
  const setCommandPaletteCategory = useAppSelector((s) => s.setCommandPaletteCategory);
  const startNewConversation = useAppSelector((s) => s.startNewConversation);
  const setNewAgentModalOpen = useAppSelector((s) => s.setNewAgentModalOpen);
  const togglePlanMode = useAppSelector((s) => s.togglePlanMode);
  const undoLastCheckpoint = useAppSelector((s) => s.undoLastCheckpoint);
  const openSettings = useAppSelector((s) => s.openSettings);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);
  const openArena = useAppSelector((s) => s.openArena);
  const openPersistent = useAppSelector((s) => s.openPersistent);
  const openSwarm = useAppSelector((s) => s.openSwarm);
  const openReflexes = useAppSelector((s) => s.openReflexes);
  const openAutomationsHub = useAppSelector((s) => s.openAutomationsHub);
  const openCreateAutomationModal = useAppSelector((s) => s.openCreateAutomationModal);
  const toggleTerminalSplit = useAppSelector((s) => s.toggleTerminalSplit);
  const createUserTerminal = useAppSelector((s) => s.createUserTerminal);
  const terminalSplitOpen = useAppSelector((s) => s.terminalSplitOpen);
  const openEvolveModal = useAppSelector((s) => s.openEvolveModal);
  const checkForUpdates = useAppSelector((s) => s.checkForUpdates);
  const selectProject = useAppSelector((s) => s.selectProject);
  const selectSession = useAppSelector((s) => s.selectSession);
  const setSelectedModel = useAppSelector((s) => s.setSelectedModel);
  const searchSessions = useAppSelector((s) => s.searchSessions);

  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [historyHits, setHistoryHits] = useState<MessageSearchHit[]>([]);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [categoryMenuOpen, setCategoryMenuOpen] = useState(false);

  const inputRef = useRef<HTMLInputElement>(null);
  const categoryMenuRef = useRef<HTMLDivElement>(null);
  const searchSeqRef = useRef(0);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setSelectedIndex(0);
      setHistoryHits([]);
      setHistoryLoading(false);
      setCategoryMenuOpen(false);
      return;
    }
    inputRef.current?.focus();
  }, [open]);

  useEffect(() => {
    if (!categoryMenuOpen) {
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      if (
        categoryMenuRef.current &&
        event.target instanceof Node &&
        !categoryMenuRef.current.contains(event.target)
      ) {
        setCategoryMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
    };
  }, [categoryMenuOpen]);

  useEffect(() => {
    if (!open) {
      return;
    }
    const handleCaptureKeyDown = (event: KeyboardEvent) => {
      if (event.isComposing || event.keyCode === 229) {
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        if (categoryMenuOpen) {
          setCategoryMenuOpen(false);
        } else {
          setCommandPaletteOpen(false);
        }
      }
    };
    window.addEventListener("keydown", handleCaptureKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleCaptureKeyDown, true);
    };
  }, [categoryMenuOpen, open, setCommandPaletteOpen]);

  useEffect(() => {
    if (!open || (category !== "all" && category !== "conversations")) {
      setHistoryHits([]);
      setHistoryLoading(false);
      return;
    }
    const trimmed = query.trim();
    searchSeqRef.current += 1;
    const seq = searchSeqRef.current;

    if (trimmed.length < 2) {
      setHistoryHits([]);
      setHistoryLoading(false);
      return;
    }

    setHistoryLoading(true);
    const timer = window.setTimeout(() => {
      void searchSessions(trimmed, null, 12)
        .then((hits) => {
          if (searchSeqRef.current === seq) {
            setHistoryHits(hits);
            setHistoryLoading(false);
          }
        })
        .catch(() => {
          if (searchSeqRef.current === seq) {
            setHistoryHits([]);
            setHistoryLoading(false);
          }
        });
    }, 120);

    return () => {
      window.clearTimeout(timer);
    };
  }, [category, open, query, searchSessions]);

  const availableModels = useMemo(() => {
    if (!open) return [];
    return getAvailableCatalogModels(
      catalogModels,
      providerStatuses,
      subscriptionsOverview,
      credentialAccounts,
      localDiscoveries,
    );
  }, [
    open,
    catalogModels,
    providerStatuses,
    subscriptionsOverview,
    credentialAccounts,
    localDiscoveries,
  ]);

  const projectNamesById = useMemo(() => new Map(projects.map((p) => [p.id, p.name])), [projects]);

  const activeCheckpoints = activeSessionId ? (checkpointsBySession[activeSessionId] ?? []) : [];
  const hasUndoableCheckpoint = activeCheckpoints.some((cp) => cp.kind === "mutation");

  const flatItems = useMemo(() => {
    if (!open) return [];
    const normalized = query.trim().toLowerCase();

    const allSessions = Object.values(sessionsByProject)
      .flat()
      .sort((a, b) => b.updatedAtMs - a.updatedAtMs);

    const conversationItems: PaletteItem[] = allSessions.map((session) => {
      const projectName = projectNamesById.get(session.projectId);
      const isWorkspace = session.projectId !== GENERAL_PROJECT_ID && Boolean(projectName);
      return {
        id: `conversation-${sanitizeIdSegment(session.id)}`,
        group: "Conversations",
        label: session.title,
        projectLabel: isWorkspace ? projectName : undefined,
        timestampMs: session.updatedAtMs,
        isWorking: Boolean(activeStreamingSessionIds[session.id]),
        isWaitingApproval: Boolean(activePendingInterruptSessionIds[session.id]),
        keywords: `conversation chat session ${session.title} ${projectName ?? ""}`,
        icon: MessageSquare,
        onSelect: () => {
          void selectSession(session.id, session.projectId);
        },
      };
    });

    const actions: PaletteItem[] = [
      {
        id: "action-new-chat",
        group: "Actions",
        label: "New Chat",
        subtitle: "Start a fresh conversation in the current project",
        keywords: "new session chat conversation",
        icon: MessageSquarePlus,
        onSelect: () => {
          void startNewConversation();
        },
      },
      {
        id: "action-new-agent-session",
        group: "Actions",
        label: "New Agent Session",
        subtitle: "Create a specialist chat with custom handle, role prompt, or Git worktree",
        keywords: "agent session handle role worktree specialist",
        icon: Bot,
        onSelect: () => {
          setNewAgentModalOpen(true);
        },
      },
      {
        id: "action-open-arena",
        group: "Actions",
        label: "Arena",
        subtitle: "Race multiple models in parallel and combine the best diff",
        keywords: "arena race compare models bakeoff graft",
        icon: Swords,
        onSelect: () => {
          openArena("");
        },
      },
      {
        id: "action-open-persistent",
        group: "Actions",
        label: "Persistent",
        subtitle: "Run an autonomous multi-cycle goal with verification and self-audit",
        keywords: "persistent autonomous cycles long horizon loop",
        icon: InfinityIcon,
        onSelect: () => {
          openPersistent("");
        },
      },
      {
        id: "action-open-swarm",
        group: "Actions",
        label: "Swarm",
        subtitle: "Split a multi-part task across parallel coordinated workers",
        keywords: "swarm parallel workers coordinator multi-agent",
        icon: Network,
        onSelect: () => {
          openSwarm("");
        },
      },
      {
        id: "action-open-automations",
        group: "Actions",
        label: "Open Automations",
        subtitle: "View, test, and manage your scheduled background automations",
        keywords: "automations schedules cron recurring hub background",
        icon: Clock,
        onSelect: () => {
          openAutomationsHub();
        },
      },
      {
        id: "action-new-automation",
        group: "Actions",
        label: "New Automation",
        subtitle: "Describe a recurring task in plain language or pick a template",
        keywords: "new automation create schedule recurring cron template",
        icon: Sparkles,
        onSelect: () => {
          openAutomationsHub();
          openCreateAutomationModal();
        },
      },
      {
        id: "action-open-reflexes",
        group: "Actions",
        label: "Reflexes",
        subtitle: "Open and run compiled 0-token deterministic procedures",
        keywords: "reflex reflexes 0-token procedure macro",
        icon: Zap,
        onSelect: () => {
          openReflexes();
        },
      },
      {
        id: "action-open-integrations",
        group: "Actions",
        label: "Integrations",
        subtitle: "Browse connectors, chat bridges, custom MCP servers, and plugins",
        keywords:
          "integrations connectors plugins custom mcp registry slack telegram whatsapp discord linear github notion vercel cloudflare supabase",
        icon: LayoutGrid,
        onSelect: () => {
          openIntegrations({ tab: "catalog" });
        },
      },
      {
        id: "action-open-evolve",
        group: "Actions",
        label: "Evolve",
        subtitle: "Evolve global harness policy from past session trajectories",
        keywords: "evolve self-evolve policy harness optimize",
        icon: Sparkles,
        onSelect: () => {
          openEvolveModal();
        },
      },
      {
        id: "action-toggle-terminal",
        group: "Actions",
        label: terminalSplitOpen ? "Hide Terminal" : "Toggle Terminal",
        subtitle: "Open or hide the integrated right-split native terminal (Ctrl+`)",
        badge: terminalSplitOpen ? "OPEN" : undefined,
        keywords: "terminal shell pty console bash powershell zsh ctrl+`",
        icon: Terminal,
        onSelect: () => {
          toggleTerminalSplit();
        },
      },
      {
        id: "action-new-terminal-tab",
        group: "Actions",
        label: "New Terminal Tab",
        subtitle: "Open a new OS shell tab in the right split pane (Ctrl+Shift+`)",
        keywords: "terminal new shell tab pty console",
        icon: Terminal,
        onSelect: () => {
          void createUserTerminal();
        },
      },
      {
        id: "action-toggle-plan-mode",
        group: "Actions",
        label: "Toggle Plan Mode",
        subtitle: "Switch between read-only planning and execution",
        badge: planMode ? "ON" : "OFF",
        keywords: "plan mode readonly architect shift+p",
        icon: Sparkles,
        onSelect: () => {
          togglePlanMode();
        },
      },
      ...(activeSessionId && hasUndoableCheckpoint
        ? [
            {
              id: "action-undo-last-change",
              group: "Actions" as const,
              label: "Undo Last Change",
              subtitle: "Restore files to the previous mutation checkpoint",
              keywords: "undo checkpoint rollback restore revert",
              icon: RotateCcw,
              onSelect: () => {
                void undoLastCheckpoint(activeSessionId);
              },
            },
          ]
        : []),
      {
        id: "action-open-settings",
        group: "Actions",
        label: "Open Settings",
        subtitle: "Configure appearance, models, permissions, and extensions",
        keywords: "settings preferences configuration",
        icon: Settings,
        onSelect: () => {
          openSettings("general");
        },
      },
      {
        id: "action-terminal-settings",
        group: "Actions",
        label: "Terminal Settings",
        subtitle: "Configure OS shells, clean profile mode, WSL, and OS containment",
        keywords: "terminal settings shell profile pty wsl containment sandbox",
        icon: Terminal,
        onSelect: () => {
          openSettings("extensions", "terminal");
        },
      },
      {
        id: "action-voice-settings",
        group: "Actions",
        label: "Voice Input Settings",
        subtitle: "Configure offline Whisper models, microphone, language, and dictation shortcut",
        keywords: "voice microphone whisper speech dictation transcribe stt audio",
        icon: Mic,
        onSelect: () => {
          openSettings("extensions", "voice");
        },
      },
      {
        id: "action-check-updates",
        group: "Actions",
        label: "Check for Updates",
        subtitle: "Check signed releases for a newer Seri Desktop version",
        keywords: "update upgrade version release",
        icon: Download,
        onSelect: () => {
          openSettings("general");
          void checkForUpdates();
        },
      },
    ];

    const settingsItems: PaletteItem[] = [
      {
        id: "settings-general",
        group: "Settings",
        label: "General",
        subtitle: "Appearance, notifications, tray, shortcut, and updates",
        keywords: "settings general theme appearance tray shortcut updates",
        icon: SlidersHorizontal,
        onSelect: () => openSettings("general"),
      },
      {
        id: "settings-projects",
        group: "Settings",
        label: "Projects",
        subtitle: "Manage workspace folders and archived projects",
        keywords: "settings projects workspaces folders",
        icon: Folder,
        onSelect: () => openSettings("projects"),
      },
      {
        id: "settings-models",
        group: "Settings",
        label: "Models & Accounts",
        subtitle: "API keys, subscriptions, local endpoints, and model catalog",
        keywords: "settings models providers api keys subscriptions oauth local ollama catalog",
        icon: Layers,
        onSelect: () => openSettings("models"),
      },
      {
        id: "settings-permissions",
        group: "Settings",
        label: "Permissions",
        subtitle: "Approval modes, category rules, shell allowlist, and deny globs",
        keywords: "settings permissions security policy ask auto turbo read-only",
        icon: Shield,
        onSelect: () => openSettings("permissions"),
      },
      {
        id: "settings-review",
        group: "Settings",
        label: "Self-Evolve",
        subtitle: "Pending review inbox, policy versions, memory, and skills",
        badge: pendingReviewCount > 0 ? String(pendingReviewCount) : undefined,
        keywords: "settings self-evolve pending review memory skills policy archivist",
        icon: GitPullRequest,
        onSelect: () => openSettings("review"),
      },
      {
        id: "settings-automations",
        group: "Settings",
        label: "Automations Preferences",
        subtitle: "Background execution preferences and 0-token compiled Reflexes",
        keywords: "settings automations preferences schedules cron interval reflexes tray",
        icon: Clock,
        onSelect: () => openSettings("automations"),
      },
      {
        id: "settings-extensions",
        group: "Settings",
        label: "Tools",
        subtitle: "Code Intelligence (LSP), Browser, Search & Routing, Voice & Hooks Trust",
        keywords: "settings tools hooks trust lsp browser cdp web search routing voice whisper",
        icon: Wrench,
        onSelect: () => openSettings("extensions"),
      },
      {
        id: "settings-diagnostics",
        group: "Settings",
        label: "Diagnostics & Data",
        subtitle: "Health checks, storage GC, secret scrub, and trajectory telemetry",
        keywords: "settings diagnostics doctor health gc scrub vacuum sqlite telemetry",
        icon: Activity,
        onSelect: () => openSettings("diagnostics"),
      },
    ];

    const projectItems: PaletteItem[] = projects.map((project) => ({
      id: `project-${sanitizeIdSegment(project.id)}`,
      group: "Projects",
      label: project.name,
      subtitle:
        project.kind === "general"
          ? "Default workspace"
          : `${project.roots.length} folder${project.roots.length === 1 ? "" : "s"}`,
      badge: project.id === activeProjectId ? "Active" : undefined,
      keywords: `project workspace switch ${project.name} ${project.roots.join(" ")}`,
      icon: project.kind === "workspace" ? Folder : Globe,
      onSelect: () => {
        void selectProject(project.id);
      },
    }));

    const baseCounts = new Map<string, number>();
    for (const model of availableModels) {
      const base = `model-${sanitizeIdSegment(model.providerId)}-${sanitizeIdSegment(model.modelId)}`;
      baseCounts.set(base, (baseCounts.get(base) ?? 0) + 1);
    }
    const activeKey = selectedModel ? modelKey(selectedModel) : null;
    const modelItems: PaletteItem[] = availableModels.map((model) => {
      const base = `model-${sanitizeIdSegment(model.providerId)}-${sanitizeIdSegment(model.modelId)}`;
      const isDuplicate = (baseCounts.get(base) ?? 0) > 1;
      const id = isDuplicate
        ? `${base}-${model.credentialKind}-${sanitizeIdSegment(model.credentialId ?? "default")}`
        : base;
      const pillLabel = formatAccountRoutePill(model);
      const route = formatShortRouteBadge(
        model.providerId,
        model.credentialKind,
        model.accountLabel,
      );
      const serviceName =
        model.credentialKind === "subscription" ? subscriptionServiceName(model.providerId) : "";
      const kindKeywords =
        model.routeKind === "subscription"
          ? "sub subscription oauth"
          : model.routeKind === "api-key"
            ? "api api-key key byok"
            : "local offline";
      return {
        id,
        group: "Models",
        label: model.displayName,
        subtitle: `${route} · ${model.modelId}`,
        badge: activeKey === modelKey(model) ? "Active" : undefined,
        routePill: {
          label: pillLabel,
          className: routePillClassName(model.credentialKind),
        },
        keywords: `model switch ${model.displayName} ${model.modelId} ${model.providerId} ${serviceName} ${model.accountLabel ?? ""} ${pillLabel} ${route} ${kindKeywords}`,
        icon: Cpu,
        onSelect: () => {
          setSelectedModel(toSelectedModel(model));
        },
      };
    });

    const historyItems: PaletteItem[] = historyHits.map((hit) => {
      const projectName = projectNamesById.get(hit.projectId);
      const isWorkspace = hit.projectId !== GENERAL_PROJECT_ID && Boolean(projectName);
      return {
        id: `history-${sanitizeIdSegment(hit.sessionId)}-${hit.seq}`,
        group: "History",
        label: hit.sessionTitle,
        subtitle: hit.snippet,
        projectLabel: isWorkspace ? projectName : undefined,
        keywords: `${hit.sessionTitle} ${hit.snippet}`,
        icon: History,
        onSelect: () => {
          void selectSession(hit.sessionId, hit.projectId);
        },
      };
    });

    const orderedPools: PaletteItem[] = [
      ...(groupAllowedInCategory("Conversations", category)
        ? conversationItems.filter((item) => matchesQuery(item, normalized))
        : []),
      ...(groupAllowedInCategory("History", category) ? historyItems : []),
      ...(groupAllowedInCategory("Actions", category)
        ? actions.filter((item) => matchesQuery(item, normalized))
        : []),
      ...(groupAllowedInCategory("Projects", category)
        ? projectItems.filter((item) => matchesQuery(item, normalized))
        : []),
      ...(groupAllowedInCategory("Models", category)
        ? modelItems.filter((item) => matchesQuery(item, normalized))
        : []),
      ...(groupAllowedInCategory("Settings", category)
        ? settingsItems.filter((item) => matchesQuery(item, normalized))
        : []),
    ];

    return orderedPools;
  }, [
    activeProjectId,
    activeSessionId,
    availableModels,
    category,
    checkForUpdates,
    startNewConversation,
    hasUndoableCheckpoint,
    historyHits,
    open,
    openArena,
    openAutomationsHub,
    openCreateAutomationModal,
    openEvolveModal,
    openIntegrations,
    openPersistent,
    openReflexes,
    openSettings,
    openSwarm,
    activePendingInterruptSessionIds,
    pendingReviewCount,
    planMode,
    projectNamesById,
    projects,
    query,
    selectProject,
    selectSession,
    selectedModel,
    sessionsByProject,
    setNewAgentModalOpen,
    setSelectedModel,
    terminalSplitOpen,
    toggleTerminalSplit,
    createUserTerminal,
    activeStreamingSessionIds,
    togglePlanMode,
    undoLastCheckpoint,
  ]);

  const effectiveIndex = flatItems.length === 0 ? 0 : Math.min(selectedIndex, flatItems.length - 1);

  const runItem = (item: PaletteItem) => {
    setCommandPaletteOpen(false);
    item.onSelect();
  };

  const handleInputKeyDown = (event: ReactKeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing || event.keyCode === 229) {
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (flatItems.length > 0) {
        setSelectedIndex((prev) => (prev + 1) % flatItems.length);
      }
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (flatItems.length > 0) {
        setSelectedIndex((prev) => (prev - 1 + flatItems.length) % flatItems.length);
      }
    } else if (event.key === "Enter") {
      event.preventDefault();
      const target = flatItems[effectiveIndex];
      if (target) {
        runItem(target);
      }
    }
  };

  if (!open) {
    return null;
  }

  const activeCategoryMeta =
    CATEGORY_OPTIONS.find((opt) => opt.id === category) ?? CATEGORY_OPTIONS[0];
  const grouped = GROUP_ORDER.map((group) => ({
    group,
    items: flatItems.map((item, idx) => ({ item, idx })).filter(({ item }) => item.group === group),
  })).filter((section) => section.items.length > 0);
  const showGroupHeaders = grouped.length > 1 || category === "all";

  return (
    <div className="fixed inset-0 z-[60] flex items-start justify-center px-4 pt-[11vh]">
      <button
        type="button"
        aria-label="Close command palette"
        tabIndex={-1}
        onClick={() => setCommandPaletteOpen(false)}
        className="fixed inset-0 cursor-default bg-[var(--ds-backdrop)]"
      />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Search and command palette"
        data-testid="command-palette"
        className="ds-modal ds-animate-modal relative z-10 flex w-full max-w-[600px] flex-col overflow-visible rounded-[12px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
      >
        <div className="flex items-center gap-2.5 border-b border-[var(--ds-border-color)] px-3 py-2.5">
          <div ref={categoryMenuRef} className="relative shrink-0">
            <button
              type="button"
              data-testid="search-category-trigger"
              aria-haspopup="menu"
              aria-expanded={categoryMenuOpen}
              onClick={() => setCategoryMenuOpen((prev) => !prev)}
              className="ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-3 text-[12px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
            >
              <span>{activeCategoryMeta?.label ?? "All"}</span>
              <ChevronDown className="h-3 w-3 text-[var(--ds-text-muted)]" strokeWidth={1.75} />
            </button>

            {categoryMenuOpen && (
              <div
                role="menu"
                data-testid="search-category-menu"
                className="ds-menu ds-animate-popover absolute top-9 left-0 z-30 w-40 rounded-[12px] bg-[var(--ds-bg-elevated)] p-1"
              >
                {CATEGORY_OPTIONS.map((opt) => {
                  const selected = opt.id === category;
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      role="menuitem"
                      data-testid={`search-category-option-${opt.id}`}
                      onClick={() => {
                        setCommandPaletteCategory(opt.id);
                        setSelectedIndex(0);
                        setCategoryMenuOpen(false);
                        inputRef.current?.focus();
                      }}
                      className={`flex w-full items-center justify-between rounded-[6px] px-2.5 py-1.5 text-left text-[12.5px] transition-colors ${
                        selected
                          ? "bg-[var(--ds-bg-hover)] font-medium text-[var(--ds-text-primary)]"
                          : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      <span>{opt.label}</span>
                      {selected && (
                        <Check
                          className="h-3.5 w-3.5 text-[var(--ds-text-primary)]"
                          strokeWidth={1.75}
                        />
                      )}
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          <input
            ref={inputRef}
            type="text"
            value={query}
            data-testid="command-palette-input"
            aria-label="Search conversations, projects, commands, or settings"
            placeholder={activeCategoryMeta?.placeholder ?? "Search..."}
            onChange={(event) => {
              setQuery(event.target.value);
              setSelectedIndex(0);
            }}
            onKeyDown={handleInputKeyDown}
            className="h-7 min-w-0 flex-1 bg-transparent text-[13px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
          />

          <kbd className="rounded-[4px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-muted)]">
            ESC
          </kbd>
        </div>

        <div
          role="listbox"
          aria-label="Search results"
          className="max-h-[380px] overflow-y-auto p-1.5"
        >
          {grouped.length === 0 ? (
            <div className="px-3 py-8 text-center text-xs text-[var(--ds-text-muted)]">
              {historyLoading ? "Searching..." : "No matching results."}
            </div>
          ) : (
            <div className="flex flex-col gap-2">
              {grouped.map(({ group, items }) => (
                <div key={group} className="flex flex-col gap-0.5">
                  {showGroupHeaders && (
                    <div className="flex items-center justify-between px-2.5 py-1">
                      <span className="text-[10.5px] font-medium text-[var(--ds-text-muted)]">
                        {group === "History" ? "Messages" : group}
                      </span>
                      {group === "History" && historyLoading && (
                        <span className="font-mono text-[10px] text-[var(--ds-text-muted)]">
                          Searching…
                        </span>
                      )}
                    </div>
                  )}
                  {items.map(({ item, idx }) => {
                    const Icon = item.icon;
                    const isSelected = idx === effectiveIndex;
                    const showCompactRow = item.group === "Conversations";
                    return (
                      <button
                        key={item.id}
                        type="button"
                        role="option"
                        data-testid={`command-palette-item-${item.id}`}
                        aria-selected={isSelected}
                        onMouseEnter={() => setSelectedIndex(idx)}
                        onClick={() => runItem(item)}
                        className={`flex w-full items-center gap-2.5 rounded-[6px] px-2.5 py-2 text-left transition-colors ${
                          isSelected
                            ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                            : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                        }`}
                      >
                        {!showCompactRow && (
                          <Icon
                            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                            strokeWidth={1.5}
                          />
                        )}
                        <div className="min-w-0 flex-1">
                          <div className="flex items-center gap-2">
                            <span className="truncate text-[13px] font-medium text-[var(--ds-text-primary)]">
                              {item.label}
                            </span>
                            {item.projectLabel && (
                              <span className="inline-flex shrink-0 items-center gap-1 text-[11.5px] text-[var(--ds-text-muted)]">
                                <Folder className="h-3 w-3" strokeWidth={1.5} />
                                <span className="max-w-[140px] truncate">{item.projectLabel}</span>
                              </span>
                            )}
                          </div>
                          {item.subtitle && (
                            <div className="truncate text-[11.5px] text-[var(--ds-text-muted)]">
                              {item.subtitle}
                            </div>
                          )}
                        </div>
                        <div className="flex shrink-0 items-center gap-2">
                          {item.routePill && (
                            <span
                              className={`rounded-full px-1.5 py-0.5 font-mono text-[10px] ${item.routePill.className}`}
                            >
                              {item.routePill.label}
                            </span>
                          )}
                          {item.badge && (
                            <span className="rounded-full bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-secondary)]">
                              {item.badge}
                            </span>
                          )}
                          {item.isWaitingApproval ? (
                            <Terminal
                              className="h-3.5 w-3.5 animate-pulse text-[var(--ds-status-orange)]"
                              strokeWidth={1.6}
                            />
                          ) : item.isWorking ? (
                            <span className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-accent)]" />
                          ) : item.timestampMs ? (
                            <RelativeTime
                              timestampMs={item.timestampMs}
                              variant="compact"
                              className="text-[11.5px] tabular-nums text-[var(--ds-text-muted)]"
                            />
                          ) : null}
                        </div>
                      </button>
                    );
                  })}
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
