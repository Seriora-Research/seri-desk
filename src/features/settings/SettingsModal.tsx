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
  Shield,
  Sparkles,
  X,
} from "lucide-react";
import { lazy, Suspense } from "react";
import { Badge, Button, Modal } from "../../components/ui";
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
  icon: LucideIcon;
}

const SETTINGS_SECTIONS: readonly SettingsSectionSpec[] = [
  {
    id: "models",
    label: "Models",
    icon: Layers,
  },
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
    id: "lsp",
    label: "Code Intelligence",
    icon: Code2,
  },
  {
    id: "browser",
    label: "Browser",
    icon: Globe,
  },
  {
    id: "projects",
    label: "Projects",
    icon: FolderKanban,
  },
  {
    id: "automations",
    label: "Automations",
    icon: Clock,
  },
  {
    id: "review",
    label: "Pending Review",
    icon: GitPullRequest,
  },
  {
    id: "plugins",
    label: "Plugins & Hooks",
    icon: Plug,
  },
  {
    id: "diagnostics",
    label: "Diagnostics",
    icon: Activity,
  },
];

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
      <div className="flex h-[620px] max-h-[85vh]">
        <nav
          aria-label="Settings navigation"
          className="flex w-52 shrink-0 flex-col bg-[#0D0D10] p-3"
        >
          <div className="px-2.5 pt-0.5 pb-3">
            <h2
              id="settings-modal-title"
              className="text-[11px] font-medium tracking-wider text-[#63636E] uppercase"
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
                    className={`flex w-full items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-left text-[12.5px] transition-colors ${
                      isActive
                        ? "bg-white/[0.08] font-medium text-[#FAFAFA]"
                        : "text-[#8E8E99] hover:bg-white/[0.04] hover:text-[#E4E4E7]"
                    }`}
                  >
                    <Icon className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                    <span className="min-w-0 flex-1 truncate">{item.label}</span>
                    {item.id === "review" && pendingReviewCount > 0 && (
                      <Badge className="bg-[#162038] text-[#93c5fd]">{pendingReviewCount}</Badge>
                    )}
                  </button>
                </li>
              );
            })}
          </ul>
        </nav>

        <div className="flex min-w-0 flex-1 flex-col bg-[#131317]">
          <div className="flex h-12 shrink-0 items-center justify-between px-6">
            <h3 className="text-[14px] font-semibold tracking-[-0.014em] text-[#FAFAFA]">
              {currentSpec?.label ?? "Settings"}
            </h3>

            <Button variant="ghost" size="icon" aria-label="Close settings" onClick={closeSettings}>
              <X className="h-4 w-4" strokeWidth={1.5} />
            </Button>
          </div>

          <div className="flex-1 overflow-y-auto px-6 pt-1 pb-6">
            <Suspense
              fallback={
                <div className="py-8 text-center text-xs text-[#71717A]">Loading section...</div>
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
