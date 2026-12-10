import { Check, ChevronDown, ChevronRight, RefreshCw, Search, Settings, Zap } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { CredentialKind } from "../../bindings/tauri";
import { ProviderLogo } from "../../components/ProviderLogo";
import { useAppSelector } from "../../stores/appStore";
import {
  type AvailableModelOption,
  formatAccountRoutePill,
  formatAccountTriggerLabel,
  formatEffortLabel,
  formatModelOptionSummary,
  formatShortRouteBadge,
  getAvailableCatalogModels,
  groupAvailableModels,
  type ModelExecutionPrefs,
  modelHasConfigurableOptions,
  modelKey,
  type RouteKind,
  resolveModelExecutionState,
  type SelectedModel,
  shouldShowTriggerAccountLabel,
  subscriptionServiceName,
  supportedEffortsFor,
  supportsFastMode,
  toSelectedModel,
} from "./chatModels";

export interface ModelSwitcherProps {
  disabled?: boolean;
  onSelect?: (model: SelectedModel) => void;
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
  const selectedEffort = useAppSelector((s) => s.selectedEffort);
  const selectedContextWindow = useAppSelector((s) => s.selectedContextWindow);
  const selectedSpeedMode = useAppSelector((s) => s.selectedSpeedMode);
  const modelPrefsByKey = useAppSelector((s) => s.modelPrefsByKey);
  const setSelectedModel = useAppSelector((s) => s.setSelectedModel);
  const selectModelWithPrefs = useAppSelector((s) => s.selectModelWithPrefs);
  const refreshCatalog = useAppSelector((s) => s.refreshCatalog);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [inspectedKey, setInspectedKey] = useState<string | null>(null);
  const containerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const activeKey = selectedModel ? modelKey(selectedModel) : null;

