import {
  Check,
  CheckCircle2,
  GitMerge,
  Layers,
  Play,
  Plus,
  ShieldCheck,
  Sparkles,
  Square,
  Swords,
  Terminal,
  Trash2,
  Undo2,
  X,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ArenaContenderSpec_Deserialize,
  CatalogModel_Serialize,
  CredentialKind,
  IsolationLevel,
  ModeLaneState,
} from "../../bindings/tauri";
import { Button, Input, Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { DiffViewer } from "../artifacts/DiffViewer";
import { SubagentDotsSpinner } from "../chat/SubagentCard";

interface ContenderSlot {
  key: string;
  modelKey: string;
}

interface ModelRef {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
  displayName?: string;
}

function catalogModelKey(m: ModelRef): string {
  return `${m.credentialKind}::${m.providerId}::${m.modelId}`;
}

function modelToContenderSpec(m: ModelRef): ArenaContenderSpec_Deserialize {
  return {
    label: m.displayName || m.modelId,
    providerId: m.providerId,
    modelId: m.modelId,
    credentialKind: m.credentialKind,
    credentialId: null,
    reasoningEffort: null,
  };
}

function formatDurationMs(ms: number): string {
  if (ms < 1_000) return `${ms}ms`;
  return `${(ms / 1_000).toFixed(1)}s`;
}

function formatTokens(input: number, output: number): string {
  const total = input + output;
  if (total === 0) return "0 tok";
  if (total >= 1_000) return `${(total / 1_000).toFixed(1)}k tok`;
  return `${total} tok`;
}

function LaneStatusGlyph({ status }: { status: ModeLaneState }) {
  if (status === "running" || status === "verifying") {
    return (
      <SubagentDotsSpinner
        className={`h-3.5 w-3.5 ${status === "verifying" ? "text-[#93c5fd]" : "text-[#FAFAFA]"}`}
      />
    );
  }
  if (status === "succeeded") {
    return <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.9} />;
  }
  if (status === "failed") {
    return <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.8} />;
  }
  return <span className="h-2 w-2 shrink-0 rounded-full bg-[#52525B]" />;
}

