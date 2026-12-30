import { Check, Search, SlidersHorizontal, X } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorConfigureView } from "../connectors/ConnectorConfigureView";
import { SetupFlowRunner } from "../connectors/SetupFlowRunner";
import { BUILTIN_SHELVES, CATALOG_FILTER_OPTIONS, type CatalogShelfFilter } from "./catalogShelves";
import { IntegrationsCatalogTab } from "./IntegrationsCatalogTab";
import { IntegrationsInstalledTab } from "./IntegrationsInstalledTab";

export function IntegrationsView() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeTab = useAppSelector((s) => s.integrationsTab);
  const focusConnectorId = useAppSelector((s) => s.integrationsFocusConnectorId);
  const focusAccountId = useAppSelector((s) => s.integrationsFocusAccountId);
  const openAddMcpNonce = useAppSelector((s) => s.integrationsOpenAddMcpNonce);

  const descriptors = useAppSelector((s) => s.connectorDescriptors);
  const accounts = useAppSelector((s) => s.connectorAccounts);
  const bindings = useAppSelector((s) => s.connectorBindings);
  const connectorsLoading = useAppSelector((s) => s.connectorsLoading);
  const mcpServers = useAppSelector((s) => s.mcpServers);
  const plugins = useAppSelector((s) => s.plugins);
  const mcpLoading = useAppSelector((s) => s.mcpLoading);
  const pluginsLoading = useAppSelector((s) => s.pluginsLoading);

  const loadConnectorsOverview = useAppSelector((s) => s.loadConnectorsOverview);
  const loadPluginsAndMcp = useAppSelector((s) => s.loadPluginsAndMcp);
  const setIntegrationsTab = useAppSelector((s) => s.setIntegrationsTab);
  const clearIntegrationsFocus = useAppSelector((s) => s.clearIntegrationsFocus);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);

  const [query, setQuery] = useState("");
  const [shelfFilter, setShelfFilter] = useState<CatalogShelfFilter>("all");
  const [filterMenuOpen, setFilterMenuOpen] = useState(false);
  const [setupConnectorId, setSetupConnectorId] = useState<string | null>(focusConnectorId);
  const [configureAccountId, setConfigureAccountId] = useState<string | null>(focusAccountId);

  const filterMenuRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void loadConnectorsOverview();
  }, [loadConnectorsOverview]);

  useEffect(() => {
    void loadPluginsAndMcp(activeProjectId);
  }, [activeProjectId, loadPluginsAndMcp]);

  useEffect(() => {
    if (focusConnectorId) {
      setSetupConnectorId(focusConnectorId);
      setConfigureAccountId(null);
      clearIntegrationsFocus();
    } else if (focusAccountId) {
      setConfigureAccountId(focusAccountId);
      setSetupConnectorId(null);
      clearIntegrationsFocus();
    }
  }, [clearIntegrationsFocus, focusAccountId, focusConnectorId]);

  useEffect(() => {
    if (!filterMenuOpen) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (
        filterMenuRef.current &&
        event.target instanceof Node &&
        !filterMenuRef.current.contains(event.target)
      ) {
        setFilterMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setFilterMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [filterMenuOpen]);

  const descriptorById = useMemo(() => {
    const map = new Map<string, (typeof descriptors)[number]>();
    for (const d of descriptors) map.set(d.id, d);
    return map;
  }, [descriptors]);

  const countByShelfId = useMemo(() => {
    const counts: Partial<Record<CatalogShelfFilter, number>> = {
      all: descriptors.length,
    };
    for (const shelf of BUILTIN_SHELVES) {
      counts[shelf.id as CatalogShelfFilter] = descriptors.filter((d) =>
        shelf.categories.includes(d.category),
      ).length;
    }
    return counts;
  }, [descriptors]);

  const handleRefreshAll = useCallback(() => {
    void loadConnectorsOverview();
    void loadPluginsAndMcp(activeProjectId);
  }, [activeProjectId, loadConnectorsOverview, loadPluginsAndMcp]);

  const handleSwitchTab = (tab: "catalog" | "installed") => {
    setSetupConnectorId(null);
    setConfigureAccountId(null);
    setIntegrationsTab(tab);
  };

  const handleOpenManagedConnector = (connectorId: string) => {
    const existing = accounts.find((a) => a.connectorId === connectorId);
    if (existing) {
      setSetupConnectorId(null);
      setConfigureAccountId(existing.id);
    } else {
      setConfigureAccountId(null);
      setSetupConnectorId(connectorId);
    }
  };

  const installedCount = accounts.length + mcpServers.length + plugins.length;
  const activeSetupDescriptor = setupConnectorId
    ? (descriptorById.get(setupConnectorId) ?? null)
    : null;
  const activeConfigureAccount = configureAccountId
    ? (accounts.find((a) => a.id === configureAccountId) ?? null)
    : null;
  const inDrilldown = Boolean(activeSetupDescriptor || activeConfigureAccount);

  return (
    <main
      aria-label="Integrations"
      data-testid="integrations-view"
      className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto bg-[var(--ds-bg-canvas)]"
    >
      <div className="mx-auto flex w-full max-w-[920px] flex-col gap-6 px-6 pt-7 pb-14 sm:px-8">
        {/* Top bar: Title + Catalog | Installed pill switcher */}
        <div className="flex flex-wrap items-center justify-between gap-4">
          <h1 className="text-[20px] font-semibold tracking-[-0.025em] text-[var(--ds-text-primary)]">
            Integrations
          </h1>

          <div
            role="tablist"
            aria-label="Integrations views"
            className="inline-flex items-center gap-0.5 rounded-full bg-[var(--ds-bg-recessed)] p-1"
          >
            <button
              type="button"
              role="tab"
              aria-selected={!inDrilldown && activeTab === "catalog"}
              data-testid="integrations-tab-catalog"
              onClick={() => handleSwitchTab("catalog")}
              className={`ds-focus-ring cursor-pointer rounded-full px-3.5 py-1 text-[12.5px] transition-colors ${
                !inDrilldown && activeTab === "catalog"
                  ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                  : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              Catalog
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={!inDrilldown && activeTab === "installed"}
              data-testid="integrations-tab-installed"
              onClick={() => handleSwitchTab("installed")}
              className={`ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-full px-3.5 py-1 text-[12.5px] transition-colors ${
                !inDrilldown && activeTab === "installed"
                  ? "bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                  : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <span>Installed</span>
              {installedCount > 0 && (
                <span
                  data-testid="integrations-installed-count"
                  className="font-mono text-[10.5px] text-[var(--ds-text-muted)]"
                >
                  {installedCount}
                </span>
              )}
            </button>
          </div>
        </div>

        {/* Inline drill-down flows (zero modal nesting) */}
        {activeSetupDescriptor ? (
          <div className="mx-auto w-full max-w-[740px]">
            <SetupFlowRunner
              descriptor={activeSetupDescriptor}
              onBack={() => setSetupConnectorId(null)}
              onConnected={(account) => {
                setSetupConnectorId(null);
                setConfigureAccountId(account.id);
              }}
            />
          </div>
        ) : activeConfigureAccount ? (
          <div className="mx-auto w-full max-w-[740px]">
            <ConnectorConfigureView
              account={activeConfigureAccount}
              descriptor={descriptorById.get(activeConfigureAccount.connectorId) ?? null}
              onBack={() => setConfigureAccountId(null)}
            />
          </div>
        ) : activeTab === "catalog" ? (
          <>
            {/* Full-width borderless search + filter button */}
            <div className="flex items-center gap-2.5">
              <div className="flex h-10 min-w-0 flex-1 items-center gap-2.5 rounded-full bg-[var(--ds-bg-recessed)] px-4 transition-colors focus-within:bg-[var(--ds-bg-elevated)] focus-within:shadow-[var(--ds-focus-input)]">
                <Search
                  className="h-4 w-4 shrink-0 text-[var(--ds-text-muted)]"
                  strokeWidth={1.6}
                />
                <input
                  type="text"
                  data-testid="connector-catalog-search"
                  aria-label="Search integrations and MCP servers"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  placeholder="Search integrations & MCP servers…"
                  className="min-w-0 flex-1 bg-transparent text-[13px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
                />
                {query.length > 0 && (
                  <button
                    type="button"
                    aria-label="Clear search"
                    onClick={() => setQuery("")}
                    className="ds-focus-ring cursor-pointer rounded-full p-0.5 text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                  >
                    <X className="h-3.5 w-3.5" strokeWidth={1.7} />
                  </button>
                )}
              </div>

              <div ref={filterMenuRef} className="relative shrink-0">
                <button
                  type="button"
                  data-testid="integrations-filter-btn"
                  aria-label="Filter integration categories"
                  aria-haspopup="menu"
                  aria-expanded={filterMenuOpen}
                  title="Filter categories"
                  onClick={() => setFilterMenuOpen((prev) => !prev)}
                  className={`ds-focus-ring relative inline-flex h-10 w-10 cursor-pointer items-center justify-center rounded-full transition-colors ${
                    filterMenuOpen || shelfFilter !== "all"
                      ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                      : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  }`}
                >
                  <SlidersHorizontal className="h-4 w-4" strokeWidth={1.6} />
                  {shelfFilter !== "all" && (
                    <span
                      aria-hidden="true"
                      className="absolute top-2 right-2 h-1.5 w-1.5 rounded-full bg-[var(--ds-accent)]"
                    />
                  )}
                </button>

                {filterMenuOpen && (
                  <div
                    role="menu"
                    data-testid="integrations-filter-menu"
                    className="ds-menu ds-animate-popover absolute right-0 top-full z-30 mt-2 w-56 rounded-[12px] bg-[var(--ds-bg-elevated)] p-1.5"
                  >
                    {CATALOG_FILTER_OPTIONS.map((opt) => {
                      const active = shelfFilter === opt.id;
                      const count = countByShelfId[opt.id];
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          role="menuitemradio"
                          aria-checked={active}
                          data-testid={`integrations-filter-option-${opt.id}`}
                          onClick={() => {
                            setShelfFilter(opt.id);
                            setFilterMenuOpen(false);
                          }}
                          className={`ds-focus-ring flex w-full cursor-pointer items-center justify-between gap-2 rounded-[8px] px-2.5 py-1.5 text-left text-[12.5px] transition-colors ${
                            active
                              ? "bg-[var(--ds-bg-hover)] font-medium text-[var(--ds-text-primary)]"
                              : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                          }`}
                        >
                          <span className="truncate">{opt.label}</span>
                          <span className="inline-flex shrink-0 items-center gap-1.5">
                            {count !== undefined && count > 0 && (
                              <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                                {count}
                              </span>
                            )}
                            {active && (
                              <Check
                                className="h-3.5 w-3.5 text-[var(--ds-accent)]"
                                strokeWidth={2}
                              />
                            )}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>

            {shelfFilter !== "all" && (
              <div className="flex items-center gap-2">
                <span className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-recessed)] px-3 py-1 text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                  <span>{CATALOG_FILTER_OPTIONS.find((o) => o.id === shelfFilter)?.label}</span>
                  <button
                    type="button"
                    data-testid="integrations-clear-filter-btn"
                    onClick={() => setShelfFilter("all")}
                    className="cursor-pointer text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                  >
                    <X className="h-3 w-3" strokeWidth={1.8} />
                  </button>
                </span>
              </div>
            )}

            <IntegrationsCatalogTab
              descriptors={descriptors}
              accounts={accounts}
              customMcpCount={mcpServers.length}
              loading={connectorsLoading}
              query={query}
              shelfFilter={shelfFilter}
              onSelectShelfFilter={(next) => setShelfFilter(next)}
              onConnectConnector={(connectorId) => {
                setConfigureAccountId(null);
                setSetupConnectorId(connectorId);
              }}
              onConfigureAccount={(accountId) => {
                setSetupConnectorId(null);
                setConfigureAccountId(accountId);
              }}
              onAddCustomMcp={() => openIntegrations({ tab: "installed", openAddMcp: true })}
              onRegistryInstalled={() => handleSwitchTab("installed")}
            />
          </>
        ) : (
          <IntegrationsInstalledTab
            descriptors={descriptors}
            accounts={accounts}
            bindings={bindings}
            openAddMcpNonce={openAddMcpNonce}
            refreshing={connectorsLoading || mcpLoading || pluginsLoading}
            onRefreshAll={handleRefreshAll}
            onConfigureAccount={(accountId) => {
              setSetupConnectorId(null);
              setConfigureAccountId(accountId);
            }}
            onOpenManagedConnector={handleOpenManagedConnector}
            onBrowseCatalog={() => handleSwitchTab("catalog")}
          />
        )}
      </div>
    </main>
  );
}
