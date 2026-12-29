import { useEffect, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import { BrowserSettings } from "./BrowserSettings";
import { LspSettings } from "./LspSettings";
import { PluginsSettings } from "./PluginsSettings";
import { SearchAndRoutingSettings } from "./SearchAndRoutingSettings";
import { VoiceSettings } from "./VoiceSettings";

type ExtensionsTabId = "plugins" | "lsp" | "browser" | "search-routing" | "voice";

const SUB_TABS: readonly { id: ExtensionsTabId; label: string }[] = [
  { id: "plugins", label: "Plugins & Custom MCP" },
  { id: "lsp", label: "Code Intelligence" },
  { id: "browser", label: "Browser" },
  { id: "search-routing", label: "Search & Routing" },
  { id: "voice", label: "Voice" },
];

function isExtensionsTab(value: string | null): value is ExtensionsTabId {
  return (
    value === "plugins" ||
    value === "lsp" ||
    value === "browser" ||
    value === "search-routing" ||
    value === "voice"
  );
}

export function ExtensionsSettings() {
  const activeSettingsSubTab = useAppSelector((s) => s.activeSettingsSubTab);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const [activeTab, setActiveTab] = useState<ExtensionsTabId>(
    isExtensionsTab(activeSettingsSubTab) ? activeSettingsSubTab : "plugins",
  );

  useEffect(() => {
    if (isExtensionsTab(activeSettingsSubTab)) {
      setActiveTab(activeSettingsSubTab);
    }
  }, [activeSettingsSubTab]);

  const handleSelectTab = (tab: ExtensionsTabId) => {
    setActiveTab(tab);
    setActiveSettingsSection("extensions", tab);
  };

  return (
    <div data-testid="extensions-settings" className="flex flex-col gap-5">
      <div
        role="tablist"
        aria-label="Extensions and tools views"
        className="inline-flex w-fit flex-wrap items-center gap-0.5 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5"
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

      {activeTab === "plugins" && <PluginsSettings />}
      {activeTab === "lsp" && <LspSettings />}
      {activeTab === "browser" && <BrowserSettings />}
      {activeTab === "search-routing" && <SearchAndRoutingSettings />}
      {activeTab === "voice" && <VoiceSettings />}
    </div>
  );
}
