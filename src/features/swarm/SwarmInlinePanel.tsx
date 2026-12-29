import {
  ArrowRight,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Circle,
  Columns2,
  Network,
  SlidersHorizontal,
  Square,
  Trash2,
  Undo2,
  XCircle,
} from "lucide-react";
import { memo, useEffect, useRef, useState } from "react";
import type { SwarmRunStatus, SwarmWorkerStatus } from "../../bindings/tauri";
import { ConfirmDialog } from "../../components/ui";
import { useAppSelector, useLiveStreamSelector } from "../../stores/appStore";
import { formatDurationMs, formatTokens } from "../arena/arenaModels";
import { DiffViewer } from "../artifacts/DiffViewer";
import { SubagentDotsSpinner } from "../chat/SubagentCard";

function isSwarmActiveStatus(status: SwarmRunStatus): boolean {
  return (
    status === "planning" ||
    status === "running" ||
    status === "integrating" ||
    status === "verifying"
  );
}

function WorkerGlyph({ status }: { status: SwarmWorkerStatus }) {
  if (status === "running") {
    return <SubagentDotsSpinner className="h-3 w-3 shrink-0 text-[var(--ds-text-primary)]" />;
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

export interface SwarmInlinePanelProps {
  sessionId: string;
}

export const SwarmInlinePanel = memo(function SwarmInlinePanel({
  sessionId,
}: SwarmInlinePanelProps) {
  const run = useAppSelector((s) => s.swarmRunsBySession[sessionId] ?? null);
  const live = useLiveStreamSelector((s) => s.swarmLiveBySession[sessionId] ?? null);
  const applying = useAppSelector((s) => s.swarmApplying);
  const appliedNotice = useAppSelector((s) => s.swarmAppliedNoticeBySession[sessionId] ?? null);

  const openSwarm = useAppSelector((s) => s.openSwarm);
  const cancelSwarmRun = useAppSelector((s) => s.cancelSwarmRun);
  const applySwarmRun = useAppSelector((s) => s.applySwarmRun);
  const discardSwarmRun = useAppSelector((s) => s.discardSwarmRun);
  const setSplitSessionId = useAppSelector((s) => s.setSplitSessionId);

  const [expandedWorkerId, setExpandedWorkerId] = useState<string | null>(null);
  const [showAllMail, setShowAllMail] = useState(false);
  const [diffOpen, setDiffOpen] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [discardConfirmOpen, setDiscardConfirmOpen] = useState(false);
  const diffRef = useRef<HTMLDivElement>(null);

  const isActive = run ? isSwarmActiveStatus(run.status) : false;

  useEffect(() => {
    if (!isActive) setStopping(false);
  }, [isActive]);

  useEffect(() => {
    if (!run || isActive) {
      setDiscardConfirmOpen(false);
    }
  }, [run, isActive]);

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

  const isolationLabel = run.isolation === "overlay-cow" ? "Overlay CoW" : "Read-Only";
  const doneWorkers = run.workers.filter(
    (w) => w.status === "succeeded" || w.status === "failed" || w.status === "cancelled",
  ).length;
  const visibleMessages = showAllMail ? run.boardMessages : run.boardMessages.slice(-3);
  const hiddenMailCount = Math.max(0, run.boardMessages.length - visibleMessages.length);

  const handleStop = () => {
    setStopping(true);
    void cancelSwarmRun(sessionId);
  };

  return (
    <section
      data-testid="swarm-inline-panel"
      aria-label="Agent Swarm"
      className="flex flex-col gap-3.5 py-1 text-[var(--ds-text-primary)]"
    >
      {/* Quiet borderless header */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
        <div className="flex min-w-0 items-center gap-2 text-[var(--ds-text-muted)]">
          <Network
            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
            strokeWidth={1.6}
          />
          <span className="font-medium text-[var(--ds-text-primary)]">Swarm</span>
          <span className="text-[var(--ds-text-muted)] opacity-60">·</span>
          <span>{isolationLabel}</span>
          {run.workers.length > 0 && (
            <>
              <span className="text-[var(--ds-text-muted)] opacity-60">·</span>
              <span className="tabular-nums">
                {doneWorkers}/{run.workers.length} workers
              </span>
            </>
          )}
          {run.conflictFiles.length > 0 && (
            <>
              <span className="text-[var(--ds-text-muted)] opacity-60">·</span>
              <span className="text-[var(--ds-text-secondary)]">
                {run.conflictFiles.length} overlap grafted
              </span>
            </>
          )}
        </div>

        <div className="flex items-center gap-2.5">
          {isActive ? (
            <button
              type="button"
              data-testid="swarm-stop-btn"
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
          ) : (
            <>
              <button
                type="button"
                data-testid="swarm-defaults-btn"
                onClick={() => openSwarm("", { defaultsOnly: true })}
                className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                <span>Defaults</span>
              </button>
              <button
                type="button"
                data-testid="swarm-discard-btn"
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

      {/* Step 1: Plan */}
      <div className="flex items-start gap-2.5">
        {run.status === "planning" ? (
          <SubagentDotsSpinner className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
        ) : (
          <Check
            className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
            strokeWidth={2}
          />
        )}
        <div className="min-w-0 flex-1">
          <div className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
            {run.status === "planning"
              ? "Planning workstreams…"
              : `Planned ${run.workers.length} workstream${run.workers.length === 1 ? "" : "s"}`}
          </div>
          {run.planSummary && (
            <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-muted)]">{run.planSummary}</p>
          )}
        </div>
      </div>

      {/* Step 2: Workers along subtle vertical hairline */}
      {run.workers.length > 0 && (
        <div className="ml-1.5 flex flex-col gap-1 border-l border-[var(--ds-border-color)] pl-4">
          {run.workers.map((worker) => {
            const expanded = expandedWorkerId === worker.id;
            const liveLane = live?.lanes.find((l) => l.laneId === worker.id);
            const activity =
              liveLane?.currentActivity ??
              worker.error ??
              worker.summary ??
              (worker.status === "queued" && worker.dependsOn.length > 0
                ? `Waiting for ${worker.dependsOn.map((d) => `@${d}`).join(", ")}`
                : worker.status);
            const totalTok = worker.inputTokens + worker.outputTokens;
            return (
              <div key={worker.id} className="flex flex-col">
                <div className="group flex items-center justify-between gap-2 rounded-[6px] px-1.5 py-1 transition-colors hover:bg-[var(--ds-bg-subtle)]">
                  <button
                    type="button"
                    data-testid={`swarm-worker-row-${worker.handle}`}
                    onClick={() => setExpandedWorkerId(expanded ? null : worker.id)}
                    className="ds-focus-ring flex min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-[6px] text-left"
                  >
                    <WorkerGlyph status={worker.status} />
                    <span className="shrink-0 font-mono text-[11.5px] font-medium text-[var(--ds-accent)]">
                      @{worker.handle}
                    </span>
                    <span className="shrink-0 text-[11px] text-[var(--ds-text-muted)]">
                      {worker.modelLabel || worker.modelId}
                    </span>
                    <span className="truncate text-[11.5px] text-[var(--ds-text-secondary)]">
                      {activity}
                    </span>
                  </button>

                  <div className="flex shrink-0 items-center gap-2.5 text-[11px] tabular-nums text-[var(--ds-text-muted)]">
                    {worker.filesTouched > 0 && (
                      <span>
                        {worker.filesTouched}f{" "}
                        <span className="text-[var(--ds-diff-add-text)]">+{worker.addedLines}</span>{" "}
                        <span className="text-[var(--ds-diff-del-text)]">
                          -{worker.removedLines}
                        </span>
                      </span>
                    )}
                    {worker.elapsedMs > 0 && <span>{formatDurationMs(worker.elapsedMs)}</span>}
                    <button
                      type="button"
                      data-testid={`swarm-worker-split-${worker.handle}`}
                      title={`Inspect @${worker.handle} in Split View`}
                      aria-label={`Open @${worker.handle} in Split View`}
                      onClick={() => setSplitSessionId(worker.sessionId)}
                      className="ds-focus-ring inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <Columns2 className="h-3 w-3" strokeWidth={1.6} />
                    </button>
                  </div>
                </div>

                {expanded && (
                  <div className="ml-5 mt-1 mb-2 flex flex-col gap-1 text-[11.5px] text-[var(--ds-text-secondary)]">
                    <p className="leading-relaxed">{worker.brief}</p>
                    {worker.ownedPaths.length > 0 && (
                      <div className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                        owns: {worker.ownedPaths.join(", ")}
                      </div>
                    )}
                    {totalTok > 0 && (
                      <div className="text-[10.5px] text-[var(--ds-text-muted)] tabular-nums">
                        {formatTokens(worker.inputTokens, worker.outputTokens)}
                      </div>
                    )}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}

      {/* Step 3: Live Coordination Feed (Mailbox messages) */}
      {run.boardMessages.length > 0 && (
        <div
          data-testid="swarm-coordination-feed"
          className="ml-1.5 flex flex-col gap-1 border-l border-[var(--ds-border-color)] pl-4"
        >
          <div className="flex items-center justify-between text-[11px] text-[var(--ds-text-muted)]">
            <span>Coordination feed</span>
            {hiddenMailCount > 0 && (
              <button
                type="button"
                onClick={() => setShowAllMail((prev) => !prev)}
                className="ds-focus-ring cursor-pointer rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
              >
                {showAllMail ? "Show recent" : `Show all (${run.boardMessages.length})`}
              </button>
            )}
          </div>
          {visibleMessages.map((msg) => (
            <div
              key={msg.id}
              className="flex items-baseline gap-1.5 text-[11.5px] leading-relaxed text-[var(--ds-text-secondary)]"
            >
              <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-accent)]">
                @{msg.fromHandle}
              </span>
              <ArrowRight className="h-2.5 w-2.5 shrink-0 text-[var(--ds-text-muted)]" />
              <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-accent)]">
                @{msg.toHandle}
              </span>
              <span className="truncate">{msg.body}</span>
            </div>
          ))}
        </div>
      )}

      {/* Step 4: Integration & High-Contrast Apply Bar */}
      {(run.status === "integrating" || run.status === "verifying") && (
        <div className="flex items-center gap-2.5">
          <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-primary)]" />
          <span className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
            {run.status === "integrating"
              ? "Integrating worker overlays…"
              : "Verifying integrated Swarm…"}
          </span>
        </div>
      )}

      {!isActive && run.integrationSummary && (
        <div className="flex flex-col gap-2.5">
          <div className="flex items-center gap-2.5">
            {run.status === "failed" ? (
              <XCircle
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-red)]"
                strokeWidth={1.8}
              />
            ) : (
              <Check
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
                strokeWidth={2}
              />
            )}
            <span className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
              {run.status === "failed"
                ? "Swarm failed"
                : run.verifyOutcome
                  ? run.verifyOutcome.passed
                    ? "Integrated & verified"
                    : "Integrated (verification failed)"
                  : "Integrated"}
            </span>
          </div>

          <p className="ml-1.5 border-l border-[var(--ds-border-color)] pl-4 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
            {run.integrationSummary}
          </p>

          {(appliedNotice || run.applied) && (
            <div className="ml-1.5 flex flex-wrap items-center gap-2 border-l border-[var(--ds-status-green-mid)] pl-4 text-[11.5px] text-[var(--ds-success-text)]">
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.8} />
              <span>
                Applied{" "}
                {appliedNotice
                  ? `${appliedNotice.files.length} file${appliedNotice.files.length === 1 ? "" : "s"}`
                  : "Swarm changes"}
                .
              </span>
              <span className="inline-flex items-center gap-1 text-[var(--ds-text-muted)]">
                <Undo2 className="h-3 w-3" />
                <span>/undo ready</span>
              </span>
            </div>
          )}

          {run.mergedDiffs.length > 0 && !run.applied && (
            <div className="ml-1.5 flex flex-col gap-2.5 border-l border-[var(--ds-border-color)] pl-4">
              <div className="flex flex-wrap items-center gap-3">
                <button
                  type="button"
                  data-testid="swarm-apply-btn"
                  disabled={applying || !run.canApply}
                  onClick={() => void applySwarmRun(sessionId)}
                  className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3 py-1.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:cursor-default disabled:opacity-50"
                >
                  <Check className="h-3.5 w-3.5" strokeWidth={2} />
                  <span>{applying ? "Applying…" : "Apply Swarm"}</span>
                </button>
                <button
                  type="button"
                  data-testid="swarm-inspect-diff-btn"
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
                  {run.mergedDiffs.map((diff) => (
                    <DiffViewer key={diff.path} diff={diff} />
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}

      <ConfirmDialog
        open={discardConfirmOpen && Boolean(run) && !isActive}
        testId="discard-swarm-dialog"
        title="Discard Swarm Run"
        description="Are you sure you want to discard this Swarm run and all worker changes? This action cannot be undone."
        confirmLabel="Discard"
        confirmAriaLabel="Confirm discard Swarm run"
        busy={applying}
        onCancel={() => setDiscardConfirmOpen(false)}
        onConfirm={async () => {
          try {
            await discardSwarmRun(sessionId);
          } finally {
            setDiscardConfirmOpen(false);
          }
        }}
      />
    </section>
  );
});
