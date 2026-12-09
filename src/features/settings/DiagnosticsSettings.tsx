import {
  Activity,
  AlertCircle,
  AlertTriangle,
  Bell,
  CheckCircle2,
  Download,
  HardDrive,
  Info,
  Keyboard,
  Monitor,
  RefreshCw,
  ShieldAlert,
  Sparkles,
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
        className: "border-[#254434] bg-[#102018] text-[#86efac]",
        Icon: CheckCircle2,
      };
    case "warn":
      return {
        label: "warn",
        className: "border-[#5b4b31] bg-[#1a1611] text-[#fcd34d]",
        Icon: AlertTriangle,
      };
    case "fail":
      return {
        label: "fail",
        className: "border-[#3f2226] bg-[#1a1113] text-[#fca5a5]",
        Icon: XCircle,
      };
    case "info":
      return {
        label: "info",
        className: "border-[#2c3a5e] bg-[#162038] text-[#93c5fd]",
        Icon: Info,
      };
  }
}

function updateStatusMeta(status: UpdateStatusKind): { label: string; className: string } {
  switch (status) {
    case "up-to-date":
      return {
        label: "Up to date",
        className: "border-[#254434] bg-[#102018] text-[#86efac]",
      };
    case "available":
      return {
        label: "Update available",
        className: "border-[#2c3a5e] bg-[#162038] text-[#93c5fd]",
      };
    case "unconfigured":
      return {
        label: "Not configured",
        className:
          "border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-muted)]",
      };
    case "error":
      return {
        label: "Check failed",
        className: "border-[#3f2226] bg-[#1a1113] text-[#fca5a5]",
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
  const desktopPreferences = useAppSelector((s) => s.desktopPreferences);
  const updateCheckResult = useAppSelector((s) => s.updateCheckResult);

  const runDiagnostics = useAppSelector((s) => s.runDiagnostics);
  const runStorageGc = useAppSelector((s) => s.runStorageGc);
  const runSecretScrub = useAppSelector((s) => s.runSecretScrub);
  const loadDesktopPreferences = useAppSelector((s) => s.loadDesktopPreferences);
  const updateDesktopPreferences = useAppSelector((s) => s.updateDesktopPreferences);
  const checkForUpdates = useAppSelector((s) => s.checkForUpdates);

  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);
  const [shortcutDraft, setShortcutDraft] = useState("");
  const [shortcutFeedback, setShortcutFeedback] = useState<string | null>(null);
  const latestPrefsRef = useRef<DesktopPreferences_Serialize>({
    notificationsEnabled: true,
    trayEnabled: false,
    quickLauncherShortcut: null,
  });

  if (desktopPreferences) {
    latestPrefsRef.current = desktopPreferences;
  }

  useEffect(() => {
    setShortcutDraft(desktopPreferences?.quickLauncherShortcut ?? "");
  }, [desktopPreferences?.quickLauncherShortcut]);

  useEffect(() => {
    void runDiagnostics(activeProjectId).catch(() => {});
    void loadDesktopPreferences().catch(() => {});
  }, [activeProjectId, loadDesktopPreferences, runDiagnostics]);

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

  const storage = diagnosticsReport?.storage ?? null;
  const secretScan = diagnosticsReport?.secretScan ?? null;
  const notificationsEnabled = desktopPreferences?.notificationsEnabled ?? true;
  const trayEnabled = desktopPreferences?.trayEnabled ?? false;

  return (
    <section data-testid="diagnostics-settings" className="flex flex-col gap-6">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-lg border border-[#3f2226] bg-[#1a1113] px-3 py-2 text-xs text-[#fca5a5]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Activity className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
            <h4 className="text-xs font-medium text-[var(--text-primary)]">System Health Checks</h4>
            {diagnosticsReport && (
              <span className="font-mono text-[10px] text-[var(--text-muted)]">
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
          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-5 text-center text-xs text-[var(--text-muted)]">
            {diagnosticsLoading ? "Running diagnostics..." : "No diagnostics data loaded yet."}
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            {diagnosticsReport.checks.map((check) => {
              const meta = statusBadgeMeta(check.status);
              const StatusIcon = meta.Icon;
              return (
                <article
                  key={check.id}
                  data-testid={`diagnostic-check-${check.id}`}
                  className="flex flex-col gap-1.5 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-3.5"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <Badge className={meta.className}>
                        <StatusIcon className="h-2.5 w-2.5" strokeWidth={2} />
                        <span>{meta.label}</span>
                      </Badge>
                      <span className="text-xs font-medium text-[var(--text-primary)]">
                        {check.title}
                      </span>
                    </div>
                    {check.actionHint && (
                      <span className="font-mono text-[10px] text-[#fcd34d]">
                        {check.actionHint}
                      </span>
                    )}
                  </div>
                  <p className="text-xs text-[var(--text-secondary)]">{check.summary}</p>
                  {check.details.length > 0 && (
                    <ul className="mt-1 flex flex-col gap-0.5 border-t border-[var(--border-hairline)] pt-1.5 font-mono text-[11px] text-[var(--text-muted)]">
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

      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        <div className="flex flex-col justify-between gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4">
          <div className="flex flex-col gap-2.5">
            <div className="flex items-center gap-2">
              <HardDrive className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
              <h4 className="text-xs font-medium text-[var(--text-primary)]">Storage &amp; GC</h4>
            </div>

            <dl className="grid grid-cols-2 gap-y-1.5 text-xs">
              <dt className="font-mono text-[var(--text-muted)]">seri.db</dt>
              <dd className="text-right font-mono text-[var(--text-primary)]">
                {storage ? formatBytes(storage.dbBytes) : "—"}
              </dd>
              <dt className="font-mono text-[var(--text-muted)]">artifacts/</dt>
              <dd className="text-right font-mono text-[var(--text-primary)]">
                {storage ? formatBytes(storage.artifactsBytes) : "—"}
              </dd>
              <dt className="font-mono text-[var(--text-muted)]">checkpoints/blobs/</dt>
              <dd className="text-right font-mono text-[var(--text-primary)]">
                {storage ? formatBytes(storage.checkpointsBytes) : "—"}
              </dd>
              <dt className="border-t border-[var(--border-hairline)] pt-1.5 font-medium text-[var(--text-secondary)]">
                Total
              </dt>
              <dd className="border-t border-[var(--border-hairline)] pt-1.5 text-right font-mono font-medium text-[var(--text-primary)]">
                {storage ? formatBytes(storage.totalBytes) : "—"}
              </dd>
            </dl>

            {lastGcReport && (
              <div
                data-testid="diagnostics-gc-result"
                className="rounded-lg border border-[#254434] bg-[#102018] px-2.5 py-2 text-[11px] text-[#86efac]"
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

        <div className="flex flex-col justify-between gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4">
          <div className="flex flex-col gap-2.5">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <ShieldAlert
                  className="h-3.5 w-3.5 text-[var(--text-secondary)]"
                  strokeWidth={1.5}
                />
                <h4 className="text-xs font-medium text-[var(--text-primary)]">Secret Scrub</h4>
              </div>
              {secretScan && (
                <Badge
                  className={
                    secretScan.totalHits > 0
                      ? "border-[#5b4b31] bg-[#1a1611] text-[#fcd34d]"
                      : "border-[#254434] bg-[#102018] text-[#86efac]"
                  }
                >
                  {secretScan.totalHits} hits
                </Badge>
              )}
            </div>

            <dl className="grid grid-cols-2 gap-y-1.5 text-xs">
              <dt className="text-[var(--text-muted)]">DB messages</dt>
              <dd className="text-right font-mono text-[var(--text-primary)]">
                {secretScan ? secretScan.dbMessagesAffected : "—"}
              </dd>
              <dt className="text-[var(--text-muted)]">DB recaps</dt>
              <dd className="text-right font-mono text-[var(--text-primary)]">
                {secretScan ? secretScan.dbRecapsAffected : "—"}
              </dd>
              <dt className="text-[var(--text-muted)]">Memory files</dt>
              <dd className="text-right font-mono text-[var(--text-primary)]">
                {secretScan ? secretScan.memoryFilesAffected : "—"}
              </dd>
            </dl>

            {lastScrubReport && (
              <div
                data-testid="diagnostics-scrub-result"
                className="rounded-lg border border-[#254434] bg-[#102018] px-2.5 py-2 text-[11px] text-[#86efac]"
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
        data-testid="desktop-polish-card"
        className="flex flex-col gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Monitor className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
            <h4 className="text-xs font-medium text-[var(--text-primary)]">
              Desktop Polish &amp; Updates
            </h4>
          </div>
          <Badge variant="muted">
            v{updateCheckResult?.currentVersion ?? appInfo?.version ?? "0.1.0"}
          </Badge>
        </div>

        <div className="flex flex-col gap-2">
          <div className="flex items-center justify-between gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2.5">
            <div className="flex min-w-0 items-center gap-2.5">
              <Bell className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" strokeWidth={1.5} />
              <div className="min-w-0">
                <div className="text-xs font-medium text-[var(--text-primary)]">
                  Background OS notifications
                </div>
                <p className="text-[11px] text-[var(--text-muted)]">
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
              className={`shrink-0 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                notificationsEnabled
                  ? "border-[#254434] bg-[#102018] text-[#86efac]"
                  : "border-[var(--border-hairline)] bg-[var(--bg-primary)] text-[var(--text-muted)]"
              }`}
            >
              {notificationsEnabled ? "ON" : "OFF"}
            </button>
          </div>

          <div className="flex items-center justify-between gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2.5">
            <div className="flex min-w-0 items-center gap-2.5">
              <Monitor
                className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                strokeWidth={1.5}
              />
              <div className="min-w-0">
                <div className="text-xs font-medium text-[var(--text-primary)]">
                  System tray icon (keep Scheduler alive)
                </div>
                <p className="text-[11px] text-[var(--text-muted)]">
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
              className={`shrink-0 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                trayEnabled
                  ? "border-[#254434] bg-[#102018] text-[#86efac]"
                  : "border-[var(--border-hairline)] bg-[var(--bg-primary)] text-[var(--text-muted)]"
              }`}
            >
              {trayEnabled ? "ON" : "OFF"}
            </button>
          </div>

          <div className="flex flex-col gap-2.5 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2.5">
            <div className="flex min-w-0 items-center gap-2.5">
              <Keyboard
                className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                strokeWidth={1.5}
              />
              <div className="min-w-0">
                <div className="text-xs font-medium text-[var(--text-primary)]">
                  Quick launcher shortcut
                </div>
                <p className="text-[11px] text-[var(--text-muted)]">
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
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 border-t border-[var(--border-hairline)] pt-3">
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
            {updateCheckResult ? (
              <>
                <Badge className={updateStatusMeta(updateCheckResult.status).className}>
                  {updateStatusMeta(updateCheckResult.status).label}
                </Badge>
                {updateCheckResult.latestVersion &&
                  updateCheckResult.latestVersion !== updateCheckResult.currentVersion && (
                    <span className="font-mono text-[11px] text-[var(--text-primary)]">
                      v{updateCheckResult.currentVersion} → v{updateCheckResult.latestVersion}
                    </span>
                  )}
                {updateCheckResult.notes && (
                  <span className="text-[11px] text-[var(--text-secondary)]">
                    {updateCheckResult.notes}
                  </span>
                )}
              </>
            ) : (
              <span className="text-[11px] text-[var(--text-muted)]">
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
    </section>
  );
}
