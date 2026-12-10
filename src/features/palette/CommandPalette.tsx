import {
  Activity,
  Clock,
  Cpu,
  Download,
  Folder,
  GitPullRequest,
  Globe,
  History,
  type LucideIcon,
  MessageSquarePlus,
  Plug,
  RotateCcw,
  Search,
  Settings,
  Sparkles,
} from "lucide-react";
import {
  type KeyboardEvent as ReactKeyboardEvent,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { MessageSearchHit } from "../../bindings/tauri";
import { Badge } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import {
  formatAccountRoutePill,
  formatShortRouteBadge,
  getAvailableCatalogModels,
  modelKey,
  routePillClassName,
  subscriptionServiceName,
  toSelectedModel,
} from "../chat/chatModels";

type PaletteGroup = "Actions" | "Projects" | "Models" | "History";

interface PaletteItem {
  id: string;
  group: PaletteGroup;
  label: string;
  subtitle?: string;
  badge?: string;
  routePill?: {
    label: string;
    className: string;
  };
  keywords: string;
  icon: LucideIcon;
  onSelect: () => void;
}

const GROUP_ORDER: readonly PaletteGroup[] = ["Actions", "Projects", "Models", "History"];

function sanitizeIdSegment(value: string): string {
  return value.replace(/[^a-zA-Z0-9._-]/g, "-");
}

function matchesQuery(item: PaletteItem, normalizedQuery: string): boolean {
  if (normalizedQuery.length === 0) {
    return true;
  }
  const haystack = `${item.label} ${item.subtitle ?? ""} ${item.keywords}`.toLowerCase();
  return normalizedQuery
    .split(/\s+/)
    .filter(Boolean)
    .every((token) => haystack.includes(token));
}

export function CommandPalette() {
  const open = useAppSelector((s) => s.commandPaletteOpen);
  const projects = useAppSelector((s) => s.projects);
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
  const createSession = useAppSelector((s) => s.createSession);
  const togglePlanMode = useAppSelector((s) => s.togglePlanMode);
  const undoLastCheckpoint = useAppSelector((s) => s.undoLastCheckpoint);
  const openSettings = useAppSelector((s) => s.openSettings);
  const checkForUpdates = useAppSelector((s) => s.checkForUpdates);
  const selectProject = useAppSelector((s) => s.selectProject);
  const selectSession = useAppSelector((s) => s.selectSession);
  const setSelectedModel = useAppSelector((s) => s.setSelectedModel);
  const searchSessions = useAppSelector((s) => s.searchSessions);

  const [query, setQuery] = useState("");
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [historyHits, setHistoryHits] = useState<MessageSearchHit[]>([]);
  const [historyLoading, setHistoryLoading] = useState(false);

  const inputRef = useRef<HTMLInputElement>(null);
  const searchSeqRef = useRef(0);

  useEffect(() => {
    if (!open) {
      setQuery("");
      setSelectedIndex(0);
      setHistoryHits([]);
      setHistoryLoading(false);
      return;
    }
    inputRef.current?.focus();
  }, [open]);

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
        setCommandPaletteOpen(false);
      }
    };
    window.addEventListener("keydown", handleCaptureKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleCaptureKeyDown, true);
    };
  }, [open, setCommandPaletteOpen]);

  useEffect(() => {
    if (!open) {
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
  }, [open, query, searchSessions]);

  const availableModels = useMemo(
    () =>
      getAvailableCatalogModels(
        catalogModels,
        providerStatuses,
        subscriptionsOverview,
        credentialAccounts,
        localDiscoveries,
      ),
    [catalogModels, providerStatuses, subscriptionsOverview, credentialAccounts, localDiscoveries],
  );

  const projectNamesById = useMemo(() => new Map(projects.map((p) => [p.id, p.name])), [projects]);

  const activeCheckpoints = activeSessionId ? (checkpointsBySession[activeSessionId] ?? []) : [];
  const hasUndoableCheckpoint = activeCheckpoints.some((cp) => cp.kind === "mutation");

  const flatItems = useMemo(() => {
    const normalized = query.trim().toLowerCase();

    const actions: PaletteItem[] = [
      {
        id: "action-new-chat",
        group: "Actions",
        label: "New Chat",
        subtitle: "Start a fresh conversation in the current project",
        keywords: "new session chat conversation",
        icon: MessageSquarePlus,
        onSelect: () => {
          void createSession();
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
        id: "action-open-automations",
        group: "Actions",
        label: "Open Automations",
        subtitle: "Manage scheduled read-only tasks and run history",
        keywords: "automations schedules cron interval timer",
        icon: Clock,
        onSelect: () => {
          openSettings("automations");
        },
      },
      {
        id: "action-open-review",
        group: "Actions",
        label: "Open Pending Review",
        subtitle: "Inspect proposed memory and skill updates",
        badge: pendingReviewCount > 0 ? String(pendingReviewCount) : undefined,
        keywords: "pending review inbox memory skills archivist",
        icon: GitPullRequest,
        onSelect: () => {
          openSettings("review");
        },
      },
      {
        id: "action-open-plugins",
        group: "Actions",
        label: "Open Plugins & Hooks",
        subtitle: "Manage plugins, MCP servers, and SHA-256 hook trust",
        keywords: "plugins hooks mcp extensions trust",
        icon: Plug,
        onSelect: () => {
          openSettings("plugins");
        },
      },
      {
        id: "action-open-diagnostics",
        group: "Actions",
        label: "Open Diagnostics",
        subtitle: "Health checks, storage GC, secret scrub, and desktop preferences",
        keywords: "diagnostics doctor health gc scrub vacuum sqlite",
        icon: Activity,
        onSelect: () => {
          openSettings("diagnostics");
        },
      },
      {
        id: "action-open-settings",
        group: "Actions",
        label: "Open Settings",
        subtitle: "Configure providers, permissions, and projects",
        keywords: "settings preferences configuration",
        icon: Settings,
        onSelect: () => {
          openSettings();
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
          openSettings("diagnostics");
          void checkForUpdates();
        },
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

    const historyItems: PaletteItem[] = historyHits.map((hit) => ({
      id: `history-${sanitizeIdSegment(hit.sessionId)}-${hit.seq}`,
      group: "History",
      label: hit.sessionTitle,
      subtitle: hit.snippet,
      badge: projectNamesById.get(hit.projectId) ?? hit.projectId,
      keywords: `${hit.sessionTitle} ${hit.snippet}`,
      icon: History,
      onSelect: () => {
        void selectSession(hit.sessionId, hit.projectId);
      },
    }));

    return [
      ...actions.filter((item) => matchesQuery(item, normalized)),
      ...projectItems.filter((item) => matchesQuery(item, normalized)),
      ...modelItems.filter((item) => matchesQuery(item, normalized)),
      ...historyItems,
    ];
  }, [
    activeProjectId,
    activeSessionId,
    availableModels,
    checkForUpdates,
    createSession,
    hasUndoableCheckpoint,
    historyHits,
    openSettings,
    pendingReviewCount,
    planMode,
    projectNamesById,
    projects,
    query,
    selectProject,
    selectSession,
    selectedModel,
    setSelectedModel,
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

  const grouped = GROUP_ORDER.map((group) => ({
    group,
    items: flatItems.map((item, idx) => ({ item, idx })).filter(({ item }) => item.group === group),
  })).filter((section) => section.items.length > 0);

  return (
    <div className="fixed inset-0 z-[60] flex items-start justify-center px-4 pt-[12vh]">
      <button
        type="button"
        aria-label="Close command palette"
        tabIndex={-1}
        onClick={() => setCommandPaletteOpen(false)}
        className="fixed inset-0 cursor-default bg-black/70 backdrop-blur-[2px]"
      />
      <div
        role="dialog"
        aria-modal="true"
        aria-label="Command palette"
        data-testid="command-palette"
        className="relative z-10 flex w-full max-w-xl flex-col overflow-hidden rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-2xl"
      >
        <div className="flex items-center gap-2.5 border-b border-[var(--border-hairline)] bg-[var(--bg-primary)] px-3.5 py-2.5">
          <Search className="h-4 w-4 shrink-0 text-[var(--text-muted)]" strokeWidth={1.5} />
          <input
            ref={inputRef}
            type="text"
            value={query}
            data-testid="command-palette-input"
            aria-label="Search commands, projects, models, or history"
            placeholder="Type a command, switch project/model, or search history..."
            onChange={(event) => {
              setQuery(event.target.value);
              setSelectedIndex(0);
            }}
            onKeyDown={handleInputKeyDown}
            className="h-7 min-w-0 flex-1 bg-transparent text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
          />
          <kbd className="rounded border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-muted)]">
            ESC
          </kbd>
        </div>

        <div
          role="listbox"
          aria-label="Command palette results"
          className="max-h-[380px] overflow-y-auto p-2"
        >
          {grouped.length === 0 ? (
            <div className="px-3 py-8 text-center text-xs text-[var(--text-muted)]">
              {historyLoading
                ? "Searching history..."
                : "No matching commands, models, or sessions."}
            </div>
          ) : (
            <div className="flex flex-col gap-3">
              {grouped.map(({ group, items }) => (
                <div key={group} className="flex flex-col gap-0.5">
                  <div className="flex items-center justify-between px-2 py-1">
                    <span className="text-[10px] font-medium tracking-wider text-[var(--text-muted)] uppercase">
                      {group}
                    </span>
                    {group === "History" && historyLoading && (
                      <span className="font-mono text-[10px] text-[var(--text-muted)]">
                        Searching...
                      </span>
                    )}
                  </div>
                  {items.map(({ item, idx }) => {
                    const Icon = item.icon;
                    const isSelected = idx === effectiveIndex;
                    return (
                      <button
                        key={item.id}
                        type="button"
                        role="option"
                        data-testid={`command-palette-item-${item.id}`}
                        aria-selected={isSelected}
                        onMouseEnter={() => setSelectedIndex(idx)}
                        onClick={() => runItem(item)}
                        className={`flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left transition-colors ${
                          isSelected
                            ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                            : "text-[var(--text-secondary)] hover:bg-[#141418] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        <Icon
                          className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                          strokeWidth={1.5}
                        />
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-medium text-[var(--text-primary)]">
                            {item.label}
                          </div>
                          {item.subtitle && (
                            <div className="truncate text-[11px] text-[var(--text-muted)]">
                              {item.subtitle}
                            </div>
                          )}
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                          {item.routePill && (
                            <span
                              className={`rounded px-1.5 py-0.5 font-mono text-[10px] ${item.routePill.className}`}
                            >
                              {item.routePill.label}
                            </span>
                          )}
                          {item.badge && <Badge variant="muted">{item.badge}</Badge>}
                        </div>
                      </button>
                    );
                  })}
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="flex items-center justify-between border-t border-[var(--border-hairline)] bg-[var(--bg-primary)] px-3.5 py-2 text-[10px] text-[var(--text-muted)]">
          <div className="flex items-center gap-3 font-mono">
            <span>↑↓ Navigate</span>
            <span>↵ Select</span>
            <span>ESC Close</span>
          </div>
          {query.trim().length >= 2 && historyLoading && (
            <span className="font-mono">Searching FTS5 history...</span>
          )}
        </div>
      </div>
    </div>
  );
}
