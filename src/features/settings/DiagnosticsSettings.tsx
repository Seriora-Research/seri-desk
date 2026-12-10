import {
  Activity,
  AlertCircle,
  AlertTriangle,
  Bell,
  CheckCircle2,
  Database as DatabaseIcon,
  Download,
  HardDrive,
  Info,
  Keyboard,
  Monitor,
  RefreshCw,
  ShieldAlert,
  Sparkles,
  Trash2,
  XCircle,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type {
  DesktopPreferences_Serialize,
  DiagnosticStatus,
  UpdateStatusKind,
} from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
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
  className: string;
  Icon: typeof CheckCircle2;
} {
  switch (status) {
    case "ok":
      return {
        label: "ok",
        className: "bg-[#102018] text-[#86efac]",
        Icon: CheckCircle2,
      };
    case "warn":
      return {
        label: "warn",
        className: "bg-[#1f1910] text-[#fcd34d]",
        Icon: AlertTriangle,
      };
    case "fail":
      return {
        label: "fail",
        className: "bg-[#241316] text-[#fca5a5]",
        Icon: XCircle,
      };
    case "info":
      return {
        label: "info",
        className: "bg-[#141e33] text-[#93c5fd]",
        Icon: Info,
      };
  }
}

function updateStatusMeta(status: UpdateStatusKind): { label: string; className: string } {
  switch (status) {
    case "up-to-date":
      return {
        label: "Up to date",
        className: "bg-[#102018] text-[#86efac]",
      };
    case "available":
      return {
        label: "Update available",
        className: "bg-[#141e33] text-[#93c5fd]",
      };
    case "unconfigured":
      return {
        label: "Not configured",
        className: "bg-white/[0.05] text-[#71717A]",
      };
    case "error":
      return {
        label: "Check failed",
        className: "bg-[#241316] text-[#fca5a5]",
      };
  }
}

