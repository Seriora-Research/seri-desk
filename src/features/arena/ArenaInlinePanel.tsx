import {
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Circle,
  GitMerge,
  SlidersHorizontal,
  Sparkles,
  Square,
  Swords,
  Terminal,
  Trash2,
  Undo2,
  X,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { ModeLaneState } from "../../bindings/tauri";
import { Button } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { DiffViewer } from "../artifacts/DiffViewer";
import {
  type AvailableModelOption,
  getAvailableCatalogModels,
  getVisibleCatalogModels,
} from "../chat/chatModels";
import { SubagentDotsSpinner } from "../chat/SubagentCard";
import {
  catalogModelKey,
  formatDurationMs,
  formatTokens,
  modelToContenderSpec,
} from "./arenaModels";
import { SearchableModelPicker } from "./SearchableModelPicker";

function LaneStatusGlyph({ status }: { status: ModeLaneState }) {
  if (status === "running" || status === "verifying") {
    return (
      <SubagentDotsSpinner
        className={`h-3.5 w-3.5 shrink-0 ${status === "verifying" ? "text-[#D4D4D8]" : "text-[#FAFAFA]"}`}
      />
    );
  }
  if (status === "succeeded") {
    return <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.9} />;
  }
  if (status === "failed") {
    return <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.8} />;
  }
  return <Circle className="h-3.5 w-3.5 shrink-0 text-[#52525B]" strokeWidth={1.5} />;
}

function StepPhaseGlyph({ state }: { state: "pending" | "active" | "done" | "error" }) {
  if (state === "active") {
    return <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" />;
  }
  if (state === "done") {
    return <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={2} />;
  }
  if (state === "error") {
    return <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.8} />;
  }
  return <Circle className="h-3.5 w-3.5 shrink-0 text-[#3F3F46]" strokeWidth={1.5} />;
}

export interface ArenaInlinePanelProps {
  sessionId: string;
}

