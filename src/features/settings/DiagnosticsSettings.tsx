import {
  Activity,
  AlertCircle,
  AlertTriangle,
  ArrowUpRight,
  CheckCircle2,
  ChevronRight,
  Code2,
  Cpu,
  Database as DatabaseIcon,
  Download,
  GitBranch,
  Globe,
  HardDrive,
  KeyRound,
  type LucideIcon,
  Puzzle,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Terminal,
  Trash2,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { Badge, Button, InfoTooltip, InlineConfirm } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { type SettingsSection, type SettingsSubTab, useAppSelector } from "../../stores/appStore";
import {
  type DiagnosticIconKey,
  type DiagnosticsOverviewState,
  type ResolvedDiagnosticCheck,
  resolveDiagnosticsView,
} from "./diagnosticsPresentation";

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) {
    return "0 B";
  }
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unitIdx = 0;
  while (value >= 1024 && unitIdx < units.length - 1) {
    value /= 1024;
    unitIdx += 1;
  }
  const decimals = unitIdx === 0 ? 0 : value >= 100 ? 0 : 1;
  return `${value.toFixed(decimals)} ${units[unitIdx]}`;
}

function formatCheckedTime(checkedAtMs: number): string {
  return new Date(checkedAtMs).toLocaleTimeString([], {
    hour: "numeric",
    minute: "2-digit",
  });
}

const CHECK_ICONS: Record<DiagnosticIconKey, LucideIcon> = {
  database: DatabaseIcon,
  credentials: KeyRound,
  privacy: ShieldCheck,
  storage: HardDrive,
  browser: Globe,
  terminal: Terminal,
  antigravity: Sparkles,
  "local-models": Cpu,
  code: Code2,
  extensions: Puzzle,
  git: GitBranch,
  system: Activity,
};

const OVERVIEW_BADGE_STYLES: Record<
  DiagnosticsOverviewState,
  { className: string; Icon: LucideIcon }
> = {
  healthy: {
    className: "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]",
    Icon: CheckCircle2,
  },
  attention: {
    className: "bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]",
    Icon: AlertTriangle,
  },
  issue: {
    className: "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]",
    Icon: AlertCircle,
  },
};