export function ArenaModal() {
  const arenaOpen = useAppSelector((s) => s.arenaOpen);
  const arenaInitialPrompt = useAppSelector((s) => s.arenaInitialPrompt);
  const arenaRunning = useAppSelector((s) => s.arenaRunning);
  const arenaGrafting = useAppSelector((s) => s.arenaGrafting);
  const arenaApplying = useAppSelector((s) => s.arenaApplying);
  const arenaLiveProgress = useAppSelector((s) => s.arenaLiveProgress);
  const arenaRun = useAppSelector((s) => s.arenaRun);
  const arenaAppliedNotice = useAppSelector((s) => s.arenaAppliedNotice);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);

  const closeArena = useAppSelector((s) => s.closeArena);
  const runArena = useAppSelector((s) => s.runArena);
  const cancelArenaRun = useAppSelector((s) => s.cancelArenaRun);
  const discardArenaRun = useAppSelector((s) => s.discardArenaRun);
  const applyArenaLane = useAppSelector((s) => s.applyArenaLane);
  const graftArenaLanes = useAppSelector((s) => s.graftArenaLanes);
  const applyArenaGraft = useAppSelector((s) => s.applyArenaGraft);

  const activeProject = useMemo(
    () => projects.find((p) => p.id === activeProjectId) ?? null,
    [projects, activeProjectId],
  );
  const hasWorkspaceRoots = (activeProject?.roots.length ?? 0) > 0;

  const modelByKey = useMemo(() => {
    const map = new Map<string, CatalogModel_Serialize>();
    for (const model of catalogModels) {
      map.set(catalogModelKey(model), model);
    }
    return map;
  }, [catalogModels]);

  const [prompt, setPrompt] = useState(arenaInitialPrompt);
  const [isolation, setIsolation] = useState<IsolationLevel>(
    hasWorkspaceRoots ? "overlay-cow" : "shared-read-only",
  );
  const [verifyCommand, setVerifyCommand] = useState("");
  const [slots, setSlots] = useState<ContenderSlot[]>([]);
  const [selectedLaneId, setSelectedLaneId] = useState<string>("lane-1");
  const [graftOpen, setGraftOpen] = useState(false);
  const [judgeModelKey, setJudgeModelKey] = useState<string>("");
  const [graftInstructions, setGraftInstructions] = useState("");

  useEffect(() => {
    if (arenaOpen && arenaInitialPrompt) {
      setPrompt(arenaInitialPrompt);
    }
  }, [arenaOpen, arenaInitialPrompt]);

  useEffect(() => {
    if (!hasWorkspaceRoots && isolation !== "shared-read-only") {
      setIsolation("shared-read-only");
    }
  }, [hasWorkspaceRoots, isolation]);

  // Seed default 2 contender slots from catalog models.
  useEffect(() => {
    const firstModel = catalogModels[0];
    if (!firstModel) return;
    setSlots((prev) => {
      if (prev.length >= 2) return prev;
      const primary: ModelRef = selectedModel ?? firstModel;
      const primaryKey = catalogModelKey(primary);
      const second = catalogModels.find((m) => catalogModelKey(m) !== primaryKey) ?? firstModel;
      return [
        { key: "slot-1", modelKey: primaryKey },
        { key: "slot-2", modelKey: catalogModelKey(second) },
      ];
    });
    setJudgeModelKey((prev) => {
      if (prev && modelByKey.has(prev)) return prev;
      const primary: ModelRef = selectedModel ?? firstModel;
      return catalogModelKey(primary);
    });
  }, [catalogModels, selectedModel, modelByKey]);

  useEffect(() => {
    if (arenaRun && !arenaRun.lanes.some((l) => l.laneId === selectedLaneId)) {
      setSelectedLaneId(arenaRun.lanes[0]?.laneId ?? "lane-1");
    }
  }, [arenaRun, selectedLaneId]);

  const canLaunch =
    !arenaRunning &&
    prompt.trim().length > 0 &&
    slots.length >= 2 &&
    slots.every((s) => modelByKey.has(s.modelKey));

  const handleAddSlot = () => {
    const firstModel = catalogModels[0];
    if (slots.length >= 3 || !firstModel) return;
    const used = new Set(slots.map((s) => s.modelKey));
    const next = catalogModels.find((m) => !used.has(catalogModelKey(m))) ?? firstModel;
    setSlots((prev) => [...prev, { key: `slot-${Date.now()}`, modelKey: catalogModelKey(next) }]);
  };

  const handleRemoveSlot = (key: string) => {
    if (slots.length <= 2) return;
    setSlots((prev) => prev.filter((s) => s.key !== key));
  };

  const handleLaunch = async () => {
    if (!canLaunch) return;
    const contenders = slots
      .map((s) => modelByKey.get(s.modelKey))
      .filter((m): m is CatalogModel_Serialize => Boolean(m))
      .map(modelToContenderSpec);
    if (contenders.length < 2) return;
    setGraftOpen(false);
    setSelectedLaneId("lane-1");
    await runArena({
      prompt: prompt.trim(),
      isolation,
      contenders,
      verifyCommand: isolation === "overlay-cow" ? verifyCommand.trim() || null : null,
    });
  };

  const handleSynthesizeGraft = async () => {
    const judgeModel = modelByKey.get(judgeModelKey) ?? selectedModel ?? catalogModels[0];
    if (!judgeModel) return;
    await graftArenaLanes(modelToContenderSpec(judgeModel), graftInstructions);
  };

  const showResultsView = arenaRunning || arenaRun !== null;
  const selectedLane = arenaRun?.lanes.find((l) => l.laneId === selectedLaneId) ?? null;
  const hasAnyDiffs = Boolean(arenaRun?.lanes.some((l) => l.diffs.length > 0));

  return (
    <Modal
      open={arenaOpen}
      onClose={closeArena}
      ariaLabel="Multi-Model Arena"
      className="max-w-4xl"
    >
      <div
        data-testid="arena-modal"
        className="flex max-h-[84vh] flex-col overflow-hidden rounded-xl border border-white/[0.08] bg-[#111114] text-[#FAFAFA]"
      >
        {/* Header */}
        <div className="flex items-center justify-between border-b border-white/[0.06] px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <Swords className="h-4 w-4 text-[#93c5fd]" strokeWidth={1.75} />
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-[14px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                  Multi-Model Arena
                </h2>
                <span className="rounded-md bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-[#A1A1AA]">
                  {isolation === "overlay-cow" ? "Overlay CoW" : "Read-Only"}
                </span>
              </div>
              <p className="text-[11.5px] text-[#71717A]">
                Race models in isolated overlays, verify objectively, and apply or graft the best
                parts.
              </p>
            </div>
          </div>

          <button
            type="button"
            aria-label="Close Arena"
            onClick={closeArena}
            className="rounded-lg p-1.5 text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <X className="h-4 w-4" strokeWidth={1.6} />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto px-5 py-4">
          {!showResultsView ? (
            <div data-testid="arena-launcher" className="space-y-4">
              {/* Prompt */}
              <div className="space-y-1.5">
                <label
                  htmlFor="arena-prompt-input"
                  className="block text-[11.5px] font-medium text-[#A1A1AA]"
                >
                  Task Prompt
                </label>
                <textarea
                  id="arena-prompt-input"
                  data-testid="arena-prompt-input"
                  rows={3}
                  value={prompt}
                  onChange={(e) => setPrompt(e.target.value)}
                  placeholder="Describe the feature, refactor, bug fix, or analysis to race across models..."
                  className="w-full resize-none rounded-lg border border-white/[0.08] bg-[#16161B] px-3 py-2 text-[13px] text-[#FAFAFA] placeholder:text-[#52525B] focus:border-white/[0.2] focus:outline-none"
                />
              </div>

              {/* Contenders */}
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-[11.5px] font-medium text-[#A1A1AA]">
                    Contenders ({slots.length}/3)
                  </span>
                  {slots.length < 3 && catalogModels.length > 0 && (
                    <button
                      type="button"
                      data-testid="arena-add-contender-btn"
                      onClick={handleAddSlot}
                      className="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium text-[#93c5fd] transition-colors hover:bg-white/[0.05]"
                    >
                      <Plus className="h-3 w-3" strokeWidth={1.7} />
                      Add 3rd model
                    </button>
                  )}
                </div>

                {catalogModels.length === 0 ? (
                  <div className="rounded-lg border border-white/[0.06] bg-white/[0.02] px-3 py-2.5 text-[12px] text-[#71717A]">
                    Configure at least one provider or subscription in Settings to race models.
                  </div>
                ) : (
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    {slots.map((slot, idx) => (
                      <div
                        key={slot.key}
                        className="flex items-center gap-2 rounded-lg border border-white/[0.08] bg-[#16161B] px-2.5 py-2"
                      >
                        <span className="shrink-0 font-mono text-[10.5px] text-[#71717A]">
                          #{idx + 1}
                        </span>
                        <select
                          aria-label={`Contender ${idx + 1}`}
                          data-testid={`arena-contender-select-${idx}`}
                          value={slot.modelKey}
                          onChange={(e) => {
                            const val = e.target.value;
                            setSlots((prev) =>
                              prev.map((item) =>
                                item.key === slot.key ? { ...item, modelKey: val } : item,
                              ),
                            );
                          }}
                          className="min-w-0 flex-1 bg-transparent text-[12.5px] text-[#EAEAEF] focus:outline-none"
                        >
                          {catalogModels.map((m) => {
                            const key = catalogModelKey(m);
                            return (
                              <option key={key} value={key} className="bg-[#16161B] text-[#FAFAFA]">
                                {m.displayName || m.modelId} ({m.providerId})
                              </option>
                            );
                          })}
                        </select>
                        {slots.length > 2 && (
                          <button
                            type="button"
                            aria-label={`Remove contender ${idx + 1}`}
                            onClick={() => handleRemoveSlot(slot.key)}
                            className="rounded p-1 text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#fca5a5]"
                          >
                            <Trash2 className="h-3 w-3" strokeWidth={1.6} />
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* Adaptive Isolation & Verification */}
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="space-y-1.5">
                  <span className="block text-[11.5px] font-medium text-[#A1A1AA]">
                    Adaptive Isolation
                  </span>
                  <div className="flex gap-1.5">
                    <button
                      type="button"
                      data-testid="arena-isolation-cow"
                      disabled={!hasWorkspaceRoots}
                      onClick={() => setIsolation("overlay-cow")}
                      className={`flex flex-1 items-center justify-center gap-1.5 rounded-lg border px-2.5 py-2 text-[12px] font-medium transition-colors ${
                        isolation === "overlay-cow"
                          ? "border-[#93c5fd]/40 bg-[#93c5fd]/10 text-[#FAFAFA]"
                          : "border-white/[0.08] bg-[#16161B] text-[#8E8E99] hover:text-[#FAFAFA]"
                      } disabled:cursor-not-allowed disabled:opacity-40`}
                    >
                      <Layers className="h-3.5 w-3.5" strokeWidth={1.6} />
                      <span>Overlay CoW</span>
                    </button>
                    <button
                      type="button"
                      data-testid="arena-isolation-readonly"
                      onClick={() => setIsolation("shared-read-only")}
                      className={`flex flex-1 items-center justify-center gap-1.5 rounded-lg border px-2.5 py-2 text-[12px] font-medium transition-colors ${
                        isolation === "shared-read-only"
                          ? "border-[#93c5fd]/40 bg-[#93c5fd]/10 text-[#FAFAFA]"
                          : "border-white/[0.08] bg-[#16161B] text-[#8E8E99] hover:text-[#FAFAFA]"
                      }`}
                    >
                      <ShieldCheck className="h-3.5 w-3.5" strokeWidth={1.6} />
                      <span>Read-Only</span>
                    </button>
                  </div>
                  <p className="text-[11px] text-[#71717A]">
                    {isolation === "overlay-cow"
                      ? "Copy-on-Write overlay per model (<5ms). Real files stay untouched until Apply or Graft."
                      : "Zero-copy read-only analysis across models. Ideal for reviews and design decisions."}
                  </p>
                </div>

                {isolation === "overlay-cow" && (
                  <div className="space-y-1.5">
                    <label
                      htmlFor="arena-verify-cmd"
                      className="block text-[11.5px] font-medium text-[#A1A1AA]"
                    >
                      Objective Verify Command (optional)
                    </label>
                    <Input
                      id="arena-verify-cmd"
                      data-testid="arena-verify-cmd"
                      value={verifyCommand}
                      onChange={(e) => setVerifyCommand(e.target.value)}
                      placeholder="e.g. cargo test  or  pnpm test"
                      className="font-mono text-[12px]"
                    />
                    <p className="text-[11px] text-[#71717A]">
                      Runs in a warm shadow slot (inherits Cargo target &amp; links node_modules).
                    </p>
                  </div>
                )}
              </div>
            </div>
          ) : (
            <div data-testid="arena-scorecard-view" className="space-y-4">
              {/* Applied confirmation banner */}
              {arenaAppliedNotice && (
                <div
                  data-testid="arena-applied-banner"
                  className="flex items-center justify-between gap-3 rounded-lg border border-[#4ade80]/25 bg-[#4ade80]/10 px-3.5 py-2.5 text-[12px] text-[#bbf7d0]"
                >
                  <div className="flex items-center gap-2">
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-[#4ade80]" strokeWidth={1.75} />
                    <span>
                      Applied <strong>{arenaAppliedNotice.label}</strong> (
                      {arenaAppliedNotice.files.length} file
                      {arenaAppliedNotice.files.length === 1 ? "" : "s"}:{" "}
                      <span className="font-mono">{arenaAppliedNotice.files.join(", ")}</span>)
                    </span>
                  </div>
                  <span className="inline-flex shrink-0 items-center gap-1 rounded bg-white/[0.08] px-2 py-0.5 font-mono text-[10.5px] text-[#FAFAFA]">
                    <Undo2 className="h-3 w-3" strokeWidth={1.6} />
                    /undo ready
                  </span>
                </div>
              )}

              {/* Status Strip */}
              <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-white/[0.02] px-3.5 py-2 text-[12px]">
                <div className="flex items-center gap-2 text-[#D4D4D8]">
                  {arenaRunning ? (
                    <>
                      <SubagentDotsSpinner className="h-3.5 w-3.5 text-[#93c5fd]" />
                      <span className="font-medium capitalize">
                        {arenaLiveProgress?.phase ?? "Racing"}…
                      </span>
                    </>
                  ) : (
                    <>
                      <Check className="h-3.5 w-3.5 text-[#4ade80]" strokeWidth={1.8} />
                      <span className="font-medium">
                        {arenaRun?.consensusSummary ?? "Arena completed"}
                      </span>
                    </>
                  )}
                </div>
                <span className="truncate font-mono text-[11px] text-[#71717A]">
                  {arenaRun?.prompt ?? prompt}
                </span>
              </div>

              {/* Objective Scorecard Grid */}
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
                {(arenaRun
                  ? arenaRun.lanes.map((l) => ({
                      laneId: l.laneId,
                      label: l.label,
                      modelId: l.modelId,
                      status: l.status,
                      currentActivity:
                        l.error ??
                        l.activityLog[l.activityLog.length - 1] ??
                        (l.status === "succeeded" ? "Completed" : "Running"),
                      filesTouched: l.filesTouched,
                      addedLines: l.addedLines,
                      removedLines: l.removedLines,
                      verifyPassed: l.verifyOutcome ? l.verifyOutcome.passed : null,
                      elapsedMs: l.elapsedMs,
                      inputTokens: l.inputTokens,
                      outputTokens: l.outputTokens,
                      costUsd: l.costUsd,
                    }))
                  : (arenaLiveProgress?.lanes ?? [])
                ).map((lane) => {
                  const isSelected = lane.laneId === selectedLaneId;
                  const isApplied = arenaRun?.appliedLaneId === lane.laneId;
                  return (
                    <button
                      key={lane.laneId}
                      type="button"
                      data-testid={`arena-lane-card-${lane.laneId}`}
                      onClick={() => setSelectedLaneId(lane.laneId)}
                      className={`flex flex-col gap-2 rounded-xl border p-3 text-left transition-colors ${
                        isSelected
                          ? "border-white/[0.22] bg-white/[0.06]"
                          : "border-white/[0.06] bg-[#151519] hover:border-white/[0.12] hover:bg-white/[0.03]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex min-w-0 items-center gap-2">
                          <LaneStatusGlyph status={lane.status} />
                          <span className="truncate text-[12.5px] font-medium text-[#FAFAFA]">
                            {lane.label}
                          </span>
                        </div>
                        {isApplied && (
                          <span className="shrink-0 rounded bg-[#4ade80]/15 px-1.5 py-0.5 font-mono text-[10px] text-[#4ade80]">
                            Applied
                          </span>
                        )}
                      </div>

                      <p className="truncate font-mono text-[11px] text-[#8E8E99]">
                        {lane.currentActivity}
                      </p>

                      {/* Objective metrics */}
                      <div className="flex flex-wrap items-center gap-1.5 font-mono text-[10.5px]">
                        {lane.verifyPassed !== null && lane.verifyPassed !== undefined && (
                          <span
                            className={`rounded px-1.5 py-0.5 ${
                              lane.verifyPassed
                                ? "bg-[#4ade80]/15 text-[#4ade80]"
                                : "bg-[#f87171]/15 text-[#fca5a5]"
                            }`}
                          >
                            {lane.verifyPassed ? "verify ok" : "verify fail"}
                          </span>
                        )}
                        <span className="rounded bg-white/[0.05] px-1.5 py-0.5 text-[#D4D4D8]">
                          {lane.filesTouched}f{" "}
                          <span className="text-[#4ade80]">+{lane.addedLines}</span>{" "}
                          <span className="text-[#f87171]">-{lane.removedLines}</span>
                        </span>
                        <span className="text-[#71717A]">{formatDurationMs(lane.elapsedMs)}</span>
                        <span className="text-[#71717A]">
                          {formatTokens(lane.inputTokens, lane.outputTokens)}
                        </span>
                        {lane.costUsd !== null && lane.costUsd !== undefined && (
                          <span className="text-[#71717A]">${lane.costUsd.toFixed(4)}</span>
                        )}
                      </div>
                    </button>
                  );
                })}
              </div>

              {/* Semantic Graft Panel */}
              {arenaRun && graftOpen && (
                <div
                  data-testid="arena-graft-panel"
                  className="space-y-3 rounded-xl border border-[#93c5fd]/25 bg-[#14161D] p-3.5"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <GitMerge className="h-4 w-4 text-[#93c5fd]" strokeWidth={1.7} />
                      <span className="text-[12.5px] font-semibold text-[#FAFAFA]">
                        Semantic Graft — Combine Best Parts
                      </span>
                    </div>
                    <button
                      type="button"
                      onClick={() => setGraftOpen(false)}
                      className="text-[11px] text-[#71717A] hover:text-[#FAFAFA]"
                    >
                      Hide
                    </button>
                  </div>

                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <select
                      aria-label="Semantic Graft judge model"
                      data-testid="arena-graft-judge-select"
                      value={judgeModelKey}
                      onChange={(e) => setJudgeModelKey(e.target.value)}
                      className="rounded-lg border border-white/[0.08] bg-[#111114] px-2.5 py-1.5 text-[12px] text-[#EAEAEF] focus:outline-none"
                    >
                      {catalogModels.map((m) => {
                        const key = catalogModelKey(m);
                        return (
                          <option key={key} value={key} className="bg-[#111114]">
                            Judge: {m.displayName || m.modelId}
                          </option>
                        );
                      })}
                    </select>
                    <Input
                      data-testid="arena-graft-instructions"
                      value={graftInstructions}
                      onChange={(e) => setGraftInstructions(e.target.value)}
                      placeholder="Optional: e.g. keep #1 architecture + #2 validation"
                      className="text-[12px]"
                    />
                  </div>

                  <div className="flex items-center gap-2">
                    <Button
                      data-testid="arena-synthesize-graft-btn"
                      size="sm"
                      disabled={arenaGrafting}
                      onClick={() => void handleSynthesizeGraft()}
                    >
                      <Sparkles className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.6} />
                      {arenaGrafting ? "Synthesizing graft…" : "Synthesize Combined Patch"}
                    </Button>
                    {arenaRun.graftPreview && !arenaRun.graftPreview.applied && (
                      <Button
                        data-testid="arena-apply-graft-btn"
                        size="sm"
                        disabled={arenaApplying}
                        onClick={() => void applyArenaGraft()}
                      >
                        <Check className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.8} />
                        {arenaApplying ? "Applying…" : "Apply Grafted Patch"}
                      </Button>
                    )}
                  </div>

                  {arenaRun.graftPreview && (
                    <div data-testid="arena-graft-preview" className="space-y-2.5 pt-1">
                      <p className="rounded-lg bg-white/[0.03] px-3 py-2 text-[12px] text-[#D4D4D8]">
                        <strong className="text-[#93c5fd]">
                          {arenaRun.graftPreview.judgeLabel}:
                        </strong>{" "}
                        {arenaRun.graftPreview.rationale}
                      </p>
                      {arenaRun.graftPreview.verifyOutcome && (
                        <div className="flex items-center gap-2 font-mono text-[11px] text-[#A1A1AA]">
                          <Terminal className="h-3.5 w-3.5" strokeWidth={1.6} />
                          <span
                            className={
                              arenaRun.graftPreview.verifyOutcome.passed
                                ? "text-[#4ade80]"
                                : "text-[#fca5a5]"
                            }
                          >
                            Graft verify{" "}
                            {arenaRun.graftPreview.verifyOutcome.passed ? "passed" : "failed"} (exit{" "}
                            {arenaRun.graftPreview.verifyOutcome.exitCode})
                          </span>
                        </div>
                      )}
                      <div className="space-y-2">
                        {arenaRun.graftPreview.diffs.map((diff) => (
                          <DiffViewer key={`graft-${diff.path}`} diff={diff} />
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              )}

              {/* Selected Lane Full Inspector */}
              {selectedLane && (
                <div
                  data-testid="arena-lane-inspector"
                  className="space-y-3 rounded-xl border border-white/[0.07] bg-[#141418] p-4"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <h3 className="text-[13px] font-semibold text-[#FAFAFA]">
                        {selectedLane.label}
                      </h3>
                      <p className="font-mono text-[11px] text-[#71717A]">
                        {selectedLane.providerId} / {selectedLane.modelId}
                      </p>
                    </div>
                    {selectedLane.diffs.length > 0 && (
                      <Button
                        data-testid="arena-apply-winner-btn"
                        size="sm"
                        disabled={arenaApplying}
                        onClick={() => void applyArenaLane(selectedLane.laneId)}
                      >
                        <Check className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.8} />
                        {arenaApplying
                          ? "Applying…"
                          : arenaRun?.appliedLaneId === selectedLane.laneId
                            ? "Re-apply Winner"
                            : "Apply Winner"}
                      </Button>
                    )}
                  </div>

                  {selectedLane.error && (
                    <div className="rounded-lg border border-[#f87171]/30 bg-[#f87171]/10 px-3 py-2 text-[12px] text-[#fca5a5]">
                      {selectedLane.error}
                    </div>
                  )}

                  {selectedLane.finalText && (
                    <div className="whitespace-pre-wrap rounded-lg bg-white/[0.025] px-3 py-2.5 text-[12.5px] leading-relaxed text-[#E4E4E7]">
                      {selectedLane.finalText}
                    </div>
                  )}

                  {selectedLane.activityLog.length > 0 && (
                    <div className="space-y-1">
                      <span className="text-[11px] font-medium text-[#71717A]">
                        Execution Trace ({selectedLane.activityLog.length})
                      </span>
                      <div className="flex flex-wrap gap-1.5">
                        {selectedLane.activityLog
                          .reduce<Array<{ key: string; entry: string }>>((acc, entry) => {
                            const count = acc.filter((item) => item.entry === entry).length;
                            acc.push({
                              key: `${selectedLane.laneId}-act-${entry}-${count}`,
                              entry,
                            });
                            return acc;
                          }, [])
                          .map(({ key, entry }) => (
                            <span
                              key={key}
                              className="rounded bg-white/[0.04] px-2 py-0.5 font-mono text-[10.5px] text-[#A1A1AA]"
                            >
                              {entry}
                            </span>
                          ))}
                      </div>
                    </div>
                  )}

                  {selectedLane.verifyOutcome && (
                    <div className="space-y-1">
                      <div className="flex items-center gap-2 text-[11.5px]">
                        <Terminal className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.6} />
                        <span className="font-mono text-[#D4D4D8]">
                          {selectedLane.verifyOutcome.command}
                        </span>
                        <span
                          className={`rounded px-1.5 py-0.5 font-mono text-[10px] ${
                            selectedLane.verifyOutcome.passed
                              ? "bg-[#4ade80]/15 text-[#4ade80]"
                              : "bg-[#f87171]/15 text-[#fca5a5]"
                          }`}
                        >
                          exit {selectedLane.verifyOutcome.exitCode} ·{" "}
                          {formatDurationMs(selectedLane.verifyOutcome.durationMs)}
                        </span>
                      </div>
                      {selectedLane.verifyOutcome.outputPreview && (
                        <pre className="max-h-36 overflow-auto rounded-lg bg-[#0D0D10] p-2.5 font-mono text-[11px] text-[#A1A1AA]">
                          {selectedLane.verifyOutcome.outputPreview}
                        </pre>
                      )}
                    </div>
                  )}

                  {selectedLane.diffs.length > 0 && (
                    <div className="space-y-2">
                      <span className="text-[11px] font-medium text-[#71717A]">
                        Isolated Overlay Diffs ({selectedLane.diffs.length} file
                        {selectedLane.diffs.length === 1 ? "" : "s"})
                      </span>
                      {selectedLane.diffs.map((diff) => (
                        <DiffViewer key={`${selectedLane.laneId}-${diff.path}`} diff={diff} />
                      ))}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Footer */}
        <div className="flex items-center justify-between border-t border-white/[0.06] bg-[#0F0F12] px-5 py-3">
          {!showResultsView ? (
            <>
              <span className="text-[11.5px] text-[#71717A]">
                Zero mutation on disk until you explicitly click Apply or Graft.
              </span>
              <div className="flex items-center gap-2">
                <Button variant="ghost" size="sm" onClick={closeArena}>
                  Cancel
                </Button>
                <Button
                  data-testid="arena-launch-btn"
                  size="sm"
                  disabled={!canLaunch}
                  onClick={() => void handleLaunch()}
                >
                  <Play className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.8} />
                  Launch Arena
                </Button>
              </div>
            </>
          ) : (
            <>
              <div className="flex items-center gap-2">
                {arenaRunning ? (
                  <Button
                    data-testid="arena-cancel-btn"
                    variant="ghost"
                    size="sm"
                    onClick={() => void cancelArenaRun()}
                  >
                    <Square className="mr-1.5 h-3 w-3" strokeWidth={1.8} />
                    Stop Race
                  </Button>
                ) : (
                  <Button
                    data-testid="arena-discard-btn"
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      setGraftOpen(false);
                      void discardArenaRun();
                    }}
                  >
                    <Trash2 className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.6} />
                    New Race / Discard
                  </Button>
                )}
              </div>

              <div className="flex items-center gap-2">
                {!arenaRunning && arenaRun && hasAnyDiffs && (
                  <Button
                    data-testid="arena-open-graft-btn"
                    variant="secondary"
                    size="sm"
                    onClick={() => setGraftOpen((prev) => !prev)}
                  >
                    <GitMerge className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.6} />
                    Graft Best Parts
                  </Button>
                )}
                <Button variant="ghost" size="sm" onClick={closeArena}>
                  Close
                </Button>
              </div>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
