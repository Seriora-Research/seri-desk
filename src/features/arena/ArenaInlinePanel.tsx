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
import { memo, useEffect, useMemo, useRef, useState } from "react";
import type { ModeLaneState } from "../../bindings/tauri";
import { Button, ConfirmDialog } from "../../components/ui";
import { ElapsedClock } from "../../lib/relativeTime";
import { useAppSelector, useLiveStreamSelector } from "../../stores/appStore";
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
        className={`h-3 w-3 shrink-0 ${
          status === "verifying"
            ? "text-[var(--ds-text-secondary)]"
            : "text-[var(--ds-text-primary)]"
        }`}
      />
    );
  }
  if (status === "succeeded") {
    return (
      <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]" strokeWidth={1.9} />
    );
  }
  if (status === "failed") {
    return (
      <XCircle className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-red)]" strokeWidth={1.8} />
    );
  }
  return <Circle className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.5} />;
}

function StepPhaseGlyph({ state }: { state: "pending" | "active" | "done" | "error" }) {
  if (state === "active") {
    return <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />;
  }
  if (state === "done") {
    return (
      <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]" strokeWidth={2} />
    );
  }
  if (state === "error") {
    return (
      <XCircle className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-red)]" strokeWidth={1.8} />
    );
  }
  return <Circle className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.5} />;
}

function formatGraftElapsed(elapsedMs: number): string {
  const secs = Math.floor(elapsedMs / 1000);
  return secs > 0 ? `${secs}s` : "";
}

export interface ArenaInlinePanelProps {
  sessionId: string;
}