export function DiagnosticsSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const appInfo = useAppSelector((s) => s.appInfo);
  const diagnosticsReport = useAppSelector((s) => s.diagnosticsReport);
  const diagnosticsLoading = useAppSelector((s) => s.diagnosticsLoading);
  const lastGcReport = useAppSelector((s) => s.lastGcReport);
  const lastScrubReport = useAppSelector((s) => s.lastScrubReport);
  const trajectoryConfig = useAppSelector((s) => s.trajectoryConfig);
  const trajectoryStats = useAppSelector((s) => s.trajectoryStats);
  const desktopPreferences = useAppSelector((s) => s.desktopPreferences);
  const updateCheckResult = useAppSelector((s) => s.updateCheckResult);

  const runDiagnostics = useAppSelector((s) => s.runDiagnostics);
  const runStorageGc = useAppSelector((s) => s.runStorageGc);
  const runSecretScrub = useAppSelector((s) => s.runSecretScrub);
  const pruneOrphanWorktrees = useAppSelector((s) => s.pruneOrphanWorktrees);
  const loadTrajectoryTelemetry = useAppSelector((s) => s.loadTrajectoryTelemetry);
  const updateTrajectoryConfig = useAppSelector((s) => s.updateTrajectoryConfig);
  const exportTrajectoriesJsonl = useAppSelector((s) => s.exportTrajectoriesJsonl);
  const clearTrajectories = useAppSelector((s) => s.clearTrajectories);
  const loadDesktopPreferences = useAppSelector((s) => s.loadDesktopPreferences);
  const updateDesktopPreferences = useAppSelector((s) => s.updateDesktopPreferences);
  const checkForUpdates = useAppSelector((s) => s.checkForUpdates);

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [shortcutDraft, setShortcutDraft] = useState("");
  const [shortcutFeedback, setShortcutFeedback] = useState<string | null>(null);
  const [trajectoryFeedback, setTrajectoryFeedback] = useState<string | null>(null);
  const latestPrefsRef = useRef<DesktopPreferences_Serialize>({
    notificationsEnabled: true,
    trayEnabled: false,
    quickLauncherShortcut: null,
  });
  const latestTrajectoryRef = useRef({ enabled: true, retentionDays: 30 });

  if (desktopPreferences) {
    latestPrefsRef.current = desktopPreferences;
  }

  useEffect(() => {
    if (trajectoryConfig) {
      latestTrajectoryRef.current = trajectoryConfig;
    }
  }, [trajectoryConfig]);

  useEffect(() => {
    setShortcutDraft(desktopPreferences?.quickLauncherShortcut ?? "");
  }, [desktopPreferences?.quickLauncherShortcut]);

  useEffect(() => {
    void runDiagnostics(activeProjectId).catch(() => {});
    void loadDesktopPreferences().catch(() => {});
    void loadTrajectoryTelemetry().catch(() => {});
  }, [activeProjectId, loadDesktopPreferences, loadTrajectoryTelemetry, runDiagnostics]);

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

  const handleTogglePreference = async (field: "notificationsEnabled" | "trayEnabled") => {
    const next: DesktopPreferences_Serialize = {
      ...latestPrefsRef.current,
      [field]: !latestPrefsRef.current[field],
    };
    latestPrefsRef.current = next;
    setBusyKey(`pref:${field}`);
    setLocalError(null);
    try {
      await updateDesktopPreferences(next);
    } catch (err) {
      setLocalError(formatError(err));
      void loadDesktopPreferences().catch(() => {});
    } finally {
      setBusyKey(null);
    }
  };

  const handleSaveShortcut = async (nextShortcut: string | null) => {
    const trimmed = nextShortcut?.trim() ?? "";
    const normalized = trimmed.length > 0 ? trimmed : null;
    const next: DesktopPreferences_Serialize = {
      ...latestPrefsRef.current,
      quickLauncherShortcut: normalized,
    };
    setBusyKey("pref:shortcut");
    setLocalError(null);
    setShortcutFeedback(null);
    try {
      const updated = await updateDesktopPreferences(next);
      latestPrefsRef.current = updated;
      setShortcutDraft(updated.quickLauncherShortcut ?? "");
      setShortcutFeedback(
        updated.quickLauncherShortcut
          ? `Global shortcut set to ${updated.quickLauncherShortcut}.`
          : "Global shortcut cleared.",
      );
    } catch (err) {
      setLocalError(formatError(err));
      void loadDesktopPreferences().catch(() => {});
    } finally {
      setBusyKey(null);
    }
  };

  const handleCheckUpdates = async () => {
    setBusyKey("updates");
    setLocalError(null);
    try {
      await checkForUpdates();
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
  const notificationsEnabled = desktopPreferences?.notificationsEnabled ?? true;
  const trayEnabled = desktopPreferences?.trayEnabled ?? false;

  return (
    <section data-testid="diagnostics-settings" className="flex flex-col gap-6">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-lg bg-[#241316] px-3 py-2 text-xs text-[#fca5a5]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Activity className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
              System Health Checks
            </h4>
            {diagnosticsReport && (
              <span className="font-mono text-[10.5px] text-[#71717A]">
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
          <p className="py-3 text-xs text-[#71717A]">
            {diagnosticsLoading ? "Running diagnostics..." : "No diagnostics data loaded yet."}
          </p>
        ) : (
          <div className="divide-y divide-white/[0.06]">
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
                      <Badge className={meta.className}>
                        <StatusIcon className="h-2.5 w-2.5" strokeWidth={2} />
                        <span>{meta.label}</span>
                      </Badge>
                      <span className="text-[13px] font-medium text-[#FAFAFA]">{check.title}</span>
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
                        <span className="font-mono text-[10.5px] text-[#fcd34d]">
                          {check.actionHint}
                        </span>
                      )}
                    </div>
                  </div>
                  <p className="text-xs text-[#A1A1AA]">{check.summary}</p>
                  {check.details.length > 0 && (
                    <ul className="mt-1 flex flex-col gap-0.5 border-l border-white/[0.08] pl-3 font-mono text-[11px] text-[#71717A]">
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

      <div className="grid grid-cols-1 gap-6 border-t border-white/[0.06] pt-6 sm:grid-cols-2">
        <div className="flex flex-col justify-between gap-3 rounded-xl bg-white/[0.025] p-4">
          <div className="flex flex-col gap-2.5">
            <div className="flex items-center gap-2">
              <HardDrive className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
              <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                Storage &amp; GC
              </h4>
            </div>

            <dl className="grid grid-cols-2 gap-y-1.5 text-xs">
              <dt className="font-mono text-[#71717A]">seri.db</dt>
              <dd className="text-right font-mono text-[#E4E4E7]">
                {storage ? formatBytes(storage.dbBytes) : "—"}
              </dd>
              <dt className="font-mono text-[#71717A]">artifacts/</dt>
              <dd className="text-right font-mono text-[#E4E4E7]">
                {storage ? formatBytes(storage.artifactsBytes) : "—"}
              </dd>
              <dt className="font-mono text-[#71717A]">checkpoints/blobs/</dt>
              <dd className="text-right font-mono text-[#E4E4E7]">
                {storage ? formatBytes(storage.checkpointsBytes) : "—"}
              </dd>
              <dt className="border-t border-white/[0.06] pt-1.5 font-medium text-[#A1A1AA]">
                Total
              </dt>
              <dd className="border-t border-white/[0.06] pt-1.5 text-right font-mono font-medium text-[#FAFAFA]">
                {storage ? formatBytes(storage.totalBytes) : "—"}
              </dd>
            </dl>

            {lastGcReport && (
              <div
                data-testid="diagnostics-gc-result"
                className="rounded-lg bg-[#102018] px-2.5 py-2 text-[11px] text-[#86efac]"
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

        <div className="flex flex-col justify-between gap-3 rounded-xl bg-white/[0.025] p-4">
          <div className="flex flex-col gap-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <ShieldAlert className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
                <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                  Secret Scrub
                </h4>
              </div>
              {secretScan && (
                <Badge
                  className={
                    secretScan.totalHits > 0
                      ? "bg-[#1f1910] text-[#fcd34d]"
                      : "bg-[#102018] text-[#86efac]"
                  }
                >
                  {secretScan.totalHits} hits
                </Badge>
              )}
            </div>

            <dl className="grid grid-cols-2 gap-y-1.5 text-xs">
              <dt className="text-[#71717A]">DB messages</dt>
              <dd className="text-right font-mono text-[#E4E4E7]">
                {secretScan ? secretScan.dbMessagesAffected : "—"}
              </dd>
              <dt className="text-[#71717A]">DB recaps</dt>
              <dd className="text-right font-mono text-[#E4E4E7]">
                {secretScan ? secretScan.dbRecapsAffected : "—"}
              </dd>
              <dt className="text-[#71717A]">Memory files</dt>
              <dd className="text-right font-mono text-[#E4E4E7]">
                {secretScan ? secretScan.memoryFilesAffected : "—"}
              </dd>
            </dl>

            {lastScrubReport && (
              <div
                data-testid="diagnostics-scrub-result"
                className="rounded-lg bg-[#102018] px-2.5 py-2 text-[11px] text-[#86efac]"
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
        className="flex flex-col gap-3 border-t border-white/[0.06] pt-6"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <DatabaseIcon className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
              Trajectory Telemetry
            </h4>
          </div>
          <span
            data-testid="trajectory-stats-summary"
            className="font-mono text-[11px] text-[#71717A]"
          >
            {trajectoryStats
              ? `${trajectoryStats.sessionCount} session(s) · ${trajectoryStats.eventCount} event(s)`
              : "0 session(s) · 0 event(s)"}
          </span>
        </div>

        <p className="text-[11px] text-[#71717A]">
          Records local, secret-redacted tool/turn metrics (never file bodies) to power offline
          harness policy evolution.
        </p>

        <div className="flex flex-wrap items-center justify-between gap-3 py-1">
          <div className="flex items-center gap-2">
            <button
              type="button"
              data-testid="trajectory-enabled-toggle"
              aria-pressed={trajectoryEnabled}
              disabled={busyKey === "traj:toggle"}
              onClick={() => void handleToggleTrajectory()}
              className={`shrink-0 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                trajectoryEnabled
                  ? "bg-[#102018] text-[#86efac]"
                  : "bg-white/[0.04] text-[#71717A] hover:text-[#FAFAFA]"
              }`}
            >
              {trajectoryEnabled ? "Recording ON" : "Recording OFF"}
            </button>

            <div className="flex items-center gap-1 rounded-md bg-white/[0.03] p-0.5">
              {[7, 14, 30, 90].map((days) => {
                const active = trajectoryRetentionDays === days;
                return (
                  <button
                    key={days}
                    type="button"
                    data-testid={`trajectory-retention-${days}`}
                    disabled={busyKey === `traj:ret:${days}`}
                    onClick={() => void handleSetRetentionDays(days)}
                    className={`rounded px-2 py-0.5 font-mono text-[11px] transition-colors ${
                      active
                        ? "bg-white/[0.1] text-[#FAFAFA]"
                        : "text-[#71717A] hover:text-[#D4D4D8]"
                    }`}
                  >
                    {days}d
                  </button>
                );
              })}
            </div>
          </div>

          <div className="flex items-center gap-2">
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
            <Button
              variant="ghost"
              size="sm"
              data-testid="trajectory-clear-btn"
              disabled={busyKey === "traj:clear" || (trajectoryStats?.eventCount ?? 0) === 0}
              onClick={() => void handleClearTrajectories()}
            >
              <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Clear</span>
            </Button>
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
          <p data-testid="trajectory-feedback" className="text-[11px] text-[#86efac]">
            {trajectoryFeedback}
          </p>
        )}
      </div>

      <div
        data-testid="desktop-polish-card"
        className="flex flex-col gap-3 border-t border-white/[0.06] pt-6"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Monitor className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
              Desktop Polish &amp; Updates
            </h4>
          </div>
          <Badge variant="muted">
            v{updateCheckResult?.currentVersion ?? appInfo?.version ?? "0.1.0"}
          </Badge>
        </div>

        <div className="divide-y divide-white/[0.06]">
          <div className="flex items-center justify-between gap-3 py-3 first:pt-1">
            <div className="flex min-w-0 items-center gap-2.5">
              <Bell className="h-3.5 w-3.5 shrink-0 text-[#71717A]" strokeWidth={1.5} />
              <div className="min-w-0">
                <div className="text-xs font-medium text-[#FAFAFA]">
                  Background OS notifications
                </div>
                <p className="text-[11px] text-[#71717A]">
                  Notify when an unfocused turn, approval gate, or scheduled run needs attention.
                </p>
              </div>
            </div>
            <button
              type="button"
              data-testid="pref-notifications-toggle"
              aria-pressed={notificationsEnabled}
              disabled={busyKey === "pref:notificationsEnabled"}
              onClick={() => void handleTogglePreference("notificationsEnabled")}
              className={`shrink-0 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                notificationsEnabled
                  ? "bg-[#102018] text-[#86efac]"
                  : "bg-white/[0.04] text-[#71717A] hover:text-[#FAFAFA]"
              }`}
            >
              {notificationsEnabled ? "ON" : "OFF"}
            </button>
          </div>

          <div className="flex items-center justify-between gap-3 py-3">
            <div className="flex min-w-0 items-center gap-2.5">
              <Monitor className="h-3.5 w-3.5 shrink-0 text-[#71717A]" strokeWidth={1.5} />
              <div className="min-w-0">
                <div className="text-xs font-medium text-[#FAFAFA]">
                  System tray icon (keep Scheduler alive)
                </div>
                <p className="text-[11px] text-[#71717A]">
                  Keep Seri running in the system tray so scheduled tasks stay active when the
                  window is closed.
                </p>
              </div>
            </div>
            <button
              type="button"
              data-testid="pref-tray-toggle"
              aria-pressed={trayEnabled}
              disabled={busyKey === "pref:trayEnabled"}
              onClick={() => void handleTogglePreference("trayEnabled")}
              className={`shrink-0 rounded-md px-2.5 py-1 text-[11px] font-medium transition-colors ${
                trayEnabled
                  ? "bg-[#102018] text-[#86efac]"
                  : "bg-white/[0.04] text-[#71717A] hover:text-[#FAFAFA]"
              }`}
            >
              {trayEnabled ? "ON" : "OFF"}
            </button>
          </div>

          <div className="flex flex-col gap-2.5 py-3">
            <div className="flex min-w-0 items-center gap-2.5">
              <Keyboard className="h-3.5 w-3.5 shrink-0 text-[#71717A]" strokeWidth={1.5} />
              <div className="min-w-0">
                <div className="text-xs font-medium text-[#FAFAFA]">Quick launcher shortcut</div>
                <p className="text-[11px] text-[#71717A]">
                  Global OS hotkey to reveal and focus Seri from anywhere (e.g. Alt+Space or
                  Ctrl+Shift+Space).
                </p>
              </div>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <div className="min-w-[180px] flex-1">
                <Input
                  value={shortcutDraft}
                  data-testid="pref-shortcut-input"
                  aria-label="Quick launcher shortcut"
                  placeholder="Alt+Space or Ctrl+Shift+Space"
                  disabled={busyKey === "pref:shortcut"}
                  onChange={(event) => setShortcutDraft(event.target.value)}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      void handleSaveShortcut(shortcutDraft);
                    }
                  }}
                  className="font-mono text-xs"
                />
              </div>
              <Button
                variant="secondary"
                size="sm"
                data-testid="pref-shortcut-save"
                disabled={busyKey === "pref:shortcut"}
                onClick={() => void handleSaveShortcut(shortcutDraft)}
              >
                <span>{busyKey === "pref:shortcut" ? "Saving..." : "Save"}</span>
              </Button>
              {(shortcutDraft.trim().length > 0 || desktopPreferences?.quickLauncherShortcut) && (
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid="pref-shortcut-clear"
                  disabled={busyKey === "pref:shortcut"}
                  onClick={() => void handleSaveShortcut(null)}
                >
                  <span>Clear</span>
                </Button>
              )}
            </div>

            {shortcutFeedback && (
              <p data-testid="pref-shortcut-feedback" className="text-[11px] text-[#86efac]">
                {shortcutFeedback}
              </p>
            )}
          </div>

          <div className="flex flex-wrap items-center justify-between gap-3 pt-3">
            <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
              {updateCheckResult ? (
                <>
                  <Badge className={updateStatusMeta(updateCheckResult.status).className}>
                    {updateStatusMeta(updateCheckResult.status).label}
                  </Badge>
                  {updateCheckResult.latestVersion &&
                    updateCheckResult.latestVersion !== updateCheckResult.currentVersion && (
                      <span className="font-mono text-[11px] text-[#FAFAFA]">
                        v{updateCheckResult.currentVersion} → v{updateCheckResult.latestVersion}
                      </span>
                    )}
                  {updateCheckResult.notes && (
                    <span className="text-[11px] text-[#A1A1AA]">{updateCheckResult.notes}</span>
                  )}
                </>
              ) : (
                <span className="text-[11px] text-[#71717A]">
                  Signed updates via GitHub Releases (Tauri Updater).
                </span>
              )}
            </div>

            <Button
              variant="secondary"
              size="sm"
              data-testid="check-updates-btn"
              disabled={busyKey === "updates"}
              onClick={() => void handleCheckUpdates()}
            >
              <Download className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Check for Updates</span>
            </Button>
          </div>
        </div>
      </div>
    </section>
  );
}
