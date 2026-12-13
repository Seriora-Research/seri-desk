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
import { useEffect, useRef, useState } from "react";
import type { SwarmRunStatus, SwarmWorkerStatus } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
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
    return <SubagentDotsSpinner className="h-3 w-3 shrink-0 text-[#FAFAFA]" />;
  }
  if (status === "succeeded") {
    return <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.9} />;
  }
  if (status === "failed") {
    return <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.8} />;
  }
  return <Circle className="h-3 w-3 shrink-0 text-[#3F3F46]" strokeWidth={1.5} />;
}

export interface SwarmInlinePanelProps {
  sessionId: string;
}

export function SwarmInlinePanel({ sessionId }: SwarmInlinePanelProps) {
  const run = useAppSelector((s) => s.swarmRunsBySession[sessionId] ?? null);
  const live = useAppSelector((s) => s.swarmLiveBySession[sessionId] ?? null);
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
  const diffRef = useRef<HTMLDivElement>(null);

  const isActive = run ? isSwarmActiveStatus(run.status) : false;

  useEffect(() => {
    if (!isActive) setStopping(false);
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
      className="flex flex-col gap-3.5 py-1"
    >
      {/* Quiet borderless header */}
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
        <div className="flex min-w-0 items-center gap-2 text-[#71717A]">
          <Network className="h-3.5 w-3.5 shrink-0 text-[#A1A1AA]" strokeWidth={1.6} />
          <span className="font-medium text-[#D4D4D8]">Swarm</span>
          <span className="text-[#3F3F46]">·</span>
          <span>{isolationLabel}</span>
          {run.workers.length > 0 && (
            <>
              <span className="text-[#3F3F46]">·</span>
              <span className="tabular-nums">
                {doneWorkers}/{run.workers.length} workers
              </span>
            </>
          )}
          {run.conflictFiles.length > 0 && (
            <>
              <span className="text-[#3F3F46]">·</span>
              <span className="text-[#A1A1AA]">{run.conflictFiles.length} overlap grafted</span>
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
              className="inline-flex cursor-pointer items-center gap-1.5 rounded-md bg-white/[0.04] px-2 py-0.5 text-[11.5px] text-[#A1A1AA] transition-colors hover:bg-white/[0.08] hover:text-[#FAFAFA] disabled:cursor-default disabled:opacity-60"
            >
              <Square className="h-2.5 w-2.5 fill-[#f87171]/25 text-[#f87171]" strokeWidth={1.8} />
              <span>{stopping ? "Stopping…" : "Stop"}</span>
            </button>
          ) : (
            <>
              <button
                type="button"
                data-testid="swarm-defaults-btn"
                onClick={() => openSwarm(run.prompt)}
                className="inline-flex cursor-pointer items-center gap-1 text-[11.5px] text-[#71717A] transition-colors hover:text-[#D4D4D8]"
              >
                <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                <span>Defaults</span>
              </button>
              <button
                type="button"
                data-testid="swarm-discard-btn"
                onClick={() => void discardSwarmRun(sessionId)}
                className="inline-flex cursor-pointer items-center gap-1 text-[11.5px] text-[#71717A] transition-colors hover:text-[#D4D4D8]"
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
          <SubagentDotsSpinner className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" />
        ) : (
          <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={2} />
        )}
        <div className="min-w-0 flex-1">
          <div className="text-[12.5px] font-medium text-[#E4E4E7]">
            {run.status === "planning"
              ? "Planning workstreams…"
              : `Planned ${run.workers.length} workstream${run.workers.length === 1 ? "" : "s"}`}
          </div>
          {run.planSummary && (
            <p className="mt-0.5 text-[11.5px] text-[#71717A]">{run.planSummary}</p>
          )}
        </div>
      </div>

      {/* Step 2: Workers along subtle vertical hairline */}
      {run.workers.length > 0 && (
        <div className="ml-1.5 flex flex-col gap-1 border-l border-white/[0.06] pl-4">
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
                <div className="group flex items-center justify-between gap-2 rounded-md py-1 transition-colors hover:bg-white/[0.025]">
                  <button
                    type="button"
                    data-testid={`swarm-worker-row-${worker.handle}`}
                    onClick={() => setExpandedWorkerId(expanded ? null : worker.id)}
                    className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left"
                  >
                    <WorkerGlyph status={worker.status} />
                    <span className="shrink-0 font-mono text-[11.5px] font-medium text-[#E4E4E7]">
                      @{worker.handle}
                    </span>
                    <span className="shrink-0 text-[11px] text-[#52525B]">
                      {worker.modelLabel || worker.modelId}
                    </span>
                    <span className="truncate text-[11.5px] text-[#8E8E99]">{activity}</span>
                  </button>

                  <div className="flex shrink-0 items-center gap-2.5 text-[11px] tabular-nums text-[#52525B]">
                    {worker.filesTouched > 0 && (
                      <span>
                        {worker.filesTouched}f{" "}
                        <span className="text-[#4ade80]/80">+{worker.addedLines}</span>{" "}
                        <span className="text-[#fca5a5]/80">-{worker.removedLines}</span>
                      </span>
                    )}
                    {worker.elapsedMs > 0 && <span>{formatDurationMs(worker.elapsedMs)}</span>}
                    <button
                      type="button"
                      data-testid={`swarm-worker-split-${worker.handle}`}
                      title={`Inspect @${worker.handle} in Split View`}
                      aria-label={`Open @${worker.handle} in Split View`}
                      onClick={() => setSplitSessionId(worker.sessionId)}
                      className="inline-flex h-5 w-5 cursor-pointer items-center justify-center rounded text-[#52525B] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
                    >
                      <Columns2 className="h-3 w-3" strokeWidth={1.6} />
                    </button>
                  </div>
                </div>

                {expanded && (
                  <div className="ml-5 mt-1 mb-2 flex flex-col gap-1 text-[11.5px] text-[#A1A1AA]">
                    <p className="leading-relaxed">{worker.brief}</p>
                    {worker.ownedPaths.length > 0 && (
                      <div className="font-mono text-[10.5px] text-[#52525B]">
                        owns: {worker.ownedPaths.join(", ")}
                      </div>
                    )}
                    {totalTok > 0 && (
                      <div className="text-[10.5px] text-[#52525B] tabular-nums">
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
          className="ml-1.5 flex flex-col gap-1 border-l border-white/[0.06] pl-4"
        >
          <div className="flex items-center justify-between text-[11px] text-[#52525B]">
            <span>Coordination feed</span>
            {hiddenMailCount > 0 && (
              <button
                type="button"
                onClick={() => setShowAllMail((prev) => !prev)}
                className="cursor-pointer text-[#71717A] transition-colors hover:text-[#D4D4D8]"
              >
                {showAllMail ? "Show recent" : `Show all (${run.boardMessages.length})`}
              </button>
            )}
          </div>
          {visibleMessages.map((msg) => (
            <div
              key={msg.id}
              className="flex items-baseline gap-1.5 text-[11.5px] leading-relaxed text-[#8E8E99]"
            >
              <span className="shrink-0 font-mono text-[10.5px] text-[#A1A1AA]">
                @{msg.fromHandle}
              </span>
              <ArrowRight className="h-2.5 w-2.5 shrink-0 text-[#52525B]" />
              <span className="shrink-0 font-mono text-[10.5px] text-[#A1A1AA]">
                @{msg.toHandle}
              </span>
              <span className="truncate">{msg.body}</span>
            </div>
          ))}
        </div>
      )}

      {/* Steering hint while active */}
      {isActive && (
        <p className="pl-5 text-[11px] text-[#52525B]">
          Send <code className="font-mono text-[#71717A]">@worker &lt;note&gt;</code> below to steer
          a specific worker mid-run.
        </p>
      )}

      {/* Step 4: Integration & Calm Dark Apply Bar */}
      {(run.status === "integrating" || run.status === "verifying") && (
        <div className="flex items-center gap-2.5">
          <SubagentDotsSpinner className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" />
          <span className="text-[12.5px] font-medium text-[#E4E4E7]">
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
              <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.8} />
            ) : (
              <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={2} />
            )}
            <span className="text-[12.5px] font-medium text-[#E4E4E7]">
              {run.status === "failed"
                ? "Swarm failed"
                : run.verifyOutcome
                  ? run.verifyOutcome.passed
                    ? "Integrated & verified"
                    : "Integrated (verification failed)"
                  : "Integrated"}
            </span>
          </div>

          <p className="ml-1.5 border-l border-white/[0.06] pl-4 text-[12px] leading-relaxed text-[#A1A1AA]">
            {run.integrationSummary}
          </p>

          {(appliedNotice || run.applied) && (
            <div className="ml-1.5 flex flex-wrap items-center gap-2 border-l border-[#4ade80]/30 pl-4 text-[11.5px] text-[#86efac]">
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.8} />
              <span>
                Applied{" "}
                {appliedNotice
                  ? `${appliedNotice.files.length} file${appliedNotice.files.length === 1 ? "" : "s"}`
                  : "Swarm changes"}
                .
              </span>
              <span className="inline-flex items-center gap-1 text-[#71717A]">
                <Undo2 className="h-3 w-3" />
                <span>Type /undo anytime to revert.</span>
              </span>
            </div>
          )}

          {run.mergedDiffs.length > 0 && !run.applied && (
            <div className="ml-1.5 flex flex-col gap-2.5 border-l border-white/[0.06] pl-4">
              <div className="flex flex-wrap items-center gap-3">
                <button
                  type="button"
                  data-testid="swarm-apply-btn"
                  disabled={applying || !run.canApply}
                  onClick={() => void applySwarmRun(sessionId)}
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-white/[0.1] px-3 py-1.5 text-[12px] font-medium text-[#FAFAFA] transition-colors hover:bg-white/[0.16] disabled:cursor-default disabled:opacity-50"
                >
                  <Check className="h-3.5 w-3.5" strokeWidth={2} />
                  <span>{applying ? "Applying…" : "Apply Swarm"}</span>
                </button>
                <button
                  type="button"
                  data-testid="swarm-inspect-diff-btn"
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
                  {run.mergedDiffs.map((diff) => (
                    <DiffViewer key={diff.path} diff={diff} />
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </section>
  );
}
