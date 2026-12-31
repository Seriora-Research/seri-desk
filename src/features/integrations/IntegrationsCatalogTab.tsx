import { ChevronDown, ChevronRight, ChevronUp, Loader2, MoreVertical, Plus } from "lucide-react";
import { useMemo, useState } from "react";
import type {
  ConnectorAccountView_Serialize,
  ConnectorDescriptor_Serialize,
} from "../../bindings/tauri";
import { ConnectorIcon, getConnectorBrandTheme } from "../connectors/ConnectorIcon";
import { McpRegistryBrowser } from "../settings/McpRegistryBrowser";
import {
  BUILTIN_SHELVES,
  type CatalogShelfFilter,
  KNOWN_CATEGORIES,
  matchesCatalogQuery,
  SEARCH_SHELF_INITIAL,
  SHELF_CATEGORY_INITIAL,
  SHELF_OVERVIEW_INITIAL,
  SHELF_PAGE_STEP,
  sortDescriptorsForShelf,
} from "./catalogShelves";
import { IntegrationsBanner } from "./IntegrationsBanner";

export type { CatalogShelfFilter } from "./catalogShelves";

interface IntegrationsCatalogTabProps {
  descriptors: readonly ConnectorDescriptor_Serialize[];
  accounts: readonly ConnectorAccountView_Serialize[];
  customMcpCount: number;
  loading: boolean;
  query: string;
  shelfFilter: CatalogShelfFilter;
  onSelectShelfFilter: (filter: CatalogShelfFilter) => void;
  onConnectConnector: (connectorId: string) => void;
  onConfigureAccount: (accountId: string) => void;
  onAddCustomMcp: () => void;
  onRegistryInstalled: () => void;
}

