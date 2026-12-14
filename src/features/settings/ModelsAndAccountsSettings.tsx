import { useEffect, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import { LocalModelsSettings } from "./LocalModelsSettings";
import { ModelsSettings } from "./ModelsSettings";
import { ProvidersSettings } from "./ProvidersSettings";
import { SubscriptionsSettings } from "./SubscriptionsSettings";

type ModelsTabId = "accounts" | "catalog";

const SUB_TABS: readonly { id: ModelsTabId; label: string }[] = [
  { id: "accounts", label: "Accounts & Endpoints" },
  { id: "catalog", label: "Model Catalog" },
];

export function ModelsAndAccountsSettings() {
  const activeSettingsSubTab = useAppSelector((s) => s.activeSettingsSubTab);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const initialTab: ModelsTabId = activeSettingsSubTab === "catalog" ? "catalog" : "accounts";
  const [activeTab, setActiveTab] = useState<ModelsTabId>(initialTab);

  useEffect(() => {
    if (activeSettingsSubTab === "accounts" || activeSettingsSubTab === "catalog") {
      setActiveTab(activeSettingsSubTab);
    }
  }, [activeSettingsSubTab]);

  const handleSelectTab = (tab: ModelsTabId) => {
    setActiveTab(tab);
    setActiveSettingsSection("models", tab);
  };

  return (
    <div data-testid="models-accounts-settings" className="flex flex-col gap-5">
      <div
        role="tablist"
        aria-label="Models and accounts views"
        className="inline-flex w-fit items-center gap-0.5 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5"
      >
        {SUB_TABS.map((tab) => {
          const selected = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={selected}
              data-testid={`models-subtab-${tab.id}`}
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

      {activeTab === "accounts" ? (
        <div className="flex flex-col gap-8">
          <SubscriptionsSettings />
          <div className="border-t border-[var(--ds-border-color)] pt-6">
            <ProvidersSettings />
          </div>
          <div className="border-t border-[var(--ds-border-color)] pt-6">
            <LocalModelsSettings />
          </div>
        </div>
      ) : (
        <ModelsSettings />
      )}
    </div>
  );
}
