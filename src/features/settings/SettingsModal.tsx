import {
  Activity,
  ChevronRight,
  Clock,
  FolderKanban,
  GitPullRequest,
  Layers,
  Link2,
  type LucideIcon,
  Menu,
  Plug,
  Search,
  Shield,
  SlidersHorizontal,
  X,
} from "lucide-react";
import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { Modal } from "../../components/ui";
import { type SettingsSection, useAppSelector } from "../../stores/appStore";

const AutomationsSettings = lazy(() =>
  import("./AutomationsSettings").then((m) => ({ default: m.AutomationsSettings })),
);
const DiagnosticsSettings = lazy(() =>
  import("./DiagnosticsSettings").then((m) => ({ default: m.DiagnosticsSettings })),
);
const ExtensionsSettings = lazy(() =>
  import("./ExtensionsSettings").then((m) => ({ default: m.ExtensionsSettings })),
);
const GeneralSettings = lazy(() =>
  import("./GeneralSettings").then((m) => ({ default: m.GeneralSettings })),
);
const IntegrationsSettings = lazy(() =>
  import("../connectors/IntegrationsSettings").then((m) => ({ default: m.IntegrationsSettings })),
);
const ModelsAndAccountsSettings = lazy(() =>
  import("./ModelsAndAccountsSettings").then((m) => ({ default: m.ModelsAndAccountsSettings })),
);
const PermissionsSettings = lazy(() =>
  import("./PermissionsSettings").then((m) => ({ default: m.PermissionsSettings })),
);
const ProjectsSettings = lazy(() =>
  import("./ProjectsSettings").then((m) => ({ default: m.ProjectsSettings })),
);
const ReviewInboxSettings = lazy(() =>
  import("./ReviewInboxSettings").then((m) => ({ default: m.ReviewInboxSettings })),
);

interface SettingsSectionSpec {
  id: SettingsSection;
  label: string;
  subtitle: string;
  icon: LucideIcon;
  keywords: readonly string[];
}

interface SettingsCategorySpec {
  id: string;
  label: string;
  sections: readonly SettingsSectionSpec[];
}

