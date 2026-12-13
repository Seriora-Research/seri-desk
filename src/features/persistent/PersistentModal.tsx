import { Check, Infinity as InfinityIcon, Layers, Play, ShieldCheck, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type { IsolationLevel } from "../../bindings/tauri";
import { InfoTooltip } from "../../components/ui";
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

export function PersistentModal() {
  const persistentOpen = useAppSelector((s) => s.persistentOpen);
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
  const [savedNotice, setSavedNotice] = useState(false);

  useEffect(() => {
    if (!persistentOpen) return;
    setGoal(initialGoal);
    setSavedNotice(false);
    setDeadlineSecs(defaults?.deadlineSecs ?? 3600);
    setMaxCycles(defaults?.maxCycles ?? 12);
    setTokenBudget(defaults?.tokenBudget ? String(defaults.tokenBudget) : "");
    setCostBudget(defaults?.costBudgetUsd ? String(defaults.costBudgetUsd) : "");
    setIsolation(hasWorkspace ? (defaults?.isolation ?? "overlay-cow") : "shared-read-only");
    setVerifyCommand(defaults?.defaultVerifyCommand ?? "");
    setEnableSelfAudit(defaults?.enableSelfAudit ?? true);
  }, [persistentOpen, initialGoal, defaults, hasWorkspace]);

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

  useEffect(() => {
    if (!persistentOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        closePersistent();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [persistentOpen, closePersistent]);

  if (!persistentOpen) return null;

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
      enableNativeGpt63: true,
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
      enableNativeGpt63: true,
      saveAsDefaults: true,
      targetSessionId: dedicated.id,
    });
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Persistent Mode defaults"
      data-testid="persistent-modal"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) closePersistent();
      }}
    >
      <div className="flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl bg-[#111115] shadow-2xl ring-1 ring-white/[0.06]">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 px-5 pt-5 pb-3">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-white/[0.05] text-[#D4D4D8]">
              <InfinityIcon className="h-4 w-4" strokeWidth={1.6} />
            </div>
            <div>
              <h2 className="text-[14px] font-medium text-[#FAFAFA]">Persistent Mode</h2>
              <p className="text-[11.5px] text-[#71717A]">
                Configure defaults once — then run{" "}
                <code className="font-mono text-[#A1A1AA]">/persistent &lt;goal&gt;</code> from any
                chat.
              </p>
            </div>
          </div>
          <button
            type="button"
            aria-label="Close Persistent modal"
            onClick={closePersistent}
            className="inline-flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <X className="h-4 w-4" strokeWidth={1.6} />
          </button>
        </div>

        {/* Body */}
        <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-5 py-2">
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center gap-1.5">
              <label
                htmlFor="persistent-goal-input"
                className="text-[11.5px] font-medium text-[#A1A1AA]"
              >
                Goal{" "}
                <span className="font-normal text-[#52525B]">(leave blank to save defaults)</span>
              </label>
              <InfoTooltip
                label="Goal"
                text="The long-horizon objective the agent will work on across cycles until verified or stopped."
              />
            </div>
            <textarea
              id="persistent-goal-input"
              data-testid="persistent-goal-input"
              rows={3}
              value={goal}
              onChange={(e) => setGoal(e.target.value)}
              placeholder="Describe the long-horizon engineering or research goal…"
              className="w-full resize-none rounded-xl bg-white/[0.03] px-3.5 py-2.5 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.05] focus:outline-none"
            />
          </div>

          {/* Model selector */}
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center gap-1.5">
              <span className="text-[11.5px] font-medium text-[#A1A1AA]">Model</span>
              <InfoTooltip
                label="Model"
                text="The AI model used to execute each autonomous cycle and self-audit progress."
              />
            </div>
            <SearchableModelPicker
              models={selectableModels}
              value={modelKey}
              onChange={setModelKey}
              ariaLabel="Persistent model"
              testId="persistent-model-picker"
            />
          </div>

          {/* Horizon & Cycles */}
          <div className="grid grid-cols-2 gap-4">
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center gap-1.5">
                <span className="text-[11.5px] font-medium text-[#A1A1AA]">Time Horizon</span>
                <InfoTooltip
                  label="Time Horizon"
                  text="Hard time limit for the run. The agent paces its work against this clock and stops cleanly when reached."
                />
              </div>
              <div className="grid grid-cols-4 gap-1 rounded-xl bg-white/[0.03] p-1">
                {HORIZON_PRESETS.map((preset) => (
                  <button
                    key={preset.label}
                    type="button"
                    data-testid={`persistent-horizon-${preset.label}`}
                    onClick={() => setDeadlineSecs(preset.secs)}
                    className={`cursor-pointer rounded-lg py-1.5 text-[11.5px] font-medium transition-colors ${
                      deadlineSecs === preset.secs
                        ? "bg-white/[0.1] text-[#FAFAFA]"
                        : "text-[#71717A] hover:text-[#D4D4D8]"
                    }`}
                  >
                    {preset.label}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex items-center gap-1.5">
                <span className="text-[11.5px] font-medium text-[#A1A1AA]">Max Cycles</span>
                <InfoTooltip
                  label="Max Cycles"
                  text="Maximum number of work-verify-audit iterations before pausing automatically."
                />
              </div>
              <div className="grid grid-cols-3 gap-1 rounded-xl bg-white/[0.03] p-1">
                {CYCLE_PRESETS.map((count) => (
                  <button
                    key={count}
                    type="button"
                    data-testid={`persistent-cycles-${count}`}
                    onClick={() => setMaxCycles(count)}
                    className={`cursor-pointer rounded-lg py-1.5 text-[11.5px] font-medium tabular-nums transition-colors ${
                      maxCycles === count
                        ? "bg-white/[0.1] text-[#FAFAFA]"
                        : "text-[#71717A] hover:text-[#D4D4D8]"
                    }`}
                  >
                    {count}
                  </button>
                ))}
              </div>
            </div>
          </div>

          {/* Optional Hard Budget Caps */}
          <div className="grid grid-cols-2 gap-4">
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center gap-1.5">
                <label
                  htmlFor="persistent-token-cap"
                  className="text-[11.5px] font-medium text-[#A1A1AA]"
                >
                  Token Cap <span className="font-normal text-[#52525B]">(optional)</span>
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
                className="h-9 rounded-xl bg-white/[0.03] px-3 text-[12px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.05] focus:outline-none"
              />
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex items-center gap-1.5">
                <label
                  htmlFor="persistent-cost-cap"
                  className="text-[11.5px] font-medium text-[#A1A1AA]"
                >
                  Cost Cap USD <span className="font-normal text-[#52525B]">(optional)</span>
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
                className="h-9 rounded-xl bg-white/[0.03] px-3 text-[12px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.05] focus:outline-none"
              />
            </div>
          </div>

          {/* Isolation + Verify Command */}
          <div className="grid grid-cols-2 gap-4">
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center gap-1.5">
                <span className="text-[11.5px] font-medium text-[#A1A1AA]">Isolation</span>
                <InfoTooltip
                  label="Isolation"
                  text="Overlay CoW stages edits safely in memory until you click Apply; Read-Only inspects without editing files."
                />
              </div>
              <div className="grid grid-cols-2 gap-1 rounded-xl bg-white/[0.03] p-1">
                <button
                  type="button"
                  disabled={!hasWorkspace}
                  onClick={() => setIsolation("overlay-cow")}
                  className={`inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-lg py-1.5 text-[11.5px] font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
                    isolation === "overlay-cow"
                      ? "bg-white/[0.1] text-[#FAFAFA]"
                      : "text-[#71717A] hover:text-[#D4D4D8]"
                  }`}
                >
                  <Layers className="h-3 w-3" />
                  <span>Overlay CoW</span>
                </button>
                <button
                  type="button"
                  onClick={() => setIsolation("shared-read-only")}
                  className={`inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-lg py-1.5 text-[11.5px] font-medium transition-colors ${
                    isolation === "shared-read-only"
                      ? "bg-white/[0.1] text-[#FAFAFA]"
                      : "text-[#71717A] hover:text-[#D4D4D8]"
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
                  className="text-[11.5px] font-medium text-[#A1A1AA]"
                >
                  Verify Command <span className="font-normal text-[#52525B]">(optional)</span>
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
                className="h-9 rounded-xl bg-white/[0.03] px-3 font-mono text-[11.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.05] focus:outline-none"
              />
            </div>
          </div>

          {/* Done Criteria + Self-Audit Toggle */}
          <div className="flex flex-col gap-1.5">
            <div className="flex items-center gap-1.5">
              <label
                htmlFor="persistent-criteria-input"
                className="text-[11.5px] font-medium text-[#A1A1AA]"
              >
                Done Criteria{" "}
                <span className="font-normal text-[#52525B]">(optional, 1 per line)</span>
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
              className="w-full resize-none rounded-xl bg-white/[0.03] px-3.5 py-2 text-[12px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.05] focus:outline-none"
            />
          </div>

          <div className="flex items-center justify-between rounded-xl bg-white/[0.025] px-3.5 py-2.5">
            <div>
              <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#E4E4E7]">
                <span>Self-Audit Critic</span>
                <InfoTooltip
                  label="Self-Audit Critic"
                  text="Audits real diff and test evidence after each cycle to prevent premature completion or infinite loops."
                />
              </div>
              <div className="text-[11px] text-[#71717A]">
                Verifies concrete diff &amp; test evidence before accepting completion.
              </div>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={enableSelfAudit}
              onClick={() => setEnableSelfAudit((prev) => !prev)}
              className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors ${
                enableSelfAudit ? "bg-[#FAFAFA]" : "bg-white/[0.12]"
              }`}
            >
              <span
                className={`inline-block h-3.5 w-3.5 rounded-full transition-transform ${
                  enableSelfAudit ? "translate-x-4.5 bg-[#09090B]" : "translate-x-1 bg-[#A1A1AA]"
                }`}
              />
            </button>
          </div>
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between gap-3 px-5 py-4">
          <span className="text-[11px] text-[#52525B]">
            Persisted in SQLite — survives restarts cleanly.
          </span>
          <div className="flex items-center gap-2">
            <button
              type="button"
              data-testid="persistent-save-defaults-btn"
              onClick={() => void handleSaveDefaults()}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-3 py-1.5 text-[12px] font-medium text-[#A1A1AA] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
            >
              {savedNotice && <Check className="h-3.5 w-3.5 text-[#4ade80]" />}
              <span>{savedNotice ? "Saved" : "Save Defaults"}</span>
            </button>
            <button
              type="button"
              data-testid="persistent-start-btn"
              disabled={!goal.trim() || !chosenModel}
              onClick={() => void handleStart()}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-white/[0.12] px-3.5 py-1.5 text-[12px] font-medium text-[#FAFAFA] transition-colors hover:bg-white/[0.18] disabled:cursor-not-allowed disabled:opacity-40"
            >
              <Play className="h-3 w-3 fill-current" strokeWidth={1.6} />
              <span>Start Persistent</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