  useEffect(() => {
    if (!open) {
      setQuery("");
      setInspectedKey(null);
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

  const visibleModels = useMemo(
    () => filteredGroups.flatMap((group) => group.models),
    [filteredGroups],
  );

  const flyoutModel = useMemo(() => {
    if (!open || !inspectedKey) {
      return null;
    }
    const found = visibleModels.find((model) => modelKey(model) === inspectedKey) ?? null;
    return found && modelHasConfigurableOptions(found) ? found : null;
  }, [open, inspectedKey, visibleModels]);

  const resolveOptionsForModel = (model: AvailableModelOption) => {
    if (modelKey(model) === activeKey) {
      return {
        selectedEffort,
        selectedContextWindow,
        selectedSpeedMode,
      };
    }
    return resolveModelExecutionState(toSelectedModel(model), modelPrefsByKey, selectedEffort);
  };

  const handleToggleOpen = () => {
    setOpen((prev) => {
      const next = !prev;
      if (next) {
        setInspectedKey(activeKey);
      }
      return next;
    });
  };

  const handleChoose = (model: SelectedModel) => {
    if (onSelect) {
      onSelect(model);
    } else {
      setSelectedModel(model);
    }
    setOpen(false);
  };

  const handleUpdateOption = (
    model: AvailableModelOption,
    patch: ModelExecutionPrefs,
    closeAfter: boolean,
  ) => {
    const selected = toSelectedModel(model);
    selectModelWithPrefs(selected, patch);
    onSelect?.(selected);
    setInspectedKey(modelKey(model));
    if (closeAfter) {
      setOpen(false);
    }
  };

  const activeSummary = selectedModel
    ? formatModelOptionSummary(
        selectedModel,
        selectedEffort,
        selectedContextWindow,
        selectedSpeedMode,
        { includeContext: false, includeFast: false },
      )
    : null;
  const activeFastOn = Boolean(
    selectedModel && supportsFastMode(selectedModel) && selectedSpeedMode === "fast",
  );
  const showTriggerAccountLabel = Boolean(
    selectedModel && shouldShowTriggerAccountLabel(availableModels, selectedModel),
  );

  const flyoutState = flyoutModel ? resolveOptionsForModel(flyoutModel) : null;
  const flyoutEfforts = flyoutModel ? supportedEffortsFor(flyoutModel.reasoning) : [];
  const flyoutHasEffort = flyoutEfforts.length > 0;
  const flyoutHasContext = Boolean(flyoutModel && flyoutModel.contextTiers.length > 1);
  const flyoutHasFast = Boolean(flyoutModel && supportsFastMode(flyoutModel));
  const flyoutActiveContextTier =
    flyoutModel && flyoutHasContext && flyoutState
      ? (flyoutModel.contextTiers.find(
          (tier) => tier.tokens === flyoutState.selectedContextWindow,
        ) ??
        flyoutModel.contextTiers.find((tier) => tier.isDefault) ??
        flyoutModel.contextTiers[0] ??
        null)
      : null;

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
        onClick={handleToggleOpen}
        className="inline-flex h-7 max-w-[420px] items-center gap-1.5 rounded-lg px-2 text-left text-[12.5px] text-[#FAFAFA] transition-colors hover:bg-white/[0.05] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)] disabled:pointer-events-none disabled:opacity-50"
      >
        {selectedModel ? (
          <>
            <ProviderLogo
              providerId={selectedModel.providerId}
              credentialKind={selectedModel.credentialKind}
              className="h-3.5 w-3.5 shrink-0"
            />
            <span className="truncate font-semibold tracking-[-0.01em] text-[#FAFAFA]">
              {selectedModel.displayName}
            </span>
            {activeSummary && (
              <span
                data-testid="model-switcher-option-summary"
                className="shrink-0 text-[12px] text-[#8E8E99]"
              >
                {activeSummary}
              </span>
            )}
            {activeFastOn && (
              <span
                data-testid="model-switcher-fast-indicator"
                className="inline-flex shrink-0 items-center gap-0.5 text-[11.5px] font-medium text-[#4ADE80]"
              >
                <Zap
                  aria-hidden="true"
                  className="h-3 w-3 shrink-0 fill-[#4ADE80] text-[#4ADE80]"
                  strokeWidth={1.75}
                />
                <span>Fast</span>
              </span>
            )}
            {showTriggerAccountLabel && (
              <span
                data-testid="model-switcher-active-pill"
                className="shrink-0 truncate text-[11.5px] font-normal text-[#71717A]"
              >
                {formatAccountTriggerLabel(selectedModel)}
              </span>
            )}
          </>
        ) : (
          <span className="truncate text-[12.5px] text-[#8E8E99]">Select model</span>
        )}
        <ChevronDown className="h-3 w-3 shrink-0 text-[#71717A]" strokeWidth={1.75} />
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Select model and route"
          data-testid="model-switcher-popover"
          className="absolute bottom-full left-0 z-40 mb-2"
        >
          <div className="flex max-h-[min(65vh,380px)] w-[310px] flex-col overflow-hidden rounded-xl border border-white/[0.08] bg-[#141418] shadow-2xl">
            <div className="flex shrink-0 items-center justify-between gap-2 border-b border-white/[0.06] px-3 py-2">
              <span className="shrink-0 text-[11.5px] font-medium text-[#71717A]">Model</span>
              <div className="flex min-w-0 flex-1 items-center gap-1.5 rounded-md bg-white/[0.03] px-2 py-1">
                <Search className="h-3 w-3 shrink-0 text-[#71717A]" strokeWidth={1.5} />
                <input
                  ref={inputRef}
                  type="text"
                  value={query}
                  onChange={(event) => setQuery(event.target.value)}
                  placeholder="Search..."
                  aria-label="Search models"
                  data-testid="model-search-input"
                  className="w-full bg-transparent text-[12px] text-[#FAFAFA] placeholder:text-[#71717A] focus:outline-none"
                />
              </div>
            </div>

            <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
              {availableModels.length === 0 ? (
                <div className="flex flex-col items-start gap-2.5 p-3">
                  <p className="text-xs leading-relaxed text-[#8E8E99]">
                    No subscriptions, local endpoints, or API keys are configured yet.
                  </p>
                  <button
                    type="button"
                    data-testid="configure-models-settings-btn"
                    onClick={() => {
                      setOpen(false);
                      openSettings("providers");
                    }}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-white/[0.08] bg-white/[0.04] px-2.5 py-1.5 text-xs font-medium text-[#FAFAFA] transition-colors hover:bg-white/[0.08]"
                  >
                    <Settings className="h-3.5 w-3.5" strokeWidth={1.5} />
                    <span>Configure in Settings</span>
                  </button>
                </div>
              ) : filteredGroups.length === 0 ? (
                <p className="px-3 py-5 text-center text-xs text-[#71717A]">No matching models.</p>
              ) : (
                filteredGroups.map((group) => (
                  <div key={group.id} className="mb-2 last:mb-0">
                    <div
                      data-testid="model-group-header"
                      className="flex items-center justify-between gap-2 px-2.5 py-1 text-[11px] font-medium tracking-[-0.01em] text-[#71717A]"
                    >
                      <span className="truncate">{group.label}</span>
                      <span className="shrink-0 text-[10.5px] font-normal text-[#52525B]">
                        {group.kindTag}
                      </span>
                    </div>
                    <div role="listbox" className="flex flex-col gap-0.5">
                      {group.models.map((model) => {
                        const key = modelKey(model);
                        const isSelected = key === activeKey;
                        const isInspected = key === inspectedKey;
                        const hasOptions = modelHasConfigurableOptions(model);
                        const resolved = resolveOptionsForModel(model);
                        const rowSummary = formatModelOptionSummary(
                          model,
                          resolved.selectedEffort,
                          resolved.selectedContextWindow,
                          resolved.selectedSpeedMode,
                          { includeContext: false, includeFast: false },
                        );
                        const rowFastOn =
                          supportsFastMode(model) && resolved.selectedSpeedMode === "fast";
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
                            onMouseEnter={() => setInspectedKey(key)}
                            onFocus={() => setInspectedKey(key)}
                            onClick={() => handleChoose(toSelectedModel(model))}
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors ${
                              isSelected
                                ? "bg-white/[0.08]"
                                : isInspected
                                  ? "bg-white/[0.05]"
                                  : "hover:bg-white/[0.04]"
                            }`}
                          >
                            <div className="flex min-w-0 items-center gap-2">
                              <ProviderLogo
                                providerId={model.providerId}
                                credentialKind={model.credentialKind}
                                className="h-3.5 w-3.5 shrink-0"
                              />
                              <span className="truncate text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                                {model.displayName}
                              </span>
                              {rowSummary && (
                                <span className="shrink-0 text-[12px] text-[#8E8E99]">
                                  {rowSummary}
                                </span>
                              )}
                              {rowFastOn && (
                                <Zap
                                  aria-hidden="true"
                                  className="h-3 w-3 shrink-0 fill-[#4ADE80] text-[#4ADE80]"
                                  strokeWidth={1.75}
                                />
                              )}
                            </div>
                            <div className="flex shrink-0 items-center gap-1">
                              {isSelected && (
                                <Check className="h-3.5 w-3.5 text-[#FAFAFA]" strokeWidth={2} />
                              )}
                              {hasOptions && (
                                <ChevronRight
                                  aria-hidden="true"
                                  className="h-3.5 w-3.5 text-[#71717A]"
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

            <div className="flex shrink-0 items-center justify-between border-t border-white/[0.06] bg-[#101014] px-3 py-1.5">
              <button
                type="button"
                onClick={() => {
                  setOpen(false);
                  openSettings("providers");
                }}
                className="inline-flex items-center gap-1.5 text-[11px] text-[#8E8E99] transition-colors hover:text-[#FAFAFA]"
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
                className="rounded p-1 text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA] disabled:opacity-45"
              >
                <RefreshCw
                  className={`h-3 w-3 ${catalogLoading ? "animate-spin" : ""}`}
                  strokeWidth={1.5}
                />
              </button>
            </div>
          </div>

          {flyoutModel && flyoutState && (
            <div className="absolute bottom-0 left-full z-50 pl-1.5">
              <section
                data-testid="model-options-flyout"
                aria-label={`${flyoutModel.displayName} options`}
                className="max-h-[min(70vh,420px)] w-[196px] overflow-y-auto rounded-xl border border-white/[0.08] bg-[#141418] p-1.5 shadow-2xl"
              >
                {flyoutHasEffort && (
                  <div>
                    <div className="px-2.5 py-0.5 text-[11px] font-medium text-[#71717A]">
                      Thinking effort
                    </div>
                    <div
                      role="listbox"
                      aria-label="Thinking effort"
                      className="flex flex-col gap-0.5"
                    >
                      {flyoutEfforts.map((level) => {
                        const active = flyoutState.selectedEffort === level;
                        return (
                          <button
                            key={level}
                            type="button"
                            role="option"
                            aria-selected={active}
                            data-testid={`effort-option-${level}`}
                            onClick={() => handleUpdateOption(flyoutModel, { effort: level }, true)}
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1 text-left text-[12.5px] transition-colors ${
                              active
                                ? "bg-white/[0.08] font-semibold text-[#FAFAFA]"
                                : "text-[#D4D4D8] hover:bg-white/[0.05] hover:text-[#FAFAFA]"
                            }`}
                          >
                            <span>{formatEffortLabel(flyoutModel.reasoning, level)}</span>
                            {active && (
                              <Check
                                className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]"
                                strokeWidth={2}
                              />
                            )}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}

                {flyoutHasEffort && flyoutHasContext && (
                  <div className="my-1 border-t border-white/[0.06]" />
                )}

                {flyoutHasContext && (
                  <div>
                    <div className="px-2.5 py-0.5 text-[11px] font-medium text-[#71717A]">
                      Context window
                    </div>
                    <div
                      role="listbox"
                      aria-label="Context window"
                      className="flex flex-col gap-0.5"
                    >
                      {flyoutModel.contextTiers.map((tier) => {
                        const active = flyoutActiveContextTier?.tokens === tier.tokens;
                        return (
                          <button
                            key={tier.id}
                            type="button"
                            role="option"
                            aria-selected={active}
                            data-testid={`context-option-${tier.id}`}
                            onClick={() =>
                              handleUpdateOption(flyoutModel, { contextWindow: tier.tokens }, true)
                            }
                            className={`flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1 text-left text-[12.5px] transition-colors ${
                              active
                                ? "bg-white/[0.08] font-semibold text-[#FAFAFA]"
                                : "text-[#D4D4D8] hover:bg-white/[0.05] hover:text-[#FAFAFA]"
                            }`}
                          >
                            <span>{tier.label}</span>
                            {active && (
                              <Check
                                className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]"
                                strokeWidth={2}
                              />
                            )}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}

                {(flyoutHasEffort || flyoutHasContext) && flyoutHasFast && (
                  <div className="my-1 border-t border-white/[0.06]" />
                )}

                {flyoutHasFast && (
                  <div className="flex items-center justify-between px-2.5 py-1">
                    <span className="inline-flex items-center gap-1.5 text-[12.5px] font-medium text-[#FAFAFA]">
                      <Zap
                        aria-hidden="true"
                        className={`h-3 w-3 shrink-0 transition-colors ${
                          flyoutState.selectedSpeedMode === "fast"
                            ? "fill-[#4ADE80] text-[#4ADE80]"
                            : "text-[#71717A]"
                        }`}
                        strokeWidth={1.75}
                      />
                      <span>Fast</span>
                    </span>
                    <button
                      type="button"
                      role="switch"
                      aria-checked={flyoutState.selectedSpeedMode === "fast"}
                      aria-label="Fast mode"
                      data-testid="speed-selector"
                      onClick={() =>
                        handleUpdateOption(
                          flyoutModel,
                          {
                            speedMode:
                              flyoutState.selectedSpeedMode === "fast" ? "standard" : "fast",
                          },
                          false,
                        )
                      }
                      className={`relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-white/40 ${
                        flyoutState.selectedSpeedMode === "fast"
                          ? "bg-[#4ADE80]"
                          : "bg-white/[0.16]"
                      }`}
                    >
                      <span
                        aria-hidden="true"
                        className={`pointer-events-none block h-[14px] w-[14px] rounded-full transition-transform ${
                          flyoutState.selectedSpeedMode === "fast"
                            ? "translate-x-[16px] bg-[#09090B]"
                            : "translate-x-[2px] bg-[#A1A1AA]"
                        }`}
                      />
                    </button>
                  </div>
                )}
              </section>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
