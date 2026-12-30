import { useEffect, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import { BrowserSettings } from "./BrowserSettings";
import { HooksTrustSettings } from "./HooksTrustSettings";
import { LspSettings } from "./LspSettings";
import { SearchAndRoutingSettings } from "./SearchAndRoutingSettings";
import { TerminalSettings } from "./TerminalSettings";
import { VoiceSettings } from "./VoiceSettings";

type ToolsTabId = "lsp" | "browser" | "terminal" | "search-routing" | "voice" | "hooks";

const SUB_TABS: readonly { id: ToolsTabId; label: string }[] = [
  { id: "lsp", label: "Code Intelligence" },
  { id: "browser", label: "Browser" },
  { id: "terminal", label: "Terminal" },
  { id: "search-routing", label: "Search & Routing" },
  { id: "voice", label: "Voice" },
  { id: "hooks", label: "Hooks Trust" },
];

function isToolsTab(value: string | null): value is ToolsTabId {
  return (
    value === "lsp" ||
    value === "browser" ||
    value === "terminal" ||
    value === "search-routing" ||
    value === "voice" ||
    value === "hooks"
  );
}

export function ExtensionsSettings() {
  const activeSettingsSubTab = useAppSelector((s) => s.activeSettingsSubTab);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const [activeTab, setActiveTab] = useState<ToolsTabId>(
    isToolsTab(activeSettingsSubTab) ? activeSettingsSubTab : "lsp",
  );

  useEffect(() => {
    if (isToolsTab(activeSettingsSubTab)) {
      setActiveTab(activeSettingsSubTab);
    }
  }, [activeSettingsSubTab]);

  const handleSelectTab = (tab: ToolsTabId) => {
    setActiveTab(tab);
    setActiveSettingsSection("extensions", tab);
  };

  return (
    <div data-testid="extensions-settings" className="flex flex-col gap-5">
      <div
        role="tablist"
        aria-label="Tools settings views"
        className="inline-flex w-fit flex-wrap items-center gap-0.5 rounded-[8px] bg-[var(--ds-bg-recessed)] p-0.5"
      >
        {SUB_TABS.map((tab) => {
          const selected = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={selected}
              data-testid={`extensions-subtab-${tab.id}`}
              onClick={() => handleSelectTab(tab.id)}
              className={`ds-focus-ring cursor-pointer rounded-[6px] px-3 py-1 text-xs transition-colors ${
                selected
                  ? "ds-border-small bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                  : "font-normal text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              {tab.label}
            </button>
          );
        })}
      </div>

      {activeTab === "lsp" && <LspSettings />}
      {activeTab === "browser" && <BrowserSettings />}
      {activeTab === "terminal" && <TerminalSettings />}
      {activeTab === "search-routing" && <SearchAndRoutingSettings />}
      {activeTab === "voice" && <VoiceSettings />}
      {activeTab === "hooks" && <HooksTrustSettings standalone />}
    </div>
  );
}