export function IntegrationsCatalogTab({
  descriptors,
  accounts,
  customMcpCount,
  loading,
  query,
  shelfFilter,
  onSelectShelfFilter,
  onConnectConnector,
  onConfigureAccount,
  onAddCustomMcp,
  onRegistryInstalled,
}: IntegrationsCatalogTabProps) {
  const normalizedQuery = query.trim().toLowerCase();
  const hasQuery = normalizedQuery.length > 0;

  // Per-shelf visible cap keyed by active filter + search query for scalable pagination ("+N more" / "Show less").
  const paginationScope = `${shelfFilter}::${normalizedQuery}`;
  const [paginationState, setPaginationState] = useState<{
    scope: string;
    limits: Record<string, number>;
  }>({ scope: paginationScope, limits: {} });
  const visibleLimitByShelf =
    paginationState.scope === paginationScope ? paginationState.limits : {};

  const accountsByConnector = useMemo(() => {
    const map = new Map<string, ConnectorAccountView_Serialize[]>();
    for (const acc of accounts) {
      const list = map.get(acc.connectorId);
      if (list) list.push(acc);
      else map.set(acc.connectorId, [acc]);
    }
    return map;
  }, [accounts]);

  const matchingDescriptors = useMemo(() => {
    if (!hasQuery) return descriptors;
    return descriptors.filter((d) => matchesCatalogQuery(d, normalizedQuery));
  }, [descriptors, hasQuery, normalizedQuery]);

  const renderedShelves = useMemo(() => {
    const shelves: Array<{
      id: string;
      filterable: boolean;
      title: string;
      description: string;
      items: ConnectorDescriptor_Serialize[];
    }> = [];

    for (const spec of BUILTIN_SHELVES) {
      if (shelfFilter !== "all" && shelfFilter !== spec.id) continue;
      const rawItems = matchingDescriptors.filter((d) => spec.categories.includes(d.category));
      if (rawItems.length > 0) {
        shelves.push({
          id: spec.id,
          filterable: true,
          title: spec.title,
          description: spec.description,
          items: sortDescriptorsForShelf(rawItems, accountsByConnector),
        });
      }
    }

    if (shelfFilter === "all") {
      const extra = matchingDescriptors.filter((d) => !KNOWN_CATEGORIES.has(d.category));
      if (extra.length > 0) {
        shelves.push({
          id: "more",
          filterable: false,
          title: "More Integrations",
          description: "Additional built-in tools available in Seri.",
          items: sortDescriptorsForShelf(extra, accountsByConnector),
        });
      }
    }

    return shelves;
  }, [accountsByConnector, matchingDescriptors, shelfFilter]);

  const baseShelfLimit = hasQuery
    ? SEARCH_SHELF_INITIAL
    : shelfFilter === "all"
      ? SHELF_OVERVIEW_INITIAL
      : SHELF_CATEGORY_INITIAL;

  const showBanner = !hasQuery && shelfFilter === "all";
  const showRegistry = shelfFilter === "all" || shelfFilter === "mcp-registry";
  const totalBuiltinMatches = renderedShelves.reduce((acc, s) => acc + s.items.length, 0);

  return (
    <div data-testid="integrations-catalog-tab" className="space-y-9">
      {showBanner && (
        <IntegrationsBanner
          connectedCount={accounts.length}
          customMcpCount={customMcpCount}
          onExploreBridges={() => onSelectShelfFilter("bridges")}
          onAddCustomMcp={onAddCustomMcp}
        />
      )}

      {hasQuery && totalBuiltinMatches > 0 && (
        <div
          data-testid="integrations-search-summary"
          className="flex items-center justify-between px-1 text-[12px] text-[var(--ds-text-muted)]"
        >
          <span>
            {totalBuiltinMatches} built-in{" "}
            {totalBuiltinMatches === 1 ? "integration" : "integrations"} matching "{query.trim()}"
          </span>
        </div>
      )}

      {loading && descriptors.length === 0 ? (
        <div className="flex items-center justify-center gap-2 py-12 text-[12.5px] text-[var(--ds-text-muted)]">
          <Loader2 className="h-4 w-4 animate-spin" />
          <span>Loading integrations…</span>
        </div>
      ) : (
        <>
          {renderedShelves.map((shelf) => {
            const visibleLimit = visibleLimitByShelf[shelf.id] ?? baseShelfLimit;
            const visibleItems = shelf.items.slice(0, visibleLimit);
            const remainingCount = Math.max(0, shelf.items.length - visibleItems.length);
            const isExpanded = visibleLimit > baseShelfLimit;
            const nextStepCount = Math.min(remainingCount, SHELF_PAGE_STEP);

            return (
              <section
                key={shelf.id}
                data-testid={`integrations-shelf-${shelf.id}`}
                className="space-y-3"
              >
                <div className="flex items-start justify-between gap-3 px-1">
                  <div className="min-w-0 space-y-0.5">
                    <div className="flex items-center gap-2">
                      <h3 className="text-[14.5px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
                        {shelf.title}
                      </h3>
                      <span
                        data-testid={`integrations-shelf-count-${shelf.id}`}
                        className="rounded-full bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-muted)]"
                      >
                        {shelf.items.length}
                      </span>
                    </div>
                    <p className="text-[12px] text-[var(--ds-text-muted)]">{shelf.description}</p>
                  </div>

                  {shelf.filterable &&
                    shelfFilter === "all" &&
                    !hasQuery &&
                    shelf.items.length > SHELF_OVERVIEW_INITIAL && (
                      <button
                        type="button"
                        data-testid={`shelf-open-${shelf.id}`}
                        onClick={() => onSelectShelfFilter(shelf.id as CatalogShelfFilter)}
                        className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-0.5 rounded-[6px] px-2 py-1 text-[11.5px] font-medium text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                      >
                        <span>Open</span>
                        <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.7} />
                      </button>
                    )}
                </div>

                <div className="grid grid-cols-1 gap-x-8 gap-y-1 md:grid-cols-2">
                  {visibleItems.map((desc) => {
                    const linkedAccounts = accountsByConnector.get(desc.id) ?? [];
                    const primaryAccount = linkedAccounts[0] ?? null;
                    const connectedCount = linkedAccounts.length;
                    const theme = getConnectorBrandTheme(desc.iconKey);

                    return (
                      <div
                        key={desc.id}
                        data-testid={`connector-card-${desc.id}`}
                        className="group flex items-center justify-between gap-3 rounded-[11px] px-2.5 py-2.5 transition-colors hover:bg-[var(--ds-bg-hover)]/70"
                      >
                        <button
                          type="button"
                          onClick={() => {
                            if (primaryAccount) {
                              onConfigureAccount(primaryAccount.id);
                            } else {
                              onConnectConnector(desc.id);
                            }
                          }}
                          className="ds-focus-ring flex min-w-0 flex-1 cursor-pointer items-center gap-3.5 rounded-[8px] text-left"
                        >
                          <span
                            className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[10px]"
                            style={{ backgroundColor: theme.tint }}
                          >
                            <ConnectorIcon
                              iconKey={desc.iconKey}
                              variant="brand"
                              className="h-5 w-5"
                            />
                          </span>
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="truncate text-[13.5px] font-medium tracking-[-0.015em] text-[var(--ds-text-primary)]">
                                {desc.displayName}
                              </span>
                              {connectedCount > 0 && (
                                <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[var(--ds-success-bg)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--ds-success-text)]">
                                  <span
                                    aria-hidden="true"
                                    className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-green-mid)]"
                                  />
                                  <span>
                                    {connectedCount === 1
                                      ? "Connected"
                                      : `${connectedCount} linked`}
                                  </span>
                                </span>
                              )}
                            </div>
                            <p className="mt-0.5 line-clamp-1 text-[12px] text-[var(--ds-text-muted)]">
                              {desc.tagline}
                            </p>
                          </div>
                        </button>

                        <div className="flex shrink-0 items-center gap-0.5">
                          {!(
                            connectedCount > 0 &&
                            desc.authModes.every((m) => m.flow.kind === "public-mcp")
                          ) && (
                            <button
                              type="button"
                              data-testid={`connector-connect-btn-${desc.id}`}
                              aria-label={
                                connectedCount > 0
                                  ? `Add another ${desc.displayName} account`
                                  : `Connect ${desc.displayName}`
                              }
                              title={connectedCount > 0 ? "Add another account" : "Connect"}
                              onClick={() => onConnectConnector(desc.id)}
                              className={`ds-focus-ring inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)] ${
                                connectedCount > 0 ? "opacity-55 group-hover:opacity-100" : ""
                              }`}
                            >
                              <Plus className="h-4 w-4" strokeWidth={1.75} />
                            </button>
                          )}
                          {primaryAccount && (
                            <button
                              type="button"
                              data-testid={`connector-manage-btn-${desc.id}`}
                              aria-label={`Configure ${desc.displayName}`}
                              title={`Configure ${desc.displayName}`}
                              onClick={() => onConfigureAccount(primaryAccount.id)}
                              className="ds-focus-ring inline-flex h-8 w-8 cursor-pointer items-center justify-center rounded-full text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)]"
                            >
                              <MoreVertical className="h-4 w-4" strokeWidth={1.75} />
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>

                {(remainingCount > 0 || isExpanded) && (
                  <div className="flex items-center gap-2 px-1 pt-0.5">
                    {remainingCount > 0 && (
                      <button
                        type="button"
                        data-testid={`shelf-more-btn-${shelf.id}`}
                        onClick={() =>
                          setPaginationState((prev) => {
                            const currentLimits = prev.scope === paginationScope ? prev.limits : {};
                            return {
                              scope: paginationScope,
                              limits: {
                                ...currentLimits,
                                [shelf.id]:
                                  (currentLimits[shelf.id] ?? baseShelfLimit) + SHELF_PAGE_STEP,
                              },
                            };
                          })
                        }
                        className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-3 py-1 text-[11.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                      >
                        <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.7} />
                        <span>
                          {remainingCount > SHELF_PAGE_STEP
                            ? `+ ${nextStepCount} more (${remainingCount} left)`
                            : `+ ${remainingCount} more`}
                        </span>
                      </button>
                    )}
                    {isExpanded && (
                      <button
                        type="button"
                        data-testid={`shelf-less-btn-${shelf.id}`}
                        onClick={() =>
                          setPaginationState((prev) => {
                            const currentLimits = prev.scope === paginationScope ? prev.limits : {};
                            const next = { ...currentLimits };
                            delete next[shelf.id];
                            return { scope: paginationScope, limits: next };
                          })
                        }
                        className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-full px-2.5 py-1 text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                      >
                        <ChevronUp className="h-3.5 w-3.5" strokeWidth={1.7} />
                        <span>Show less</span>
                      </button>
                    )}
                  </div>
                )}
              </section>
            );
          })}

          {!showRegistry && renderedShelves.length === 0 && (
            <div className="rounded-[12px] bg-[var(--ds-bg-recessed)]/60 py-10 text-center text-[12.5px] text-[var(--ds-text-muted)]">
              No built-in integrations match "{query}".
            </div>
          )}

          {showRegistry && (
            <section data-testid="integrations-shelf-mcp-registry" className="space-y-3 pt-1">
              <div className="space-y-0.5 px-1">
                <h3 className="text-[14.5px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
                  Community MCP Registry
                </h3>
                <p className="text-[12px] text-[var(--ds-text-muted)]">
                  Discover and install remote HTTP or local stdio MCP servers directly from the
                  official registry.
                </p>
              </div>
              <McpRegistryBrowser
                catalogStyle
                externalQuery={query}
                hideSearchBar
                onInstalled={onRegistryInstalled}
                onOpenManagedConnector={onConnectConnector}
              />
            </section>
          )}
        </>
      )}

      <footer className="pt-4 text-[11.5px] leading-relaxed text-[var(--ds-text-muted)]">
        All integrations run locally inside Seri Desktop. API keys, OAuth tokens, and custom MCP
        headers are stored only in your operating system Keychain and never routed through a hosted
        Seri service.
      </footer>
    </div>
  );
}
