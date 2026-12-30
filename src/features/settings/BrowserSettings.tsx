import { AlertCircle, Check, Globe, RefreshCw, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import type { BrowserKind, BrowserProfileMode } from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

function browserKindLabel(kind: BrowserKind | null): string {
  switch (kind) {
    case "edge":
      return "Microsoft Edge";
    case "chrome":
      return "Google Chrome";
    case "brave":
      return "Brave";
    case "chromium":
      return "Chromium";
    case "custom":
      return "Custom Chromium";
    default:
      return "Chromium Browser";
  }
}

export function BrowserSettings() {
  const browserStatus = useAppSelector((s) => s.browserStatus);
  const browserLoading = useAppSelector((s) => s.browserLoading);
  const refreshBrowserStatus = useAppSelector((s) => s.refreshBrowserStatus);
  const updateBrowserConfig = useAppSelector((s) => s.updateBrowserConfig);
  const clearBrowserProfileData = useAppSelector((s) => s.clearBrowserProfileData);
  const closeSessionBrowser = useAppSelector((s) => s.closeSessionBrowser);

  const [pathEditing, setPathEditing] = useState(false);
  const [pathDraft, setPathDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    void refreshBrowserStatus().catch((err) => {
      setError(formatError(err));
    });
  }, [refreshBrowserStatus]);

  const commitConfig = async (
    next: {
      enabled: boolean;
      headless: boolean;
      allowLocalhost: boolean;
      profileMode: BrowserProfileMode;
      customBinaryPath: string | null;
    },
    successMessage?: string,
  ) => {
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      await updateBrowserConfig(next);
      if (successMessage) {
        setNotice(successMessage);
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleToggle = (field: "enabled" | "headless" | "allowLocalhost" | "persistentProfile") => {
    if (!browserStatus || saving) return;
    const nextProfileMode: BrowserProfileMode =
      field === "persistentProfile"
        ? browserStatus.profileMode === "persistent"
          ? "ephemeral"
          : "persistent"
        : browserStatus.profileMode;
    void commitConfig({
      enabled: field === "enabled" ? !browserStatus.enabled : browserStatus.enabled,
      headless: field === "headless" ? !browserStatus.headless : browserStatus.headless,
      allowLocalhost:
        field === "allowLocalhost" ? !browserStatus.allowLocalhost : browserStatus.allowLocalhost,
      profileMode: nextProfileMode,
      customBinaryPath: browserStatus.customBinaryPath,
    });
  };

  const handleSaveCustomPath = async (value: string | null) => {
    if (!browserStatus || saving) return;
    const trimmed = value?.trim() || null;
    await commitConfig(
      {
        enabled: browserStatus.enabled,
        headless: browserStatus.headless,
        allowLocalhost: browserStatus.allowLocalhost,
        profileMode: browserStatus.profileMode,
        customBinaryPath: trimmed,
      },
      trimmed ? "Saved custom browser path." : "Cleared custom browser path.",
    );
    setPathEditing(false);
  };

  const handleClearProfileData = async () => {
    if (!browserStatus || saving) return;
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      await clearBrowserProfileData();
      setNotice("Cleared saved browser logins and cookies.");
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleCloseSession = async (sessionId: string) => {
    setError(null);
    try {
      await closeSessionBrowser(sessionId);
    } catch (err) {
      setError(formatError(err));
    }
  };

  const activeCount = browserStatus?.activeSessions.length ?? 0;

  return (
    <div data-testid="browser-settings" className="flex flex-col gap-6">
      <div className="flex items-center justify-between gap-4">
        <div className="flex flex-wrap items-center gap-2 text-[11.5px] text-[var(--ds-text-muted)]">
          <span data-testid="browser-detected-summary">
            {browserStatus?.binaryFound
              ? browserKindLabel(browserStatus.browserKind)
              : "No browser detected"}
          </span>
          <span>·</span>
          <span data-testid="browser-active-count">
            {activeCount} running (
            {(browserStatus?.profileMode ?? "persistent") === "persistent"
              ? "persistent profile"
              : "ephemeral profile"}
            )
          </span>
          <InfoTooltip
            label="Native Browser"
            text="Drives your installed Chromium browser via CDP in an isolated Seri profile — never touches your personal browser cookies or passwords. Persistent mode keeps site logins you sign into inside Seri; Ephemeral wipes every session on close."
          />
        </div>

        <Button
          variant="ghost"
          size="sm"
          disabled={browserLoading || saving}
          data-testid="browser-refresh-button"
          onClick={() => void refreshBrowserStatus()}
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${browserLoading ? "animate-spin" : ""}`}
            strokeWidth={1.5}
          />
          Refresh
        </Button>
      </div>

      {error && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-[12px] text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span className="min-w-0 flex-1">{error}</span>
        </div>
      )}

      {notice && (
        <div className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-success-bg)] px-3 py-2 text-[12px] text-[var(--ds-success-text)]">
          <Check className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{notice}</span>
        </div>
      )}

      <section className="divide-y divide-[var(--ds-border-color)] rounded-[12px] bg-[var(--ds-bg-surface)] px-4">
        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Enable Native Browser (CDP)
            </span>
            <InfoTooltip
              label="Enable Native Browser"
              text="Allow the agent to open pages, inspect accessibility trees, click, type, and capture screenshots."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={browserStatus?.enabled ?? true}
            aria-label="Enable Native Browser"
            data-testid="browser-enabled-toggle"
            disabled={!browserStatus || saving}
            onClick={() => handleToggle("enabled")}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-50 ${
              (browserStatus?.enabled ?? true)
                ? "bg-[var(--ds-accent)]"
                : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                (browserStatus?.enabled ?? true) ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 py-3">
          <div className="flex min-w-[180px] items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Keep logins &amp; cookies
            </span>
            <InfoTooltip
              label="Persistent browser profile"
              text="Reuse an isolated Seri browser profile across sessions so sites you sign into stay logged in. Turn off to use a fresh disposable profile every session."
            />
          </div>
          <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
            <InlineConfirm
              warning="Clears logins and cookies."
              confirmLabel="Clear data"
              confirmAriaLabel="Confirm clear browser data"
              confirmTestId="confirm-browser-clear-profile-btn"
              disabled={!browserStatus?.persistentProfileHasData}
              busy={saving}
              onConfirm={handleClearProfileData}
            >
              {({ arm, disabled }) => (
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid="browser-clear-profile-btn"
                  disabled={disabled}
                  onClick={arm}
                >
                  <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                  Clear data
                </Button>
              )}
            </InlineConfirm>
            <button
              type="button"
              role="switch"
              aria-checked={(browserStatus?.profileMode ?? "persistent") === "persistent"}
              aria-label="Keep logins and cookies"
              data-testid="browser-persistent-toggle"
              disabled={!browserStatus?.enabled || saving}
              onClick={() => handleToggle("persistentProfile")}
              className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
                (browserStatus?.profileMode ?? "persistent") === "persistent" &&
                (browserStatus?.enabled ?? true)
                  ? "bg-[var(--ds-accent)]"
                  : "bg-[var(--ds-bg-active)]"
              }`}
            >
              <span
                aria-hidden="true"
                className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                  (browserStatus?.profileMode ?? "persistent") === "persistent" &&
                  (browserStatus?.enabled ?? true)
                    ? "translate-x-[16px]"
                    : "translate-x-[2px]"
                }`}
              />
            </button>
          </div>
        </div>

        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Headless mode
            </span>
            <InfoTooltip
              label="Headless mode"
              text="Run browser sessions silently in the background. Turn off for a visible window when handing off logins or reviews."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={browserStatus?.headless ?? true}
            aria-label="Headless mode"
            data-testid="browser-headless-toggle"
            disabled={!browserStatus?.enabled || saving}
            onClick={() => handleToggle("headless")}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
              (browserStatus?.headless ?? true) && (browserStatus?.enabled ?? true)
                ? "bg-[var(--ds-accent)]"
                : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                (browserStatus?.headless ?? true) && (browserStatus?.enabled ?? true)
                  ? "translate-x-[16px]"
                  : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 items-center gap-1.5">
            <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              Allow localhost URLs
            </span>
            <InfoTooltip
              label="Allow localhost URLs"
              text="Permit navigation to local dev servers (localhost / 127.0.0.1) while cloud metadata and private LAN hosts remain blocked."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={browserStatus?.allowLocalhost ?? true}
            aria-label="Allow localhost URLs"
            data-testid="browser-localhost-toggle"
            disabled={!browserStatus?.enabled || saving}
            onClick={() => handleToggle("allowLocalhost")}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-40 ${
              (browserStatus?.allowLocalhost ?? true) && (browserStatus?.enabled ?? true)
                ? "bg-[var(--ds-accent)]"
                : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                (browserStatus?.allowLocalhost ?? true) && (browserStatus?.enabled ?? true)
                  ? "translate-x-[16px]"
                  : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>
      </section>

      <section className="space-y-2">
        <div className="flex items-center gap-2 text-[11px] font-medium tracking-wider text-[var(--ds-text-muted)] uppercase">
          <Globe className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Browser Runtime</span>
        </div>

        <div className="flex flex-col gap-2 py-2" data-testid="browser-runtime-row">
          <div className="flex items-center justify-between gap-3">
            <div className="min-w-0 flex-1 space-y-0.5">
              <div className="flex items-center gap-2">
                <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                  {browserKindLabel(browserStatus?.browserKind ?? null)}
                </span>
                <Badge
                  variant={browserStatus?.binaryFound ? "default" : "muted"}
                  dotColor={browserStatus?.binaryFound ? "var(--ds-status-green-mid)" : undefined}
                >
                  {browserStatus?.binaryFound ? "Detected" : "Not found"}
                </Badge>
              </div>
              <p className="truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                {browserStatus?.binaryPath
                  ? browserStatus.binaryPath
                  : browserStatus?.customBinaryPath
                    ? `Custom path not found: ${browserStatus.customBinaryPath}`
                    : (browserStatus?.installHint ?? "")}
              </p>
            </div>

            <button
              type="button"
              data-testid="browser-custom-path-btn"
              onClick={() => {
                if (pathEditing) {
                  setPathEditing(false);
                } else {
                  setPathDraft(browserStatus?.customBinaryPath ?? "");
                  setPathEditing(true);
                }
              }}
              className="ds-focus-ring shrink-0 cursor-pointer rounded-[6px] px-2 py-1 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              {pathEditing
                ? "Cancel"
                : browserStatus?.customBinaryPath
                  ? "Edit path"
                  : "Custom path"}
            </button>
          </div>

          {pathEditing && (
            <form
              className="flex items-center gap-2 pt-1"
              onSubmit={(event) => {
                event.preventDefault();
                void handleSaveCustomPath(pathDraft);
              }}
            >
              <Input
                value={pathDraft}
                onChange={(e) => setPathDraft(e.target.value)}
                placeholder="Path to Edge, Chrome, Brave, or Chromium executable"
                data-testid="browser-custom-path-input"
                className="flex-1 font-mono text-[12px]"
              />
              <Button
                type="submit"
                size="sm"
                disabled={saving}
                data-testid="browser-custom-path-save"
              >
                Save
              </Button>
              {browserStatus?.customBinaryPath && (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  disabled={saving}
                  data-testid="browser-custom-path-clear"
                  onClick={() => void handleSaveCustomPath(null)}
                >
                  <X className="h-3.5 w-3.5" strokeWidth={1.5} />
                  Clear
                </Button>
              )}
            </form>
          )}
        </div>
      </section>

      {browserStatus && browserStatus.activeSessions.length > 0 && (
        <section className="space-y-2" data-testid="browser-active-sessions">
          <div className="text-[11px] font-medium tracking-wider text-[var(--ds-text-muted)] uppercase">
            Active Browser Sessions
          </div>
          <div className="divide-y divide-[var(--ds-border-color)]">
            {browserStatus.activeSessions.map((sess) => (
              <div key={sess.sessionId} className="flex items-center justify-between gap-3 py-2.5">
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-2">
                    <span
                      className="h-2 w-2 rounded-full"
                      style={{ backgroundColor: "var(--ds-status-green-mid)" }}
                    />
                    <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                      {sess.title || sess.currentUrl || "Active page"}
                    </span>
                    <span className="text-[11px] text-[var(--ds-text-muted)]">
                      {sess.headless ? "headless" : "visible"}
                    </span>
                  </div>
                  <p className="truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                    {sess.currentUrl}
                  </p>
                </div>
                <Button
                  variant="ghost"
                  size="sm"
                  data-testid={`browser-close-session-${sess.sessionId}`}
                  onClick={() => void handleCloseSession(sess.sessionId)}
                >
                  <X className="h-3.5 w-3.5" strokeWidth={1.5} />
                  Close
                </Button>
              </div>
            ))}
          </div>
        </section>
      )}
    </div>
  );
}