const SETTINGS_CATEGORIES: readonly SettingsCategorySpec[] = [
  {
    id: "workspace",
    label: "Workspace",
    sections: [
      {
        id: "general",
        label: "General",
        subtitle: "Appearance, desktop behavior, shortcuts & app updates.",
        icon: SlidersHorizontal,
        keywords: [
          "appearance",
          "theme",
          "light",
          "dark",
          "system",
          "desktop",
          "tray",
          "shortcut",
          "hotkey",
          "notifications",
          "update",
          "updates",
          "upgrade",
          "version",
          "release",
        ],
      },
      {
        id: "projects",
        label: "Projects",
        subtitle: "Workspace folders, roots & archived projects.",
        icon: FolderKanban,
        keywords: ["folders", "roots", "workspace", "archive", "general"],
      },
      {
        id: "models",
        label: "Models & Accounts",
        subtitle: "API keys, subscriptions, local endpoints & model catalog.",
        icon: Layers,
        keywords: [
          "api",
          "key",
          "openai",
          "anthropic",
          "openrouter",
          "xai",
          "groq",
          "vercel",
          "providers",
          "subscriptions",
          "oauth",
          "chatgpt",
          "codex",
          "grok",
          "antigravity",
          "acp",
          "google",
          "plan",
          "local",
          "ollama",
          "lm studio",
          "llama",
          "endpoint",
          "offline",
          "override",
          "context",
          "catalog",
          "visibility",
          "switcher",
          "curate",
          "hide",
          "show",
        ],
      },
    ],
  },
  {
    id: "safety-learning",
    label: "Safety & Learning",
    sections: [
      {
        id: "permissions",
        label: "Permissions",
        subtitle: "Approval modes, category rules, shell allowlist & deny rules.",
        icon: Shield,
        keywords: [
          "security",
          "ask",
          "auto",
          "read-only",
          "shell",
          "deny",
          "safety",
          "policy",
          "rules",
          "allowlist",
        ],
      },
      {
        id: "review",
        label: "Self-Evolve",
        subtitle: "Pending review inbox, policy versions, memory & skills.",
        icon: GitPullRequest,
        keywords: [
          "pending",
          "review",
          "memory",
          "skills",
          "policy",
          "evolve",
          "archivist",
          "approve",
          "inbox",
        ],
      },
    ],
  },
  {
    id: "tools-system",
    label: "Tools & System",
    sections: [
      {
        id: "automations",
        label: "Automations",
        subtitle: "Background runner preferences & 0-token compiled Reflexes.",
        icon: Clock,
        keywords: [
          "cron",
          "schedule",
          "timer",
          "background",
          "recurring",
          "tray",
          "autostart",
          "reflex",
          "reflexes",
          "0-token",
          "procedure",
        ],
      },
      {
        id: "integrations",
        label: "Integrations",
        subtitle: "Connect Linear, GitHub, Vercel, Supabase, Slack, Telegram, WhatsApp & more.",
        icon: Link2,
        keywords: [
          "integrations",
          "connectors",
          "linear",
          "notion",
          "github",
          "sentry",
          "vercel",
          "cloudflare",
          "supabase",
          "posthog",
          "figma",
          "atlassian",
          "jira",
          "confluence",
          "slack",
          "telegram",
          "whatsapp",
          "discord",
          "google",
          "gmail",
          "calendar",
          "drive",
          "oauth",
          "bridge",
          "remote",
          "chat",
        ],
      },
      {
        id: "extensions",
        label: "Extensions & Tools",
        subtitle: "Plugins, Custom MCP, Code Intelligence (LSP), Browser, Voice & search routing.",
        icon: Plug,
        keywords: [
          "plugins",
          "mcp",
          "custom mcp",
          "hooks",
          "extensions",
          "stdio",
          "registry",
          "github",
          "trust",
          "lsp",
          "code intelligence",
          "rust-analyzer",
          "typescript",
          "pyright",
          "gopls",
          "clangd",
          "symbols",
          "browser",
          "cdp",
          "chrome",
          "edge",
          "brave",
          "headless",
          "localhost",
          "web",
          "web search",
          "tavily",
          "searxng",
          "duckduckgo",
          "subagents",
          "routing",
          "voice",
          "microphone",
          "whisper",
          "speech",
          "dictation",
          "transcribe",
        ],
      },
      {
        id: "diagnostics",
        label: "Diagnostics & Data",
        subtitle: "System health checks, storage GC, secret scrub & telemetry.",
        icon: Activity,
        keywords: [
          "health",
          "doctor",
          "gc",
          "storage",
          "sqlite",
          "scrub",
          "vacuum",
          "secrets",
          "trajectories",
          "telemetry",
          "worktrees",
        ],
      },
    ],
  },
];

const ALL_SECTIONS = SETTINGS_CATEGORIES.flatMap((category) =>
  category.sections.map((section) => ({
    ...section,
    categoryLabel: category.label,
  })),
);

function renderSettingsSection(activeSection: SettingsSection) {
  switch (activeSection) {
    case "general":
      return <GeneralSettings />;
    case "projects":
      return <ProjectsSettings />;
    case "models":
      return <ModelsAndAccountsSettings />;
    case "permissions":
      return <PermissionsSettings />;
    case "review":
      return <ReviewInboxSettings />;
    case "automations":
      return <AutomationsSettings />;
    case "integrations":
      return <IntegrationsSettings />;
    case "extensions":
      return <ExtensionsSettings />;
    case "diagnostics":
      return <DiagnosticsSettings />;
  }
}

const COMPACT_SETTINGS_BREAKPOINT_PX = 768;

