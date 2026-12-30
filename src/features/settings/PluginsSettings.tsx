import { useEffect, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import { CustomMcpSection } from "../integrations/CustomMcpSection";
import { InstalledPluginsSection } from "../integrations/InstalledPluginsSection";
import { HooksTrustSettings } from "./HooksTrustSettings";
import { McpRegistryBrowser } from "./McpRegistryBrowser";

export function PluginsSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const pluginsLoading = useAppSelector((s) => s.pluginsLoading);
  const hooksLoading = useAppSelector((s) => s.hooksLoading);
  const connectorDescriptors = useAppSelector((s) => s.connectorDescriptors);

  const loadPluginsAndMcp = useAppSelector((s) => s.loadPluginsAndMcp);
  const loadProjectHooks = useAppSelector((s) => s.loadProjectHooks);
  const loadConnectorsOverview = useAppSelector((s) => s.loadConnectorsOverview);

  const [activeTab, setActiveTab] = useState<"installed" | "registry">("installed");

  useEffect(() => {
    void loadPluginsAndMcp(activeProjectId);
    void loadProjectHooks(activeProjectId);
  }, [activeProjectId, loadPluginsAndMcp, loadProjectHooks]);

  useEffect(() => {
    if (connectorDescriptors.length === 0) {
      void loadConnectorsOverview();
    }
  }, [connectorDescriptors.length, loadConnectorsOverview]);

  return (
    <section data-testid="plugins-settings" className="flex flex-col gap-6">
      <div className="flex items-center border-b border-[var(--ds-border-color)] pb-3">
        <div
          className="inline-flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5"
          role="tablist"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "installed"}
            data-testid="plugins-tab-installed"
            onClick={() => setActiveTab("installed")}
            className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              activeTab === "installed"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            Installed
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "registry"}
            data-testid="plugins-tab-registry"
            onClick={() => setActiveTab("registry")}
            className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              activeTab === "registry"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            MCP Registry
          </button>
        </div>
      </div>

      {activeTab === "registry" ? (
        <McpRegistryBrowser onInstalled={() => setActiveTab("installed")} />
      ) : (
        <div className="flex flex-col gap-7">
          <CustomMcpSection
            refreshing={pluginsLoading || hooksLoading}
            onRefreshAll={() => {
              void loadPluginsAndMcp(activeProjectId);
              void loadProjectHooks(activeProjectId);
            }}
          />

          <div className="border-t border-[var(--ds-border-color)] pt-6">
            <InstalledPluginsSection />
          </div>

          <div className="border-t border-[var(--ds-border-color)] pt-6">
            <HooksTrustSettings />
          </div>
        </div>
      )}
    </section>
  );
}
