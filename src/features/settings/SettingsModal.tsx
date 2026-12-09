import {
  Activity,
  Cpu,
  FolderKanban,
  GitPullRequest,
  KeyRound,
  type LucideIcon,
  Plug,
  Shield,
  Sparkles,
  X,
} from "lucide-react";
import { Badge, Button, Modal } from "../../components/ui";
import { type SettingsSection, useAppSelector } from "../../stores/appStore";
import { LocalModelsSettings } from "./LocalModelsSettings";
import { PermissionsSettings } from "./PermissionsSettings";
import { PluginsSettings } from "./PluginsSettings";
import { ProjectsSettings } from "./ProjectsSettings";
import { ProvidersSettings } from "./ProvidersSettings";
import { ReviewInboxSettings } from "./ReviewInboxSettings";
import { SubscriptionsSettings } from "./SubscriptionsSettings";

interface SettingsSectionSpec {
  id: SettingsSection;
  label: string;
  icon: LucideIcon;
  phase?: string;
  summary?: string;
  details?: string;
}

const SETTINGS_SECTIONS: readonly SettingsSectionSpec[] = [
  {
    id: "providers",
    label: "Providers",
    icon: KeyRound,
  },
  {
    id: "subscriptions",
    label: "Subscriptions",
    icon: Sparkles,
  },
  {
    id: "local",
    label: "Local Models",
    icon: Cpu,
  },
  {
    id: "permissions",
    label: "Permissions",
    icon: Shield,
  },
  {
    id: "projects",
    label: "Projects",
    icon: FolderKanban,
  },
  {
    id: "review",
    label: "Pending Review",
    icon: GitPullRequest,
  },
  {
    id: "plugins",
    label: "Plugins & MCP",
    icon: Plug,
  },
  {
    id: "diagnostics",
    label: "Diagnostics",
    icon: Activity,
    phase: "Phase 6",
    summary: "SQLite health, FTS5 index status, and retroactive secret scrub.",
    details:
      "Run database integrity checks, inspect artifact storage usage, and trigger retroactive secret scrubbing with WAL checkpointing.",
  },
];

function renderSettingsSection(
  activeSection: SettingsSection,
  currentSpec: SettingsSectionSpec | undefined,
) {
  switch (activeSection) {
    case "providers":
      return <ProvidersSettings />;
    case "subscriptions":
      return <SubscriptionsSettings />;
    case "local":
      return <LocalModelsSettings />;
    case "permissions":
      return <PermissionsSettings />;
    case "projects":
      return <ProjectsSettings />;
    case "review":
      return <ReviewInboxSettings />;
    case "plugins":
      return <PluginsSettings />;
    default:
      return (
        <section className="flex h-full flex-col justify-center">
          <div className="max-w-md rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-6">
            <div className="flex items-center gap-2">
              <h4 className="text-sm font-medium text-[var(--text-primary)]">
                {currentSpec?.label}
              </h4>
              {currentSpec?.phase && <Badge variant="default">{currentSpec.phase}</Badge>}
            </div>
            {currentSpec?.summary && (
              <p className="mt-2 text-xs font-medium text-[var(--text-secondary)]">
                {currentSpec.summary}
              </p>
            )}
            {currentSpec?.details && (
              <p className="mt-2 text-xs leading-relaxed text-[var(--text-muted)]">
                {currentSpec.details}
              </p>
            )}
          </div>
        </section>
      );
  }
}

export function SettingsModal() {
  const settingsOpen = useAppSelector((s) => s.settingsOpen);
  const activeSection = useAppSelector((s) => s.activeSettingsSection);
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);
  const closeSettings = useAppSelector((s) => s.closeSettings);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const currentSpec =
    SETTINGS_SECTIONS.find((item) => item.id === activeSection) ?? SETTINGS_SECTIONS[4];

  return (
    <Modal
      open={settingsOpen}
      onClose={closeSettings}
      titleId="settings-modal-title"
      testId="settings-modal"
      className="max-w-4xl"
    >
      <div className="flex h-[600px] max-h-[85vh]">
        <nav
          aria-label="Settings navigation"
          className="flex w-56 shrink-0 flex-col border-r border-[var(--border-hairline)] bg-[var(--bg-primary)] p-3"
        >
          <div className="px-2 pb-3">
            <h2
              id="settings-modal-title"
              className="text-xs font-medium tracking-wide text-[var(--text-muted)] uppercase"
            >
              Settings
            </h2>
          </div>

          <ul className="flex flex-1 flex-col gap-0.5 overflow-y-auto">
            {SETTINGS_SECTIONS.map((item) => {
              const Icon = item.icon;
              const isActive = item.id === activeSection;
              return (
                <li key={item.id}>
                  <button
                    type="button"
                    data-testid={`settings-nav-${item.id}`}
                    aria-current={isActive ? "page" : undefined}
                    onClick={() => setActiveSettingsSection(item.id)}
                    className={`flex w-full items-center gap-2.5 rounded-md px-2.5 py-2 text-left text-xs transition-colors ${
                      isActive
                        ? "bg-[var(--bg-elevated)] font-medium text-[var(--text-primary)]"
                        : "text-[var(--text-secondary)] hover:bg-[#131317] hover:text-[var(--text-primary)]"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                    <span className="min-w-0 flex-1 truncate">{item.label}</span>
                    {item.id === "review" && pendingReviewCount > 0 && (
                      <Badge className="border-[#2c3a5e] bg-[#162038] text-[#93c5fd]">
                        {pendingReviewCount}
                      </Badge>
                    )}
                  </button>
                </li>
              );
            })}
          </ul>
        </nav>

        <div className="flex min-w-0 flex-1 flex-col bg-[var(--bg-surface)]">
          <div className="flex h-12 shrink-0 items-center justify-between border-b border-[var(--border-hairline)] px-6">
            <div className="flex items-center gap-2">
              <h3 className="text-sm font-medium text-[var(--text-primary)]">
                {currentSpec?.label ?? "Settings"}
              </h3>
              {currentSpec?.phase && <Badge variant="muted">{currentSpec.phase}</Badge>}
            </div>

            <Button variant="ghost" size="icon" aria-label="Close settings" onClick={closeSettings}>
              <X className="h-4 w-4" strokeWidth={1.5} />
            </Button>
          </div>

          <div className="flex-1 overflow-y-auto p-6">
            {renderSettingsSection(activeSection, currentSpec)}
          </div>
        </div>
      </div>
    </Modal>
  );
}
