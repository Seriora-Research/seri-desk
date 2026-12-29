import {
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Circle,
  Infinity as InfinityIcon,
  Pause,
  Play,
  SlidersHorizontal,
  Square,
  Trash2,
  Undo2,
  XCircle,
} from "lucide-react";
import { memo, useEffect, useMemo, useRef, useState } from "react";
import type { PersistentRunStatus } from "../../bindings/tauri";
import { ConfirmDialog } from "../../components/ui";
import { ElapsedClock } from "../../lib/relativeTime";
import { useAppSelector, useLiveStreamSelector } from "../../stores/appStore";
import { formatDurationMs, formatTokens } from "../arena/arenaModels";
import { DiffViewer } from "../artifacts/DiffViewer";
import { SubagentDotsSpinner } from "../chat/SubagentCard";

function isPersistentActiveStatus(status: PersistentRunStatus): boolean {
  return (
    status === "planning" ||
    status === "working" ||
    status === "verifying" ||
    status === "auditing" ||
    status === "resting"
  );
}

function formatCompactSecs(totalSecs: number): string {
  const secs = Math.max(0, Math.floor(totalSecs));
  if (secs < 60) return `${secs}s`;
  const hours = Math.floor(secs / 3600);
  const mins = Math.floor((secs % 3600) / 60);
  if (hours > 0) return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
  return `${mins}m`;
}

function verdictLabel(verdict: string | null | undefined): string | null {
  if (!verdict) return null;
  if (verdict === "done") return "verified";
  if (verdict === "pivot") return "pivoted";
  if (verdict === "ask-human") return "needs input";
  return null;
}

function formatCompactElapsedMs(elapsedMs: number): string {
  return formatCompactSecs(elapsedMs / 1000);
}

export interface PersistentInlinePanelProps {
  sessionId: string;
}