function DiagnosticCheckRow({
  check,
  expanded,
  pruningWorktrees,
  onToggle,
  onPruneWorktrees,
  onOpenSettingsLink,
}: {
  check: ResolvedDiagnosticCheck;
  expanded: boolean;
  pruningWorktrees: boolean;
  onToggle: () => void;
  onPruneWorktrees: () => void;
  onOpenSettingsLink: (section: SettingsSection, subTab?: SettingsSubTab) => void;
}) {
  const CheckIcon = CHECK_ICONS[check.icon];
  const showPruneAction = check.id === "worktrees" && check.status === "warn";
  const quietNote = !check.needsAttention ? check.actionHint : null;
  const hasTechnicalDetails = check.details.length > 0 || Boolean(quietNote);
  const settingsLink = check.settingsLink;

  return (
    <article data-testid={`diagnostic-check-${check.id}`}>
      <div className="flex items-center transition-colors hover:bg-[var(--ds-bg-hover)]/45">
        <button
          type="button"
          data-testid={`diagnostic-check-toggle-${check.id}`}
          aria-expanded={expanded}
          onClick={onToggle}
          className="ds-focus-ring flex min-w-0 flex-1 items-center justify-between gap-3 px-4 py-3 text-left"
        >
          <div className="flex min-w-0 flex-1 items-center gap-3">
            <span className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[8px] bg-[var(--ds-bg-recessed)]/75 text-[var(--ds-text-muted)]">
              <CheckIcon className="h-3.5 w-3.5" strokeWidth={1.6} />
            </span>
            <div className="min-w-0 flex-1">
              <div className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                {check.title}
              </div>
              <p
                className={`text-[11.5px] text-[var(--ds-text-secondary)] ${
                  expanded ? "leading-relaxed" : "truncate"
                }`}
              >
                {check.summary}
              </p>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-2">
            <span
              className={`inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[11px] font-medium ${check.tone.pillClassName}`}
            >
              <span
                aria-hidden="true"
                className="h-1.5 w-1.5 shrink-0 rounded-full"
                style={{ backgroundColor: check.tone.dotColor }}
              />
              <span>{check.tone.label}</span>
            </span>
            <ChevronRight
              className={`h-3.5 w-3.5 text-[var(--ds-text-muted)] transition-transform duration-150 ${
                expanded ? "rotate-90" : ""
              }`}
              strokeWidth={1.6}
            />
          </div>
        </button>

        {showPruneAction && (
          <div className="pr-3">
            <Button
              variant="secondary"
              size="sm"
              data-testid="diagnostics-prune-worktrees-btn"
              disabled={pruningWorktrees}
              onClick={(event) => {
                event.stopPropagation();
                onPruneWorktrees();
              }}
            >
              <span>{pruningWorktrees ? "Pruning..." : "Prune Orphans"}</span>
            </Button>
          </div>
        )}
      </div>

      {expanded && (
        <div
          data-testid={`diagnostic-check-details-${check.id}`}
          className="mx-4 mb-3 flex flex-col gap-2.5 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3.5 py-3"
        >
          <div className="flex flex-col gap-0.5">
            <span className="text-[11px] font-medium text-[var(--ds-text-muted)]">
              Why this matters
            </span>
            <p className="text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
              {check.why}
            </p>
          </div>

          {check.needsAttention && check.actionHint && (
            <div
              className={`rounded-[6px] px-2.5 py-2 text-[11.5px] leading-relaxed ${
                check.status === "fail"
                  ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
                  : "bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]"
              }`}
            >
              <span className="font-medium">Suggested next step: </span>
              <span>{check.actionHint}</span>
            </div>
          )}

          {settingsLink && (
            <div className="flex items-center">
              <Button
                variant="ghost"
                size="sm"
                data-testid={`diagnostic-check-link-${check.id}`}
                onClick={() => onOpenSettingsLink(settingsLink.section, settingsLink.subTab)}
                className="-ml-2 text-[var(--ds-text-primary)]"
              >
                <span>{settingsLink.label}</span>
                <ArrowUpRight
                  className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                  strokeWidth={1.6}
                />
              </Button>
            </div>
          )}

          {hasTechnicalDetails && (
            <div className="flex flex-col gap-1 border-t border-[var(--ds-border-color)] pt-2">
              <span className="text-[11px] font-medium text-[var(--ds-text-muted)]">
                Technical details
              </span>
              <ul className="flex flex-col gap-1 font-mono text-[11px] leading-relaxed text-[var(--ds-text-muted)] break-words">
                {check.details.map((detail) => (
                  <li key={detail} className="break-words">
                    {detail}
                  </li>
                ))}
                {quietNote && <li className="break-words">Note: {quietNote}</li>}
              </ul>
            </div>
          )}
        </div>
      )}
    </article>
  );
}

function DiagnosticCheckGroup({
  testId,
  label,
  checks,
  expandedOverrides,
  pruningWorktrees,
  onToggleCheck,
  onPruneWorktrees,
  onOpenSettingsLink,
}: {
  testId: string;
  label: string;
  checks: readonly ResolvedDiagnosticCheck[];
  expandedOverrides: Record<string, boolean>;
  pruningWorktrees: boolean;
  onToggleCheck: (check: ResolvedDiagnosticCheck, currentExpanded: boolean) => void;
  onPruneWorktrees: () => void;
  onOpenSettingsLink: (section: SettingsSection, subTab?: SettingsSubTab) => void;
}) {
  if (checks.length === 0) {
    return null;
  }

  return (
    <div data-testid={testId} className="flex flex-col gap-2">
      <h5 className="px-0.5 text-[11.5px] font-medium text-[var(--ds-text-muted)]">{label}</h5>
      <div className="divide-y divide-[var(--ds-border-color)] overflow-hidden rounded-[12px] bg-[var(--ds-bg-surface)]">
        {checks.map((check) => {
          const expanded = expandedOverrides[check.id] ?? check.needsAttention;
          return (
            <DiagnosticCheckRow
              key={check.id}
              check={check}
              expanded={expanded}
              pruningWorktrees={pruningWorktrees}
              onToggle={() => onToggleCheck(check, expanded)}
              onPruneWorktrees={onPruneWorktrees}
              onOpenSettingsLink={onOpenSettingsLink}
            />
          );
        })}
      </div>
    </div>
  );
}

