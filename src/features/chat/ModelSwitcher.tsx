import { Check, ChevronDown, RefreshCw, Search, Settings } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import {
  formatAccountRoutePill,
  formatShortRouteBadge,
  formatTokenCount,
  getAvailableCatalogModels,
  groupAvailableModels,
  modelKey,
  type RouteKind,
  routePillClassName,
  type SelectedModel,
  subscriptionServiceName,
  toSelectedModel,
} from "./chatModels";

export interface ModelSwitcherProps {
  disabled?: boolean;
  onSelect?: (model: SelectedModel) => void;
}

function groupDotClassName(kind: RouteKind): string {
  if (kind === "subscription") return "bg-[#60a5fa]";
  if (kind === "api-key") return "bg-[#4ade80]";
  return "bg-[#a1a1aa]";
}

export function ModelSwitcher({ disabled = false, onSelect }: ModelSwitcherProps) {
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const catalogLoading = useAppSelector((s) => s.catalogLoading);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const setSelectedModel = useAppSelector((s) => s.setSelectedModel);
  const refreshCatalog = useAppSelector((s) => s.refreshCatalog);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const containerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    inputRef.current?.focus();
    const handlePointerDown = (event: MouseEvent) => {
      if (
        containerRef.current &&
        event.target instanceof Node &&
        !containerRef.current.contains(event.target)
      ) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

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

  const filteredGroups = useMemo(() => {
    const tokens = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
    const providerDisplayById = new Map(providerStatuses.map((p) => [p.id, p.displayName]));
    const filtered =
      tokens.length === 0
        ? availableModels
        : availableModels.filter((model) => {
            const pill = formatAccountRoutePill(model);
            const route = formatShortRouteBadge(
              model.providerId,
              model.credentialKind,
              model.accountLabel,
            );
            const providerDisplay = providerDisplayById.get(model.providerId) ?? model.providerId;
            const serviceName =
              model.credentialKind === "subscription"
                ? subscriptionServiceName(model.providerId)
                : "";
            const kindKeywords =
              model.routeKind === "subscription"
                ? "sub subscription oauth"
                : model.routeKind === "api-key"
                  ? "api api-key key byok"
                  : "local offline";
            const haystack = [
              model.displayName,
              model.modelId,
              model.providerId,
              providerDisplay,
              serviceName,
              model.accountLabel ?? "",
              pill,
              route,
              kindKeywords,
            ]
              .join(" ")
              .toLowerCase();
            return tokens.every((token) => haystack.includes(token));
          });
    return groupAvailableModels(filtered, providerStatuses);
  }, [availableModels, providerStatuses, query]);

  const handleChoose = (model: SelectedModel) => {
    if (onSelect) {
      onSelect(model);
    } else {
      setSelectedModel(model);
    }
    setOpen(false);
  };

  const activeKey = selectedModel ? modelKey(selectedModel) : null;

  return (
    <div ref={containerRef} className="relative">
      <button
        type="button"
        disabled={disabled}
        data-testid="model-switcher-btn"
        aria-expanded={open}
        aria-haspopup="listbox"
        onClick={() => setOpen((prev) => !prev)}
        className="inline-flex h-7 max-w-[340px] items-center gap-1.5 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-2 text-xs text-[var(--text-primary)] transition-colors hover:border-[#32323a] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-50"
      >
        {selectedModel ? (
          <>
            <span className="truncate font-medium">{selectedModel.displayName}</span>
            <span
              data-testid="model-switcher-active-pill"
              className={`shrink-0 rounded px-1.5 py-0.5 font-mono text-[10px] ${routePillClassName(selectedModel.credentialKind)}`}
            >
              {formatAccountRoutePill(selectedModel)}
            </span>
          </>
        ) : (
          <span className="truncate text-[var(--text-muted)]">Select model</span>
        )}
        <ChevronDown className="h-3 w-3 shrink-0 text-[var(--text-muted)]" strokeWidth={1.5} />
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Select model and route"
          data-testid="model-switcher-popover"
          className="absolute bottom-full left-0 z-40 mb-2 w-96 overflow-hidden rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] shadow-2xl"
        >
          <div className="flex items-center gap-2 border-b border-[var(--border-hairline)] px-2.5 py-2">
            <Search className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" strokeWidth={1.5} />
            <input
              ref={inputRef}
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search model, sub/api/local, or account label..."
              aria-label="Search models"
              data-testid="model-search-input"
              className="w-full bg-transparent text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
            />
          </div>

          <div className="max-h-72 overflow-y-auto p-1.5">
            {availableModels.length === 0 ? (
              <div className="flex flex-col items-start gap-2.5 p-3">
                <p className="text-xs leading-relaxed text-[var(--text-secondary)]">
                  No subscriptions, local endpoints, or API keys are configured yet.
                </p>
                <button
                  type="button"
                  data-testid="configure-models-settings-btn"
                  onClick={() => {
                    setOpen(false);
                    openSettings("providers");
                  }}
                  className="inline-flex items-center gap-1.5 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-2.5 py-1.5 text-xs font-medium text-[var(--text-primary)] transition-colors hover:border-[#32323a]"
                >
                  <Settings className="h-3.5 w-3.5" strokeWidth={1.5} />
                  <span>Configure in Settings</span>
                </button>
              </div>
            ) : filteredGroups.length === 0 ? (
              <p className="px-3 py-5 text-center text-xs text-[var(--text-muted)]">
                No matching models.
              </p>
            ) : (
              filteredGroups.map((group) => (
                <div key={group.id} className="mb-2 last:mb-0">
                  <div className="flex items-center gap-1.5 px-2 py-1 text-[10px] font-medium tracking-wider text-[var(--text-muted)] uppercase">
                    <span
                      aria-hidden="true"
                      className={`h-1.5 w-1.5 shrink-0 rounded-full ${groupDotClassName(group.kind)}`}
                    />
                    <span className="truncate">{group.label}</span>
                  </div>
                  <div role="listbox" className="flex flex-col gap-0.5">
                    {group.models.map((model) => {
                      const key = modelKey(model);
                      const isSelected = key === activeKey;
                      const testId = model.credentialId
                        ? `model-option-${model.credentialKind}-${model.providerId}-${model.credentialId}-${model.modelId}`
                        : `model-option-${model.credentialKind}-${model.providerId}-${model.modelId}`;
                      return (
                        <button
                          key={key}
                          type="button"
                          role="option"
                          aria-selected={isSelected}
                          data-testid={testId}
                          data-credential-id={model.credentialId ?? undefined}
                          data-route-kind={model.routeKind}
                          onClick={() => handleChoose(toSelectedModel(model))}
                          className={`flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs transition-colors ${
                            isSelected
                              ? "bg-[#222229] text-[var(--text-primary)]"
                              : "text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
                          }`}
                        >
                          <div className="flex min-w-0 flex-col">
                            <span className="truncate font-medium text-[var(--text-primary)]">
                              {model.displayName}
                            </span>
                            {model.displayName !== model.modelId && (
                              <span className="truncate font-mono text-[10px] text-[var(--text-muted)]">
                                {model.modelId}
                              </span>
                            )}
                          </div>
                          <div className="flex shrink-0 items-center gap-1.5">
                            <span
                              className={`max-w-[140px] truncate rounded px-1.5 py-0.5 font-mono text-[10px] ${routePillClassName(model.credentialKind)}`}
                            >
                              {formatAccountRoutePill(model)}
                            </span>
                            <span className="font-mono text-[10px] text-[var(--text-muted)]">
                              {formatTokenCount(model.contextWindow)}
                            </span>
                            {isSelected && (
                              <Check
                                className="h-3 w-3 text-[var(--text-primary)]"
                                strokeWidth={1.75}
                              />
                            )}
                          </div>
                        </button>
                      );
                    })}
                  </div>
                </div>
              ))
            )}
          </div>

          <div className="flex items-center justify-between border-t border-[var(--border-hairline)] bg-[var(--bg-primary)] px-2.5 py-1.5">
            <button
              type="button"
              onClick={() => {
                setOpen(false);
                openSettings("providers");
              }}
              className="inline-flex items-center gap-1.5 text-[11px] text-[var(--text-secondary)] transition-colors hover:text-[var(--text-primary)]"
            >
              <Settings className="h-3 w-3" strokeWidth={1.5} />
              <span>Configure in Settings</span>
            </button>
            <button
              type="button"
              disabled={catalogLoading}
              aria-label="Refresh model catalog"
              title="Refresh model catalog"
              onClick={() => void refreshCatalog(true)}
              className="rounded p-1 text-[var(--text-muted)] transition-colors hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)] disabled:opacity-45"
            >
              <RefreshCw
                className={`h-3 w-3 ${catalogLoading ? "animate-spin" : ""}`}
                strokeWidth={1.5}
              />
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
