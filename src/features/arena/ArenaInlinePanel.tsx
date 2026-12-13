import {
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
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
import { useEffect, useMemo, useState } from "react";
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
        className={`h-3.5 w-3.5 ${status === "verifying" ? "text-[#D4D4D8]" : "text-[#FAFAFA]"}`}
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

  // If no combined graft preview exists once the race completes, select lane-1 automatically so diffs are immediately visible.
  useEffect(() => {
    if (!run) return;
    if (!run.graftPreview && !selectedLaneId) {
      setSelectedLaneId(run.lanes[0]?.laneId ?? null);
    }
  }, [run, selectedLaneId]);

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
              ? `Ready · ${l.filesTouched} file${l.filesTouched === 1 ? "" : "s"} modified`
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

  const selectedLane = run?.lanes.find((l) => l.laneId === selectedLaneId) ?? null;
  const hasAnyDiffs = Boolean(run?.lanes.some((l) => l.diffs.length > 0));
  const isolationLabel =
    (run?.isolation ?? liveProgress?.isolation) === "overlay-cow" ? "Overlay CoW" : "Read-Only";

  const phaseLabel = (() => {
    if (!isRunning) {
      return run?.consensusSummary ?? "Arena completed";
    }
    if (liveProgress?.phase === "grafting" || graftStatus) {
      return graftStatus ?? "Combining best parts…";
    }
    if (liveProgress?.phase === "verifying") {
      return "Verifying solutions…";
    }
    return `Racing ${displayLanes.length} models…`;
  })();

  const handleSynthesizeGraft = async () => {
    const judgeModel = modelByKey.get(judgeModelKey) ?? selectableModels[0];
    if (!judgeModel) return;
    await graftArenaLanes(modelToContenderSpec(judgeModel), graftInstructions, sessionId);
  };

  return (
    <section
      data-testid="arena-inline-panel"
      aria-label="Arena Execution Panel"
      className="flex flex-col gap-3.5 rounded-2xl bg-[#101014] p-4 text-[#FAFAFA] ring-1 ring-white/[0.07] transition-all duration-200"
    >
      {/* Header strip */}
      <div className="flex flex-wrap items-center justify-between gap-2.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-xl bg-white/[0.05]">
            {isRunning ? (
              <SubagentDotsSpinner className="h-3.5 w-3.5 text-[#FAFAFA]" />
            ) : (
              <Swords className="h-3.5 w-3.5 text-[#E4E4E7]" strokeWidth={1.7} />
            )}
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[13px] font-medium text-[#FAFAFA]">{phaseLabel}</span>
              <span className="rounded-full bg-white/[0.05] px-2 py-0.5 font-mono text-[10px] text-[#8E8E99]">
                {isolationLabel}
              </span>
              {isGraftPhaseActive && graftElapsedSec > 0 && (
                <span className="font-mono text-[10.5px] text-[#71717A]">{graftElapsedSec}s</span>
              )}
            </div>
          </div>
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

      {/* Inline error / auto-graft note */}
      {(appError || run?.autoGraftNote) && (
        <div
          role="alert"
          data-testid="arena-inline-error"
          className="flex items-start justify-between gap-2.5 rounded-xl bg-[#241316] px-3.5 py-2 text-[12px] text-[#fca5a5]"
        >
          <span className="leading-relaxed">{appError ?? run?.autoGraftNote}</span>
          {appError && (
            <button
              type="button"
              aria-label="Dismiss error"
              onClick={clearError}
              className="shrink-0 cursor-pointer rounded p-0.5 text-[#fca5a5]/70 transition-colors hover:text-[#fecaca]"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>
          )}
        </div>
      )}

      {/* Applied confirmation pill */}
      {appliedNotice && (
        <div
          data-testid="arena-applied-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-xl bg-[#4ade80]/10 px-3.5 py-2 text-[12px] text-[#bbf7d0]"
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

      {/* Recommended Combined Patch Hero Card (Auto-Graft or Manual Graft) */}
      {!isRunning && run?.graftPreview && (
        <div
          data-testid="arena-graft-preview"
          className="space-y-3 rounded-xl bg-white/[0.045] p-3.5 ring-1 ring-white/[0.08]"
        >
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <GitMerge className="h-3.5 w-3.5 shrink-0 text-[#EAEAEF]" strokeWidth={1.7} />
              <span className="text-[12.5px] font-medium text-[#FAFAFA]">Combined Patch</span>
              <span className="rounded-md bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10px] text-[#A1A1AA]">
                {run.graftPreview.judgeLabel}
              </span>
              <span className="rounded-md bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#A1A1AA]">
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
            </div>

            <div className="flex items-center gap-2">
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
          </div>

          <p className="text-[12px] leading-relaxed text-[#D4D4D8]">{run.graftPreview.rationale}</p>

          {run.graftPreview.diffs.length > 0 && (
            <div className="space-y-2">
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

      {/* Contender Cards */}
      <div
        data-testid="arena-scorecard-view"
        className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-3"
      >
        {displayLanes.map((lane) => {
          const isSelected = lane.laneId === selectedLaneId;
          const isApplied = run?.appliedLaneId === lane.laneId;
          return (
            <button
              key={lane.laneId}
              type="button"
              data-testid={`arena-lane-card-${lane.laneId}`}
              onClick={() => {
                setSelectedLaneId((prev) => (prev === lane.laneId ? null : lane.laneId));
                setTraceOpen(false);
              }}
              className={`flex cursor-pointer flex-col gap-2 rounded-xl p-3 text-left transition-all duration-150 ${
                isSelected
                  ? "bg-white/[0.08] ring-1 ring-white/[0.14]"
                  : "bg-white/[0.03] hover:bg-white/[0.055]"
              }`}
            >
              <div className="flex items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2">
                  <LaneStatusGlyph status={lane.status} />
                  <span className="truncate text-[12px] font-medium text-[#FAFAFA]">
                    {lane.label}
                  </span>
                </div>
                {isApplied && (
                  <span className="shrink-0 rounded-full bg-[#4ade80]/15 px-2 py-0.5 font-mono text-[9.5px] text-[#4ade80]">
                    Applied
                  </span>
                )}
              </div>

              <p
                title={lane.error ?? lane.currentActivity}
                className={`line-clamp-2 text-[11.5px] leading-snug ${
                  lane.error ? "font-mono text-[#fca5a5]" : "text-[#8E8E99]"
                }`}
              >
                {lane.error ?? lane.currentActivity}
              </p>

              <div className="flex flex-wrap items-center gap-1.5 font-mono text-[10px]">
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
                  {lane.filesTouched}f <span className="text-[#4ade80]">+{lane.addedLines}</span>{" "}
                  <span className="text-[#f87171]">-{lane.removedLines}</span>
                </span>
                <span className="text-[#71717A]">{formatDurationMs(lane.elapsedMs)}</span>
                <span className="text-[#71717A]">
                  {formatTokens(lane.inputTokens, lane.outputTokens)}
                </span>
              </div>
            </button>
          );
        })}
      </div>

      {/* Selected Contender Inspector (expandable on click) */}
      {!isRunning && selectedLane && (
        <div
          data-testid="arena-lane-inspector"
          className="space-y-3 rounded-xl bg-white/[0.025] p-3.5"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <LaneStatusGlyph status={selectedLane.status} />
              <span className="text-[12.5px] font-medium text-[#FAFAFA]">{selectedLane.label}</span>
              <span className="font-mono text-[10.5px] text-[#63636E]">{selectedLane.modelId}</span>
            </div>

            {selectedLane.diffs.length > 0 && (
              <Button
                data-testid="arena-apply-winner-btn"
                variant={run?.graftPreview ? "secondary" : "primary"}
                size="sm"
                disabled={arenaApplying || run?.appliedLaneId === selectedLane.laneId}
                onClick={() => void applyArenaLane(selectedLane.laneId, sessionId)}
              >
                <Check className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.9} />
                {run?.appliedLaneId === selectedLane.laneId
                  ? "Applied"
                  : `Apply ${selectedLane.label}`}
              </Button>
            )}
          </div>

          {selectedLane.error && (
            <div className="rounded-lg bg-[#241316] px-3 py-2 font-mono text-[11.5px] text-[#fca5a5]">
              {selectedLane.error}
            </div>
          )}

          {selectedLane.finalText && (
            <div className="whitespace-pre-wrap text-[12px] leading-relaxed text-[#D4D4D8]">
              {selectedLane.finalText}
            </div>
          )}

          {selectedLane.verifyOutcome && (
            <div className="rounded-xl bg-[#0B0B0E] p-3 font-mono text-[11px]">
              <div className="mb-1.5 flex items-center gap-2 text-[#A1A1AA]">
                <Terminal className="h-3.5 w-3.5" strokeWidth={1.6} />
                <span>{selectedLane.verifyOutcome.command}</span>
                <span
                  className={
                    selectedLane.verifyOutcome.passed ? "text-[#4ade80]" : "text-[#fca5a5]"
                  }
                >
                  exit {selectedLane.verifyOutcome.exitCode} (
                  {formatDurationMs(selectedLane.verifyOutcome.durationMs)})
                </span>
              </div>
              <pre className="max-h-36 overflow-auto whitespace-pre-wrap text-[#8E8E99]">
                {selectedLane.verifyOutcome.outputPreview || "(no output)"}
              </pre>
            </div>
          )}

          {selectedLane.diffs.length > 0 && (
            <div className="space-y-2">
              {selectedLane.diffs.map((diff) => (
                <DiffViewer key={`${selectedLane.laneId}-${diff.path}`} diff={diff} />
              ))}
            </div>
          )}

          {selectedLane.activityLog.length > 0 && (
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
                <span>Activity trace ({selectedLane.activityLog.length} steps)</span>
              </button>
              {traceOpen && (
                <ul className="mt-2 space-y-1 pl-4 font-mono text-[11px] text-[#8E8E99]">
                  {selectedLane.activityLog
                    .reduce<Array<{ key: string; step: string }>>((acc, step) => {
                      const count = acc.filter((item) => item.step === step).length;
                      acc.push({ key: `${selectedLane.laneId}-${step}-${count}`, step });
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

      {/* Subtle Custom Combine / Re-synthesize Control */}
      {!isRunning && run && hasAnyDiffs && (
        <div className="pt-0.5">
          <button
            type="button"
            data-testid="arena-open-graft-btn"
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

          {customGraftOpen && (
            <div
              data-testid="arena-graft-panel"
              className="mt-2.5 space-y-2.5 rounded-xl bg-white/[0.03] p-3.5 ring-1 ring-white/[0.07]"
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
      )}
    </section>
  );
}