export function ArenaInlinePanel({ sessionId }: ArenaInlinePanelProps) {
  const run = useAppSelector((s) => s.arenaRunsBySession[sessionId] ?? null);
  const liveProgress = useAppSelector((s) => s.arenaLiveProgressBySession[sessionId] ?? null);
  const isRunning = useAppSelector((s) => s.arenaRunningSessionId === sessionId);
  const graftStatus = useAppSelector((s) => s.arenaGraftStatusBySession[sessionId] ?? null);
  const appliedNotice = useAppSelector((s) => s.arenaAppliedNoticeBySession[sessionId] ?? null);
  const dismissed = useAppSelector((s) => Boolean(s.arenaPanelDismissedBySession[sessionId]));
  const arenaGrafting = useAppSelector((s) => s.arenaGrafting);
  const arenaApplying = useAppSelector((s) => s.arenaApplying);
  const appError = useAppSelector((s) => s.error);
  const clearError = useAppSelector((s) => s.clearError);

  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const selectedModel = useAppSelector((s) => s.selectedModel);

  const openArena = useAppSelector((s) => s.openArena);
  const cancelArenaRun = useAppSelector((s) => s.cancelArenaRun);
  const discardArenaRun = useAppSelector((s) => s.discardArenaRun);
  const dismissInlineArenaPanel = useAppSelector((s) => s.dismissInlineArenaPanel);
  const applyArenaLane = useAppSelector((s) => s.applyArenaLane);
  const graftArenaLanes = useAppSelector((s) => s.graftArenaLanes);
  const applyArenaGraft = useAppSelector((s) => s.applyArenaGraft);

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

  const [selectedLaneId, setSelectedLaneId] = useState<string | null>(null);
  const [graftDiffOpen, setGraftDiffOpen] = useState(false);
  const [customGraftOpen, setCustomGraftOpen] = useState(false);
  const [traceOpen, setTraceOpen] = useState(false);
  const [judgeModelKey, setJudgeModelKey] = useState<string>("");
  const [graftInstructions, setGraftInstructions] = useState("");
  const [graftElapsedSec, setGraftElapsedSec] = useState(0);

  const customGraftRef = useRef<HTMLDivElement>(null);
  const graftDiffRef = useRef<HTMLDivElement>(null);
  const laneInspectorRef = useRef<HTMLDivElement>(null);

  const isGraftPhaseActive =
    arenaGrafting || (isRunning && (liveProgress?.phase === "grafting" || Boolean(graftStatus)));

  useEffect(() => {
    if (!isGraftPhaseActive) {
      setGraftElapsedSec(0);
      return;
    }
    const startedAt = Date.now();
    const timer = window.setInterval(() => {
      setGraftElapsedSec(Math.floor((Date.now() - startedAt) / 1000));
    }, 500);
    return () => window.clearInterval(timer);
  }, [isGraftPhaseActive]);

  useEffect(() => {
    const first = selectableModels[0];
    if (!first) return;
    setJudgeModelKey((prev) => {
      if (prev && modelByKey.has(prev)) return prev;
      const preferredKey = selectedModel ? catalogModelKey(selectedModel) : null;
      const preferred = (preferredKey && modelByKey.get(preferredKey)) || first;
      return catalogModelKey(preferred);
    });
  }, [selectableModels, selectedModel, modelByKey]);

  // Smoothly scroll expanded controls into view so the chat never hides them below the fold.
  useEffect(() => {
    if (!customGraftOpen) return;
    const raf = window.requestAnimationFrame(() => {
      if (typeof customGraftRef.current?.scrollIntoView === "function") {
        customGraftRef.current.scrollIntoView({ behavior: "smooth", block: "end" });
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [customGraftOpen]);

  useEffect(() => {
    if (!graftDiffOpen) return;
    const raf = window.requestAnimationFrame(() => {
      if (typeof graftDiffRef.current?.scrollIntoView === "function") {
        graftDiffRef.current.scrollIntoView({ behavior: "smooth", block: "nearest" });
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [graftDiffOpen]);

  useEffect(() => {
    if (!selectedLaneId) return;
    const raf = window.requestAnimationFrame(() => {
      if (typeof laneInspectorRef.current?.scrollIntoView === "function") {
        laneInspectorRef.current.scrollIntoView({ behavior: "smooth", block: "nearest" });
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [selectedLaneId]);

  if ((!isRunning && !run) || (dismissed && !isRunning)) {
    return null;
  }

  const displayLanes = run
    ? run.lanes.map((l) => ({
        laneId: l.laneId,
        label: l.label,
        status: l.status,
        currentActivity:
          l.error ??
          (l.status === "succeeded"
            ? l.filesTouched > 0
              ? `${l.filesTouched} file${l.filesTouched === 1 ? "" : "s"} modified`
              : "Completed"
            : l.status === "cancelled"
              ? "Cancelled"
              : "Failed"),
        filesTouched: l.filesTouched,
        addedLines: l.addedLines,
        removedLines: l.removedLines,
        verifyPassed: l.verifyOutcome ? l.verifyOutcome.passed : null,
        elapsedMs: l.elapsedMs,
        inputTokens: l.inputTokens,
        outputTokens: l.outputTokens,
        error: l.error,
      }))
    : (liveProgress?.lanes ?? []);

  const hasAnyDiffs = Boolean(run?.lanes.some((l) => l.diffs.length > 0));
  const isolation = run?.isolation ?? liveProgress?.isolation ?? "overlay-cow";
  const isolationLabel = isolation === "overlay-cow" ? "Overlay CoW" : "Read-Only";

  const finishedCount = displayLanes.filter(
    (l) => l.status === "succeeded" || l.status === "failed" || l.status === "cancelled",
  ).length;
  const allLanesDone = displayLanes.length > 0 && finishedCount === displayLanes.length;

  const raceStepState: "pending" | "active" | "done" | "error" = (() => {
    if (!allLanesDone && isRunning) return "active";
    if (displayLanes.length > 0 && displayLanes.every((l) => l.status === "failed")) {
      return "error";
    }
    return allLanesDone || !isRunning ? "done" : "pending";
  })();

  const hasVerifyStep = Boolean(
    run?.verifyCommand ||
      liveProgress?.phase === "verifying" ||
      displayLanes.some((l) => l.verifyPassed !== null && l.verifyPassed !== undefined),
  );
  const verifyStepState: "pending" | "active" | "done" | "error" = (() => {
    if (isRunning && liveProgress?.phase === "verifying") return "active";
    const verifiedLanes = displayLanes.filter(
      (l) => l.verifyPassed !== null && l.verifyPassed !== undefined,
    );
    if (verifiedLanes.length > 0) {
      return verifiedLanes.some((l) => l.verifyPassed) ? "done" : "error";
    }
    return "pending";
  })();

  const showCombineStep =
    isolation !== "shared-read-only" &&
    (isRunning || Boolean(run?.graftPreview) || Boolean(run?.autoGraftNote) || hasAnyDiffs);

  const combineStepState: "pending" | "active" | "done" | "error" = (() => {
    if (isGraftPhaseActive) return "active";
    if (run?.graftPreview) return "done";
    if (run?.autoGraftNote) return "error";
    return "pending";
  })();

  const handleSynthesizeGraft = async () => {
    const judgeModel = modelByKey.get(judgeModelKey) ?? selectableModels[0];
    if (!judgeModel) return;
    await graftArenaLanes(modelToContenderSpec(judgeModel), graftInstructions, sessionId);
  };

  let stepCounter = 0;
  const nextStepNum = () => {
    stepCounter += 1;
    return String(stepCounter).padStart(2, "0");
  };
  const raceNum = nextStepNum();
  const verifyNum = hasVerifyStep ? nextStepNum() : null;
  const combineNum = showCombineStep ? nextStepNum() : null;

  return (
    <section
      data-testid="arena-inline-panel"
      aria-label="Arena Execution Panel"
      className="overflow-hidden rounded-2xl bg-[#101014] text-[#FAFAFA] ring-1 ring-white/[0.07] transition-all duration-200"
    >
      {/* Compact top bar */}
      <div className="flex flex-wrap items-center justify-between gap-2.5 px-4 py-3">
        <div className="flex min-w-0 items-center gap-2">
          <Swords className="h-3.5 w-3.5 shrink-0 text-[#A1A1AA]" strokeWidth={1.7} />
          <span className="text-[12.5px] font-medium text-[#FAFAFA]">Arena</span>
          <span className="rounded-full bg-white/[0.05] px-2 py-0.5 font-mono text-[10px] text-[#8E8E99]">
            {isolationLabel}
          </span>
          {!isRunning && run?.consensusSummary && (
            <span className="hidden truncate text-[11.5px] text-[#71717A] sm:inline">
              · {run.consensusSummary}
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5">
          {isRunning ? (
            <button
              type="button"
              data-testid="arena-inline-stop-btn"
              onClick={() => void cancelArenaRun(sessionId)}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-white/[0.05] px-2.5 py-1 text-[11.5px] font-medium text-[#D4D4D8] transition-colors hover:bg-white/[0.09] hover:text-[#FAFAFA]"
            >
              <Square className="h-3 w-3" strokeWidth={1.7} />
              Stop
            </button>
          ) : (
            <>
              <button
                type="button"
                data-testid="arena-inline-configure-btn"
                onClick={() => openArena("")}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-2 py-1 text-[11.5px] text-[#8E8E99] transition-colors hover:bg-white/[0.05] hover:text-[#FAFAFA]"
              >
                <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                Defaults
              </button>
              {run && !appliedNotice && hasAnyDiffs && (
                <button
                  type="button"
                  data-testid="arena-inline-discard-btn"
                  disabled={arenaApplying || arenaGrafting}
                  onClick={() => void discardArenaRun(sessionId)}
                  className="inline-flex cursor-pointer items-center gap-1 rounded-lg px-2 py-1 text-[11.5px] text-[#8E8E99] transition-colors hover:bg-white/[0.05] hover:text-[#fca5a5] disabled:opacity-40"
                >
                  <Trash2 className="h-3 w-3" strokeWidth={1.6} />
                  Discard
                </button>
              )}
              {appliedNotice && (
                <button
                  type="button"
                  aria-label="Hide Arena panel"
                  onClick={() => dismissInlineArenaPanel(sessionId)}
                  className="cursor-pointer rounded-lg p-1 text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
                >
                  <X className="h-3.5 w-3.5" strokeWidth={1.6} />
                </button>
              )}
            </>
          )}
        </div>
      </div>

      {/* Inline error banner */}
      {appError && (
        <div
          role="alert"
          data-testid="arena-inline-error"
          className="mx-4 mb-3 flex items-start justify-between gap-2.5 rounded-xl bg-[#241316] px-3.5 py-2 text-[12px] text-[#fca5a5]"
        >
          <span className="leading-relaxed">{appError}</span>
          <button
            type="button"
            aria-label="Dismiss error"
            onClick={clearError}
            className="shrink-0 cursor-pointer rounded p-0.5 text-[#fca5a5]/70 transition-colors hover:text-[#fecaca]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>
      )}

      {/* Applied confirmation pill */}
      {appliedNotice && (
        <div
          data-testid="arena-applied-banner"
          className="mx-4 mb-3 flex flex-wrap items-center justify-between gap-2 rounded-xl bg-[#4ade80]/10 px-3.5 py-2 text-[12px] text-[#bbf7d0]"
        >
          <div className="flex items-center gap-2">
            <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.8} />
            <span>
              Applied <strong>{appliedNotice.label}</strong> ({appliedNotice.files.length} file
              {appliedNotice.files.length === 1 ? "" : "s"}:{" "}
              <span className="font-mono">{appliedNotice.files.join(", ")}</span>)
            </span>
          </div>
          <span className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-white/[0.08] px-2 py-0.5 font-mono text-[10.5px] text-[#FAFAFA]">
            <Undo2 className="h-3 w-3" strokeWidth={1.6} />
            /undo ready
          </span>
        </div>
      )}

      {/* Unified step-by-step progression */}
      <ol className="divide-y divide-white/[0.045] border-t border-white/[0.045]">
        {/* STEP 1: Race contenders */}
        <li data-testid="arena-scorecard-view" className="px-4 py-3">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2.5">
              <span className="w-5 font-mono text-[10.5px] text-[#52525B]">{raceNum}</span>
              <StepPhaseGlyph state={raceStepState} />
              <span className="text-[12.5px] font-medium text-[#FAFAFA]">
                {raceStepState === "active"
                  ? `Racing ${displayLanes.length} models in parallel…`
                  : `Raced ${displayLanes.length} models`}
              </span>
            </div>
            <span className="font-mono text-[10.5px] text-[#71717A]">
              {finishedCount}/{displayLanes.length}
            </span>
          </div>

          {/* Contender sub-rows inside Step 1 */}
          <div className="mt-2.5 ml-7 divide-y divide-white/[0.04] overflow-hidden rounded-xl bg-white/[0.025]">
            {displayLanes.map((lane) => {
              const isSelected = lane.laneId === selectedLaneId;
              const isApplied = run?.appliedLaneId === lane.laneId;
              const fullLane = run?.lanes.find((l) => l.laneId === lane.laneId) ?? null;

              return (
                <div key={lane.laneId}>
                  <button
                    type="button"
                    data-testid={`arena-lane-card-${lane.laneId}`}
                    onClick={() => {
                      if (!fullLane) return;
                      setSelectedLaneId((prev) => (prev === lane.laneId ? null : lane.laneId));
                      setTraceOpen(false);
                    }}
                    className={`flex w-full items-center gap-2.5 px-3 py-2 text-left transition-colors duration-150 ${
                      fullLane ? "cursor-pointer" : "cursor-default"
                    } ${isSelected ? "bg-white/[0.06]" : "hover:bg-white/[0.035]"}`}
                  >
                    <LaneStatusGlyph status={lane.status} />

                    <span className="min-w-0 truncate text-[12px] font-medium text-[#EAEAEF]">
                      {lane.label}
                    </span>

                    <span
                      title={lane.error ?? lane.currentActivity}
                      className={`hidden min-w-0 flex-1 truncate text-[11.5px] sm:inline ${
                        lane.error ? "font-mono text-[#fca5a5]" : "text-[#71717A]"
                      }`}
                    >
                      {lane.error ?? lane.currentActivity}
                    </span>

                    <div className="ml-auto flex shrink-0 items-center gap-1.5 font-mono text-[10px]">
                      {isApplied && (
                        <span className="rounded-full bg-[#4ade80]/15 px-1.5 py-0.5 text-[#4ade80]">
                          Applied
                        </span>
                      )}
                      {lane.verifyPassed !== null && lane.verifyPassed !== undefined && (
                        <span
                          className={`rounded-md px-1.5 py-0.5 ${
                            lane.verifyPassed
                              ? "bg-[#4ade80]/15 text-[#4ade80]"
                              : "bg-[#f87171]/15 text-[#fca5a5]"
                          }`}
                        >
                          {lane.verifyPassed ? "verify ok" : "verify fail"}
                        </span>
                      )}
                      <span className="rounded-md bg-white/[0.045] px-1.5 py-0.5 text-[#A1A1AA]">
                        {lane.filesTouched}f{" "}
                        <span className="text-[#4ade80]">+{lane.addedLines}</span>{" "}
                        <span className="text-[#f87171]">-{lane.removedLines}</span>
                      </span>
                      <span className="text-[#71717A]">{formatDurationMs(lane.elapsedMs)}</span>
                      <span className="hidden text-[#71717A] md:inline">
                        {formatTokens(lane.inputTokens, lane.outputTokens)}
                      </span>
                      {fullLane &&
                        (isSelected ? (
                          <ChevronDown className="h-3.5 w-3.5 text-[#63636E]" strokeWidth={1.6} />
                        ) : (
                          <ChevronRight className="h-3.5 w-3.5 text-[#63636E]" strokeWidth={1.6} />
                        ))}
                    </div>
                  </button>

                  {/* Inline expandable contender inspector right under the clicked row */}
                  {isSelected && fullLane && (
                    <div
                      ref={laneInspectorRef}
                      data-testid="arena-lane-inspector"
                      className="space-y-3 bg-black/20 px-3.5 py-3"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-mono text-[10.5px] text-[#71717A]">
                          {fullLane.modelId} ·{" "}
                          {formatTokens(fullLane.inputTokens, fullLane.outputTokens)}
                        </span>
                        {fullLane.diffs.length > 0 && (
                          <Button
                            data-testid="arena-apply-winner-btn"
                            variant={run?.graftPreview ? "secondary" : "primary"}
                            size="sm"
                            disabled={arenaApplying || run?.appliedLaneId === fullLane.laneId}
                            onClick={() => void applyArenaLane(fullLane.laneId, sessionId)}
                          >
                            <Check className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.9} />
                            {run?.appliedLaneId === fullLane.laneId
                              ? "Applied"
                              : `Apply ${fullLane.label}`}
                          </Button>
                        )}
                      </div>

                      {fullLane.error && (
                        <div className="rounded-lg bg-[#241316] px-3 py-2 font-mono text-[11.5px] text-[#fca5a5]">
                          {fullLane.error}
                        </div>
                      )}

                      {fullLane.finalText && (
                        <div className="whitespace-pre-wrap text-[12px] leading-relaxed text-[#D4D4D8]">
                          {fullLane.finalText}
                        </div>
                      )}

                      {fullLane.verifyOutcome && (
                        <div className="rounded-xl bg-[#0B0B0E] p-3 font-mono text-[11px]">
                          <div className="mb-1.5 flex items-center gap-2 text-[#A1A1AA]">
                            <Terminal className="h-3.5 w-3.5" strokeWidth={1.6} />
                            <span>{fullLane.verifyOutcome.command}</span>
                            <span
                              className={
                                fullLane.verifyOutcome.passed ? "text-[#4ade80]" : "text-[#fca5a5]"
                              }
                            >
                              exit {fullLane.verifyOutcome.exitCode} (
                              {formatDurationMs(fullLane.verifyOutcome.durationMs)})
                            </span>
                          </div>
                          <pre className="max-h-36 overflow-auto whitespace-pre-wrap text-[#8E8E99]">
                            {fullLane.verifyOutcome.outputPreview || "(no output)"}
                          </pre>
                        </div>
                      )}

                      {fullLane.diffs.length > 0 && (
                        <div className="space-y-2">
                          {fullLane.diffs.map((diff) => (
                            <DiffViewer key={`${fullLane.laneId}-${diff.path}`} diff={diff} />
                          ))}
                        </div>
                      )}

                      {fullLane.activityLog.length > 0 && (
                        <div>
                          <button
                            type="button"
                            onClick={() => setTraceOpen((prev) => !prev)}
                            className="inline-flex cursor-pointer items-center gap-1.5 text-[11px] text-[#71717A] transition-colors hover:text-[#D4D4D8]"
                          >
                            {traceOpen ? (
                              <ChevronDown className="h-3 w-3" strokeWidth={1.6} />
                            ) : (
                              <ChevronRight className="h-3 w-3" strokeWidth={1.6} />
                            )}
                            <span>Activity trace ({fullLane.activityLog.length} steps)</span>
                          </button>
                          {traceOpen && (
                            <ul className="mt-2 space-y-1 pl-4 font-mono text-[11px] text-[#8E8E99]">
                              {fullLane.activityLog
                                .reduce<Array<{ key: string; step: string }>>((acc, step) => {
                                  const count = acc.filter((item) => item.step === step).length;
                                  acc.push({ key: `${fullLane.laneId}-${step}-${count}`, step });
                                  return acc;
                                }, [])
                                .map(({ key, step }) => (
                                  <li key={key} className="list-disc">
                                    {step}
                                  </li>
                                ))}
                            </ul>
                          )}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </li>

        {/* STEP 2 (optional): Verify solutions */}
        {verifyNum && (
          <li className="px-4 py-3">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2.5">
                <span className="w-5 font-mono text-[10.5px] text-[#52525B]">{verifyNum}</span>
                <StepPhaseGlyph state={verifyStepState} />
                <span
                  className={`text-[12.5px] font-medium ${
                    verifyStepState === "pending" ? "text-[#71717A]" : "text-[#FAFAFA]"
                  }`}
                >
                  {verifyStepState === "active"
                    ? "Running verification command…"
                    : verifyStepState === "pending"
                      ? "Verify solutions"
                      : "Verification complete"}
                </span>
                {run?.verifyCommand && (
                  <span className="rounded-md bg-white/[0.045] px-1.5 py-0.5 font-mono text-[10.5px] text-[#8E8E99]">
                    {run.verifyCommand}
                  </span>
                )}
              </div>
            </div>
          </li>
        )}

        {/* STEP 3: Combine best parts (Auto-Graft & Custom Re-combine) */}
        {combineNum && (
          <li
            data-testid={!isRunning && run?.graftPreview ? "arena-graft-preview" : undefined}
            className="px-4 py-3"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2.5">
                <span className="w-5 shrink-0 font-mono text-[10.5px] text-[#52525B]">
                  {combineNum}
                </span>
                <StepPhaseGlyph state={combineStepState} />
                <span
                  className={`truncate text-[12.5px] font-medium ${
                    combineStepState === "pending" ? "text-[#71717A]" : "text-[#FAFAFA]"
                  }`}
                >
                  {isGraftPhaseActive
                    ? (graftStatus ?? "Combining best parts…")
                    : run?.graftPreview
                      ? "Combined patch ready"
                      : "Combine best parts"}
                </span>
                {run?.graftPreview && (
                  <span className="rounded-md bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#A1A1AA]">
                    {run.graftPreview.judgeLabel}
                  </span>
                )}
                {isGraftPhaseActive && graftElapsedSec > 0 && (
                  <span className="font-mono text-[10.5px] text-[#71717A]">{graftElapsedSec}s</span>
                )}
              </div>

              {!isRunning && run?.graftPreview && (
                <div className="flex items-center gap-2">
                  <span className="rounded-md bg-white/[0.045] px-1.5 py-0.5 font-mono text-[10px] text-[#A1A1AA]">
                    {run.graftPreview.filesTouched}f{" "}
                    <span className="text-[#4ade80]">+{run.graftPreview.addedLines}</span>{" "}
                    <span className="text-[#f87171]">-{run.graftPreview.removedLines}</span>
                  </span>
                  {run.graftPreview.verifyOutcome && (
                    <span
                      className={`rounded-md px-1.5 py-0.5 font-mono text-[10px] ${
                        run.graftPreview.verifyOutcome.passed
                          ? "bg-[#4ade80]/15 text-[#4ade80]"
                          : "bg-[#f87171]/15 text-[#fca5a5]"
                      }`}
                    >
                      {run.graftPreview.verifyOutcome.passed
                        ? "verify ok"
                        : `verify exit ${run.graftPreview.verifyOutcome.exitCode}`}
                    </span>
                  )}
                  <Button
                    data-testid="arena-apply-graft-btn"
                    variant="primary"
                    size="sm"
                    disabled={arenaApplying || run.graftPreview.applied}
                    onClick={() => void applyArenaGraft(sessionId)}
                  >
                    <Check className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.9} />
                    {run.graftPreview.applied ? "Applied" : "Apply Combined"}
                  </Button>
                </div>
              )}

              {combineStepState === "pending" && isRunning && (
                <span className="font-mono text-[10.5px] text-[#52525B]">waiting…</span>
              )}
            </div>

            {run?.autoGraftNote && !run.graftPreview && (
              <div className="mt-2 ml-7 rounded-xl bg-[#241316] px-3 py-2 text-[11.5px] text-[#fca5a5]">
                {run.autoGraftNote}
              </div>
            )}

            {/* Combined patch rationale + diff preview */}
            {!isRunning && run?.graftPreview && (
              <div className="mt-2.5 ml-7 space-y-2.5">
                <p className="text-[12px] leading-relaxed text-[#D4D4D8]">
                  {run.graftPreview.rationale}
                </p>

                {run.graftPreview.diffs.length > 0 && (
                  <div ref={graftDiffRef} className="space-y-2">
                    <button
                      type="button"
                      data-testid="arena-toggle-graft-diff"
                      onClick={() => setGraftDiffOpen((prev) => !prev)}
                      className="inline-flex cursor-pointer items-center gap-1.5 text-[11.5px] text-[#8E8E99] transition-colors hover:text-[#FAFAFA]"
                    >
                      {graftDiffOpen ? (
                        <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
                      ) : (
                        <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
                      )}
                      <span>
                        {graftDiffOpen ? "Hide combined diff" : "Inspect combined diff"} (
                        {run.graftPreview.diffs.length} file
                        {run.graftPreview.diffs.length === 1 ? "" : "s"})
                      </span>
                    </button>
                    {graftDiffOpen && (
                      <div className="space-y-2">
                        {run.graftPreview.diffs.map((diff) => (
                          <DiffViewer key={`inline-graft-${diff.path}`} diff={diff} />
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}

            {/* Smooth collapsible custom re-combine controls */}
            {!isRunning && run && hasAnyDiffs && (
              <div ref={customGraftRef} className="mt-2.5 ml-7">
                <button
                  type="button"
                  data-testid="arena-open-graft-btn"
                  aria-expanded={customGraftOpen}
                  onClick={() => setCustomGraftOpen((prev) => !prev)}
                  className="inline-flex cursor-pointer items-center gap-1.5 text-[11.5px] text-[#8E8E99] transition-colors hover:text-[#FAFAFA]"
                >
                  <GitMerge className="h-3 w-3" strokeWidth={1.6} />
                  <span>
                    {customGraftOpen
                      ? "Hide custom combination"
                      : run.graftPreview
                        ? "Re-combine with custom instructions…"
                        : "Combine best parts with a Judge…"}
                  </span>
                </button>

                <div
                  className={`grid transition-[grid-template-rows,opacity] duration-200 ease-out ${
                    customGraftOpen
                      ? "mt-2.5 grid-rows-[1fr] opacity-100"
                      : "grid-rows-[0fr] opacity-0"
                  }`}
                >
                  <div className={customGraftOpen ? "overflow-visible" : "overflow-hidden"}>
                    {customGraftOpen && (
                      <div
                        data-testid="arena-graft-panel"
                        className="space-y-2.5 rounded-xl bg-white/[0.03] p-3.5 ring-1 ring-white/[0.07]"
                      >
                        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                          <SearchableModelPicker
                            models={selectableModels}
                            value={judgeModelKey}
                            onChange={setJudgeModelKey}
                            prefixLabel="Judge"
                            ariaLabel="Graft judge model"
                            testId="arena-graft-judge-select"
                          />
                          <input
                            type="text"
                            data-testid="arena-graft-instructions"
                            value={graftInstructions}
                            onChange={(e) => setGraftInstructions(e.target.value)}
                            placeholder="Optional: e.g. keep #1 architecture + #2 validation"
                            className="rounded-xl bg-white/[0.04] px-3 py-2 text-[12px] text-[#FAFAFA] placeholder:text-[#63636E] transition-colors focus:bg-white/[0.06] focus:outline-none focus:ring-1 focus:ring-white/[0.12]"
                          />
                        </div>

                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <Button
                            data-testid="arena-synthesize-graft-btn"
                            variant="primary"
                            size="sm"
                            disabled={arenaGrafting || !judgeModelKey}
                            onClick={() => void handleSynthesizeGraft()}
                          >
                            <Sparkles className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.7} />
                            {arenaGrafting ? "Synthesizing…" : "Synthesize Combined Patch"}
                          </Button>

                          {arenaGrafting && (
                            <div
                              data-testid="arena-graft-progress"
                              className="flex min-w-0 items-center gap-2 text-[11.5px] text-[#A1A1AA]"
                            >
                              <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" />
                              <span className="truncate">
                                {graftStatus ?? "Synthesizing combined patch…"}
                              </span>
                              {graftElapsedSec > 0 && (
                                <span className="shrink-0 font-mono text-[10.5px] text-[#71717A]">
                                  {graftElapsedSec}s
                                </span>
                              )}
                            </div>
                          )}
                        </div>
                      </div>
                    )}
                  </div>
                </div>
              </div>
            )}
          </li>
        )}
      </ol>
    </section>
  );
}
