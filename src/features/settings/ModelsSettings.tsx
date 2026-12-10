import { RefreshCw, Search, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { ProviderLogo } from "../../components/ProviderLogo";
import { Button } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import {
  type CuratableRouteModel,
  formatTokenCount,
  getAvailableCatalogModels,
  listCuratableRouteModels,
  type RouteKind,
  subscriptionServiceName,
} from "../chat/chatModels";

interface SourceGroup {
  id: string;
  label: string;
  kind: RouteKind;
  kindTag: string;
  items: CuratableRouteModel[];
}

const INITIAL_GROUP_LIMIT = 50;

function providerDisplayName(
  providerId: string,
  providerNames: ReadonlyMap<string, string>,
): string {
  const known = providerNames.get(providerId);
  if (known) return known;
  const fallback: Record<string, string> = {
    anthropic: "Anthropic",
    openai: "OpenAI",
    google: "Google",
    xai: "xAI",
    groq: "Groq",
    openrouter: "OpenRouter",
    vercel: "Vercel AI Gateway",
  };
  return fallback[providerId] ?? providerId;
}

export function ModelsSettings() {
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const catalogLoading = useAppSelector((s) => s.catalogLoading);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const setModelVisibility = useAppSelector((s) => s.setModelVisibility);
  const refreshCatalog = useAppSelector((s) => s.refreshCatalog);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const [query, setQuery] = useState("");
  const [activeFilter, setActiveFilter] = useState<string>("all");
  const [expandedGroups, setExpandedGroups] = useState<Record<string, boolean>>({});
  const searchInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    searchInputRef.current?.focus();
  }, []);

  const providerNames = useMemo(
    () => new Map(providerStatuses.map((p) => [p.id, p.displayName])),
    [providerStatuses],
  );

  const availableModels = useMemo(
    () =>
      getAvailableCatalogModels(
        catalogModels,
        providerStatuses,
        subscriptionsOverview,
        credentialAccounts,
        localDiscoveries,
      ),
    [catalogModels, providerStatuses, subscriptionsOverview, credentialAccounts, localDiscoveries],
  );

  const curatableModels = useMemo(
    () => listCuratableRouteModels(availableModels, modelVisibility),
    [availableModels, modelVisibility],
  );

  const allGroups = useMemo(() => {
    const groupsById = new Map<string, SourceGroup>();
    const orderedIds: string[] = [];

    for (const item of curatableModels) {
      const { model } = item;
      const groupId = `${model.credentialKind}::${model.providerId}`;
      let group = groupsById.get(groupId);
      if (!group) {
        const label =
          model.routeKind === "subscription"
            ? `${subscriptionServiceName(model.providerId)} Subscription`
            : model.routeKind === "local"
              ? (model.accountLabel ?? "Local Models")
              : providerDisplayName(model.providerId, providerNames);
        const kindTag =
          model.routeKind === "subscription"
            ? "Sub"
            : model.routeKind === "local"
              ? "Local"
              : "API";
        group = {
          id: groupId,
          label,
          kind: model.routeKind,
          kindTag,
          items: [],
        };
        groupsById.set(groupId, group);
        orderedIds.push(groupId);
      }
      group.items.push(item);
    }

    const kindOrder: Record<RouteKind, number> = {
      subscription: 0,
      local: 1,
      "api-key": 2,
    };

    return orderedIds
      .map((id) => groupsById.get(id))
      .filter((group): group is SourceGroup => Boolean(group))
      .sort((a, b) => kindOrder[a.kind] - kindOrder[b.kind]);
  }, [curatableModels, providerNames]);

  const enabledCount = useMemo(
    () => curatableModels.filter((item) => item.enabled).length,
    [curatableModels],
  );

  const filteredGroups = useMemo(() => {
    const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const hasSearch = tokens.length > 0;

    return allGroups
      .filter((group) => {
        if (activeFilter === "all" || activeFilter === "enabled") {
          return true;
        }
        return group.id === activeFilter;
      })
      .map((group) => {
        const matching = group.items.filter((item) => {
          if (activeFilter === "enabled" && !item.enabled) {
            return false;
          }
          if (!hasSearch) {
            return true;
          }
          const haystack = [
            item.model.displayName,
            item.model.modelId,
            item.model.providerId,
            group.label,
            group.kindTag,
            ...item.accountLabels,
          ]
            .join(" ")
            .toLowerCase();
          return tokens.every((token) => haystack.includes(token));
        });

        const sorted = [...matching].sort((a, b) => {
          if (!hasSearch && a.enabled !== b.enabled) {
            return a.enabled ? -1 : 1;
          }
          return a.model.displayName.localeCompare(b.model.displayName);
        });

        return {
          ...group,
          items: sorted,
        };
      })
      .filter((group) => group.items.length > 0);
  }, [allGroups, activeFilter, query]);

  return (
    <div className="flex h-full flex-col gap-4">
      <div className="flex items-start justify-between gap-3">
        <div>
          <h3 className="text-sm font-medium text-[var(--text-primary)]">Models</h3>
          <p className="mt-1 text-xs text-[var(--text-secondary)]">
            Choose which models appear in the chat model selector. All tool-capable models remain
            searchable here.
          </p>
        </div>
        <button
          type="button"
          disabled={catalogLoading}
          onClick={() => void refreshCatalog(true)}
          aria-label="Refresh model catalog"
          title="Refresh model catalog"
          className="inline-flex h-7 items-center gap-1.5 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2.5 text-xs text-[var(--text-secondary)] transition-colors hover:border-[var(--border-subtle)] hover:text-[var(--text-primary)] disabled:opacity-45"
        >
          <RefreshCw
            className={`h-3 w-3 ${catalogLoading ? "animate-spin" : ""}`}
            strokeWidth={1.6}
          />
          <span>Refresh</span>
        </button>
      </div>

      {curatableModels.length === 0 ? (
        <div className="flex flex-col items-start gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-5">
          <p className="text-xs leading-relaxed text-[var(--text-secondary)]">
            No subscriptions, API keys, or local endpoints are connected yet. Connect a service to
            choose which models appear in your chat switcher.
          </p>
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              variant="primary"
              onClick={() => setActiveSettingsSection("subscriptions")}
            >
              Connect Subscription
            </Button>
            <Button
              size="sm"
              variant="secondary"
              onClick={() => setActiveSettingsSection("providers")}
            >
              Add API Key
            </Button>
          </div>
        </div>
      ) : (
        <>
          <div className="flex items-center gap-2 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2 focus-within:border-[var(--border-subtle)]">
            <Search className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" strokeWidth={1.6} />
            <input
              ref={searchInputRef}
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search models, providers, or services..."
              aria-label="Search models"
              data-testid="settings-models-search"
              className="w-full bg-transparent text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
            />
            {query.length > 0 && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => setQuery("")}
                className="rounded p-0.5 text-[var(--text-muted)] transition-colors hover:text-[var(--text-primary)]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.75} />
              </button>
            )}
          </div>

          <div
            className="flex flex-wrap items-center gap-1.5"
            role="tablist"
            aria-label="Filter models"
          >
            <button
              type="button"
              role="tab"
              aria-selected={activeFilter === "all"}
              data-testid="models-filter-all"
              onClick={() => setActiveFilter("all")}
              className={`rounded-md px-2.5 py-1 text-[11.5px] transition-colors ${
                activeFilter === "all"
                  ? "bg-white/[0.1] font-medium text-[#FAFAFA]"
                  : "text-[#8E8E99] hover:bg-white/[0.04] hover:text-[#FAFAFA]"
              }`}
            >
              All ({curatableModels.length})
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeFilter === "enabled"}
              data-testid="models-filter-enabled"
              onClick={() => setActiveFilter("enabled")}
              className={`rounded-md px-2.5 py-1 text-[11.5px] transition-colors ${
                activeFilter === "enabled"
                  ? "bg-white/[0.1] font-medium text-[#FAFAFA]"
                  : "text-[#8E8E99] hover:bg-white/[0.04] hover:text-[#FAFAFA]"
              }`}
            >
              Enabled ({enabledCount})
            </button>
            {allGroups.map((group) => (
              <button
                key={group.id}
                type="button"
                role="tab"
                aria-selected={activeFilter === group.id}
                data-testid={`models-filter-${group.id}`}
                onClick={() => setActiveFilter(group.id)}
                className={`rounded-md px-2.5 py-1 text-[11.5px] transition-colors ${
                  activeFilter === group.id
                    ? "bg-white/[0.1] font-medium text-[#FAFAFA]"
                    : "text-[#8E8E99] hover:bg-white/[0.04] hover:text-[#FAFAFA]"
                }`}
              >
                {group.label} ({group.items.length})
              </button>
            ))}
          </div>

          <div className="min-h-0 flex-1 space-y-5 overflow-y-auto pr-1">
            {filteredGroups.length === 0 ? (
              <p className="py-10 text-center text-xs text-[var(--text-muted)]">
                No matching models.
              </p>
            ) : (
              filteredGroups.map((group) => {
                const isExpanded = Boolean(expandedGroups[group.id]) || query.trim().length > 0;
                const enabledInGroup = group.items.filter((item) => item.enabled).length;
                const visibleLimit = Math.max(INITIAL_GROUP_LIMIT, enabledInGroup + 10);
                const visibleItems = isExpanded ? group.items : group.items.slice(0, visibleLimit);
                const hiddenCount = group.items.length - visibleItems.length;

                return (
                  <section key={group.id} className="space-y-1.5">
                    <div className="flex items-center justify-between gap-2 px-1">
                      <div className="flex items-center gap-2">
                        <span className="text-[11.5px] font-medium text-[#8E8E99]">
                          {group.label}
                        </span>
                        <span className="text-[10.5px] text-[#52525B]">{group.kindTag}</span>
                      </div>
                      <span className="text-[11px] text-[#71717A]">
                        {enabledInGroup} / {group.items.length} enabled
                      </span>
                    </div>

                    <div className="divide-y divide-white/[0.05] overflow-hidden rounded-lg border border-white/[0.07] bg-[var(--bg-surface)]">
                      {visibleItems.map((entry) => {
                        const { model } = entry;
                        const showSlug = model.modelId !== model.displayName;
                        return (
                          <div
                            key={entry.key}
                            data-testid={`settings-model-row-${entry.key}`}
                            className="flex items-center justify-between gap-3 px-3 py-2 transition-colors hover:bg-white/[0.02]"
                          >
                            <div className="flex min-w-0 items-center gap-2.5">
                              <ProviderLogo
                                providerId={model.providerId}
                                credentialKind={model.credentialKind}
                                className="h-4 w-4 shrink-0"
                              />
                              <div className="min-w-0">
                                <div className="flex items-center gap-2">
                                  <span className="truncate text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                                    {model.displayName}
                                  </span>
                                  <span className="shrink-0 text-[11px] text-[#71717A]">
                                    {formatTokenCount(model.contextWindow)}
                                  </span>
                                </div>
                                {showSlug && (
                                  <div className="truncate font-mono text-[11px] text-[#71717A]">
                                    {model.modelId}
                                  </div>
                                )}
                              </div>
                            </div>

                            <button
                              type="button"
                              role="switch"
                              aria-checked={entry.enabled}
                              aria-label={`Toggle ${model.displayName}`}
                              data-testid={`model-visibility-toggle-${entry.key}`}
                              onClick={() =>
                                void setModelVisibility({ [entry.key]: !entry.enabled })
                              }
                              className={`relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white/40 ${
                                entry.enabled ? "bg-[#FAFAFA]" : "bg-white/[0.16]"
                              }`}
                            >
                              <span
                                aria-hidden="true"
                                className={`pointer-events-none block h-[14px] w-[14px] rounded-full transition-transform ${
                                  entry.enabled
                                    ? "translate-x-[16px] bg-[#09090B]"
                                    : "translate-x-[2px] bg-[#A1A1AA]"
                                }`}
                              />
                            </button>
                          </div>
                        );
                      })}
                    </div>

                    {hiddenCount > 0 && (
                      <button
                        type="button"
                        onClick={() => setExpandedGroups((prev) => ({ ...prev, [group.id]: true }))}
                        className="w-full rounded-md border border-dashed border-white/[0.08] py-1.5 text-center text-[11.5px] text-[#8E8E99] transition-colors hover:border-white/[0.14] hover:text-[#FAFAFA]"
                      >
                        Show {hiddenCount} more models in {group.label}
                      </button>
                    )}
                  </section>
                );
              })
            )}
          </div>
        </>
      )}
    </div>
  );
}
