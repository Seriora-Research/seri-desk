import { AlertCircle, ArrowRight, Bell, Clock, Monitor, Power, Zap } from "lucide-react";
import { useEffect, useState } from "react";
import { Badge, Button } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

export function AutomationsSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const schedules = useAppSelector((s) => s.schedules);
  const reflexes = useAppSelector((s) => s.reflexes);
  const reflexSuggestions = useAppSelector((s) => s.reflexSuggestions);
  const desktopPreferences = useAppSelector((s) => s.desktopPreferences);

  const loadSchedules = useAppSelector((s) => s.loadSchedules);
  const loadReflexes = useAppSelector((s) => s.loadReflexes);
  const loadReflexSuggestions = useAppSelector((s) => s.loadReflexSuggestions);
  const loadDesktopPreferences = useAppSelector((s) => s.loadDesktopPreferences);
  const updateDesktopPreferences = useAppSelector((s) => s.updateDesktopPreferences);
  const openAutomationsHub = useAppSelector((s) => s.openAutomationsHub);
  const openReflexes = useAppSelector((s) => s.openReflexes);
  const closeSettings = useAppSelector((s) => s.closeSettings);

  const [savingPref, setSavingPref] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    void loadSchedules(null);
    void loadReflexes(activeProjectId);
    void loadReflexSuggestions(activeProjectId);
    void loadDesktopPreferences().catch(() => {});
  }, [activeProjectId, loadDesktopPreferences, loadReflexes, loadReflexSuggestions, loadSchedules]);

  const activeCount = schedules.filter((s) => s.enabled).length;
  const trayEnabled = desktopPreferences?.trayEnabled ?? true;
  const autostartEnabled = desktopPreferences?.autostartEnabled ?? true;
  const notificationsEnabled = desktopPreferences?.notificationsEnabled ?? true;

  const handleTogglePref = async (
    key: "trayEnabled" | "autostartEnabled" | "notificationsEnabled",
    nextValue: boolean,
  ) => {
    setSavingPref(key);
    setLocalError(null);
    try {
      await updateDesktopPreferences({
        notificationsEnabled: key === "notificationsEnabled" ? nextValue : notificationsEnabled,
        trayEnabled: key === "trayEnabled" ? nextValue : trayEnabled,
        autostartEnabled: key === "autostartEnabled" ? nextValue : autostartEnabled,
        quickLauncherShortcut: desktopPreferences?.quickLauncherShortcut ?? null,
        autoUpdateOnStartup: desktopPreferences?.autoUpdateOnStartup ?? true,
        autoResumeInterruptedTasks: desktopPreferences?.autoResumeInterruptedTasks ?? true,
      });
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setSavingPref(null);
    }
  };

  return (
    <section data-testid="automations-settings" className="flex flex-col gap-5">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      {/* Primary Hub Launcher */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-4">
        <div className="flex min-w-0 items-start gap-3">
          <div className="mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]">
            <Clock className="h-4 w-4" strokeWidth={1.6} />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-[13.5px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                Automations Hub
              </span>
              <Badge variant="subtle">{schedules.length} total</Badge>
              {activeCount > 0 && (
                <Badge dotColor="var(--ds-status-green-mid)">{activeCount} active</Badge>
              )}
            </div>
            <p className="mt-0.5 text-[12px] text-[var(--ds-text-secondary)]">
              Create automations in plain language, browse starter templates, test previews, and
              read reports from the main sidebar.
            </p>
          </div>
        </div>
        <Button
          variant="primary"
          size="sm"
          data-testid="settings-open-automations-hub-btn"
          onClick={() => {
            closeSettings();
            openAutomationsHub();
          }}
        >
          <span>Open Automations Hub</span>
          <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.7} />
        </Button>
      </div>

      {/* Background Execution Preferences */}
      <div className="flex flex-col divide-y divide-[var(--ds-border-color)] rounded-[12px] bg-[var(--ds-bg-surface)]">
        <div className="px-4 py-3">
          <h4 className="text-[12.5px] font-semibold text-[var(--ds-text-primary)]">
            Background execution
          </h4>
          <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
            Control how Seri stays ready to run your scheduled automations on this device.
          </p>
        </div>

        <div className="flex items-center justify-between gap-4 px-4 py-3">
          <div className="flex min-w-0 items-start gap-2.5">
            <Monitor
              className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                Keep running in system tray
              </div>
              <div className="text-[11.5px] text-[var(--ds-text-secondary)]">
                Closing the window minimizes Seri to the tray so automations keep firing on time.
              </div>
            </div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={trayEnabled}
            data-testid="automations-pref-tray-switch"
            disabled={savingPref !== null}
            onClick={() => void handleTogglePref("trayEnabled", !trayEnabled)}
            className={`ds-focus-ring relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-50 ${
              trayEnabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                trayEnabled ? "translate-x-4.5" : "translate-x-0.5"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 px-4 py-3">
          <div className="flex min-w-0 items-start gap-2.5">
            <Power
              className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                Launch Seri automatically at login
              </div>
              <div className="text-[11.5px] text-[var(--ds-text-secondary)]">
                Starts quietly in the background after you reboot so morning digests never miss.
              </div>
            </div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={autostartEnabled}
            data-testid="automations-pref-autostart-switch"
            disabled={savingPref !== null}
            onClick={() => void handleTogglePref("autostartEnabled", !autostartEnabled)}
            className={`ds-focus-ring relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-50 ${
              autostartEnabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                autostartEnabled ? "translate-x-4.5" : "translate-x-0.5"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 px-4 py-3">
          <div className="flex min-w-0 items-start gap-2.5">
            <Bell
              className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
            <div className="min-w-0">
              <div className="text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                Desktop notifications
              </div>
              <div className="text-[11.5px] text-[var(--ds-text-secondary)]">
                Show native notifications when an automation completes with actionable findings.
              </div>
            </div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={notificationsEnabled}
            data-testid="automations-pref-notifications-switch"
            disabled={savingPref !== null}
            onClick={() => void handleTogglePref("notificationsEnabled", !notificationsEnabled)}
            className={`ds-focus-ring relative inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-50 ${
              notificationsEnabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                notificationsEnabled ? "translate-x-4.5" : "translate-x-0.5"
              }`}
            />
          </button>
        </div>
      </div>

      {/* Advanced: Compiled Reflexes */}
      <div
        data-testid="automations-reflexes-card"
        className="flex flex-wrap items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-3.5"
      >
        <div className="flex min-w-0 items-center gap-2.5">
          <Zap className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                Compiled Reflexes
              </span>
              <Badge variant="muted">0-token · Advanced</Badge>
              {reflexes.length > 0 && <Badge variant="subtle">{reflexes.length} saved</Badge>}
              {reflexSuggestions.length > 0 && (
                <Badge
                  variant="subtle"
                  data-testid="automations-reflex-suggestions-badge"
                  dotColor="var(--ds-status-orange)"
                >
                  {reflexSuggestions.length} detected
                </Badge>
              )}
            </div>
            <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
              Run deterministic compiled procedures locally without spending tokens.
            </p>
          </div>
        </div>
        <Button
          variant="secondary"
          size="sm"
          data-testid="automations-open-reflexes-btn"
          onClick={() => {
            closeSettings();
            openReflexes();
          }}
        >
          <Zap className="h-3 w-3" strokeWidth={1.6} />
          <span>Manage Reflexes</span>
        </Button>
      </div>
    </section>
  );
}
