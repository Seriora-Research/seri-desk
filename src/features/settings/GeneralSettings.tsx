import {
  AlertCircle,
  Bell,
  Download,
  ExternalLink,
  Keyboard,
  Loader2,
  Monitor,
  Moon,
  RefreshCw,
  RotateCw,
  Sun,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { DesktopPreferences_Serialize, UpdateStatusKind } from "../../bindings/tauri";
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

export function GeneralSettings() {
  const appInfo = useAppSelector((s) => s.appInfo);
  const desktopPreferences = useAppSelector((s) => s.desktopPreferences);
  const updateCheckResult = useAppSelector((s) => s.updateCheckResult);
  const updateProgress = useAppSelector((s) => s.updateProgress);
  const updateInstalling = useAppSelector((s) => s.updateInstalling);
  const updateInstalledVersion = useAppSelector((s) => s.updateInstalledVersion);
  const updateInstallError = useAppSelector((s) => s.updateInstallError);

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
  const latestPrefsRef = useRef<DesktopPreferences_Serialize>({
    notificationsEnabled: true,
    trayEnabled: true,
    autostartEnabled: true,
    quickLauncherShortcut: null,
    autoUpdateOnStartup: true,
    autoResumeInterruptedTasks: true,
  });

  if (desktopPreferences) {
    latestPrefsRef.current = desktopPreferences;
  }

  useEffect(() => {
    setShortcutDraft(desktopPreferences?.quickLauncherShortcut ?? "");
  }, [desktopPreferences?.quickLauncherShortcut]);

  useEffect(() => {
    void loadDesktopPreferences().catch(() => {});
  }, [loadDesktopPreferences]);

  const handleTogglePreference = async (
    field:
      | "notificationsEnabled"
      | "trayEnabled"
      | "autostartEnabled"
      | "autoUpdateOnStartup"
      | "autoResumeInterruptedTasks",
  ) => {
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

  const notificationsEnabled = desktopPreferences?.notificationsEnabled ?? true;
  const trayEnabled = desktopPreferences?.trayEnabled ?? true;
  const autostartEnabled = desktopPreferences?.autostartEnabled ?? true;
  const autoUpdateOnStartup = desktopPreferences?.autoUpdateOnStartup ?? true;
  const autoResumeInterruptedTasks = desktopPreferences?.autoResumeInterruptedTasks ?? true;
  const isUpdating =
    updateInstalling ||
    updateProgress?.stage === "downloading" ||
    updateProgress?.stage === "installing";
  const updateProgressPercent =
    updateProgress?.stage === "downloading" ? (updateProgress.percent ?? null) : null;
  const isInstallingStage = updateProgress?.stage === "installing";

  return (
    <section data-testid="general-settings" className="flex flex-col gap-6">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div data-testid="desktop-polish-card" className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Monitor className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Appearance &amp; Desktop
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

        <div className="divide-y divide-[var(--ds-border-color)] rounded-[12px] bg-[var(--ds-bg-surface)] px-4">
          <div className="flex flex-wrap items-center justify-between gap-3 py-3">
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

          <div className="flex items-center justify-between gap-3 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <Monitor
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.5}
              />
              <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                Launch at login (background)
              </span>
              <InfoTooltip
                label="Launch at login"
                text="Start Seri minimized in the system tray when you log in so automations run reliably after reboots."
              />
            </div>
            <button
              type="button"
              data-testid="pref-autostart-toggle"
              aria-pressed={autostartEnabled}
              disabled={busyKey === "pref:autostartEnabled"}
              onClick={() => void handleTogglePreference("autostartEnabled")}
              className={`ds-focus-ring shrink-0 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                autostartEnabled
                  ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                  : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              {autostartEnabled ? "ON" : "OFF"}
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

          <div className="flex items-center justify-between gap-3 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <RefreshCw
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.5}
              />
              <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                Auto-update on startup
              </span>
              <InfoTooltip
                label="Auto-update on startup"
                text="Check and install updates automatically in the startup window before opening Seri."
              />
            </div>
            <button
              type="button"
              data-testid="general-auto-update-toggle"
              aria-pressed={autoUpdateOnStartup}
              disabled={busyKey === "pref:autoUpdateOnStartup"}
              onClick={() => void handleTogglePreference("autoUpdateOnStartup")}
              className={`ds-focus-ring shrink-0 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                autoUpdateOnStartup
                  ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                  : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              {autoUpdateOnStartup ? "ON" : "OFF"}
            </button>
          </div>

          <div className="flex items-center justify-between gap-3 py-3">
            <div className="flex min-w-0 items-center gap-2">
              <RefreshCw
                className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                strokeWidth={1.5}
              />
              <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                Auto-resume interrupted tasks
              </span>
              <InfoTooltip
                label="Auto-resume interrupted tasks"
                text="Automatically resume safe in-flight chats and long tasks after an unexpected shutdown, restart, or update."
              />
            </div>
            <button
              type="button"
              data-testid="general-auto-resume-toggle"
              aria-pressed={autoResumeInterruptedTasks}
              disabled={busyKey === "pref:autoResumeInterruptedTasks"}
              onClick={() => void handleTogglePreference("autoResumeInterruptedTasks")}
              className={`ds-focus-ring shrink-0 rounded-[6px] px-2.5 py-1 text-[11px] font-medium transition-colors ${
                autoResumeInterruptedTasks
                  ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                  : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              {autoResumeInterruptedTasks ? "ON" : "OFF"}
            </button>
          </div>

          <div data-testid="app-updates-row" className="flex flex-col gap-3 py-3">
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
                  <div className="flex min-w-0 items-center gap-2">
                    <Download
                      className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                      strokeWidth={1.5}
                    />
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
                className="mb-1 flex flex-col gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2.5"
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
                className="mb-1 flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-[11px] text-[var(--ds-danger-text)]"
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
