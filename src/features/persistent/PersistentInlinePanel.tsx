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
import { useEffect, useRef, useState } from "react";
import type { PersistentRunStatus } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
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

export interface PersistentInlinePanelProps {
  sessionId: string;
}

export function PersistentInlinePanel({ sessionId }: PersistentInlinePanelProps) {
  const run = useAppSelector((s) => s.persistentRunsBySession[sessionId] ?? null);
  const live = useAppSelector((s) => s.persistentLiveBySession[sessionId] ?? null);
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
  const [liveTick, setLiveTick] = useState(0);
  const diffRef = useRef<HTMLDivElement>(null);

  const isActive = run ? isPersistentActiveStatus(run.status) : false;

  useEffect(() => {
    if (!isActive) {
      setStopping(false);
      return;
    }
    const timer = window.setInterval(() => {
      setLiveTick((t) => t + 1);
    }, 1000);
    return () => window.clearInterval(timer);
  }, [isActive]);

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
  const elapsedSecs =
    Math.floor(run.elapsedActiveMs / 1000) + (isActive ? Math.max(0, liveTick) : 0);
  const elapsedLabel = formatCompactSecs(elapsedSecs);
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
      className="flex flex-col gap-3 py-1"
    >
      {/* Quiet borderless header */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
        <div className="flex min-w-0 items-center gap-2 text-[#71717A]">
          <InfinityIcon className="h-3.5 w-3.5 shrink-0 text-[#A1A1AA]" strokeWidth={1.6} />
          <span className="font-medium text-[#D4D4D8]">Persistent</span>
          <span className="text-[#3F3F46]">·</span>
          <span>{isolationLabel}</span>
          <span className="text-[#3F3F46]">·</span>
          <span className="tabular-nums">
            Cycle {run.currentCycle}/{run.maxCycles}
          </span>
          <span className="text-[#3F3F46]">·</span>
          <span className="tabular-nums">
            {elapsedLabel} / {deadlineLabel}
          </span>
          {totalTokens > 0 && (
            <>
              <span className="text-[#3F3F46]">·</span>
              <span className="tabular-nums">
                {formatTokens(run.totalInputTokens, run.totalOutputTokens)}
              </span>
            </>
          )}
          {run.nativeGpt63Active && (
            <>
              <span className="text-[#3F3F46]">·</span>
              <span className="text-[#A1A1AA]">native clock</span>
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
                className="inline-flex cursor-pointer items-center gap-1 rounded-md px-2 py-0.5 text-[11.5px] text-[#A1A1AA] transition-colors hover:bg-white/[0.05] hover:text-[#FAFAFA]"
              >
                <Pause className="h-3 w-3" strokeWidth={1.7} />
                <span>Pause</span>
              </button>
              <button
                type="button"
                data-testid="persistent-stop-btn"
                disabled={stopping}
                onClick={handleStop}
                className="inline-flex cursor-pointer items-center gap-1.5 rounded-md bg-white/[0.04] px-2 py-0.5 text-[11.5px] text-[#A1A1AA] transition-colors hover:bg-white/[0.08] hover:text-[#FAFAFA] disabled:cursor-default disabled:opacity-60"
              >
                <Square
                  className="h-2.5 w-2.5 fill-[#f87171]/25 text-[#f87171]"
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
                  className="inline-flex cursor-pointer items-center gap-1 rounded-md bg-white/[0.08] px-2.5 py-0.5 text-[11.5px] font-medium text-[#FAFAFA] transition-colors hover:bg-white/[0.14]"
                >
                  <Play className="h-3 w-3 fill-current" strokeWidth={1.6} />
                  <span>Resume</span>
                </button>
              )}
              <button
                type="button"
                data-testid="persistent-defaults-btn"
                onClick={() => openPersistent(run.goal)}
                className="inline-flex cursor-pointer items-center gap-1 text-[11.5px] text-[#71717A] transition-colors hover:text-[#D4D4D8]"
              >
                <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                <span>Defaults</span>
              </button>
              <button
                type="button"
                data-testid="persistent-discard-btn"
                onClick={() => void discardPersistentRun(sessionId)}
                className="inline-flex cursor-pointer items-center gap-1 text-[11.5px] text-[#71717A] transition-colors hover:text-[#D4D4D8]"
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
          <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" />
        ) : run.status === "completed" ? (
          <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={2} />
        ) : run.status === "failed" ? (
          <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.8} />
        ) : (
          <Circle className="h-3 w-3 shrink-0 text-[#71717A]" strokeWidth={1.6} />
        )}
        <span className="text-[12.5px] font-medium text-[#E4E4E7]">{statusHeadline}</span>
        <span className="text-[11.5px] text-[#52525B]">{run.modelLabel}</span>
      </div>

      {/* Queued mid-run steering indicator */}
      {run.pendingSteerNote && (
        <div
          data-testid="persistent-steer-banner"
          className="ml-1.5 border-l border-white/[0.1] pl-3.5 text-[11.5px] text-[#A1A1AA]"
        >
          <span className="text-[#71717A]">Queued for Cycle {run.currentCycle + 1}:</span>{" "}
          <span>{run.pendingSteerNote}</span>
        </div>
      )}

      {/* Cycle timeline along subtle vertical hairline */}
      {run.cycles.length > 0 && (
        <div className="ml-1.5 flex flex-col gap-1 border-l border-white/[0.06] pl-4">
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
                  className="group flex w-full cursor-pointer items-center justify-between gap-3 rounded-md py-1 text-left transition-colors hover:bg-white/[0.025]"
                >
                  <div className="flex min-w-0 items-center gap-2">
                    {cyc.auditVerdict === "done" ? (
                      <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.9} />
                    ) : cyc.verifyPassed === false ? (
                      <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.7} />
                    ) : (
                      <Check className="h-3 w-3 shrink-0 text-[#71717A]" strokeWidth={1.8} />
                    )}
                    <span className="shrink-0 font-mono text-[11px] text-[#71717A]">
                      C{cyc.cycleIndex}
                    </span>
                    <span className="truncate text-[12px] text-[#D4D4D8]">{cyc.phaseSummary}</span>
                  </div>
                  <div className="flex shrink-0 items-center gap-2.5 text-[11px] tabular-nums text-[#52525B]">
                    {hasDiff && (
                      <span>
                        {cyc.filesTouched}f{" "}
                        <span className="text-[#4ade80]/80">+{cyc.addedLines}</span>{" "}
                        <span className="text-[#fca5a5]/80">-{cyc.removedLines}</span>
                      </span>
                    )}
                    {cyc.verifyPassed === true && (
                      <span className="text-[#4ade80]/80">verify ok</span>
                    )}
                    {cyc.verifyPassed === false && (
                      <span className="text-[#fca5a5]/80">verify fail</span>
                    )}
                    {vLabel && <span className="text-[#8E8E99]">{vLabel}</span>}
                    {cyc.durationMs > 0 && <span>{formatDurationMs(cyc.durationMs)}</span>}
                    {expanded ? (
                      <ChevronDown className="h-3 w-3 text-[#52525B]" />
                    ) : (
                      <ChevronRight className="h-3 w-3 text-[#3F3F46] group-hover:text-[#71717A]" />
                    )}
                  </div>
                </button>
                {expanded && (
                  <div className="ml-5 mt-1 mb-2 flex flex-col gap-1 text-[11.5px] leading-relaxed text-[#A1A1AA]">
                    {cyc.auditReason && <p>{cyc.auditReason}</p>}
                    <div className="flex flex-wrap gap-3 text-[11px] text-[#52525B] tabular-nums">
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

      {/* Quiet steering hint while active */}
      {isActive && (
        <p className="pl-5 text-[11px] text-[#52525B]">
          Send a message below anytime to steer the next cycle without interrupting current work.
        </p>
      )}

      {/* Applied confirmation */}
      {(appliedNotice || run.applied) && (
        <div className="ml-1.5 flex flex-wrap items-center gap-2 border-l border-[#4ade80]/30 pl-4 text-[11.5px] text-[#86efac]">
          <CheckCircle2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.8} />
          <span>
            Applied{" "}
            {appliedNotice
              ? `${appliedNotice.files.length} file${appliedNotice.files.length === 1 ? "" : "s"}`
              : "changes"}
            .
          </span>
          <span className="inline-flex items-center gap-1 text-[#71717A]">
            <Undo2 className="h-3 w-3" />
            <span>Type /undo anytime to revert.</span>
          </span>
        </div>
      )}

      {/* Calm dark monochrome Apply bar below summary (never loud white) */}
      {!isActive && run.diffs.length > 0 && !run.applied && (
        <div className="ml-1.5 flex flex-col gap-2.5 border-l border-white/[0.06] pl-4">
          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              data-testid="persistent-apply-btn"
              disabled={applying || !run.canApply}
              onClick={() => void applyPersistentRun(sessionId)}
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-white/[0.1] px-3 py-1.5 text-[12px] font-medium text-[#FAFAFA] transition-colors hover:bg-white/[0.16] disabled:cursor-default disabled:opacity-50"
            >
              <Check className="h-3.5 w-3.5" strokeWidth={2} />
              <span>{applying ? "Applying…" : "Apply Changes"}</span>
            </button>
            <button
              type="button"
              data-testid="persistent-inspect-diff-btn"
              onClick={() => setDiffOpen((prev) => !prev)}
              className="inline-flex cursor-pointer items-center gap-1 text-[11.5px] text-[#8E8E99] transition-colors hover:text-[#FAFAFA]"
            >
              {diffOpen ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              <span>
                Inspect diff ({run.filesTouched} file{run.filesTouched === 1 ? "" : "s"} ·{" "}
                <span className="text-[#4ade80]/80">+{run.addedLines}</span>{" "}
                <span className="text-[#fca5a5]/80">-{run.removedLines}</span>)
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
    </section>
  );
}
