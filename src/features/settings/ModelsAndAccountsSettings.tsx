import { useEffect, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import type { SettingsSubTab } from "../../stores/slices/types";
import { LocalModelsSettings } from "./LocalModelsSettings";
import { ModelsSettings } from "./ModelsSettings";
import { ProvidersSettings } from "./ProvidersSettings";
import { SubscriptionsSettings } from "./SubscriptionsSettings";

type ModelsTabId = "subscriptions" | "api-keys" | "local" | "catalog";

function resolveModelsTab(subTab: SettingsSubTab | null): ModelsTabId {
  if (subTab === "api-keys" || subTab === "local" || subTab === "catalog") {
    return subTab;
  }
  return "subscriptions";
}

export function ModelsAndAccountsSettings() {
  const activeSettingsSubTab = useAppSelector((s) => s.activeSettingsSubTab);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);
  const externalRuntimes = useAppSelector((s) => s.externalRuntimes);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const refreshExternalRuntimes = useAppSelector((s) => s.refreshExternalRuntimes);
  const refreshProviderStatuses = useAppSelector((s) => s.refreshProviderStatuses);
  const discoverLocalEndpoints = useAppSelector((s) => s.discoverLocalEndpoints);

  const [activeTab, setActiveTab] = useState<ModelsTabId>(() =>
    resolveModelsTab(activeSettingsSubTab),
  );

  useEffect(() => {
    if (
      activeSettingsSubTab === "accounts" ||
      activeSettingsSubTab === "subscriptions" ||
      activeSettingsSubTab === "api-keys" ||
      activeSettingsSubTab === "local" ||
      activeSettingsSubTab === "catalog"
    ) {
      setActiveTab(resolveModelsTab(activeSettingsSubTab));
    }
  }, [activeSettingsSubTab]);

  useEffect(() => {
    void refreshExternalRuntimes().catch(() => {});
    void refreshProviderStatuses().catch(() => {});
    void discoverLocalEndpoints().catch(() => {});
  }, [refreshExternalRuntimes, refreshProviderStatuses, discoverLocalEndpoints]);

  const connectedSubAccounts = externalRuntimes.reduce(
    (sum, rt) => sum + rt.accounts.filter((acc) => acc.authenticated).length,
    0,
  );
  const apiKeyCount = credentialAccounts?.apiKeys.length ?? 0;
  const localCount = localDiscoveries.length;

  const tabs: readonly { id: ModelsTabId; label: string; count?: number }[] = [
    { id: "subscriptions", label: "Subscriptions", count: connectedSubAccounts },
    { id: "api-keys", label: "API Keys", count: apiKeyCount },
    { id: "local", label: "Local & Custom", count: localCount },
    { id: "catalog", label: "Model Catalog" },
  ];

  const handleSelectTab = (tab: ModelsTabId) => {
    setActiveTab(tab);
    setActiveSettingsSection("models", tab);
  };

  return (
    <div data-testid="models-accounts-settings" className="flex flex-col gap-5">
      <div
        role="tablist"
        aria-label="Models and accounts views"
        className="inline-flex w-fit flex-wrap items-center gap-0.5 rounded-[10px] bg-[var(--ds-bg-recessed)] p-1"
      >
        {tabs.map((tab) => {
          const selected = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={selected}
              data-testid={`models-subtab-${tab.id}`}
              onClick={() => handleSelectTab(tab.id)}
              className={`ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[7px] px-3 py-1.5 text-xs transition-colors ${
                selected
                  ? "ds-border-small bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                  : "font-normal text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <span>{tab.label}</span>
              {tab.count !== undefined && (
                <span
                  className={`rounded-full px-1.5 py-0.2 text-[10.5px] tabular-nums ${
                    selected
                      ? "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)]"
                      : "text-[var(--ds-text-muted)]"
                  }`}
                >
                  {tab.count}
                </span>
              )}
            </button>
          );
        })}
      </div>

      {activeTab === "subscriptions" && <SubscriptionsSettings />}
      {activeTab === "api-keys" && <ProvidersSettings />}
      {activeTab === "local" && <LocalModelsSettings />}
      {activeTab === "catalog" && <ModelsSettings />}
    </div>
  );
}