export function DiagnosticsSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const diagnosticsReport = useAppSelector((s) => s.diagnosticsReport);
  const diagnosticsLoading = useAppSelector((s) => s.diagnosticsLoading);
  const lastGcReport = useAppSelector((s) => s.lastGcReport);
  const lastScrubReport = useAppSelector((s) => s.lastScrubReport);
  const trajectoryConfig = useAppSelector((s) => s.trajectoryConfig);
  const trajectoryStats = useAppSelector((s) => s.trajectoryStats);

  const runDiagnostics = useAppSelector((s) => s.runDiagnostics);
  const runStorageGc = useAppSelector((s) => s.runStorageGc);
  const runSecretScrub = useAppSelector((s) => s.runSecretScrub);
  const pruneOrphanWorktrees = useAppSelector((s) => s.pruneOrphanWorktrees);
  const loadTrajectoryTelemetry = useAppSelector((s) => s.loadTrajectoryTelemetry);
  const updateTrajectoryConfig = useAppSelector((s) => s.updateTrajectoryConfig);
  const exportTrajectoriesJsonl = useAppSelector((s) => s.exportTrajectoriesJsonl);
  const clearTrajectories = useAppSelector((s) => s.clearTrajectories);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [trajectoryFeedback, setTrajectoryFeedback] = useState<string | null>(null);
  const [expandedOverrides, setExpandedOverrides] = useState<Record<string, boolean>>({});
  const latestTrajectoryRef = useRef({ enabled: true, retentionDays: 30 });

  useEffect(() => {
    if (trajectoryConfig) {
      latestTrajectoryRef.current = trajectoryConfig;
    }
  }, [trajectoryConfig]);

  useEffect(() => {
    void runDiagnostics(activeProjectId).catch(() => {});
    void loadTrajectoryTelemetry().catch(() => {});
  }, [activeProjectId, loadTrajectoryTelemetry, runDiagnostics]);

  const diagnosticsView = useMemo(
    () => (diagnosticsReport ? resolveDiagnosticsView(diagnosticsReport.checks) : null),
    [diagnosticsReport],
  );

  const handleToggleCheck = (check: ResolvedDiagnosticCheck, currentExpanded: boolean) => {
    setExpandedOverrides((prev) => ({
      ...prev,
      [check.id]: !currentExpanded,
    }));
  };

  const handleRefresh = async () => {
    setBusyKey("refresh");
    setLocalError(null);
    try {
      await runDiagnostics(activeProjectId);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleRunGc = async () => {
    setBusyKey("gc");
    setLocalError(null);
    try {
      await runStorageGc();
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handlePruneWorktrees = async () => {
    setBusyKey("prune-wt");
    setLocalError(null);
    try {
      await pruneOrphanWorktrees();
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleRunScrub = async () => {
    setBusyKey("scrub");
    setLocalError(null);
    try {
      await runSecretScrub();
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleToggleTrajectory = async () => {
    const next = {
      ...latestTrajectoryRef.current,
      enabled: !latestTrajectoryRef.current.enabled,
    };
    latestTrajectoryRef.current = next;
    setBusyKey("traj:toggle");
    setLocalError(null);
    setTrajectoryFeedback(null);
    try {
      await updateTrajectoryConfig(next);
    } catch (err) {
      setLocalError(formatError(err));
      void loadTrajectoryTelemetry().catch(() => {});
    } finally {
      setBusyKey(null);
    }
  };

  const handleSetRetentionDays = async (days: number) => {
    const next = {
      ...latestTrajectoryRef.current,
      retentionDays: days,
    };
    latestTrajectoryRef.current = next;
    setBusyKey(`traj:ret:${days}`);
    setLocalError(null);
    setTrajectoryFeedback(null);
    try {
      await updateTrajectoryConfig(next);
    } catch (err) {
      setLocalError(formatError(err));
      void loadTrajectoryTelemetry().catch(() => {});
    } finally {
      setBusyKey(null);
    }
  };

  const handleExportTrajectories = async () => {
    setBusyKey("traj:export");
    setLocalError(null);
    setTrajectoryFeedback(null);
    try {
      const jsonl = await exportTrajectoriesJsonl(null);
      const lineCount = jsonl.trim() ? jsonl.trim().split("\n").length : 0;
      const blob = new Blob([jsonl], { type: "application/x-ndjson" });
      const url = URL.createObjectURL(blob);
      const anchor = document.createElement("a");
      anchor.href = url;
      anchor.download = `seri-trajectories-${new Date().toISOString().slice(0, 10)}.jsonl`;
      document.body.appendChild(anchor);
      anchor.click();
      anchor.remove();
      URL.revokeObjectURL(url);
      setTrajectoryFeedback(`Exported ${lineCount} event(s) to JSONL.`);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleClearTrajectories = async () => {
    setBusyKey("traj:clear");
    setLocalError(null);
    setTrajectoryFeedback(null);
    try {
      const deleted = await clearTrajectories();
      setTrajectoryFeedback(`Cleared ${deleted} recorded trajectory event(s).`);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const storage = diagnosticsReport?.storage ?? null;
  const secretScan = diagnosticsReport?.secretScan ?? null;
  const trajectoryEnabled = trajectoryConfig?.enabled ?? true;
  const trajectoryRetentionDays = trajectoryConfig?.retentionDays ?? 30;
  const isRefreshing = diagnosticsLoading || busyKey === "refresh";

  const overviewMetaParts: string[] = [];
  if (diagnosticsView && diagnosticsReport) {
    const { attentionCount, readyCount, optionalCount } = diagnosticsView.overview;
    if (attentionCount > 0) {
      overviewMetaParts.push(
        `${attentionCount} ${attentionCount === 1 ? "needs attention" : "need attention"}`,
      );
    }
    overviewMetaParts.push(`${readyCount} ready`);
    if (optionalCount > 0) {
      overviewMetaParts.push(`${optionalCount} optional`);
    }
    overviewMetaParts.push(`Checked ${formatCheckedTime(diagnosticsReport.checkedAtMs)}`);
  }

  const overviewStyle = diagnosticsView
    ? OVERVIEW_BADGE_STYLES[diagnosticsView.overview.state]
    : null;
  const OverviewIcon = overviewStyle?.Icon ?? Activity;

  return (
    <section data-testid="diagnostics-settings" className="flex flex-col gap-6">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex flex-col gap-4">
        <div
          data-testid="diagnostics-health-overview"
          className="flex flex-wrap items-center justify-between gap-4 rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-4"
        >
          <div className="flex min-w-0 flex-1 items-start gap-3">
            <span
              className={`mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-full ${
                overviewStyle?.className ?? "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)]"
              }`}
            >
              <OverviewIcon className="h-4 w-4" strokeWidth={1.75} />
            </span>

            <div className="min-w-0 flex-1">
              <h4 className="text-[13.5px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                {diagnosticsView
                  ? diagnosticsView.overview.headline
                  : diagnosticsLoading
                    ? "Checking system health…"
                    : "System health"}
              </h4>
              <p className="mt-0.5 text-[12px] leading-relaxed text-[var(--ds-text-secondary)]">
                {diagnosticsView
                  ? diagnosticsView.overview.description
                  : diagnosticsLoading
                    ? "Scanning your database, privacy checks, and tools."
                    : "Run a quick check to inspect your local setup."}
              </p>
              {overviewMetaParts.length > 0 && (
                <p className="mt-1.5 text-[11px] text-[var(--ds-text-muted)]">
                  {overviewMetaParts.join(" · ")}
                </p>
              )}
            </div>
          </div>

          <Button
            variant="secondary"
            size="sm"
            data-testid="diagnostics-refresh-btn"
            disabled={isRefreshing}
            onClick={() => void handleRefresh()}
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${isRefreshing ? "animate-spin" : ""}`}
              strokeWidth={1.5}
            />
            <span>Refresh</span>
          </Button>
        </div>

        {diagnosticsView && (
          <>
            <DiagnosticCheckGroup
              testId="diagnostics-attention-group"
              label="Needs attention"
              checks={diagnosticsView.attentionChecks}
              expandedOverrides={expandedOverrides}
              pruningWorktrees={busyKey === "prune-wt"}
              onToggleCheck={handleToggleCheck}
              onPruneWorktrees={() => void handlePruneWorktrees()}
              onOpenSettingsLink={setActiveSettingsSection}
            />

            <DiagnosticCheckGroup
              testId="diagnostics-core-group"
              label="Core system"
              checks={diagnosticsView.coreChecks}
              expandedOverrides={expandedOverrides}
              pruningWorktrees={busyKey === "prune-wt"}
              onToggleCheck={handleToggleCheck}
              onPruneWorktrees={() => void handlePruneWorktrees()}
              onOpenSettingsLink={setActiveSettingsSection}
            />

            <DiagnosticCheckGroup
              testId="diagnostics-tools-group"
              label="Tools & optional features"
              checks={diagnosticsView.toolChecks}
              expandedOverrides={expandedOverrides}
              pruningWorktrees={busyKey === "prune-wt"}
              onToggleCheck={handleToggleCheck}
              onPruneWorktrees={() => void handlePruneWorktrees()}
              onOpenSettingsLink={setActiveSettingsSection}
            />
          </>
        )}
      </div>

      <div className="flex flex-col gap-3">
        <h5 className="px-0.5 text-[11.5px] font-medium text-[var(--ds-text-muted)]">
          Data &amp; maintenance
        </h5>

        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <div className="flex flex-col justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4">
            <div className="flex flex-col gap-2.5">
              <div className="flex items-center gap-2">
                <HardDrive className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                  Storage &amp; GC
                </h4>
                <InfoTooltip
                  label="Storage & GC"
                  text="Removes unused undo snapshots, orphaned files, and compacts the local database to free up disk space."
                />
              </div>

              <dl className="grid grid-cols-2 gap-y-1.5 text-xs">
                <dt className="font-mono text-[var(--ds-text-muted)]">seri.db</dt>
                <dd className="text-right font-mono text-[var(--ds-text-primary)]">
                  {storage ? formatBytes(storage.dbBytes) : "—"}
                </dd>
                <dt className="font-mono text-[var(--ds-text-muted)]">artifacts/</dt>
                <dd className="text-right font-mono text-[var(--ds-text-primary)]">
                  {storage ? formatBytes(storage.artifactsBytes) : "—"}
                </dd>
                <dt className="font-mono text-[var(--ds-text-muted)]">checkpoints/blobs/</dt>
                <dd className="text-right font-mono text-[var(--ds-text-primary)]">
                  {storage ? formatBytes(storage.checkpointsBytes) : "—"}
                </dd>
                <dt className="border-t border-[var(--ds-border-color)] pt-1.5 font-medium text-[var(--ds-text-secondary)]">
                  Total
                </dt>
                <dd className="border-t border-[var(--ds-border-color)] pt-1.5 text-right font-mono font-medium text-[var(--ds-text-primary)]">
                  {storage ? formatBytes(storage.totalBytes) : "—"}
                </dd>
              </dl>

              {lastGcReport && (
                <div
                  data-testid="diagnostics-gc-result"
                  className="rounded-[6px] bg-[var(--ds-success-bg)] px-2.5 py-2 text-[11px] text-[var(--ds-success-text)]"
                >
                  Reclaimed {formatBytes(lastGcReport.reclaimedBytes)} · {lastGcReport.deletedBlobs}{" "}
                  blobs, {lastGcReport.deletedArtifacts} artifacts,{" "}
                  {lastGcReport.deletedScheduleRuns} runs pruned.
                </div>
              )}
            </div>

            <Button
              variant="secondary"
              size="sm"
              data-testid="diagnostics-gc-btn"
              disabled={busyKey === "gc"}
              onClick={() => void handleRunGc()}
              className="w-full justify-center"
            >
              <Sparkles className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Run GC &amp; Compact DB</span>
            </Button>
          </div>

          <div className="flex flex-col justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4">
            <div className="flex flex-col gap-2.5">
              <div className="flex items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <ShieldAlert
                    className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                    strokeWidth={1.5}
                  />
                  <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                    Secret Scrub
                  </h4>
                  <InfoTooltip
                    label="Secret Scrub"
                    text="Scans your local chat history and memory files for accidentally pasted API keys or tokens and redacts them."
                  />
                </div>
                {secretScan && (
                  <Badge
                    dotColor={
                      secretScan.totalHits > 0
                        ? "var(--ds-status-orange)"
                        : "var(--ds-status-green-mid)"
                    }
                  >
                    {secretScan.totalHits} hits
                  </Badge>
                )}
              </div>

              <dl className="grid grid-cols-2 gap-y-1.5 text-xs">
                <dt className="text-[var(--ds-text-muted)]">DB messages</dt>
                <dd className="text-right font-mono text-[var(--ds-text-primary)]">
                  {secretScan ? secretScan.dbMessagesAffected : "—"}
                </dd>
                <dt className="text-[var(--ds-text-muted)]">DB recaps</dt>
                <dd className="text-right font-mono text-[var(--ds-text-primary)]">
                  {secretScan ? secretScan.dbRecapsAffected : "—"}
                </dd>
                <dt className="text-[var(--ds-text-muted)]">Memory files</dt>
                <dd className="text-right font-mono text-[var(--ds-text-primary)]">
                  {secretScan ? secretScan.memoryFilesAffected : "—"}
                </dd>
              </dl>

              {lastScrubReport && (
                <div
                  data-testid="diagnostics-scrub-result"
                  className="rounded-[6px] bg-[var(--ds-success-bg)] px-2.5 py-2 text-[11px] text-[var(--ds-success-text)]"
                >
                  Scrubbed {lastScrubReport.totalHitsCleaned} hit(s) across{" "}
                  {lastScrubReport.messagesScrubbed} messages, {lastScrubReport.recapsScrubbed}{" "}
                  recaps, and {lastScrubReport.memoryFilesScrubbed} memory files (VACUUM complete).
                </div>
              )}
            </div>

            <Button
              variant="secondary"
              size="sm"
              data-testid="diagnostics-scrub-btn"
              disabled={busyKey === "scrub"}
              onClick={() => void handleRunScrub()}
              className="w-full justify-center"
            >
              <ShieldAlert className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Scrub &amp; VACUUM</span>
            </Button>
          </div>
        </div>

        <div
          data-testid="trajectory-telemetry-section"
          className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <DatabaseIcon className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                Trajectory Telemetry
              </h4>
              <InfoTooltip
                label="Trajectory Telemetry"
                text="Records local, secret-redacted tool/turn metrics (never file bodies) to power offline harness policy evolution."
              />
            </div>
            <span
              data-testid="trajectory-stats-summary"
              className="font-mono text-[11px] text-[var(--ds-text-muted)]"
            >
              {trajectoryStats
                ? `${trajectoryStats.sessionCount} session(s) · ${trajectoryStats.eventCount} event(s)`
                : "0 session(s) · 0 event(s)"}
            </span>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 py-1">
            <div className="flex items-center gap-2">
              <button
                type="button"
                data-testid="trajectory-enabled-toggle"
                aria-pressed={trajectoryEnabled}
                disabled={busyKey === "traj:toggle"}
                onClick={() => void handleToggleTrajectory()}
                className={`ds-focus-ring shrink-0 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  trajectoryEnabled
                    ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                    : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                {trajectoryEnabled ? "Recording ON" : "Recording OFF"}
              </button>

              <div className="flex items-center gap-0.5 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5">
                {[7, 14, 30, 90].map((days) => {
                  const active = trajectoryRetentionDays === days;
                  return (
                    <button
                      key={days}
                      type="button"
                      data-testid={`trajectory-retention-${days}`}
                      disabled={busyKey === `traj:ret:${days}`}
                      onClick={() => void handleSetRetentionDays(days)}
                      className={`ds-focus-ring rounded-[6px] px-2 py-0.5 font-mono text-[11px] transition-colors ${
                        active
                          ? "ds-border-small bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                          : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      {days}d
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-end gap-2">
              <Button
                variant="secondary"
                size="sm"
                data-testid="trajectory-export-btn"
                disabled={busyKey === "traj:export"}
                onClick={() => void handleExportTrajectories()}
              >
                <Download className="h-3.5 w-3.5" strokeWidth={1.5} />
                <span>Export JSONL</span>
              </Button>
              <InlineConfirm
                warning="Deletes recorded events."
                confirmLabel="Clear"
                confirmAriaLabel="Confirm clear trajectories"
                confirmTestId="confirm-trajectory-clear-btn"
                disabled={(trajectoryStats?.eventCount ?? 0) === 0}
                busy={busyKey === "traj:clear"}
                onConfirm={handleClearTrajectories}
              >
                {({ arm, disabled }) => (
                  <Button
                    variant="ghost"
                    size="sm"
                    data-testid="trajectory-clear-btn"
                    disabled={disabled}
                    onClick={arm}
                  >
                    <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                    <span>Clear</span>
                  </Button>
                )}
              </InlineConfirm>
            </div>
          </div>

          {trajectoryStats && trajectoryStats.byTier.length > 0 && (
            <div className="flex flex-wrap items-center gap-2">
              {trajectoryStats.byTier.map((row) => (
                <Badge key={row.tier} variant="muted" className="font-mono text-[10px]">
                  {row.tier}: {row.sessions}s / {row.events}e
                </Badge>
              ))}
            </div>
          )}

          {trajectoryFeedback && (
            <p
              data-testid="trajectory-feedback"
              className="text-[11px] text-[var(--ds-success-text)]"
            >
              {trajectoryFeedback}
            </p>
          )}
        </div>
      </div>
    </section>
  );
}
