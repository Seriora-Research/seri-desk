import { Check, ChevronDown, RefreshCw, Search, Settings } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { CredentialKind } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import {
  formatAccountRoutePill,
  formatAccountTriggerLabel,
  formatShortRouteBadge,
  formatTokenCount,
  getAvailableCatalogModels,
  groupAvailableModels,
  modelKey,
  type RouteKind,
  type SelectedModel,
  subscriptionServiceName,
  toSelectedModel,
} from "./chatModels";

export interface ModelSwitcherProps {
  disabled?: boolean;
  onSelect?: (model: SelectedModel) => void;
}

function groupDotClassName(kind: RouteKind): string {
  if (kind === "subscription") return "bg-[#818cf8]";
  if (kind === "api-key") return "bg-[#34d399]";
  return "bg-[#a1a1aa]";
}

function credentialDotClassName(kind: CredentialKind): string {
  if (kind === "subscription") return "bg-[#818cf8]";
  if (kind === "apiKey") return "bg-[#34d399]";
  return "bg-[#a1a1aa]";
}

function credentialRouteKind(kind: CredentialKind): RouteKind {
  if (kind === "subscription") return "subscription";
  if (kind === "apiKey") return "api-key";
  return "local";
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
        data-route-kind={
          selectedModel ? credentialRouteKind(selectedModel.credentialKind) : undefined
        }
        aria-expanded={open}
        aria-haspopup="listbox"
        onClick={() => setOpen((prev) => !prev)}
        className="inline-flex h-7 max-w-[340px] items-center gap-1.5 rounded-lg px-2 py-1 text-left text-[var(--text-primary)] transition-colors hover:bg-white/[0.05] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-50"
      >
        {selectedModel ? (
          <>
            <span
              aria-hidden="true"
              className={`h-1.5 w-1.5 shrink-0 rounded-full ${credentialDotClassName(selectedModel.credentialKind)}`}
            />
            <span className="truncate text-[12.5px] font-semibold tracking-[-0.01em] text-[var(--text-primary)]">
              {selectedModel.displayName}
            </span>
            <span
              data-testid="model-switcher-active-pill"
              className="shrink-0 truncate text-[11.5px] font-normal text-[var(--text-muted)]"
            >
              {formatAccountTriggerLabel(selectedModel)}
            </span>
          </>
        ) : (
          <span className="truncate text-[12.5px] text-[var(--text-muted)]">Select model</span>
        )}
        <ChevronDown className="h-3 w-3 shrink-0 text-[var(--text-muted)]" strokeWidth={1.75} />
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Select model and route"
          data-testid="model-switcher-popover"
          className="absolute bottom-full left-0 z-40 mb-2 w-80 overflow-hidden rounded-xl border border-white/[0.08] bg-[#111114] shadow-2xl"
        >
          <div className="flex items-center gap-2 border-b border-white/[0.06] px-3 py-2.5">
            <Search className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" strokeWidth={1.5} />
            <input
              ref={inputRef}
              type="text"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              placeholder="Search models or accounts..."
              aria-label="Search models"
              data-testid="model-search-input"
              className="w-full bg-transparent text-[12.5px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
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
                  className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1.5 text-xs font-medium text-[var(--text-primary)] transition-colors hover:bg-white/[0.08]"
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
                <div key={group.id} className="mb-2.5 last:mb-0">
                  <div
                    data-testid="model-group-header"
                    className="flex items-center justify-between gap-2 px-2.5 py-1 text-[11.5px] font-medium tracking-[-0.01em] text-[var(--text-secondary)]"
                  >
                    <div className="flex min-w-0 items-center gap-1.5">
                      <span
                        aria-hidden="true"
                        className={`h-1.5 w-1.5 shrink-0 rounded-full ${groupDotClassName(group.kind)}`}
                      />
                      <span className="truncate">{group.label}</span>
                    </div>
                    <span className="shrink-0 text-[10.5px] font-normal text-[var(--text-muted)]">
                      {group.kindTag}
                    </span>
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
                          className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors ${
                            isSelected
                              ? "bg-white/[0.08] text-[var(--text-primary)]"
                              : "text-[var(--text-secondary)] hover:bg-white/[0.04] hover:text-[var(--text-primary)]"
                          }`}
                        >
                          <div className="flex min-w-0 flex-col">
                            <span className="truncate text-[12.5px] font-semibold tracking-[-0.01em] text-[var(--text-primary)]">
                              {model.displayName}
                            </span>
                            {model.displayName !== model.modelId && (
                              <span className="truncate font-mono text-[10.5px] text-[var(--text-muted)]">
                                {model.modelId}
                              </span>
                            )}
                          </div>
                          <div className="flex shrink-0 items-center gap-2">
                            <span className="font-mono text-[10.5px] text-[var(--text-muted)]">
                              {formatTokenCount(model.contextWindow)}
                            </span>
                            {isSelected && (
                              <Check
                                className="h-3.5 w-3.5 text-[var(--text-primary)]"
                                strokeWidth={2}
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

          <div className="flex items-center justify-between border-t border-white/[0.06] bg-[#0c0c0f] px-3 py-2">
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
