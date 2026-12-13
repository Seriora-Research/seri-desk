import { Check, Layers, Network, Play, ShieldCheck, X } from "lucide-react";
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

const WORKER_COUNTS = [2, 3, 4, 5] as const;

export function SwarmModal() {
  const swarmOpen = useAppSelector((s) => s.swarmOpen);
  const initialPrompt = useAppSelector((s) => s.swarmInitialPrompt);
  const defaults = useAppSelector((s) => s.swarmDefaults);
  const closeSwarm = useAppSelector((s) => s.closeSwarm);
  const runSwarm = useAppSelector((s) => s.runSwarm);
  const saveSwarmDefaults = useAppSelector((s) => s.saveSwarmDefaults);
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

  const [prompt, setPrompt] = useState(initialPrompt);
  const [coordinatorKey, setCoordinatorKey] = useState("");
  const [separateWorkerModel, setSeparateWorkerModel] = useState(false);
  const [workerKey, setWorkerKey] = useState("");
  const [maxWorkers, setMaxWorkers] = useState(3);
  const [isolation, setIsolation] = useState<IsolationLevel>("overlay-cow");
  const [verifyCommand, setVerifyCommand] = useState("");
  const [savedNotice, setSavedNotice] = useState(false);

  useEffect(() => {
    if (!swarmOpen) return;
    setPrompt(initialPrompt);
    setSavedNotice(false);
    setMaxWorkers(defaults?.maxWorkers ?? 3);
    setIsolation(hasWorkspace ? (defaults?.isolation ?? "overlay-cow") : "shared-read-only");
    setVerifyCommand(defaults?.defaultVerifyCommand ?? "");
    setSeparateWorkerModel(Boolean(defaults?.workerModel));
  }, [swarmOpen, initialPrompt, defaults, hasWorkspace]);

  useEffect(() => {
    if (!swarmOpen || selectableModels.length === 0) return;
    const savedCoord = defaults?.coordinator
      ? catalogModelKey({
          providerId: defaults.coordinator.providerId,
          modelId: defaults.coordinator.modelId,
          credentialKind: defaults.coordinator.credentialKind,
          credentialId: defaults.coordinator.credentialId ?? null,
        })
      : null;
    const activeKey = selectedModel ? catalogModelKey(selectedModel) : null;
    const fallbackKey = selectableModels[0] ? catalogModelKey(selectableModels[0]) : "";
    const resolvedCoord =
      (savedCoord && modelByKey.has(savedCoord) && savedCoord) ||
      (activeKey && modelByKey.has(activeKey) && activeKey) ||
      fallbackKey;
    setCoordinatorKey(resolvedCoord);

    const savedWorker = defaults?.workerModel
      ? catalogModelKey({
          providerId: defaults.workerModel.providerId,
          modelId: defaults.workerModel.modelId,
          credentialKind: defaults.workerModel.credentialKind,
          credentialId: defaults.workerModel.credentialId ?? null,
        })
      : null;
    setWorkerKey((savedWorker && modelByKey.has(savedWorker) && savedWorker) || resolvedCoord);
  }, [swarmOpen, defaults, selectableModels, selectedModel, modelByKey]);

  useEffect(() => {
    if (!swarmOpen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") closeSwarm();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [swarmOpen, closeSwarm]);

  if (!swarmOpen) return null;

  const coordModel = modelByKey.get(coordinatorKey) ?? selectableModels[0] ?? null;
  const workerModelOpt = separateWorkerModel ? (modelByKey.get(workerKey) ?? null) : null;

  const handleSaveDefaults = async () => {
    await saveSwarmDefaults({
      coordinator: coordModel ? modelToContenderSpec(coordModel) : null,
      workerModel: workerModelOpt ? modelToContenderSpec(workerModelOpt) : null,
      useRoleRoutes: false,
      maxWorkers,
      isolation: hasWorkspace ? isolation : "shared-read-only",
      defaultVerifyCommand: verifyCommand.trim() || null,
    });
    setSavedNotice(true);
    window.setTimeout(() => setSavedNotice(false), 1800);
  };

  const handleLaunch = async () => {
    const trimmed = prompt.trim();
    if (!trimmed || !coordModel) return;
    const shortTitle = `Swarm · ${trimmed.length > 44 ? `${trimmed.slice(0, 44).trim()}…` : trimmed}`;
    const dedicated = await createSession(shortTitle, activeProjectId);
    if (!dedicated) return;
    await runSwarm({
      prompt: trimmed,
      isolation: hasWorkspace ? isolation : "shared-read-only",
      coordinator: modelToContenderSpec(coordModel),
      workerModel: workerModelOpt ? modelToContenderSpec(workerModelOpt) : null,
      maxWorkers,
      verifyCommand: verifyCommand.trim() || null,
      saveAsDefaults: true,
      targetSessionId: dedicated.id,
    });
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Swarm defaults"
      data-testid="swarm-modal"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) closeSwarm();
      }}
    >
      <div className="flex max-h-[88vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl bg-[#111115] shadow-2xl ring-1 ring-white/[0.06]">
        {/* Header */}
        <div className="flex items-start justify-between gap-3 px-5 pt-5 pb-3">
          <div className="flex items-center gap-2.5">
            <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-white/[0.05] text-[#D4D4D8]">
              <Network className="h-4 w-4" strokeWidth={1.6} />
            </div>
            <div>
              <h2 className="text-[14px] font-medium text-[#FAFAFA]">Agent Swarm</h2>
              <p className="text-[11.5px] text-[#71717A]">
                Configure defaults once — then run{" "}
                <code className="font-mono text-[#A1A1AA]">/swarm &lt;task&gt;</code> from any chat.
              </p>
            </div>
          </div>
          <button
            type="button"
            aria-label="Close Swarm modal"
            onClick={closeSwarm}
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
                htmlFor="swarm-prompt-input"
                className="text-[11.5px] font-medium text-[#A1A1AA]"
              >
                Task Prompt{" "}
                <span className="font-normal text-[#52525B]">(leave blank to save defaults)</span>
              </label>
              <InfoTooltip
                label="Task Prompt"
                text="The overall task the Coordinator will split into parallel workstreams across specialized workers."
              />
            </div>
            <textarea
              id="swarm-prompt-input"
              data-testid="swarm-prompt-input"
              rows={3}
              value={prompt}
              onChange={(e) => setPrompt(e.target.value)}
              placeholder="Describe the multi-part feature or refactor to split across parallel workers…"
              className="w-full resize-none rounded-xl bg-white/[0.03] px-3.5 py-2.5 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.05] focus:outline-none"
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <div className="flex items-center gap-1.5">
              <span className="text-[11.5px] font-medium text-[#A1A1AA]">Coordinator Model</span>
              <InfoTooltip
                label="Coordinator Model"
                text="Plans worker assignments, coordinates handoffs, and resolves overlapping file edits during integration."
              />
            </div>
            <SearchableModelPicker
              models={selectableModels}
              value={coordinatorKey}
              onChange={setCoordinatorKey}
              ariaLabel="Swarm coordinator model"
              testId="swarm-coordinator-picker"
            />
          </div>

          <div className="flex flex-col gap-2 rounded-xl bg-white/[0.025] px-3.5 py-2.5">
            <div className="flex items-center justify-between">
              <div>
                <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#E4E4E7]">
                  <span>Dedicated Worker Model</span>
                  <InfoTooltip
                    label="Dedicated Worker Model"
                    text="Optional separate model for worker sessions — e.g. a faster model for parallel coding while a frontier model coordinates."
                  />
                </div>
                <div className="text-[11px] text-[#71717A]">
                  Use a different or faster model for parallel workers.
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={separateWorkerModel}
                onClick={() => setSeparateWorkerModel((prev) => !prev)}
                className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors ${
                  separateWorkerModel ? "bg-[#FAFAFA]" : "bg-white/[0.12]"
                }`}
              >
                <span
                  className={`inline-block h-3.5 w-3.5 rounded-full transition-transform ${
                    separateWorkerModel
                      ? "translate-x-4.5 bg-[#09090B]"
                      : "translate-x-1 bg-[#A1A1AA]"
                  }`}
                />
              </button>
            </div>
            {separateWorkerModel && (
              <SearchableModelPicker
                models={selectableModels}
                value={workerKey}
                onChange={setWorkerKey}
                ariaLabel="Swarm worker model"
                testId="swarm-worker-picker"
              />
            )}
          </div>

          <div className="grid grid-cols-2 gap-4">
            <div className="flex flex-col gap-1.5">
              <div className="flex items-center gap-1.5">
                <span className="text-[11.5px] font-medium text-[#A1A1AA]">Max Workers</span>
                <InfoTooltip
                  label="Max Workers"
                  text="Upper limit on how many parallel worker agents the Coordinator can spawn for this task."
                />
              </div>
              <div className="grid grid-cols-4 gap-1 rounded-xl bg-white/[0.03] p-1">
                {WORKER_COUNTS.map((count) => (
                  <button
                    key={count}
                    type="button"
                    data-testid={`swarm-workers-${count}`}
                    onClick={() => setMaxWorkers(count)}
                    className={`cursor-pointer rounded-lg py-1.5 text-[11.5px] font-medium tabular-nums transition-colors ${
                      maxWorkers === count
                        ? "bg-white/[0.1] text-[#FAFAFA]"
                        : "text-[#71717A] hover:text-[#D4D4D8]"
                    }`}
                  >
                    {count}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex items-center gap-1.5">
                <span className="text-[11.5px] font-medium text-[#A1A1AA]">Isolation</span>
                <InfoTooltip
                  label="Isolation"
                  text="Overlay CoW isolates each worker's edits until merged & applied; Read-Only runs parallel analysis without writing files."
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
          </div>

          <div className="flex flex-col gap-1.5">
            <div className="flex items-center gap-1.5">
              <label
                htmlFor="swarm-verify-cmd"
                className="text-[11.5px] font-medium text-[#A1A1AA]"
              >
                Verify Command <span className="font-normal text-[#52525B]">(optional)</span>
              </label>
              <InfoTooltip
                label="Verify Command"
                text="Test or build command run at 0 tokens on the merged Swarm patch before you apply it."
              />
            </div>
            <input
              id="swarm-verify-cmd"
              data-testid="swarm-verify-input"
              type="text"
              value={verifyCommand}
              onChange={(e) => setVerifyCommand(e.target.value)}
              placeholder="cargo test or pnpm test"
              className="h-9 rounded-xl bg-white/[0.03] px-3 font-mono text-[11.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.05] focus:outline-none"
            />
          </div>
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between gap-4 px-5 py-4">
          <span className="min-w-0 flex-1 text-[11px] text-[#52525B]">
            Workers nest cleanly under the Swarm chat in the sidebar.
          </span>
          <div className="flex shrink-0 items-center gap-2">
            <button
              type="button"
              data-testid="swarm-save-defaults-btn"
              onClick={() => void handleSaveDefaults()}
              className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-lg px-3 py-1.5 text-[12px] font-medium text-[#A1A1AA] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
            >
              {savedNotice && <Check className="h-3.5 w-3.5 text-[#4ade80]" />}
              <span>{savedNotice ? "Saved" : "Save Defaults"}</span>
            </button>
            <button
              type="button"
              data-testid="swarm-launch-btn"
              disabled={!prompt.trim() || !coordModel}
              onClick={() => void handleLaunch()}
              className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 whitespace-nowrap rounded-lg bg-white/[0.12] px-3.5 py-1.5 text-[12px] font-medium text-[#FAFAFA] transition-colors hover:bg-white/[0.18] disabled:cursor-not-allowed disabled:opacity-40"
            >
              <Play className="h-3 w-3 fill-current" strokeWidth={1.6} />
              <span>Launch Swarm</span>
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
