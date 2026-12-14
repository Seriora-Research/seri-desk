import {
  Activity,
  Clock,
  Code2,
  Cpu,
  FolderKanban,
  GitPullRequest,
  Globe,
  KeyRound,
  Layers,
  type LucideIcon,
  Plug,
  Search,
  Shield,
  Sparkles,
  X,
} from "lucide-react";
import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { Modal } from "../../components/ui";
import { type SettingsSection, useAppSelector } from "../../stores/appStore";

const AutomationsSettings = lazy(() =>
  import("./AutomationsSettings").then((m) => ({ default: m.AutomationsSettings })),
);
const BrowserSettings = lazy(() =>
  import("./BrowserSettings").then((m) => ({ default: m.BrowserSettings })),
);
const DiagnosticsSettings = lazy(() =>
  import("./DiagnosticsSettings").then((m) => ({ default: m.DiagnosticsSettings })),
);
const LocalModelsSettings = lazy(() =>
  import("./LocalModelsSettings").then((m) => ({ default: m.LocalModelsSettings })),
);
const LspSettings = lazy(() => import("./LspSettings").then((m) => ({ default: m.LspSettings })));
const ModelsSettings = lazy(() =>
  import("./ModelsSettings").then((m) => ({ default: m.ModelsSettings })),
);
const PermissionsSettings = lazy(() =>
  import("./PermissionsSettings").then((m) => ({ default: m.PermissionsSettings })),
);
const PluginsSettings = lazy(() =>
  import("./PluginsSettings").then((m) => ({ default: m.PluginsSettings })),
);
const ProjectsSettings = lazy(() =>
  import("./ProjectsSettings").then((m) => ({ default: m.ProjectsSettings })),
);
const ProvidersSettings = lazy(() =>
  import("./ProvidersSettings").then((m) => ({ default: m.ProvidersSettings })),
);
const ReviewInboxSettings = lazy(() =>
  import("./ReviewInboxSettings").then((m) => ({ default: m.ReviewInboxSettings })),
);
const SubscriptionsSettings = lazy(() =>
  import("./SubscriptionsSettings").then((m) => ({ default: m.SubscriptionsSettings })),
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
    id: "models-accounts",
    label: "Models & Accounts",
    sections: [
      {
        id: "models",
        label: "Models",
        subtitle: "Curate which catalog models appear in the switcher.",
        icon: Layers,
        keywords: ["catalog", "visibility", "switcher", "curate", "hide", "show"],
      },
      {
        id: "subscriptions",
        label: "Subscriptions",
        subtitle: "ChatGPT, Grok & Google Antigravity (ACP) plans.",
        icon: Sparkles,
        keywords: ["oauth", "chatgpt", "codex", "grok", "antigravity", "acp", "google", "plan"],
      },
      {
        id: "providers",
        label: "Providers",
        subtitle: "API keys, web search engines & subagent routing.",
        icon: KeyRound,
        keywords: [
          "api",
          "key",
          "openai",
          "anthropic",
          "openrouter",
          "xai",
          "web search",
          "tavily",
          "brave",
          "searxng",
          "subagents",
          "routing",
        ],
      },
      {
        id: "local",
        label: "Local Models",
        subtitle: "Ollama, LM Studio, llama.cpp & custom endpoints.",
        icon: Cpu,
        keywords: ["ollama", "lm studio", "llama", "endpoint", "offline", "override", "context"],
      },
    ],
  },
  {
    id: "workspace-safety",
    label: "Workspace & Safety",
    sections: [
      {
        id: "projects",
        label: "Projects",
        subtitle: "Workspace folders, roots & archived projects.",
        icon: FolderKanban,
        keywords: ["folders", "roots", "workspace", "archive", "general"],
      },
      {
        id: "permissions",
        label: "Permissions",
        subtitle: "Approval modes, shell allowlist & deny rules.",
        icon: Shield,
        keywords: ["security", "ask", "auto", "read-only", "shell", "deny", "safety", "policy"],
      },
      {
        id: "review",
        label: "Pending Review",
        subtitle: "Approve memory, skills, harness policy & reflex patches.",
        icon: GitPullRequest,
        keywords: [
          "memory",
          "skills",
          "policy",
          "evolve",
          "archivist",
          "reflex",
          "approve",
          "inbox",
        ],
      },
    ],
  },
  {
    id: "capabilities",
    label: "Capabilities",
    sections: [
      {
        id: "lsp",
        label: "Code Intelligence",
        subtitle: "Native LSP servers, symbols & post-edit diagnostics.",
        icon: Code2,
        keywords: [
          "lsp",
          "rust-analyzer",
          "typescript",
          "pyright",
          "gopls",
          "clangd",
          "symbols",
          "diagnostics",
        ],
      },
      {
        id: "browser",
        label: "Browser",
        subtitle: "Native Chrome / Edge CDP automation & headless toggle.",
        icon: Globe,
        keywords: ["cdp", "chrome", "edge", "brave", "headless", "localhost", "web"],
      },
      {
        id: "plugins",
        label: "Plugins & Hooks",
        subtitle: "Plugins, MCP servers, registry & SHA-256 project hooks.",
        icon: Plug,
        keywords: ["mcp", "hooks", "extensions", "stdio", "registry", "github", "trust"],
      },
      {
        id: "automations",
        label: "Automations",
        subtitle: "Scheduled background tasks & cron cadences.",
        icon: Clock,
        keywords: ["cron", "schedule", "timer", "background", "recurring"],
      },
    ],
  },
  {
    id: "system",
    label: "System",
    sections: [
      {
        id: "diagnostics",
        label: "Diagnostics",
        subtitle: "Desktop tray, shortcuts, updates, storage & telemetry.",
        icon: Activity,
        keywords: [
          "desktop",
          "tray",
          "shortcut",
          "hotkey",
          "notifications",
          "updates",
          "gc",
          "storage",
          "scrub",
          "trajectories",
          "telemetry",
          "health",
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
    case "models":
      return <ModelsSettings />;
    case "providers":
      return <ProvidersSettings />;
    case "subscriptions":
      return <SubscriptionsSettings />;
    case "local":
      return <LocalModelsSettings />;
    case "permissions":
      return <PermissionsSettings />;
    case "lsp":
      return <LspSettings />;
    case "browser":
      return <BrowserSettings />;
    case "projects":
      return <ProjectsSettings />;
    case "automations":
      return <AutomationsSettings />;
    case "review":
      return <ReviewInboxSettings />;
    case "plugins":
      return <PluginsSettings />;
    case "diagnostics":
      return <DiagnosticsSettings />;
  }
}

export function SettingsModal() {
  const settingsOpen = useAppSelector((s) => s.settingsOpen);
  const activeSection = useAppSelector((s) => s.activeSettingsSection);
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);
  const updateCheckResult = useAppSelector((s) => s.updateCheckResult);
  const updateInstalledVersion = useAppSelector((s) => s.updateInstalledVersion);
  const hasUpdateAvailable =
    updateInstalledVersion != null || updateCheckResult?.status === "available";
  const closeSettings = useAppSelector((s) => s.closeSettings);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const [query, setQuery] = useState("");

  useEffect(() => {
    if (!settingsOpen) {
      setQuery("");
    }
  }, [settingsOpen]);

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

  return (
    <Modal
      open={settingsOpen}
      onClose={closeSettings}
      titleId="settings-modal-title"
      testId="settings-modal"
      className="max-w-4xl border-0 bg-transparent p-0 shadow-none"
    >
      <div className="ds-modal flex h-[640px] max-h-[86vh] overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
        {/* Categorized left navigation */}
        <nav
          aria-label="Settings navigation"
          className="flex w-60 shrink-0 flex-col border-r border-[var(--ds-border-color)] bg-[var(--ds-bg-canvas)] p-3"
        >
          <div className="px-2 pt-1 pb-2.5">
            <h2
              id="settings-modal-title"
              className="text-[11px] font-medium tracking-[0.06em] text-[var(--ds-text-muted)] uppercase"
            >
              Settings
            </h2>
          </div>

          {/* Quick filter */}
          <div className="ds-input mb-3 flex items-center gap-2 px-2.5 py-1.5 transition-shadow focus-within:shadow-[var(--ds-focus-input)]">
            <Search
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
            <input
              type="text"
              data-testid="settings-search-input"
              aria-label="Filter settings"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && firstFilteredSection) {
                  e.preventDefault();
                  setActiveSettingsSection(firstFilteredSection.id);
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
                            onClick={() => setActiveSettingsSection(item.id)}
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
                            {item.id === "diagnostics" && hasUpdateAvailable && (
                              <span
                                data-testid="settings-nav-diagnostics-update-badge"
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
        </nav>

        {/* Right section content */}
        <div className="flex min-w-0 flex-1 flex-col bg-[var(--ds-bg-elevated)]">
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
              className="ds-focus-ring cursor-pointer rounded-[6px] p-1.5 text-[var(--ds-text-muted)] transition-colors duration-150 hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <X className="h-4 w-4" strokeWidth={1.6} />
            </button>
          </div>

          <div className="flex-1 overflow-y-auto px-6 pt-4 pb-6">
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
