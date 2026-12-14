import {
  Activity,
  AlertCircle,
  AlertTriangle,
  Bell,
  CheckCircle2,
  Database as DatabaseIcon,
  Download,
  ExternalLink,
  HardDrive,
  Info,
  Keyboard,
  Loader2,
  Monitor,
  Moon,
  RefreshCw,
  RotateCw,
  ShieldAlert,
  Sparkles,
  Sun,
  Trash2,
  XCircle,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type {
  DesktopPreferences_Serialize,
  DiagnosticStatus,
  UpdateStatusKind,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { type ThemePreference, useTheme } from "../../lib/theme";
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

const RELEASES_TAG_BASE_URL = "https://github.com/Seriora-Research/seri-desk/releases/tag";

function releaseNotesUrl(version: string): string {
  const tag = version.startsWith("v") ? version : `v${version}`;
  return `${RELEASES_TAG_BASE_URL}/${encodeURIComponent(tag)}`;
}

function updateStatusMeta(status: UpdateStatusKind): {
  label: string;
  dotColor?: string;
  variant?: "default" | "muted" | "subtle";
} {
  switch (status) {
    case "up-to-date":
      return {
        label: "Up to date",
        dotColor: "var(--ds-status-green-mid)",
      };
    case "available":
      return {
        label: "New version",
        dotColor: "var(--ds-accent)",
      };
    case "unconfigured":
      return {
        label: "Not configured",
        variant: "muted",
      };
    case "error":
      return {
        label: "Check failed",
        dotColor: "var(--ds-status-red)",
      };
  }
}

const APPEARANCE_OPTIONS: readonly {
  id: ThemePreference;
  label: string;
  Icon: typeof Sun;
}[] = [
  { id: "light", label: "Light", Icon: Sun },
  { id: "dark", label: "Dark", Icon: Moon },
  { id: "system", label: "System", Icon: Monitor },
];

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
  const updateProgress = useAppSelector((s) => s.updateProgress);
  const updateInstalling = useAppSelector((s) => s.updateInstalling);
  const updateInstalledVersion = useAppSelector((s) => s.updateInstalledVersion);
  const updateInstallError = useAppSelector((s) => s.updateInstallError);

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
  const installAvailableUpdate = useAppSelector((s) => s.installAvailableUpdate);
  const relaunchApp = useAppSelector((s) => s.relaunchApp);
  const { preference: themePreference, setPreference: setThemePreference } = useTheme();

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
  const isUpdating =
    updateInstalling ||
    updateProgress?.stage === "downloading" ||
    updateProgress?.stage === "installing";
  const updateProgressPercent =
    updateProgress?.stage === "downloading" ? (updateProgress.percent ?? null) : null;
  const isInstallingStage = updateProgress?.stage === "installing";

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
          <p
            data-testid="trajectory-feedback"
            className="text-[11px] text-[var(--ds-success-text)]"
          >
            {trajectoryFeedback}
          </p>
        )}
      </div>

      <div
        data-testid="desktop-polish-card"
        className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Monitor className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Desktop Polish &amp; Updates
            </h4>
          </div>
          <div className="flex items-center gap-1.5">
            {updateInstalledVersion ? (
              <Badge
                data-testid="updates-header-new-badge"
                dotColor="var(--ds-status-green-mid)"
                className="bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
              >
                Ready to update
              </Badge>
            ) : (
              updateCheckResult?.status === "available" && (
                <Badge
                  data-testid="updates-header-new-badge"
                  dotColor="var(--ds-accent)"
                  className="bg-[var(--ds-accent-soft)] text-[var(--ds-accent)]"
                >
                  New version
                </Badge>
              )
            )}
            <Badge variant="muted">
              v{updateCheckResult?.currentVersion ?? appInfo?.version ?? "0.1.0"}
            </Badge>
          </div>
        </div>

        <div className="divide-y divide-[var(--ds-border-color)]">
          <div className="flex flex-wrap items-center justify-between gap-3 py-3 first:pt-1">
            <div className="flex min-w-0 items-center gap-2.5">
              <Sun className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
              <div className="text-xs font-medium text-[var(--ds-text-primary)]">Appearance</div>
            </div>
            <fieldset
              aria-label="Appearance theme"
              className="m-0 inline-flex shrink-0 items-center gap-0.5 rounded-[6px] border-0 bg-[var(--ds-bg-recessed)] p-0.5"
            >
              {APPEARANCE_OPTIONS.map(({ id, label, Icon }) => {
                const active = themePreference === id;
                return (
                  <button
                    key={id}
                    type="button"
                    data-testid={`theme-pref-${id}`}
                    aria-pressed={active}
                    onClick={() => setThemePreference(id)}
                    className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-[11px] transition-colors ${
                      active
                        ? "ds-border-small bg-[var(--ds-bg-elevated)] font-medium text-[var(--ds-text-primary)]"
                        : "font-normal text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                    }`}
                  >
                    <Icon className="h-3 w-3" strokeWidth={1.6} />
                    <span>{label}</span>
                  </button>
                );
              })}
            </fieldset>
          </div>

          <div className="flex items-center justify-between gap-3 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <Bell
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.5}
              />
              <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                Background OS notifications
              </span>
              <InfoTooltip
                label="Background OS notifications"
                text="Notify when an unfocused turn, approval gate, or scheduled run needs attention."
              />
            </div>
            <button
              type="button"
              data-testid="pref-notifications-toggle"
              aria-pressed={notificationsEnabled}
              disabled={busyKey === "pref:notificationsEnabled"}
              onClick={() => void handleTogglePreference("notificationsEnabled")}
              className={`ds-focus-ring shrink-0 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                notificationsEnabled
                  ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                  : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              {notificationsEnabled ? "ON" : "OFF"}
            </button>
          </div>

          <div className="flex items-center justify-between gap-3 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <Monitor
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.5}
              />
              <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                System tray icon
              </span>
              <InfoTooltip
                label="System tray icon"
                text="Keep Seri running in the system tray so scheduled tasks stay active when the window is closed."
              />
            </div>
            <button
              type="button"
              data-testid="pref-tray-toggle"
              aria-pressed={trayEnabled}
              disabled={busyKey === "pref:trayEnabled"}
              onClick={() => void handleTogglePreference("trayEnabled")}
              className={`ds-focus-ring shrink-0 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                trayEnabled
                  ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                  : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              {trayEnabled ? "ON" : "OFF"}
            </button>
          </div>

          <div className="flex flex-col gap-2.5 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <Keyboard
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.5}
              />
              <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                Quick launcher shortcut
              </span>
              <InfoTooltip
                label="Quick launcher shortcut"
                text="Global OS hotkey to reveal and focus Seri from anywhere (e.g. Alt+Space or Ctrl+Shift+Space)."
              />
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
              <p
                data-testid="pref-shortcut-feedback"
                className="text-[11px] text-[var(--ds-success-text)]"
              >
                {shortcutFeedback}
              </p>
            )}
          </div>

          <div className="flex flex-col gap-2.5 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                {updateInstalledVersion ? (
                  <>
                    <Badge
                      data-testid="update-ready-badge"
                      dotColor="var(--ds-status-green-mid)"
                      className="bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                    >
                      Ready to update
                    </Badge>
                    <span className="font-mono text-[11px] text-[var(--ds-text-primary)]">
                      v{updateCheckResult?.currentVersion ?? appInfo?.version ?? "0.1.0"} → v
                      {updateInstalledVersion}
                    </span>
                    <a
                      href={releaseNotesUrl(updateInstalledVersion)}
                      target="_blank"
                      rel="noreferrer noopener"
                      data-testid="update-release-notes-link"
                      className="ds-focus-ring inline-flex items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[11px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <span>Release notes</span>
                      <ExternalLink className="h-2.5 w-2.5" strokeWidth={1.6} />
                    </a>
                  </>
                ) : updateCheckResult ? (
                  (() => {
                    const statusMeta = updateStatusMeta(updateCheckResult.status);
                    const isNewVersion = updateCheckResult.status === "available";
                    const showStatusHint =
                      (updateCheckResult.status === "error" ||
                        updateCheckResult.status === "unconfigured") &&
                      Boolean(updateCheckResult.notes);
                    return (
                      <>
                        <Badge
                          data-testid={isNewVersion ? "update-new-version-badge" : undefined}
                          variant={statusMeta.variant}
                          dotColor={statusMeta.dotColor}
                          className={
                            isNewVersion
                              ? "bg-[var(--ds-accent-soft)] text-[var(--ds-accent)]"
                              : undefined
                          }
                        >
                          {statusMeta.label}
                        </Badge>
                        {updateCheckResult.latestVersion &&
                          updateCheckResult.latestVersion !== updateCheckResult.currentVersion && (
                            <span className="font-mono text-[11px] text-[var(--ds-text-primary)]">
                              v{updateCheckResult.currentVersion} → v
                              {updateCheckResult.latestVersion}
                            </span>
                          )}
                        {isNewVersion && updateCheckResult.latestVersion && (
                          <a
                            href={releaseNotesUrl(updateCheckResult.latestVersion)}
                            target="_blank"
                            rel="noreferrer noopener"
                            data-testid="update-release-notes-link"
                            className="ds-focus-ring inline-flex items-center gap-1 rounded-[6px] px-1.5 py-0.5 text-[11px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                          >
                            <span>Release notes</span>
                            <ExternalLink className="h-2.5 w-2.5" strokeWidth={1.6} />
                          </a>
                        )}
                        {showStatusHint && (
                          <span className="truncate text-[11px] text-[var(--ds-text-muted)]">
                            {updateCheckResult.notes}
                          </span>
                        )}
                      </>
                    );
                  })()
                ) : (
                  <div className="flex items-center gap-1.5">
                    <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                      App updates
                    </span>
                    <InfoTooltip
                      label="App updates"
                      text="Checks GitHub Releases for signed updates and downloads them in the background until you restart."
                    />
                  </div>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {updateInstalledVersion ? (
                  <Button
                    variant="primary"
                    size="sm"
                    data-testid="relaunch-update-btn"
                    onClick={() => void relaunchApp()}
                  >
                    <RotateCw className="h-3.5 w-3.5" strokeWidth={1.5} />
                    <span>Restart to Update</span>
                  </Button>
                ) : (
                  updateCheckResult?.status === "available" && (
                    <Button
                      variant="primary"
                      size="sm"
                      data-testid="install-update-btn"
                      aria-busy={isUpdating}
                      disabled={isUpdating}
                      onClick={() => void installAvailableUpdate()}
                    >
                      <span className="inline-grid place-items-center">
                        <span
                          className={`col-start-1 row-start-1 inline-flex items-center gap-1.5 ${
                            isUpdating ? "invisible" : ""
                          }`}
                        >
                          <Download className="h-3.5 w-3.5" strokeWidth={1.5} />
                          <span>Download Update</span>
                        </span>
                        {isUpdating && (
                          <Loader2
                            aria-hidden="true"
                            className="col-start-1 row-start-1 h-3.5 w-3.5 animate-spin"
                            strokeWidth={1.75}
                          />
                        )}
                      </span>
                    </Button>
                  )
                )}

                <Button
                  variant="secondary"
                  size="sm"
                  data-testid="check-updates-btn"
                  aria-busy={busyKey === "updates"}
                  disabled={busyKey === "updates" || isUpdating}
                  onClick={() => void handleCheckUpdates()}
                >
                  <span className="inline-grid place-items-center">
                    <span
                      className={`col-start-1 row-start-1 inline-flex items-center gap-1.5 ${
                        busyKey === "updates" ? "invisible" : ""
                      }`}
                    >
                      <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.5} />
                      <span>Check for Updates</span>
                    </span>
                    {busyKey === "updates" && (
                      <Loader2
                        data-testid="check-updates-spinner"
                        aria-hidden="true"
                        className="col-start-1 row-start-1 h-3.5 w-3.5 animate-spin"
                        strokeWidth={1.75}
                      />
                    )}
                  </span>
                </Button>
              </div>
            </div>

            {isUpdating && (
              <div
                data-testid="update-progress-bar"
                className="flex flex-col gap-1.5 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2"
              >
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="font-medium text-[var(--ds-text-primary)]">
                    {isInstallingStage
                      ? "Installing update..."
                      : updateProgressPercent != null
                        ? `Downloading ${updateProgressPercent}%`
                        : "Downloading update..."}
                  </span>
                  {updateProgress?.stage === "downloading" &&
                    updateProgress.totalBytes != null &&
                    updateProgress.totalBytes > 0 && (
                      <span className="font-mono text-[10.5px] tabular-nums text-[var(--ds-text-muted)]">
                        {formatBytes(updateProgress.downloadedBytes)} /{" "}
                        {formatBytes(updateProgress.totalBytes)}
                      </span>
                    )}
                </div>
                <div className="h-1 w-full overflow-hidden rounded-full bg-[var(--ds-bg-hover)]">
                  <div
                    className={`h-full rounded-full bg-[var(--ds-accent)] transition-[width] duration-150 ${
                      !isInstallingStage && updateProgressPercent == null
                        ? "w-1/3 animate-pulse"
                        : ""
                    }`}
                    style={
                      isInstallingStage
                        ? { width: "100%" }
                        : updateProgressPercent != null
                          ? { width: `${Math.min(100, Math.max(0, updateProgressPercent))}%` }
                          : undefined
                    }
                  />
                </div>
              </div>
            )}

            {updateInstalledVersion && !isUpdating && (
              <p
                data-testid="update-installed-notice"
                className="text-[11px] text-[var(--ds-success-text)]"
              >
                Version v{updateInstalledVersion} is downloaded and ready. Click Restart to Update.
              </p>
            )}

            {updateInstallError && (
              <div
                role="alert"
                data-testid="update-install-error"
                className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-2.5 py-1.5 text-[11px] text-[var(--ds-danger-text)]"
              >
                <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                <span>{updateInstallError}</span>
              </div>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