export const ArenaInlinePanel = memo(function ArenaInlinePanel({
  sessionId,
}: ArenaInlinePanelProps) {
  const run = useAppSelector((s) => s.arenaRunsBySession[sessionId] ?? null);
  const liveProgress = useLiveStreamSelector(
    (s) => s.arenaLiveProgressBySession[sessionId] ?? null,
  );
  const isRunning = useAppSelector((s) => s.arenaRunningSessionId === sessionId);
  const isCancelling = useAppSelector((s) => s.arenaCancellingSessionId === sessionId);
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
  const [graftStartedAtMs, setGraftStartedAtMs] = useState<number | null>(null);
  const [discardConfirmOpen, setDiscardConfirmOpen] = useState(false);

  const customGraftRef = useRef<HTMLDivElement>(null);
  const graftDiffRef = useRef<HTMLDivElement>(null);
  const laneInspectorRef = useRef<HTMLDivElement>(null);

  const isGraftPhaseActive =
    arenaGrafting || (isRunning && (liveProgress?.phase === "grafting" || Boolean(graftStatus)));

  useEffect(() => {
    if (!isGraftPhaseActive) {
      setGraftStartedAtMs(null);
      return;
    }
    setGraftStartedAtMs((prev) => prev ?? Date.now());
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

  useEffect(() => {
    if (!run || isRunning || appliedNotice) {
      setDiscardConfirmOpen(false);
    }
  }, [run, isRunning, appliedNotice]);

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
              ? `${l.filesTouched} file${l.filesTouched === 1 ? "" : "s"}`
              : "Done"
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

  return (
    <section
      data-testid="arena-inline-panel"
      aria-label="Arena Execution Panel"
      className="flex flex-col gap-3.5 py-1 text-[var(--ds-text-primary)]"
    >
      {/* Quiet borderless header */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2 text-[12px] text-[var(--ds-text-muted)]">
          <Swords
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
            strokeWidth={1.6}
          />
          <span className="font-medium text-[var(--ds-text-primary)]">Arena</span>
          <span>·</span>
          <span>{isolationLabel}</span>
          {!isRunning && run?.consensusSummary && (
            <span className="hidden truncate sm:inline">· {run.consensusSummary}</span>
          )}
        </div>

        <div className="flex items-center gap-2 text-[11.5px]">
          {isRunning ? (
            <button
              type="button"
              data-testid="arena-inline-stop-btn"
              disabled={isCancelling}
              onClick={() => void cancelArenaRun(sessionId)}
              className="ds-border ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--ds-text-secondary)] transition-colors duration-150 hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)] disabled:cursor-default disabled:opacity-55"
            >
              <Square
                className="h-3 w-3 fill-[var(--ds-danger-bg-hover)] text-[var(--ds-danger-text)]"
                strokeWidth={1.8}
              />
              <span>{isCancelling ? "Stopping…" : "Stop"}</span>
            </button>
          ) : (
            <>
              <button
                type="button"
                data-testid="arena-inline-configure-btn"
                onClick={() => openArena("", { defaultsOnly: true })}
                className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-1.5 py-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                Defaults
              </button>
              {run && !appliedNotice && hasAnyDiffs && (
                <button
                  type="button"
                  data-testid="arena-inline-discard-btn"
                  disabled={arenaApplying || arenaGrafting}
                  onClick={() => setDiscardConfirmOpen(true)}
                  className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-1.5 py-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)] disabled:opacity-40"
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
                  className="ds-focus-ring cursor-pointer rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                >
                  <X className="h-3.5 w-3.5" strokeWidth={1.6} />
                </button>
              )}
            </>
          )}
        </div>
      </div>

      {/* Inline error */}
      {appError && (
        <div
          role="alert"
          data-testid="arena-inline-error"
          className="flex items-start justify-between gap-2.5 rounded-[12px] bg-[var(--ds-danger-bg)] px-3.5 py-2 text-[12px] text-[var(--ds-danger-text)]"
        >
          <span className="leading-relaxed">{appError}</span>
          <button
            type="button"
            aria-label="Dismiss error"
            onClick={clearError}
            className="ds-focus-ring shrink-0 cursor-pointer rounded-[6px] p-0.5 text-[var(--ds-danger-text)] opacity-75 transition-opacity hover:opacity-100"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>
      )}

      {/* Applied confirmation */}
      {appliedNotice && (
        <div
          data-testid="arena-applied-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-[12px] bg-[var(--ds-success-bg)] px-3.5 py-2 text-[12px] text-[var(--ds-success-text)]"
        >
          <div className="flex items-center gap-2">
            <CheckCircle2
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
              strokeWidth={1.8}
            />
            <span>
              Applied <strong className="font-semibold">{appliedNotice.label}</strong> (
              {appliedNotice.files.length} file
              {appliedNotice.files.length === 1 ? "" : "s"}:{" "}
              <span className="font-mono">{appliedNotice.files.join(", ")}</span>)
            </span>
          </div>
          <span className="inline-flex shrink-0 items-center gap-1 font-mono text-[10.5px] text-[var(--ds-success-text)] opacity-85">
            <Undo2 className="h-3 w-3" strokeWidth={1.6} />
            /undo ready
          </span>
        </div>
      )}

      {/* Borderless step-by-step progression directly on the canvas */}
      <ol className="flex flex-col gap-3">
        {/* STEP 1: Race contenders */}
        <li data-testid="arena-scorecard-view" className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2.5">
              <StepPhaseGlyph state={raceStepState} />
              <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                {raceStepState === "active"
                  ? `Racing ${displayLanes.length} models…`
                  : `Raced ${displayLanes.length} models`}
              </span>
            </div>
            <span className="font-mono text-[11px] text-[var(--ds-text-muted)]">
              {finishedCount}/{displayLanes.length}
            </span>
          </div>

          <div className="ml-[7px] flex flex-col gap-0.5 border-l border-[var(--ds-border-color)] pl-4">
            {displayLanes.map((lane) => {
              const isSelected = lane.laneId === selectedLaneId;
              const isApplied = run?.appliedLaneId === lane.laneId;
              const fullLane = run?.lanes.find((l) => l.laneId === lane.laneId) ?? null;
              const hasDiffCounts =
                lane.filesTouched > 0 || lane.addedLines > 0 || lane.removedLines > 0;
              const totalTok = lane.inputTokens + lane.outputTokens;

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
                    className={`ds-focus-ring flex w-full items-center gap-2.5 rounded-[6px] px-2 py-1.5 text-left transition-colors duration-150 ${
                      fullLane ? "cursor-pointer" : "cursor-default"
                    } ${isSelected ? "bg-[var(--ds-bg-hover)]" : "hover:bg-[var(--ds-bg-subtle)]"}`}
                  >
                    <LaneStatusGlyph status={lane.status} />

                    <span className="min-w-0 truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                      {lane.label}
                    </span>

                    <span
                      title={lane.error ?? lane.currentActivity}
                      className={`hidden min-w-0 flex-1 truncate text-[12px] sm:inline ${
                        lane.error
                          ? "font-mono text-[var(--ds-danger-text)]"
                          : "text-[var(--ds-text-muted)]"
                      }`}
                    >
                      {lane.error ?? lane.currentActivity}
                    </span>

                    <div className="ml-auto flex shrink-0 items-center gap-2 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      {isApplied && <span className="text-[var(--ds-success-text)]">applied</span>}
                      {lane.verifyPassed !== null && lane.verifyPassed !== undefined && (
                        <span
                          className={
                            lane.verifyPassed
                              ? "text-[var(--ds-success-text)]"
                              : "text-[var(--ds-danger-text)]"
                          }
                        >
                          {lane.verifyPassed ? "verify ok" : "verify fail"}
                        </span>
                      )}
                      {hasDiffCounts && (
                        <span>
                          {lane.filesTouched}f{" "}
                          <span className="text-[var(--ds-diff-add-text)]">+{lane.addedLines}</span>{" "}
                          <span className="text-[var(--ds-diff-del-text)]">
                            -{lane.removedLines}
                          </span>
                        </span>
                      )}
                      {lane.elapsedMs > 0 && <span>{formatDurationMs(lane.elapsedMs)}</span>}
                      {totalTok > 0 && (
                        <span className="hidden md:inline">
                          {formatTokens(lane.inputTokens, lane.outputTokens)}
                        </span>
                      )}
                      {fullLane &&
                        (isSelected ? (
                          <ChevronDown
                            className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                            strokeWidth={1.6}
                          />
                        ) : (
                          <ChevronRight
                            className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                            strokeWidth={1.6}
                          />
                        ))}
                    </div>
                  </button>

                  {isSelected && fullLane && (
                    <div
                      ref={laneInspectorRef}
                      data-testid="arena-lane-inspector"
                      className="ds-border mt-1 mb-2 ml-6 space-y-3 rounded-[12px] bg-[var(--ds-bg-recessed)] p-3.5"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                          {fullLane.modelId}
                          {totalTok > 0
                            ? ` · ${formatTokens(fullLane.inputTokens, fullLane.outputTokens)}`
                            : ""}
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
                        <div className="rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 font-mono text-[11.5px] text-[var(--ds-danger-text)]">
                          {fullLane.error}
                        </div>
                      )}

                      {fullLane.finalText && (
                        <div className="whitespace-pre-wrap text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
                          {fullLane.finalText}
                        </div>
                      )}

                      {fullLane.verifyOutcome && (
                        <div className="ds-border rounded-[12px] bg-[var(--ds-bg-elevated)] p-3 font-mono text-[11px]">
                          <div className="mb-1.5 flex items-center gap-2 text-[var(--ds-text-secondary)]">
                            <Terminal className="h-3.5 w-3.5" strokeWidth={1.6} />
                            <span>{fullLane.verifyOutcome.command}</span>
                            <span
                              className={
                                fullLane.verifyOutcome.passed
                                  ? "text-[var(--ds-success-text)]"
                                  : "text-[var(--ds-danger-text)]"
                              }
                            >
                              exit {fullLane.verifyOutcome.exitCode} (
                              {formatDurationMs(fullLane.verifyOutcome.durationMs)})
                            </span>
                          </div>
                          <pre className="max-h-36 overflow-auto whitespace-pre-wrap text-[var(--ds-text-muted)]">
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
                            className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] text-[11px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                          >
                            {traceOpen ? (
                              <ChevronDown className="h-3 w-3" strokeWidth={1.6} />
                            ) : (
                              <ChevronRight className="h-3 w-3" strokeWidth={1.6} />
                            )}
                            <span>Activity trace ({fullLane.activityLog.length} steps)</span>
                          </button>
                          {traceOpen && (
                            <ul className="mt-2 space-y-1 pl-4 font-mono text-[11px] text-[var(--ds-text-secondary)]">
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
        {hasVerifyStep && (
          <li className="flex items-center gap-2.5">
            <StepPhaseGlyph state={verifyStepState} />
            <span
              className={`text-[13px] font-medium ${
                verifyStepState === "pending"
                  ? "text-[var(--ds-text-muted)]"
                  : "text-[var(--ds-text-primary)]"
              }`}
            >
              {verifyStepState === "active"
                ? "Verifying solutions…"
                : verifyStepState === "pending"
                  ? "Verify solutions"
                  : "Verified solutions"}
            </span>
            {run?.verifyCommand && (
              <span className="font-mono text-[11px] text-[var(--ds-text-muted)]">
                {run.verifyCommand}
              </span>
            )}
          </li>
        )}

        {/* STEP 3: Combine best parts */}
        {showCombineStep && (
          <li
            data-testid={!isRunning && run?.graftPreview ? "arena-graft-preview" : undefined}
            className="flex flex-col gap-2"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2.5">
                <StepPhaseGlyph state={combineStepState} />
                <span
                  className={`truncate text-[13px] font-medium ${
                    combineStepState === "pending"
                      ? "text-[var(--ds-text-muted)]"
                      : "text-[var(--ds-text-primary)]"
                  }`}
                >
                  {isGraftPhaseActive
                    ? (graftStatus ?? "Combining best parts…")
                    : run?.graftPreview
                      ? "Combined patch ready"
                      : "Combine best parts"}
                </span>
                {run?.graftPreview && (
                  <span className="font-mono text-[11px] text-[var(--ds-text-muted)]">
                    · {run.graftPreview.judgeLabel}
                  </span>
                )}
                {isGraftPhaseActive && graftStartedAtMs !== null && (
                  <ElapsedClock
                    startedAtMs={graftStartedAtMs}
                    active={isGraftPhaseActive}
                    format={formatGraftElapsed}
                    className="font-mono text-[11px] text-[var(--ds-text-muted)]"
                  />
                )}
              </div>

              {!isRunning && run?.graftPreview && (
                <div className="flex items-center gap-2 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                  <span>
                    {run.graftPreview.filesTouched}f{" "}
                    <span className="text-[var(--ds-diff-add-text)]">
                      +{run.graftPreview.addedLines}
                    </span>{" "}
                    <span className="text-[var(--ds-diff-del-text)]">
                      -{run.graftPreview.removedLines}
                    </span>
                  </span>
                  {run.graftPreview.verifyOutcome && (
                    <span
                      className={
                        run.graftPreview.verifyOutcome.passed
                          ? "text-[var(--ds-success-text)]"
                          : "text-[var(--ds-danger-text)]"
                      }
                    >
                      {run.graftPreview.verifyOutcome.passed
                        ? "verify ok"
                        : `verify exit ${run.graftPreview.verifyOutcome.exitCode}`}
                    </span>
                  )}
                </div>
              )}

              {combineStepState === "pending" && isRunning && (
                <span className="font-mono text-[11px] text-[var(--ds-text-muted)]">waiting…</span>
              )}
            </div>

            {run?.autoGraftNote && !run.graftPreview && (
              <div className="ml-6 rounded-[12px] bg-[var(--ds-danger-bg)] px-3 py-2 text-[11.5px] text-[var(--ds-danger-text)]">
                {run.autoGraftNote}
              </div>
            )}

            {!isRunning && run?.graftPreview && (
              <div className="ml-[7px] space-y-3 border-l border-[var(--ds-border-color)] pl-4">
                <p className="text-[12.5px] leading-relaxed text-[var(--ds-text-secondary)]">
                  {run.graftPreview.rationale}
                </p>

                {/* Calm unified action bar right below the rationale */}
                <div className="flex flex-wrap items-center gap-2 pt-0.5">
                  <button
                    type="button"
                    data-testid="arena-apply-graft-btn"
                    disabled={arenaApplying || run.graftPreview.applied}
                    onClick={() => void applyArenaGraft(sessionId)}
                    className={`ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] px-3 py-1.5 text-[12px] font-medium transition-colors duration-150 ${
                      run.graftPreview.applied
                        ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                        : "bg-[var(--ds-bg-inverted)] text-[var(--ds-text-inverted)] hover:bg-[var(--ds-bg-inverted-hover)]"
                    } disabled:cursor-default disabled:opacity-60`}
                  >
                    <Check
                      className={`h-3.5 w-3.5 ${
                        run.graftPreview.applied
                          ? "text-[var(--ds-status-green-mid)]"
                          : "text-[var(--ds-text-inverted)]"
                      }`}
                      strokeWidth={1.9}
                    />
                    <span>
                      {arenaApplying
                        ? "Applying…"
                        : run.graftPreview.applied
                          ? "Applied"
                          : "Apply Combined"}
                    </span>
                  </button>

                  {run.graftPreview.diffs.length > 0 && (
                    <button
                      type="button"
                      data-testid="arena-toggle-graft-diff"
                      onClick={() => setGraftDiffOpen((prev) => !prev)}
                      className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2.5 py-1.5 text-[12px] text-[var(--ds-text-secondary)] transition-colors duration-150 hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      {graftDiffOpen ? (
                        <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
                      ) : (
                        <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
                      )}
                      <span>
                        {graftDiffOpen ? "Hide diff" : "Inspect diff"} (
                        {run.graftPreview.diffs.length})
                      </span>
                    </button>
                  )}

                  {hasAnyDiffs && (
                    <button
                      type="button"
                      data-testid="arena-open-graft-btn"
                      aria-expanded={customGraftOpen}
                      onClick={() => setCustomGraftOpen((prev) => !prev)}
                      className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] px-2.5 py-1.5 text-[12px] text-[var(--ds-text-muted)] transition-colors duration-150 hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <GitMerge className="h-3 w-3" strokeWidth={1.6} />
                      <span>{customGraftOpen ? "Close re-combine" : "Re-combine"}</span>
                    </button>
                  )}
                </div>

                {graftDiffOpen && run.graftPreview.diffs.length > 0 && (
                  <div ref={graftDiffRef} className="space-y-2 pt-0.5">
                    {run.graftPreview.diffs.map((diff) => (
                      <DiffViewer key={`inline-graft-${diff.path}`} diff={diff} />
                    ))}
                  </div>
                )}
              </div>
            )}

            {/* Smooth collapsible custom re-combine */}
            {!isRunning && run && hasAnyDiffs && (
              <div ref={customGraftRef} className="ml-6">
                {!run.graftPreview && (
                  <button
                    type="button"
                    data-testid="arena-open-graft-btn"
                    aria-expanded={customGraftOpen}
                    onClick={() => setCustomGraftOpen((prev) => !prev)}
                    className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] px-2 py-1 text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  >
                    <GitMerge className="h-3 w-3" strokeWidth={1.6} />
                    <span>
                      {customGraftOpen ? "Hide custom combination" : "Combine best parts…"}
                    </span>
                  </button>
                )}

                <div
                  className={`grid transition-[grid-template-rows,opacity] duration-200 ease-out ${
                    customGraftOpen
                      ? "mt-2 grid-rows-[1fr] opacity-100"
                      : "grid-rows-[0fr] opacity-0"
                  }`}
                >
                  <div className={customGraftOpen ? "overflow-visible" : "overflow-hidden"}>
                    {customGraftOpen && (
                      <div
                        data-testid="arena-graft-panel"
                        className="ds-border space-y-2.5 rounded-[12px] bg-[var(--ds-bg-recessed)] p-3.5"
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
                            className="ds-input px-3 py-2 text-[12px]"
                          />
                        </div>

                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <button
                            type="button"
                            data-testid="arena-synthesize-graft-btn"
                            disabled={arenaGrafting || !judgeModelKey}
                            onClick={() => void handleSynthesizeGraft()}
                            className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3 py-1.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors duration-150 hover:bg-[var(--ds-bg-inverted-hover)] disabled:cursor-default disabled:opacity-45"
                          >
                            <Sparkles className="h-3.5 w-3.5" strokeWidth={1.7} />
                            <span>
                              {arenaGrafting ? "Synthesizing…" : "Synthesize Combined Patch"}
                            </span>
                          </button>

                          {arenaGrafting && (
                            <div
                              data-testid="arena-graft-progress"
                              className="flex min-w-0 items-center gap-2 text-[11.5px] text-[var(--ds-text-secondary)]"
                            >
                              <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
                              <span className="truncate">
                                {graftStatus ?? "Synthesizing combined patch…"}
                              </span>
                              {graftStartedAtMs !== null && (
                                <ElapsedClock
                                  startedAtMs={graftStartedAtMs}
                                  active={isGraftPhaseActive}
                                  format={formatGraftElapsed}
                                  className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]"
                                />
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

      <ConfirmDialog
        open={discardConfirmOpen && Boolean(run) && !isRunning && !appliedNotice}
        testId="discard-arena-dialog"
        title="Discard Arena Run"
        description="Are you sure you want to discard this Arena run and all contender diffs? This action cannot be undone."
        confirmLabel="Discard"
        confirmAriaLabel="Confirm discard Arena run"
        busy={arenaApplying || arenaGrafting}
        onCancel={() => setDiscardConfirmOpen(false)}
        onConfirm={async () => {
          try {
            await discardArenaRun(sessionId);
          } finally {
            setDiscardConfirmOpen(false);
          }
        }}
      />
    </section>
  );
});
