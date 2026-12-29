import {
  Activity,
  AlertCircle,
  AlertTriangle,
  CheckCircle2,
  Database as DatabaseIcon,
  Download,
  HardDrive,
  Info,
  RefreshCw,
  ShieldAlert,
  Sparkles,
  Trash2,
  XCircle,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { DiagnosticStatus } from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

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

function statusBadgeMeta(status: DiagnosticStatus): {
  label: string;
  dotColor: string;
  Icon: typeof CheckCircle2;
} {
  switch (status) {
    case "ok":
      return {
        label: "ok",
        dotColor: "var(--ds-status-green-mid)",
        Icon: CheckCircle2,
      };
    case "warn":
      return {
        label: "warn",
        dotColor: "var(--ds-status-orange)",
        Icon: AlertTriangle,
      };
    case "fail":
      return {
        label: "fail",
        dotColor: "var(--ds-status-red)",
        Icon: XCircle,
      };
    case "info":
      return {
        label: "info",
        dotColor: "var(--ds-status-blue)",
        Icon: Info,
      };
  }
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

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [trajectoryFeedback, setTrajectoryFeedback] = useState<string | null>(null);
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

      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Activity className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              System Health Checks
            </h4>
            {diagnosticsReport && (
              <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                Checked {new Date(diagnosticsReport.checkedAtMs).toLocaleTimeString()}
              </span>
            )}
          </div>
          <Button
            variant="ghost"
            size="sm"
            data-testid="diagnostics-refresh-btn"
            disabled={diagnosticsLoading || busyKey === "refresh"}
            onClick={() => void handleRefresh()}
          >
            <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>Refresh</span>
          </Button>
        </div>

        {!diagnosticsReport ? (
          <p className="py-3 text-xs text-[var(--ds-text-muted)]">
            {diagnosticsLoading ? "Running diagnostics..." : "No diagnostics data loaded yet."}
          </p>
        ) : (
          <div className="divide-y divide-[var(--ds-border-color)]">
            {diagnosticsReport.checks.map((check) => {
              const meta = statusBadgeMeta(check.status);
              const StatusIcon = meta.Icon;
              return (
                <article
                  key={check.id}
                  data-testid={`diagnostic-check-${check.id}`}
                  className="flex flex-col gap-1.5 py-3 first:pt-1 last:pb-1"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <Badge dotColor={meta.dotColor}>
                        <StatusIcon className="h-2.5 w-2.5" strokeWidth={2} />
                        <span>{meta.label}</span>
                      </Badge>
                      <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                        {check.title}
                      </span>
                    </div>
                    <div className="flex items-center gap-2">
                      {check.id === "worktrees" && check.status === "warn" && (
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid="diagnostics-prune-worktrees-btn"
                          disabled={busyKey === "prune-wt"}
                          onClick={() => void handlePruneWorktrees()}
                        >
                          <span>{busyKey === "prune-wt" ? "Pruning..." : "Prune Orphans"}</span>
                        </Button>
                      )}
                      {check.actionHint && (
                        <span className="font-mono text-[10.5px] text-[var(--ds-warning-text)]">
                          {check.actionHint}
                        </span>
                      )}
                    </div>
                  </div>
                  <p className="text-xs text-[var(--ds-text-secondary)]">{check.summary}</p>
                  {check.details.length > 0 && (
                    <ul className="mt-1 flex flex-col gap-0.5 border-l border-[var(--ds-border-color)] pl-3 font-mono text-[11px] text-[var(--ds-text-muted)]">
                      {check.details.map((detail) => (
                        <li key={detail}>{detail}</li>
                      ))}
                    </ul>
                  )}
                </article>
              );
            })}
          </div>
        )}
      </div>

      <div className="grid grid-cols-1 gap-6 border-t border-[var(--ds-border-color)] pt-6 sm:grid-cols-2">
        <div className="ds-border flex flex-col justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4">
          <div className="flex flex-col gap-2.5">
            <div className="flex items-center gap-2">
              <HardDrive className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                Storage &amp; GC
              </h4>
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
                blobs, {lastGcReport.deletedArtifacts} artifacts, {lastGcReport.deletedScheduleRuns}{" "}
                runs pruned.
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

        <div className="ds-border flex flex-col justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4">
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
        className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6"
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
    </section>
  );
}