function useIsCompactViewport(): boolean {
  const [compact, setCompact] = useState(() =>
    typeof window !== "undefined" ? window.innerWidth < COMPACT_SETTINGS_BREAKPOINT_PX : false,
  );

  useEffect(() => {
    if (typeof window === "undefined") return;
    const handleResize = () => {
      setCompact(window.innerWidth < COMPACT_SETTINGS_BREAKPOINT_PX);
    };
    handleResize();
    window.addEventListener("resize", handleResize);
    return () => window.removeEventListener("resize", handleResize);
  }, []);

  return compact;
}

export function SettingsModal() {
  const settingsOpen = useAppSelector((s) => s.settingsOpen);
  const activeSection = useAppSelector((s) => s.activeSettingsSection);
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);
  const connectorAttentionCount = useAppSelector(
    (s) =>
      s.connectorAccounts.filter((a) => a.status === "error" || a.status === "reauth-required")
        .length,
  );
  const updateCheckResult = useAppSelector((s) => s.updateCheckResult);
  const updateInstalledVersion = useAppSelector((s) => s.updateInstalledVersion);
  const hasUpdateAvailable =
    updateInstalledVersion != null || updateCheckResult?.status === "available";
  const closeSettings = useAppSelector((s) => s.closeSettings);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const isCompact = useIsCompactViewport();
  const [query, setQuery] = useState("");
  const [mobileNavOpen, setMobileNavOpen] = useState(false);

  useEffect(() => {
    if (!settingsOpen) {
      setQuery("");
      setMobileNavOpen(false);
    }
  }, [settingsOpen]);

  useEffect(() => {
    if (!isCompact) {
      setMobileNavOpen(false);
    }
  }, [isCompact]);

  useEffect(() => {
    if (!settingsOpen || !isCompact || !mobileNavOpen) return;
    const handleDrawerEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setMobileNavOpen(false);
      }
    };
    window.addEventListener("keydown", handleDrawerEscape, true);
    return () => window.removeEventListener("keydown", handleDrawerEscape, true);
  }, [settingsOpen, isCompact, mobileNavOpen]);

  const normalizedQuery = query.trim().toLowerCase();

  const filteredCategories = useMemo(() => {
    if (!normalizedQuery) return SETTINGS_CATEGORIES;
    return SETTINGS_CATEGORIES.map((category) => ({
      ...category,
      sections: category.sections.filter((section) => {
        const haystack = [category.label, section.label, section.subtitle, ...section.keywords]
          .join(" ")
          .toLowerCase();
        return haystack.includes(normalizedQuery);
      }),
    })).filter((category) => category.sections.length > 0);
  }, [normalizedQuery]);

  const firstFilteredSection = filteredCategories[0]?.sections[0] ?? null;

  const currentSpec = ALL_SECTIONS.find((item) => item.id === activeSection) ?? ALL_SECTIONS[0];

  const handleSelectSection = (section: SettingsSection) => {
    setActiveSettingsSection(section);
    if (isCompact) {
      setMobileNavOpen(false);
    }
  };

  const renderNavContents = () => (
    <>
      <div className="flex items-center justify-between px-2 pt-1 pb-2.5">
        <h2
          id={isCompact ? undefined : "settings-modal-title"}
          className="text-[11px] font-medium tracking-[0.06em] text-[var(--ds-text-muted)] uppercase"
        >
          Settings
        </h2>
        {isCompact && (
          <button
            type="button"
            data-testid="settings-mobile-nav-close"
            aria-label="Close settings navigation"
            onClick={() => setMobileNavOpen(false)}
            className="ds-focus-ring cursor-pointer rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.65} />
          </button>
        )}
      </div>

      <div className="ds-input mb-3 flex items-center gap-2 px-2.5 py-1.5 transition-shadow focus-within:shadow-[var(--ds-focus-input)]">
        <Search className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
        <input
          type="text"
          data-testid="settings-search-input"
          aria-label="Filter settings"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && firstFilteredSection) {
              e.preventDefault();
              handleSelectSection(firstFilteredSection.id);
            } else if (e.key === "Escape" && query.length > 0) {
              e.stopPropagation();
              setQuery("");
            }
          }}
          placeholder="Find a setting…"
          className="min-w-0 flex-1 bg-transparent text-[12px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
        />
        {query && (
          <button
            type="button"
            aria-label="Clear settings filter"
            onClick={() => setQuery("")}
            className="ds-focus-ring cursor-pointer rounded-[6px] p-0.5 text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3 w-3" strokeWidth={1.7} />
          </button>
        )}
      </div>

      <div className="flex flex-1 flex-col gap-3.5 overflow-y-auto pr-0.5">
        {filteredCategories.length === 0 ? (
          <div
            data-testid="settings-search-empty"
            className="px-2.5 py-6 text-center text-[11.5px] text-[var(--ds-text-muted)]"
          >
            No settings match "{query}"
          </div>
        ) : (
          filteredCategories.map((category) => (
            <div
              key={category.id}
              data-testid={`settings-category-${category.id}`}
              className="space-y-1"
            >
              <div className="px-2.5 pb-0.5 text-[10px] font-medium tracking-[0.06em] text-[var(--ds-text-muted)] uppercase">
                {category.label}
              </div>
              <ul className="flex flex-col gap-0.5">
                {category.sections.map((item) => {
                  const Icon = item.icon;
                  const isActive = item.id === activeSection;
                  return (
                    <li key={item.id}>
                      <button
                        type="button"
                        data-testid={`settings-nav-${item.id}`}
                        aria-current={isActive ? "page" : undefined}
                        onClick={() => handleSelectSection(item.id)}
                        className={`ds-focus-ring flex w-full cursor-pointer items-center gap-2.5 rounded-[6px] px-2.5 py-1.5 text-left text-[12.5px] transition-colors duration-150 ${
                          isActive
                            ? "bg-[var(--ds-bg-hover)] font-medium text-[var(--ds-text-primary)]"
                            : "font-normal text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                        }`}
                      >
                        <Icon
                          className={`h-3.5 w-3.5 shrink-0 ${
                            isActive
                              ? "text-[var(--ds-text-primary)]"
                              : "text-[var(--ds-text-muted)]"
                          }`}
                          strokeWidth={1.6}
                        />
                        <span className="min-w-0 flex-1 truncate">{item.label}</span>
                        {item.id === "review" && pendingReviewCount > 0 && (
                          <span className="inline-flex min-w-[18px] items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1.5 py-0.5 font-mono text-[10px] font-medium text-[var(--ds-accent)]">
                            {pendingReviewCount}
                          </span>
                        )}
                        {item.id === "integrations" && connectorAttentionCount > 0 && (
                          <span
                            data-testid="settings-nav-integrations-attention"
                            className="h-2 w-2 rounded-full bg-[var(--ds-status-orange)]"
                          />
                        )}
                        {item.id === "general" && hasUpdateAvailable && (
                          <span
                            data-testid="settings-nav-general-update-badge"
                            className="inline-flex items-center justify-center rounded-full bg-[var(--ds-accent-soft)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--ds-accent)]"
                          >
                            New
                          </span>
                        )}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          ))
        )}
      </div>
    </>
  );

  return (
    <Modal
      open={settingsOpen}
      onClose={closeSettings}
      titleId="settings-modal-title"
      testId="settings-modal"
      positionClassName={isCompact ? "top-10 inset-x-0 bottom-0 p-0" : "inset-0 p-5 lg:p-8"}
      className={
        isCompact
          ? "h-full max-w-none rounded-none border-0 bg-transparent p-0 shadow-none"
          : "w-[min(1040px,calc(100vw-40px))] max-w-[1040px] min-w-[680px] border-0 bg-transparent p-0 shadow-none"
      }
    >
      <div
        data-testid="settings-modal-shell"
        data-layout={isCompact ? "compact" : "desktop"}
        className={
          isCompact
            ? "relative flex h-full w-full flex-col overflow-hidden bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            : "ds-modal flex h-[min(780px,calc(100vh-80px))] min-h-[440px] overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
        }
      >
        {!isCompact && (
          <nav
            aria-label="Settings navigation"
            className="flex w-52 shrink-0 flex-col border-r border-[var(--ds-border-color)] bg-[var(--ds-bg-canvas)] p-3 lg:w-60"
          >
            {renderNavContents()}
          </nav>
        )}

        {isCompact && mobileNavOpen && (
          <>
            <button
              type="button"
              data-testid="settings-nav-backdrop"
              aria-label="Close settings navigation"
              tabIndex={-1}
              onClick={() => setMobileNavOpen(false)}
              className="absolute inset-0 z-20 cursor-default bg-[var(--ds-backdrop)]"
            />
            <nav
              aria-label="Settings navigation"
              data-testid="settings-nav-drawer"
              className="absolute inset-y-0 left-0 z-30 flex w-64 max-w-[85vw] flex-col border-r border-[var(--ds-border-color)] bg-[var(--ds-bg-canvas)] p-3 shadow-2xl"
            >
              {renderNavContents()}
            </nav>
          </>
        )}

        <div className="flex min-h-0 min-w-0 flex-1 flex-col bg-[var(--ds-bg-elevated)]">
          {isCompact ? (
            <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--ds-border-color)] px-3.5 py-2.5">
              <div className="flex min-w-0 items-center gap-2">
                <button
                  type="button"
                  data-testid="settings-mobile-nav-toggle"
                  aria-label="Open settings navigation"
                  aria-expanded={mobileNavOpen}
                  onClick={() => setMobileNavOpen((prev) => !prev)}
                  className="ds-focus-ring inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <Menu className="h-4 w-4" strokeWidth={1.65} />
                </button>
                <div className="flex min-w-0 items-center gap-1.5 text-[12.5px]">
                  <span id="settings-modal-title" className="shrink-0 text-[var(--ds-text-muted)]">
                    Settings
                  </span>
                  <ChevronRight
                    className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                    strokeWidth={1.6}
                  />
                  <span className="truncate font-medium text-[var(--ds-text-primary)]">
                    {currentSpec?.label ?? "Settings"}
                  </span>
                </div>
              </div>

              <button
                type="button"
                aria-label="Close settings"
                onClick={closeSettings}
                className="ds-focus-ring inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-full bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.65} />
              </button>
            </div>
          ) : (
            <div className="flex shrink-0 items-center justify-between gap-4 border-b border-[var(--ds-border-color)] px-6 py-4">
              <div className="min-w-0">
                <div className="text-[10.5px] font-medium tracking-[0.04em] text-[var(--ds-text-muted)]">
                  {currentSpec?.categoryLabel ?? "Settings"}
                </div>
                <h3 className="mt-0.5 text-[15px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
                  {currentSpec?.label ?? "Settings"}
                </h3>
              </div>

              <button
                type="button"
                aria-label="Close settings"
                onClick={closeSettings}
                className="ds-focus-ring inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-full bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] transition-colors duration-150 hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.65} />
              </button>
            </div>
          )}

          <div
            className={`min-h-0 flex-1 overflow-y-auto ${
              isCompact ? "px-4 pt-3.5 pb-6" : "px-6 pt-4 pb-6"
            }`}
          >
            <Suspense
              fallback={
                <div className="py-8 text-center text-xs text-[var(--ds-text-muted)]">
                  Loading section…
                </div>
              }
            >
              {renderSettingsSection(activeSection)}
            </Suspense>
          </div>
        </div>
      </div>
    </Modal>
  );
}
