import { Check, Layers, Play, Plus, ShieldCheck, Swords, Trash2, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type { IsolationLevel } from "../../bindings/tauri";
import { Button, InfoTooltip, Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import {
  type AvailableModelOption,
  getAvailableCatalogModels,
  getVisibleCatalogModels,
} from "../chat/chatModels";
import {
  catalogModelKey,
  matchSpecToAvailableModel,
  modelToContenderSpec,
  resolveDefaultArenaLineup,
} from "./arenaModels";
import { SearchableModelPicker } from "./SearchableModelPicker";

interface ContenderSlot {
  key: string;
  modelKey: string;
}

export function ArenaModal() {
  const arenaOpen = useAppSelector((s) => s.arenaOpen);
  const arenaInitialPrompt = useAppSelector((s) => s.arenaInitialPrompt);
  const arenaDefaults = useAppSelector((s) => s.arenaDefaults);
  const arenaRunning = useAppSelector((s) => s.arenaRunning);
  const appError = useAppSelector((s) => s.error);
  const clearError = useAppSelector((s) => s.clearError);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);

  const closeArena = useAppSelector((s) => s.closeArena);
  const runArena = useAppSelector((s) => s.runArena);
  const saveArenaDefaults = useAppSelector((s) => s.saveArenaDefaults);

  const activeProject = useMemo(
    () => projects.find((p) => p.id === activeProjectId) ?? null,
    [projects, activeProjectId],
  );
  const hasWorkspaceRoots = (activeProject?.roots.length ?? 0) > 0;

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
    for (const model of selectableModels) {
      map.set(catalogModelKey(model), model);
    }
    return map;
  }, [selectableModels]);

  const [prompt, setPrompt] = useState(arenaInitialPrompt);
  const [isolation, setIsolation] = useState<IsolationLevel>(
    hasWorkspaceRoots ? "overlay-cow" : "shared-read-only",
  );
  const [verifyCommand, setVerifyCommand] = useState("");
  const [autoGraft, setAutoGraft] = useState(true);
  const [slots, setSlots] = useState<ContenderSlot[]>([]);
  const [judgeModelKey, setJudgeModelKey] = useState<string>("");
  const [savedFeedback, setSavedFeedback] = useState(false);

  useEffect(() => {
    if (!arenaOpen) return;
    setPrompt(arenaInitialPrompt);
    setSavedFeedback(false);
    setIsolation(hasWorkspaceRoots ? "overlay-cow" : "shared-read-only");
  }, [arenaOpen, arenaInitialPrompt, hasWorkspaceRoots]);

  useEffect(() => {
    if (!hasWorkspaceRoots && isolation !== "shared-read-only") {
      setIsolation("shared-read-only");
    }
  }, [hasWorkspaceRoots, isolation]);

  // Seed contenders, judge, auto-combine, and verify command from saved defaults or configured models.
  useEffect(() => {
    if (!arenaOpen && slots.length >= 2) return;
    const lineup = resolveDefaultArenaLineup(selectableModels, selectedModel, arenaDefaults);
    if (!lineup) return;

    setSlots(
      lineup.contenders.map((m, idx) => ({
        key: `slot-${idx + 1}`,
        modelKey: catalogModelKey(m),
      })),
    );
    setJudgeModelKey(catalogModelKey(lineup.judge));
    setAutoGraft(lineup.autoGraft);
    setVerifyCommand(lineup.verifyCommand ?? "");
  }, [arenaOpen, arenaDefaults, selectableModels, selectedModel, slots.length]);

  const resolvedContenders = useMemo(
    () =>
      slots
        .map((s) => modelByKey.get(s.modelKey))
        .filter((m): m is AvailableModelOption => Boolean(m))
        .map(modelToContenderSpec),
    [slots, modelByKey],
  );

  const resolvedJudge = useMemo(() => {
    const direct = modelByKey.get(judgeModelKey);
    if (direct) return modelToContenderSpec(direct);
    const savedMatch = arenaDefaults?.judge
      ? matchSpecToAvailableModel(arenaDefaults.judge, selectableModels)
      : null;
    if (savedMatch) return modelToContenderSpec(savedMatch);
    return resolvedContenders[0] ?? null;
  }, [judgeModelKey, modelByKey, arenaDefaults, selectableModels, resolvedContenders]);

  const canSaveDefaults = resolvedContenders.length >= 2;
  const canLaunch = !arenaRunning && prompt.trim().length > 0 && canSaveDefaults;

  const handleAddSlot = () => {
    const firstModel = selectableModels[0];
    if (slots.length >= 3 || !firstModel) return;
    const used = new Set(slots.map((s) => s.modelKey));
    const next = selectableModels.find((m) => !used.has(catalogModelKey(m))) ?? firstModel;
    setSlots((prev) => [...prev, { key: `slot-${Date.now()}`, modelKey: catalogModelKey(next) }]);
  };

  const handleRemoveSlot = (key: string) => {
    if (slots.length <= 2) return;
    setSlots((prev) => prev.filter((s) => s.key !== key));
  };

  const handleSaveDefaults = async () => {
    if (!canSaveDefaults) return;
    await saveArenaDefaults({
      contenders: resolvedContenders,
      judge: resolvedJudge,
      autoGraft,
      defaultVerifyCommand: verifyCommand.trim() || null,
    });
    setSavedFeedback(true);
    window.setTimeout(() => setSavedFeedback(false), 1800);
  };

  const handleLaunch = async () => {
    if (!canLaunch) return;
    await runArena({
      prompt: prompt.trim(),
      isolation,
      contenders: resolvedContenders,
      verifyCommand: isolation === "overlay-cow" ? verifyCommand.trim() || null : null,
      autoGraft: isolation === "overlay-cow" ? autoGraft : false,
      judge: resolvedJudge,
      saveAsDefaults: true,
    });
  };

  return (
    <Modal
      open={arenaOpen}
      onClose={closeArena}
      ariaLabel="Multi-Model Arena"
      className="max-w-3xl border-0 bg-transparent p-0 shadow-none"
    >
      <div
        data-testid="arena-modal"
        className="flex max-h-[85vh] flex-col overflow-hidden rounded-2xl bg-[#101014] text-[#FAFAFA] shadow-[0_24px_80px_rgba(0,0,0,0.72)] ring-1 ring-white/[0.06]"
      >
        {/* Minimalist header */}
        <div className="flex items-center justify-between px-6 pt-5 pb-3.5">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-white/[0.05]">
              <Swords className="h-4 w-4 text-[#EAEAEF]" strokeWidth={1.7} />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-[14.5px] font-semibold tracking-[-0.015em] text-[#FAFAFA]">
                  Arena
                </h2>
                <span className="rounded-full bg-white/[0.05] px-2 py-0.5 font-mono text-[10px] text-[#A1A1AA]">
                  {isolation === "overlay-cow" ? "Overlay CoW" : "Read-Only"}
                </span>
              </div>
              <p className="text-[11.5px] text-[#71717A]">
                Configure default contenders once — then run{" "}
                <span className="font-mono text-[#A1A1AA]">/arena &lt;task&gt;</span> from any chat
                to race inline in a dedicated conversation.
              </p>
            </div>
          </div>

          <button
            type="button"
            aria-label="Close Arena"
            onClick={closeArena}
            className="cursor-pointer rounded-xl p-1.5 text-[#71717A] transition-colors duration-150 hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <X className="h-4 w-4" strokeWidth={1.6} />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto px-6 py-2">
          {appError && (
            <div
              role="alert"
              data-testid="arena-error-banner"
              className="mb-3 flex items-start justify-between gap-3 rounded-xl bg-[#241316] px-3.5 py-2.5 text-[12px] text-[#fca5a5]"
            >
              <span className="leading-relaxed">{appError}</span>
              <button
                type="button"
                aria-label="Dismiss error"
                onClick={clearError}
                className="shrink-0 cursor-pointer rounded-md p-0.5 text-[#fca5a5]/70 transition-colors hover:text-[#fecaca]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>
            </div>
          )}

          <div data-testid="arena-launcher" className="space-y-5 pb-3">
            {/* Prompt */}
            <div className="space-y-2">
              <div className="flex items-center gap-1.5">
                <label
                  htmlFor="arena-prompt-input"
                  className="block text-[11.5px] font-medium text-[#8E8E99]"
                >
                  Task Prompt{" "}
                  <span className="text-[#52525B]">(or leave blank to save defaults)</span>
                </label>
                <InfoTooltip
                  label="Task Prompt"
                  text="The exact same task sent simultaneously to every competing model so you can compare or combine their outputs."
                />
              </div>
              <textarea
                id="arena-prompt-input"
                data-testid="arena-prompt-input"
                rows={3}
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                placeholder="Describe the feature, refactor, bug fix, or analysis to race across models…"
                className="w-full resize-none rounded-xl bg-white/[0.035] px-3.5 py-2.5 text-[13px] leading-relaxed text-[#FAFAFA] placeholder:text-[#52525B] transition-colors duration-150 focus:bg-white/[0.055] focus:outline-none focus:ring-1 focus:ring-white/[0.12]"
              />
            </div>

            {/* Contenders */}
            <div className="space-y-2.5">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-1.5">
                  <span className="text-[11.5px] font-medium text-[#8E8E99]">
                    Default Contenders · {slots.length}/3
                  </span>
                  <InfoTooltip
                    label="Default Contenders"
                    text="Models that race in parallel on your task whenever you run /arena <task>."
                  />
                </div>
                {slots.length < 3 && selectableModels.length > 0 && (
                  <button
                    type="button"
                    data-testid="arena-add-contender-btn"
                    onClick={handleAddSlot}
                    className="inline-flex cursor-pointer items-center gap-1 rounded-lg px-2 py-1 text-[11.5px] font-medium text-[#D4D4D8] transition-colors duration-150 hover:bg-white/[0.06] hover:text-[#FAFAFA]"
                  >
                    <Plus className="h-3 w-3" strokeWidth={1.8} />
                    Add 3rd model
                  </button>
                )}
              </div>

              {selectableModels.length === 0 ? (
                <div className="rounded-xl bg-white/[0.03] px-4 py-3 text-[12px] text-[#71717A]">
                  Configure at least one provider, subscription, or local endpoint in Settings to
                  race models.
                </div>
              ) : (
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  {slots.map((slot, idx) => (
                    <div key={slot.key} className="flex items-center gap-1.5">
                      <SearchableModelPicker
                        models={selectableModels}
                        value={slot.modelKey}
                        onChange={(val) => {
                          setSlots((prev) =>
                            prev.map((item) =>
                              item.key === slot.key ? { ...item, modelKey: val } : item,
                            ),
                          );
                        }}
                        prefixLabel={`#${idx + 1}`}
                        ariaLabel={`Contender ${idx + 1}`}
                        testId={`arena-contender-select-${idx}`}
                      />
                      {slots.length > 2 && (
                        <button
                          type="button"
                          aria-label={`Remove contender ${idx + 1}`}
                          onClick={() => handleRemoveSlot(slot.key)}
                          className="cursor-pointer rounded-xl p-2 text-[#63636E] transition-colors duration-150 hover:bg-white/[0.05] hover:text-[#fca5a5]"
                        >
                          <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} />
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* Auto-Combine (Semantic Graft) */}
            {isolation === "overlay-cow" && selectableModels.length > 0 && (
              <div className="space-y-2.5 rounded-xl bg-white/[0.03] p-3.5">
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#FAFAFA]">
                      <span>Auto-combine best parts</span>
                      <InfoTooltip
                        label="Auto-combine best parts"
                        text="Uses the Judge model to synthesize the strongest ideas from every contender into one reviewable patch."
                      />
                    </div>
                    <p className="text-[11px] text-[#71717A]">
                      Automatically synthesize a combined patch preview after models finish — you
                      still approve before any file is written.
                    </p>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={autoGraft}
                    aria-label="Auto-combine best parts"
                    data-testid="arena-auto-graft-toggle"
                    onClick={() => setAutoGraft((prev) => !prev)}
                    className={`relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors duration-150 ${
                      autoGraft ? "bg-[#FAFAFA]" : "bg-white/[0.12]"
                    }`}
                  >
                    <span
                      className={`inline-block h-3.5 w-3.5 transform rounded-full transition-transform duration-150 ${
                        autoGraft
                          ? "translate-x-[18px] bg-[#09090B]"
                          : "translate-x-[3px] bg-[#A1A1AA]"
                      }`}
                    />
                  </button>
                </div>

                {autoGraft && (
                  <SearchableModelPicker
                    models={selectableModels}
                    value={judgeModelKey}
                    onChange={setJudgeModelKey}
                    prefixLabel="Judge"
                    ariaLabel="Default judge model"
                    testId="arena-default-judge-select"
                  />
                )}
              </div>
            )}

            {/* Adaptive Isolation & Verification */}
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <div className="space-y-2">
                <div className="flex items-center gap-1.5">
                  <span className="block text-[11.5px] font-medium text-[#8E8E99]">Isolation</span>
                  <InfoTooltip
                    label="Isolation"
                    text="Overlay CoW gives each contender an isolated copy until you Apply; Read-Only compares answers without editing files."
                  />
                </div>
                <div className="inline-flex w-full rounded-xl bg-white/[0.035] p-1">
                  <button
                    type="button"
                    data-testid="arena-isolation-cow"
                    disabled={!hasWorkspaceRoots}
                    onClick={() => setIsolation("overlay-cow")}
                    className={`flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-[12px] font-medium transition-all duration-150 ${
                      isolation === "overlay-cow"
                        ? "bg-white/[0.1] text-[#FAFAFA] shadow-sm"
                        : "text-[#8E8E99] hover:text-[#FAFAFA]"
                    } disabled:cursor-not-allowed disabled:opacity-35`}
                  >
                    <Layers className="h-3.5 w-3.5" strokeWidth={1.6} />
                    <span>Overlay CoW</span>
                  </button>
                  <button
                    type="button"
                    data-testid="arena-isolation-readonly"
                    onClick={() => setIsolation("shared-read-only")}
                    className={`flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-[12px] font-medium transition-all duration-150 ${
                      isolation === "shared-read-only"
                        ? "bg-white/[0.1] text-[#FAFAFA] shadow-sm"
                        : "text-[#8E8E99] hover:text-[#FAFAFA]"
                    }`}
                  >
                    <ShieldCheck className="h-3.5 w-3.5" strokeWidth={1.6} />
                    <span>Read-Only</span>
                  </button>
                </div>
                <p className="text-[11px] leading-relaxed text-[#63636E]">
                  {isolation === "overlay-cow"
                    ? "Copy-on-Write overlay per model. Real files stay untouched until Apply."
                    : "Zero-copy read-only analysis across models."}
                </p>
              </div>

              {isolation === "overlay-cow" && (
                <div className="space-y-2">
                  <div className="flex items-center gap-1.5">
                    <label
                      htmlFor="arena-verify-cmd"
                      className="block text-[11.5px] font-medium text-[#8E8E99]"
                    >
                      Verify Command <span className="text-[#52525B]">(optional)</span>
                    </label>
                    <InfoTooltip
                      label="Verify Command"
                      text="Command run automatically against each contender's overlay (e.g. cargo test) to score real pass/fail."
                    />
                  </div>
                  <input
                    id="arena-verify-cmd"
                    data-testid="arena-verify-cmd"
                    type="text"
                    value={verifyCommand}
                    onChange={(e) => setVerifyCommand(e.target.value)}
                    placeholder="cargo test  or  pnpm test"
                    className="w-full rounded-xl bg-white/[0.035] px-3.5 py-2 font-mono text-[12px] text-[#FAFAFA] placeholder:text-[#52525B] transition-colors duration-150 focus:bg-white/[0.055] focus:outline-none focus:ring-1 focus:ring-white/[0.12]"
                  />
                  <p className="text-[11px] leading-relaxed text-[#63636E]">
                    Runs in a warm shadow slot (inherits Cargo target &amp; links node_modules).
                  </p>
                </div>
              )}
            </div>
          </div>
        </div>

        {/* Soft footer */}
        <div className="flex flex-wrap items-center justify-between gap-2 bg-white/[0.02] px-6 py-3.5">
          <span className="text-[11.5px] text-[#63636E]">
            Creates a dedicated Arena conversation with a full decision audit trail.
          </span>
          <div className="flex items-center gap-2">
            <Button
              data-testid="arena-save-defaults-btn"
              variant="ghost"
              size="sm"
              disabled={!canSaveDefaults}
              onClick={() => void handleSaveDefaults()}
            >
              {savedFeedback ? (
                <>
                  <Check className="mr-1.5 h-3.5 w-3.5 text-[#4ade80]" strokeWidth={1.9} />
                  Defaults Saved
                </>
              ) : (
                "Save Defaults"
              )}
            </Button>
            <Button
              data-testid="arena-launch-btn"
              variant="primary"
              size="sm"
              disabled={!canLaunch}
              onClick={() => void handleLaunch()}
            >
              <Play className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.8} />
              Launch Arena
            </Button>
          </div>
        </div>
      </div>
    </Modal>
  );
}
