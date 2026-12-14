import {
  Check,
  ChevronDown,
  ChevronRight,
  Infinity as InfinityIcon,
  Layers,
  Play,
  ShieldCheck,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type { IsolationLevel } from "../../bindings/tauri";
import { InfoTooltip, Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { catalogModelKey, modelToContenderSpec } from "../arena/arenaModels";
import { SearchableModelPicker } from "../arena/SearchableModelPicker";
import {
  type AvailableModelOption,
  getAvailableCatalogModels,
  getVisibleCatalogModels,
} from "../chat/chatModels";

const HORIZON_PRESETS: Array<{ label: string; secs: number }> = [
  { label: "15m", secs: 900 },
  { label: "1h", secs: 3600 },
  { label: "4h", secs: 14400 },
  { label: "24h", secs: 86400 },
];

const CYCLE_PRESETS = [6, 12, 24] as const;

function horizonLabel(secs: number): string {
  const preset = HORIZON_PRESETS.find((p) => p.secs === secs);
  if (preset) return preset.label;
  if (secs >= 3600) return `${Math.round(secs / 3600)}h`;
  return `${Math.max(1, Math.round(secs / 60))}m`;
}

export function PersistentModal() {
  const persistentOpen = useAppSelector((s) => s.persistentOpen);
  const defaultsOnly = useAppSelector((s) => s.persistentDefaultsOnly);
  const initialGoal = useAppSelector((s) => s.persistentInitialGoal);
  const defaults = useAppSelector((s) => s.persistentDefaults);
  const closePersistent = useAppSelector((s) => s.closePersistent);
  const startPersistentRun = useAppSelector((s) => s.startPersistentRun);
  const savePersistentDefaults = useAppSelector((s) => s.savePersistentDefaults);
  const createSession = useAppSelector((s) => s.createSession);

  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projects = useAppSelector((s) => s.projects);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const selectedModel = useAppSelector((s) => s.selectedModel);

  const activeProject = projects.find((p) => p.id === activeProjectId);
  const hasWorkspace = Boolean(activeProject && activeProject.roots.length > 0);

  const selectableModels = useMemo(() => {
    const available = getAvailableCatalogModels(
      catalogModels,
      providerStatuses,
      subscriptionsOverview,
      credentialAccounts,
      localDiscoveries,
    );
    const visible = getVisibleCatalogModels(available, modelVisibility);
    return visible.length > 0 ? visible : available;
  }, [
    catalogModels,
    providerStatuses,
    subscriptionsOverview,
    credentialAccounts,
    localDiscoveries,
    modelVisibility,
  ]);

  const modelByKey = useMemo(() => {
    const map = new Map<string, AvailableModelOption>();
    for (const m of selectableModels) {
      map.set(catalogModelKey(m), m);
    }
    return map;
  }, [selectableModels]);

  const [goal, setGoal] = useState(initialGoal);
  const [modelKey, setModelKey] = useState("");
  const [deadlineSecs, setDeadlineSecs] = useState(3600);
  const [maxCycles, setMaxCycles] = useState(12);
  const [tokenBudget, setTokenBudget] = useState("");
  const [costBudget, setCostBudget] = useState("");
  const [isolation, setIsolation] = useState<IsolationLevel>("overlay-cow");
  const [verifyCommand, setVerifyCommand] = useState("");
  const [criteriaText, setCriteriaText] = useState("");
  const [enableSelfAudit, setEnableSelfAudit] = useState(true);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);

  useEffect(() => {
    if (!persistentOpen) return;
    setGoal(initialGoal);
    setSavedNotice(false);
    setAdvancedOpen(defaultsOnly);
    setDeadlineSecs(defaults?.deadlineSecs ?? 3600);
    setMaxCycles(defaults?.maxCycles ?? 12);
    setTokenBudget(defaults?.tokenBudget ? String(defaults.tokenBudget) : "");
    setCostBudget(defaults?.costBudgetUsd ? String(defaults.costBudgetUsd) : "");
    setIsolation(hasWorkspace ? (defaults?.isolation ?? "overlay-cow") : "shared-read-only");
    setVerifyCommand(defaults?.defaultVerifyCommand ?? "");
    setEnableSelfAudit(defaults?.enableSelfAudit ?? true);
  }, [persistentOpen, defaultsOnly, initialGoal, defaults, hasWorkspace]);

  useEffect(() => {
    if (!persistentOpen || selectableModels.length === 0) return;
    const savedKey = defaults?.model
      ? catalogModelKey({
          providerId: defaults.model.providerId,
          modelId: defaults.model.modelId,
          credentialKind: defaults.model.credentialKind,
          credentialId: defaults.model.credentialId ?? null,
        })
      : null;
    const activeKey = selectedModel ? catalogModelKey(selectedModel) : null;
    if (savedKey && modelByKey.has(savedKey)) {
      setModelKey(savedKey);
    } else if (activeKey && modelByKey.has(activeKey)) {
      setModelKey(activeKey);
    } else if (selectableModels[0]) {
      setModelKey(catalogModelKey(selectableModels[0]));
    }
  }, [persistentOpen, defaults, selectableModels, selectedModel, modelByKey]);

  const chosenModel = modelByKey.get(modelKey) ?? selectableModels[0] ?? null;
  const parsedTokenBudget =
    tokenBudget.trim().length > 0 && Number.isFinite(Number(tokenBudget))
      ? Math.max(1, Math.floor(Number(tokenBudget)))
      : null;
  const parsedCostBudget =
    costBudget.trim().length > 0 && Number.isFinite(Number(costBudget))
      ? Math.max(0.01, Number(costBudget))
      : null;

  const handleSaveDefaults = async () => {
    await savePersistentDefaults({
      model: chosenModel ? modelToContenderSpec(chosenModel) : null,
      deadlineSecs,
      maxCycles,
      tokenBudget: parsedTokenBudget,
      costBudgetUsd: parsedCostBudget,
      isolation: hasWorkspace ? isolation : "shared-read-only",
      defaultVerifyCommand: verifyCommand.trim() || null,
      enableSelfAudit,
    });
    setSavedNotice(true);
    window.setTimeout(() => setSavedNotice(false), 1800);
  };

  const handleStart = async () => {
    const trimmed = goal.trim();
    if (!trimmed || !chosenModel) return;
    const doneCriteria = criteriaText
      .split("\n")
      .map((line) => line.trim())
      .filter((line) => line.length > 0);
    const shortTitle = `Persistent · ${trimmed.length > 42 ? `${trimmed.slice(0, 42).trim()}…` : trimmed}`;
    const dedicated = await createSession(shortTitle, activeProjectId);
    if (!dedicated) return;
    await startPersistentRun({
      goal: trimmed,
      doneCriteria,
      isolation: hasWorkspace ? isolation : "shared-read-only",
      model: modelToContenderSpec(chosenModel),
      verifyCommand: verifyCommand.trim() || null,
      deadlineSecs,
      maxCycles,
      tokenBudget: parsedTokenBudget,
      costBudgetUsd: parsedCostBudget,
      enableSelfAudit,
      saveAsDefaults: true,
      targetSessionId: dedicated.id,
    });
  };

  return (
    <Modal
      open={persistentOpen}
      onClose={closePersistent}
      ariaLabel={defaultsOnly ? "Persistent Mode defaults" : "Persistent Mode"}
      testId="persistent-modal"
      className="flex max-h-[88vh] max-w-xl flex-col"
    >
      <div className="flex items-center justify-between gap-3 border-b border-[var(--ds-border-color)] px-5 py-4">
        <div className="flex items-center gap-2.5">
          <div className="flex h-8 w-8 items-center justify-center rounded-[6px] bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]">
            <InfinityIcon className="h-4 w-4" strokeWidth={1.6} />
          </div>
          <div className="flex items-center gap-1.5">
            <h2 className="text-[14.5px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
              {defaultsOnly ? "Persistent Mode Defaults" : "Persistent Mode"}
            </h2>
            <InfoTooltip
              label="Persistent Mode"
              text="Runs autonomous work-verify-audit cycles persisted in SQLite across restarts. Save defaults once, then run /persistent <goal> from any chat."
            />
          </div>
        </div>
        <button
          type="button"
          aria-label="Close Persistent modal"
          onClick={closePersistent}
          className="ds-focus-ring inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <X className="h-4 w-4" strokeWidth={1.6} />
        </button>
      </div>

      <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-5 py-4">
        {!defaultsOnly && (
          <div className="flex flex-col gap-1.5">
            <label
              htmlFor="persistent-goal-input"
              className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
            >
              Goal
            </label>
            <textarea
              id="persistent-goal-input"
              data-testid="persistent-goal-input"
              rows={3}
              value={goal}
              onChange={(e) => setGoal(e.target.value)}
              placeholder="Describe the long-horizon engineering or research goal…"
              className="ds-input w-full resize-none px-3.5 py-2.5 text-[12.5px] leading-relaxed"
            />
          </div>
        )}

        <div className="flex flex-col gap-1.5">
          <span className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]">Model</span>
          <SearchableModelPicker
            models={selectableModels}
            value={modelKey}
            onChange={setModelKey}
            ariaLabel="Persistent model"
            testId="persistent-model-picker"
          />
        </div>

        <div className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-3">
          <button
            type="button"
            data-testid="persistent-advanced-toggle"
            aria-expanded={advancedOpen}
            onClick={() => setAdvancedOpen((prev) => !prev)}
            className="ds-focus-ring flex w-full cursor-pointer items-center justify-between gap-2 rounded-[6px] px-1.5 py-1 text-left transition-colors hover:bg-[var(--ds-bg-hover)]"
          >
            <span className="flex items-center gap-1.5 text-[12px] font-medium text-[var(--ds-text-secondary)]">
              {advancedOpen ? (
                <ChevronDown
                  className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                  strokeWidth={1.7}
                />
              ) : (
                <ChevronRight
                  className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                  strokeWidth={1.7}
                />
              )}
              <span>Budget &amp; verification</span>
            </span>
            <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
              {horizonLabel(deadlineSecs)} · {maxCycles} cycles ·{" "}
              {isolation === "overlay-cow" ? "CoW" : "Read-Only"}
            </span>
          </button>

          {advancedOpen && (
            <div data-testid="persistent-advanced-panel" className="flex flex-col gap-4 pt-1">
              <div className="grid grid-cols-2 gap-4">
                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center gap-1.5">
                    <span className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                      Time Horizon
                    </span>
                    <InfoTooltip
                      label="Time Horizon"
                      text="Hard time limit for the run. The agent paces its work against this clock and stops cleanly when reached."
                    />
                  </div>
                  <div className="grid grid-cols-4 gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-1">
                    {HORIZON_PRESETS.map((preset) => (
                      <button
                        key={preset.label}
                        type="button"
                        data-testid={`persistent-horizon-${preset.label}`}
                        onClick={() => setDeadlineSecs(preset.secs)}
                        className={`ds-focus-ring cursor-pointer rounded-[6px] py-1.5 text-[11.5px] font-medium transition-colors ${
                          deadlineSecs === preset.secs
                            ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                            : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                        }`}
                      >
                        {preset.label}
                      </button>
                    ))}
                  </div>
                </div>

                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center gap-1.5">
                    <span className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                      Max Cycles
                    </span>
                    <InfoTooltip
                      label="Max Cycles"
                      text="Maximum number of work-verify-audit iterations before pausing automatically."
                    />
                  </div>
                  <div className="grid grid-cols-3 gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-1">
                    {CYCLE_PRESETS.map((count) => (
                      <button
                        key={count}
                        type="button"
                        data-testid={`persistent-cycles-${count}`}
                        onClick={() => setMaxCycles(count)}
                        className={`ds-focus-ring cursor-pointer rounded-[6px] py-1.5 text-[11.5px] font-medium tabular-nums transition-colors ${
                          maxCycles === count
                            ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                            : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                        }`}
                      >
                        {count}
                      </button>
                    ))}
                  </div>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-4">
                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center gap-1.5">
                    <label
                      htmlFor="persistent-token-cap"
                      className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
                    >
                      Token Cap{" "}
                      <span className="font-normal text-[var(--ds-text-muted)]">(optional)</span>
                    </label>
                    <InfoTooltip
                      label="Token Cap"
                      text="Stops the run once total input + output tokens reach this ceiling."
                    />
                  </div>
                  <input
                    id="persistent-token-cap"
                    type="number"
                    min={1000}
                    step={10000}
                    value={tokenBudget}
                    onChange={(e) => setTokenBudget(e.target.value)}
                    placeholder="e.g. 500000"
                    className="ds-input h-9 px-3 text-[12px]"
                  />
                </div>

                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center gap-1.5">
                    <label
                      htmlFor="persistent-cost-cap"
                      className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
                    >
                      Cost Cap USD{" "}
                      <span className="font-normal text-[var(--ds-text-muted)]">(optional)</span>
                    </label>
                    <InfoTooltip
                      label="Cost Cap USD"
                      text="Hard spending limit in USD for API-key runs. Stops safely when reached."
                    />
                  </div>
                  <input
                    id="persistent-cost-cap"
                    type="number"
                    min={0.1}
                    step={0.5}
                    value={costBudget}
                    onChange={(e) => setCostBudget(e.target.value)}
                    placeholder="e.g. 5.00"
                    className="ds-input h-9 px-3 text-[12px]"
                  />
                </div>
              </div>

              <div className="grid grid-cols-2 gap-4">
                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center gap-1.5">
                    <span className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                      Isolation
                    </span>
                    <InfoTooltip
                      label="Isolation"
                      text="Overlay CoW stages edits safely in memory until you click Apply; Read-Only inspects without editing files."
                    />
                  </div>
                  <div className="grid grid-cols-2 gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-1">
                    <button
                      type="button"
                      disabled={!hasWorkspace}
                      onClick={() => setIsolation("overlay-cow")}
                      className={`ds-focus-ring inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-[6px] py-1.5 text-[11.5px] font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
                        isolation === "overlay-cow"
                          ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                          : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      <Layers className="h-3 w-3" />
                      <span>Overlay CoW</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => setIsolation("shared-read-only")}
                      className={`ds-focus-ring inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-[6px] py-1.5 text-[11.5px] font-medium transition-colors ${
                        isolation === "shared-read-only"
                          ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                          : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      <ShieldCheck className="h-3 w-3" />
                      <span>Read-Only</span>
                    </button>
                  </div>
                </div>

                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center gap-1.5">
                    <label
                      htmlFor="persistent-verify-cmd"
                      className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
                    >
                      Verify Command{" "}
                      <span className="font-normal text-[var(--ds-text-muted)]">(optional)</span>
                    </label>
                    <InfoTooltip
                      label="Verify Command"
                      text="Shell check run at 0 tokens after every cycle (e.g. cargo test) to prove changes actually pass."
                    />
                  </div>
                  <input
                    id="persistent-verify-cmd"
                    data-testid="persistent-verify-input"
                    type="text"
                    value={verifyCommand}
                    onChange={(e) => setVerifyCommand(e.target.value)}
                    placeholder="cargo test or pnpm test"
                    className="ds-input h-9 px-3 font-mono text-[11.5px]"
                  />
                </div>
              </div>

              {!defaultsOnly && (
                <div className="flex flex-col gap-1.5">
                  <div className="flex items-center gap-1.5">
                    <label
                      htmlFor="persistent-criteria-input"
                      className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
                    >
                      Done Criteria{" "}
                      <span className="font-normal text-[var(--ds-text-muted)]">
                        (optional, 1 per line)
                      </span>
                    </label>
                    <InfoTooltip
                      label="Done Criteria"
                      text="Concrete requirements checked at the end of each cycle before the goal can be marked complete."
                    />
                  </div>
                  <textarea
                    id="persistent-criteria-input"
                    rows={2}
                    value={criteriaText}
                    onChange={(e) => setCriteriaText(e.target.value)}
                    placeholder="All tests pass&#10;Zero new clippy warnings"
                    className="ds-input w-full resize-none px-3.5 py-2 text-[12px]"
                  />
                </div>
              )}

              <div className="flex items-center justify-between rounded-[12px] bg-[var(--ds-bg-recessed)] px-3.5 py-2.5">
                <div className="flex items-center gap-1.5 text-[12px] font-medium text-[var(--ds-text-primary)]">
                  <span>Self-Audit Critic</span>
                  <InfoTooltip
                    label="Self-Audit Critic"
                    text="Audits real diff and test evidence after each cycle before accepting completion."
                  />
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={enableSelfAudit}
                  onClick={() => setEnableSelfAudit((prev) => !prev)}
                  className={`ds-focus-ring relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors ${
                    enableSelfAudit ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
                  }`}
                >
                  <span
                    className={`inline-block h-3.5 w-3.5 rounded-full transition-transform ${
                      enableSelfAudit
                        ? "translate-x-4.5 bg-white"
                        : "ds-border-small translate-x-1 bg-[var(--ds-bg-elevated)]"
                    }`}
                  />
                </button>
              </div>
            </div>
          )}
        </div>
      </div>

      <div className="flex items-center justify-end gap-3 border-t border-[var(--ds-border-color)] bg-[var(--ds-bg-subtle)] px-5 py-3.5">
        <div className="flex items-center gap-2">
          <button
            type="button"
            data-testid="persistent-save-defaults-btn"
            onClick={() => void handleSaveDefaults()}
            className={
              defaultsOnly
                ? "ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
                : "ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] px-3 py-1.5 text-[12px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            }
          >
            {savedNotice && <Check className="h-3.5 w-3.5 text-[var(--ds-status-green-mid)]" />}
            <span>{savedNotice ? "Saved" : "Save Defaults"}</span>
          </button>
          {!defaultsOnly && (
            <button
              type="button"
              data-testid="persistent-start-btn"
              disabled={!goal.trim() || !chosenModel}
              onClick={() => void handleStart()}
              className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3.5 py-1.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:cursor-not-allowed disabled:opacity-45"
            >
              <Play className="h-3 w-3 fill-current" strokeWidth={1.6} />
              <span>Start Persistent</span>
            </button>
          )}
        </div>
      </div>
    </Modal>
  );
}