export const PersistentInlinePanel = memo(function PersistentInlinePanel({
  sessionId,
}: PersistentInlinePanelProps) {
  const run = useAppSelector((s) => s.persistentRunsBySession[sessionId] ?? null);
  const live = useLiveStreamSelector((s) => s.persistentLiveBySession[sessionId] ?? null);
  const applying = useAppSelector((s) => s.persistentApplying);
  const appliedNotice = useAppSelector(
    (s) => s.persistentAppliedNoticeBySession[sessionId] ?? null,
  );

  const openPersistent = useAppSelector((s) => s.openPersistent);
  const pausePersistentRun = useAppSelector((s) => s.pausePersistentRun);
  const resumePersistentRun = useAppSelector((s) => s.resumePersistentRun);
  const cancelPersistentRun = useAppSelector((s) => s.cancelPersistentRun);
  const applyPersistentRun = useAppSelector((s) => s.applyPersistentRun);
  const discardPersistentRun = useAppSelector((s) => s.discardPersistentRun);

  const [expandedCycleId, setExpandedCycleId] = useState<string | null>(null);
  const [diffOpen, setDiffOpen] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [discardConfirmOpen, setDiscardConfirmOpen] = useState(false);
  const diffRef = useRef<HTMLDivElement>(null);

  const isActive = run ? isPersistentActiveStatus(run.status) : false;
  const elapsedActiveMs = run?.elapsedActiveMs ?? 0;

  useEffect(() => {
    if (!isActive) {
      setStopping(false);
    }
  }, [isActive]);

  useEffect(() => {
    if (!run || isActive) {
      setDiscardConfirmOpen(false);
    }
  }, [run, isActive]);

  const activeClockStartedAtMs = useMemo(
    () => (isActive ? Date.now() - elapsedActiveMs : 0),
    [elapsedActiveMs, isActive],
  );

  useEffect(() => {
    if (!diffOpen) return;
    const raf = window.requestAnimationFrame(() => {
      if (typeof diffRef.current?.scrollIntoView === "function") {
        diffRef.current.scrollIntoView({ behavior: "smooth", block: "nearest" });
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [diffOpen]);

  if (!run) {
    return null;
  }

  const totalTokens = run.totalInputTokens + run.totalOutputTokens;
  const elapsedLabel = formatCompactSecs(Math.floor(run.elapsedActiveMs / 1000));
  const deadlineLabel = formatCompactSecs(run.deadlineSecs);
  const isolationLabel = run.isolation === "overlay-cow" ? "Overlay CoW" : "Read-Only";
  const liveActivity = live?.lanes[0]?.currentActivity ?? live?.summary ?? null;

  const statusHeadline = (() => {
    if (stopping) return "Stopping…";
    switch (run.status) {
      case "planning":
        return "Planning initial cycle…";
      case "working":
        return liveActivity || `Working on Cycle ${Math.max(1, run.currentCycle)}…`;
      case "verifying":
        return `Verifying Cycle ${Math.max(1, run.currentCycle)}…`;
      case "auditing":
        return `Self-auditing Cycle ${Math.max(1, run.currentCycle)}…`;
      case "resting":
        return `Preparing Cycle ${run.currentCycle + 1}…`;
      case "paused":
        return `Paused at Cycle ${run.currentCycle}/${run.maxCycles}`;
      case "waiting-human":
        return "Waiting for your guidance";
      case "budget-reached":
        return run.error || "Budget limit reached";
      case "completed":
        return "Goal completed & verified";
      case "cancelled":
        return "Stopped";
      case "failed":
        return run.error || "Run failed";
    }
  })();

  const handleStop = () => {
    setStopping(true);
    void cancelPersistentRun(sessionId);
  };

  return (
    <section
      data-testid="persistent-inline-panel"
      aria-label="Persistent Mode"
      className="flex flex-col gap-3 py-1 text-[var(--ds-text-primary)]"
    >
      {/* Quiet borderless header */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
        <div className="flex min-w-0 items-center gap-2 text-[var(--ds-text-muted)]">
          <InfinityIcon
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
            strokeWidth={1.6}
          />
          <span className="font-medium text-[var(--ds-text-primary)]">Persistent</span>
          <span className="text-[var(--ds-text-muted)] opacity-60">·</span>
          <span>{isolationLabel}</span>
          <span className="text-[var(--ds-text-muted)] opacity-60">·</span>
          <span className="tabular-nums">
            Cycle {run.currentCycle}/{run.maxCycles}
          </span>
          <span className="text-[var(--ds-text-muted)] opacity-60">·</span>
          <span className="tabular-nums">
            {isActive ? (
              <ElapsedClock
                startedAtMs={activeClockStartedAtMs}
                active={isActive}
                format={formatCompactElapsedMs}
              />
            ) : (
              elapsedLabel
            )}{" "}
            / {deadlineLabel}
          </span>
          {totalTokens > 0 && (
            <>
              <span className="text-[var(--ds-text-muted)] opacity-60">·</span>
              <span className="tabular-nums">
                {formatTokens(run.totalInputTokens, run.totalOutputTokens)}
              </span>
            </>
          )}
        </div>

        <div className="flex items-center gap-2.5">
          {isActive ? (
            <>
              <button
                type="button"
                data-testid="persistent-pause-btn"
                onClick={() => void pausePersistentRun(sessionId)}
                className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2 py-0.5 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <Pause className="h-3 w-3" strokeWidth={1.7} />
                <span>Pause</span>
              </button>
              <button
                type="button"
                data-testid="persistent-stop-btn"
                disabled={stopping}
                onClick={handleStop}
                className="ds-border ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2 py-0.5 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)] disabled:cursor-default disabled:opacity-60"
              >
                <Square
                  className="h-2.5 w-2.5 fill-[var(--ds-danger-bg-hover)] text-[var(--ds-danger-text)]"
                  strokeWidth={1.8}
                />
                <span>{stopping ? "Stopping…" : "Stop"}</span>
              </button>
            </>
          ) : (
            <>
              {run.canResume && (
                <button
                  type="button"
                  data-testid="persistent-resume-btn"
                  onClick={() => void resumePersistentRun(sessionId)}
                  className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] bg-[var(--ds-bg-inverted)] px-2.5 py-0.5 text-[11.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
                >
                  <Play className="h-3 w-3 fill-current" strokeWidth={1.6} />
                  <span>Resume</span>
                </button>
              )}
              <button
                type="button"
                data-testid="persistent-defaults-btn"
                onClick={() => openPersistent("", { defaultsOnly: true })}
                className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                <span>Defaults</span>
              </button>
              <button
                type="button"
                data-testid="persistent-discard-btn"
                onClick={() => setDiscardConfirmOpen(true)}
                className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
              >
                <Trash2 className="h-3 w-3" strokeWidth={1.6} />
                <span>Discard</span>
              </button>
            </>
          )}
        </div>
      </div>

      {/* Live / terminal status headline */}
      <div className="flex items-center gap-2.5">
        {isActive ? (
          <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
        ) : run.status === "completed" ? (
          <Check
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
            strokeWidth={2}
          />
        ) : run.status === "failed" ? (
          <XCircle className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-red)]" strokeWidth={1.8} />
        ) : (
          <Circle className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
        )}
        <span className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
          {statusHeadline}
        </span>
        <span className="text-[11.5px] text-[var(--ds-text-muted)]">{run.modelLabel}</span>
      </div>

      {/* Queued mid-run steering indicator */}
      {run.pendingSteerNote && (
        <div
          data-testid="persistent-steer-banner"
          className="ml-1.5 border-l border-[var(--ds-border-strong)] pl-3.5 text-[11.5px] text-[var(--ds-text-secondary)]"
        >
          <span className="text-[var(--ds-text-muted)]">
            Queued for Cycle {run.currentCycle + 1}:
          </span>{" "}
          <span>{run.pendingSteerNote}</span>
        </div>
      )}

      {/* Cycle timeline along subtle vertical hairline */}
      {run.cycles.length > 0 && (
        <div className="ml-1.5 flex flex-col gap-1 border-l border-[var(--ds-border-color)] pl-4">
          {run.cycles.map((cyc) => {
            const expanded = expandedCycleId === cyc.id;
            const hasDiff = cyc.filesTouched > 0;
            const vLabel = verdictLabel(cyc.auditVerdict);
            return (
              <div key={cyc.id} className="flex flex-col">
                <button
                  type="button"
                  data-testid={`persistent-cycle-row-${cyc.cycleIndex}`}
                  onClick={() => setExpandedCycleId(expanded ? null : cyc.id)}
                  className="ds-focus-ring group flex w-full cursor-pointer items-center justify-between gap-3 rounded-[6px] px-1.5 py-1 text-left transition-colors hover:bg-[var(--ds-bg-subtle)]"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    {cyc.auditVerdict === "done" ? (
                      <Check
                        className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
                        strokeWidth={1.9}
                      />
                    ) : cyc.verifyPassed === false ? (
                      <XCircle
                        className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-red)]"
                        strokeWidth={1.7}
                      />
                    ) : (
                      <Check
                        className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                        strokeWidth={1.8}
                      />
                    )}
                    <span className="shrink-0 font-mono text-[11px] text-[var(--ds-text-muted)]">
                      C{cyc.cycleIndex}
                    </span>
                    <span className="truncate text-[12px] text-[var(--ds-text-primary)]">
                      {cyc.phaseSummary}
                    </span>
                  </div>
                  <div className="flex shrink-0 items-center gap-2.5 text-[11px] tabular-nums text-[var(--ds-text-muted)]">
                    {hasDiff && (
                      <span>
                        {cyc.filesTouched}f{" "}
                        <span className="text-[var(--ds-diff-add-text)]">+{cyc.addedLines}</span>{" "}
                        <span className="text-[var(--ds-diff-del-text)]">-{cyc.removedLines}</span>
                      </span>
                    )}
                    {cyc.verifyPassed === true && (
                      <span className="text-[var(--ds-success-text)]">verify ok</span>
                    )}
                    {cyc.verifyPassed === false && (
                      <span className="text-[var(--ds-danger-text)]">verify fail</span>
                    )}
                    {vLabel && <span className="text-[var(--ds-text-secondary)]">{vLabel}</span>}
                    {cyc.durationMs > 0 && <span>{formatDurationMs(cyc.durationMs)}</span>}
                    {expanded ? (
                      <ChevronDown className="h-3 w-3 text-[var(--ds-text-muted)]" />
                    ) : (
                      <ChevronRight className="h-3 w-3 text-[var(--ds-text-muted)] group-hover:text-[var(--ds-text-secondary)]" />
                    )}
                  </div>
                </button>
                {expanded && (
                  <div className="ml-5 mt-1 mb-2 flex flex-col gap-1 text-[11.5px] leading-relaxed text-[var(--ds-text-secondary)]">
                    {cyc.auditReason && <p>{cyc.auditReason}</p>}
                    <div className="flex flex-wrap gap-3 text-[11px] text-[var(--ds-text-muted)] tabular-nums">
                      {cyc.tokensUsed > 0 && <span>{formatTokens(cyc.tokensUsed, 0)}</span>}
                      {cyc.lspErrors !== null && cyc.lspErrors !== undefined && (
                        <span>{cyc.lspErrors} LSP error(s)</span>
                      )}
                      {cyc.verifyExitCode !== null && cyc.verifyExitCode !== undefined && (
                        <span>exit {cyc.verifyExitCode}</span>
                      )}
                    </div>
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Quiet Mission Brief when run has settled */}
      {!isActive &&
        (run.workingLedger.verifiedFacts.length > 0 ||
          Boolean(run.workingLedger.lastVerifySummary) ||
          Boolean(run.workingLedger.nextPlan) ||
          Boolean(run.error)) && (
          <div
            data-testid="persistent-mission-brief"
            className="ml-1.5 flex flex-col gap-1.5 border-l border-[var(--ds-border-strong)] pl-4 text-[11.5px]"
          >
            <div className="flex items-center justify-between gap-2">
              <span className="font-medium text-[var(--ds-text-primary)]">Mission brief</span>
              {run.filesTouched > 0 && (
                <span className="font-mono text-[10.5px] tabular-nums text-[var(--ds-text-muted)]">
                  {run.filesTouched} file{run.filesTouched === 1 ? "" : "s"} ·{" "}
                  <span className="text-[var(--ds-diff-add-text)]">+{run.addedLines}</span>{" "}
                  <span className="text-[var(--ds-diff-del-text)]">-{run.removedLines}</span>
                </span>
              )}
            </div>
            {run.workingLedger.verifiedFacts.length > 0 && (
              <ul className="flex flex-col gap-1 text-[var(--ds-text-secondary)]">
                {run.workingLedger.verifiedFacts.slice(0, 4).map((fact) => (
                  <li key={fact} className="flex items-start gap-1.5 leading-relaxed">
                    <span className="mt-1.5 h-1 w-1 shrink-0 rounded-full bg-[var(--ds-text-muted)]" />
                    <span>{fact}</span>
                  </li>
                ))}
              </ul>
            )}
            {run.workingLedger.lastVerifySummary && (
              <div className="text-[11px] text-[var(--ds-text-muted)]">
                Verification: {run.workingLedger.lastVerifySummary}
              </div>
            )}
            {run.status !== "completed" && run.workingLedger.nextPlan && (
              <div className="text-[11px] text-[var(--ds-text-muted)]">
                Next: {run.workingLedger.nextPlan}
              </div>
            )}
            {run.error && (
              <div className="text-[11px] text-[var(--ds-danger-text)]">{run.error}</div>
            )}
          </div>
        )}

      {/* Applied confirmation */}
      {(appliedNotice || run.applied) && (
        <div className="ml-1.5 flex flex-wrap items-center gap-2 border-l border-[var(--ds-status-green-mid)] pl-4 text-[11.5px] text-[var(--ds-success-text)]">
          <CheckCircle2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.8} />
          <span>
            Applied{" "}
            {appliedNotice
              ? `${appliedNotice.files.length} file${appliedNotice.files.length === 1 ? "" : "s"}`
              : "changes"}
            .
          </span>
          <span className="inline-flex items-center gap-1 text-[var(--ds-text-muted)]">
            <Undo2 className="h-3 w-3" />
            <span>/undo ready</span>
          </span>
        </div>
      )}

      {/* High-contrast Apply bar below summary */}
      {!isActive && run.diffs.length > 0 && !run.applied && (
        <div className="ml-1.5 flex flex-col gap-2.5 border-l border-[var(--ds-border-color)] pl-4">
          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              data-testid="persistent-apply-btn"
              disabled={applying || !run.canApply}
              onClick={() => void applyPersistentRun(sessionId)}
              className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3 py-1.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:cursor-default disabled:opacity-50"
            >
              <Check className="h-3.5 w-3.5" strokeWidth={2} />
              <span>{applying ? "Applying…" : "Apply Changes"}</span>
            </button>
            <button
              type="button"
              data-testid="persistent-inspect-diff-btn"
              onClick={() => setDiffOpen((prev) => !prev)}
              className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2 py-1 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              {diffOpen ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              <span>
                Inspect diff ({run.filesTouched} file{run.filesTouched === 1 ? "" : "s"} ·{" "}
                <span className="text-[var(--ds-diff-add-text)]">+{run.addedLines}</span>{" "}
                <span className="text-[var(--ds-diff-del-text)]">-{run.removedLines}</span>)
              </span>
            </button>
          </div>
          {diffOpen && (
            <div ref={diffRef} className="max-h-72 space-y-2 overflow-y-auto pt-1">
              {run.diffs.map((diff) => (
                <DiffViewer key={diff.path} diff={diff} />
              ))}
            </div>
          )}
        </div>
      )}

      <ConfirmDialog
        open={discardConfirmOpen && Boolean(run) && !isActive}
        testId="discard-persistent-dialog"
        title="Discard Persistent Run"
        description="Are you sure you want to discard this Persistent run and its unapplied changes? This action cannot be undone."
        confirmLabel="Discard"
        confirmAriaLabel="Confirm discard Persistent run"
        busy={applying}
        onCancel={() => setDiscardConfirmOpen(false)}
        onConfirm={async () => {
          try {
            await discardPersistentRun(sessionId);
          } finally {
            setDiscardConfirmOpen(false);
          }
        }}
      />
    </section>
  );
});
