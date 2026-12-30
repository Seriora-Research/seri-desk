import { AlertCircle, Check, RefreshCw, Shield, Terminal, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import type { TerminalToolConfig_Deserialize } from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

export function TerminalSettings() {
  const appInfo = useAppSelector((s) => s.appInfo);
  const terminals = useAppSelector((s) => s.terminals);
  const terminalShells = useAppSelector((s) => s.terminalShells);
  const terminalShellsLoading = useAppSelector((s) => s.terminalShellsLoading);
  const terminalConfig = useAppSelector((s) => s.terminalConfig);
  const terminalConfigLoading = useAppSelector((s) => s.terminalConfigLoading);
  const loadTerminalShells = useAppSelector((s) => s.loadTerminalShells);
  const loadTerminalConfig = useAppSelector((s) => s.loadTerminalConfig);
  const updateTerminalConfig = useAppSelector((s) => s.updateTerminalConfig);

  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [customLabel, setCustomLabel] = useState("");
  const [customExe, setCustomExe] = useState("");
  const [customArgs, setCustomArgs] = useState("");
  const [customEditing, setCustomEditing] = useState(false);

  useEffect(() => {
    void loadTerminalConfig().catch((err) => setError(formatError(err)));
    void loadTerminalShells(false).catch((err) => setError(formatError(err)));
  }, [loadTerminalConfig, loadTerminalShells]);

  useEffect(() => {
    if (!customEditing && terminalConfig) {
      setCustomLabel(terminalConfig.customShell?.label ?? "");
      setCustomExe(terminalConfig.customShell?.executable ?? "");
      setCustomArgs(terminalConfig.customShell?.args.join(" ") ?? "");
    }
  }, [customEditing, terminalConfig]);

  const effectiveConfig: TerminalToolConfig_Deserialize = terminalConfig ?? {
    enabled: true,
    defaultShellId: null,
    loadUserProfileForAgent: false,
    allowWslForAgent: false,
    osContainmentEnabled: true,
    customShell: null,
  };

  const commitConfig = async (next: TerminalToolConfig_Deserialize, successMsg?: string) => {
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      await updateTerminalConfig(next);
      if (successMsg) setNotice(successMsg);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleToggle = (
    field: "enabled" | "loadUserProfileForAgent" | "allowWslForAgent" | "osContainmentEnabled",
  ) => {
    if (saving) return;
    void commitConfig({
      ...effectiveConfig,
      [field]: !effectiveConfig[field],
    });
  };

  const handleDefaultShellChange = (value: string) => {
    if (saving) return;
    void commitConfig(
      {
        ...effectiveConfig,
        defaultShellId: value === "" ? null : value,
      },
      value === "" ? "Using automatic OS default shell." : "Updated default terminal shell.",
    );
  };

  const handleSaveCustomShell = async () => {
    const trimmedExe = customExe.trim();
    if (!trimmedExe) {
      await commitConfig(
        {
          ...effectiveConfig,
          customShell: null,
        },
        "Cleared custom shell profile.",
      );
      setCustomEditing(false);
      void loadTerminalShells(true);
      return;
    }
    const parsedArgs = customArgs
      .trim()
      .split(/\s+/)
      .filter((s) => s.length > 0);
    await commitConfig(
      {
        ...effectiveConfig,
        customShell: {
          label: customLabel.trim() || null,
          executable: trimmedExe,
          args: parsedArgs,
        },
      },
      "Saved custom shell profile.",
    );
    setCustomEditing(false);
    void loadTerminalShells(true);
  };

  const showWslToggle =
    appInfo?.platform === "windows" || terminalShells.some((s) => s.family === "wsl");
  const aliveCount = terminals.filter(
    (t) => t.activity.kind !== "exited" && t.activity.kind !== "stopped",
  ).length;
  const busy = saving || terminalConfigLoading || terminalShellsLoading;

  return (
    <div data-testid="terminal-settings" className="flex flex-col gap-6">
      <div className="flex items-center justify-between gap-4">
        <div className="flex flex-wrap items-center gap-2 text-[11.5px] text-[var(--ds-text-muted)]">
          <span data-testid="terminal-detected-summary">
            {terminalShells.length} OS {terminalShells.length === 1 ? "shell" : "shells"} detected
          </span>
          <span>·</span>
          <span data-testid="terminal-active-pty-count">{aliveCount} active PTY</span>
          <InfoTooltip
            label="Native Integrated Terminal"
            text="Runs real OS shells via Windows ConPTY or POSIX PTYs inside Seri. Agent terminals launch cleanly without user dotfiles unless opted in, while manual tabs use your normal shell profile and remain private until explicitly shared."
          />
        </div>

        <Button
          variant="ghost"
          size="sm"
          disabled={busy}
          data-testid="terminal-settings-refresh-btn"
          onClick={() => {
            void loadTerminalShells(true);
            void loadTerminalConfig();
          }}
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${terminalShellsLoading ? "animate-spin" : ""}`}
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
              Enable Native Terminal Tools
            </span>
            <InfoTooltip
              label="Enable Native Terminal"
              text="Allow the agent to open persistent native PTY terminals for dev servers, builds, REPLs, and interactive CLIs."
            />
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={effectiveConfig.enabled}
            aria-label="Enable Native Terminal Tools"
            data-testid="terminal-enabled-toggle"
            disabled={saving}
            onClick={() => handleToggle("enabled")}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-50 ${
              effectiveConfig.enabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                effectiveConfig.enabled ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3 py-3">
          <div className="flex min-w-0 flex-col gap-0.5">
            <label
              htmlFor="terminal-default-shell-select"
              className="text-[13px] font-medium text-[var(--ds-text-primary)]"
            >
              Default Shell Profile
            </label>
            <span className="text-[11.5px] text-[var(--ds-text-muted)]">
              Used when spawning new manual or agent terminal tabs.
            </span>
          </div>
          <select
            id="terminal-default-shell-select"
            data-testid="terminal-default-shell-select"
            value={effectiveConfig.defaultShellId ?? ""}
            disabled={saving}
            onChange={(e) => handleDefaultShellChange(e.target.value)}
            className="ds-input h-8 min-w-[200px] px-2.5 text-[12px]"
          >
            <option value="">Auto (OS default)</option>
            {terminalShells.map((shell) => (
              <option key={shell.id} value={shell.id}>
                {shell.label}
                {shell.isOsDefault ? " (Default)" : ""}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 flex-col gap-0.5">
            <div className="flex items-center gap-1.5">
              <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                Load user shell profile in agent terminals
              </span>
              <InfoTooltip
                label="Clean vs User Shell Profile"
                text="Off by default so agent shells start fast and deterministic without custom prompts or dotfiles breaking command detection. Enable if your projects rely on nvm/pyenv/direnv hooks in your profile."
              />
            </div>
            <span className="text-[11.5px] text-[var(--ds-text-muted)]">
              Manual terminal tabs always load your normal profile.
            </span>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={effectiveConfig.loadUserProfileForAgent}
            aria-label="Load user shell profile in agent terminals"
            data-testid="terminal-load-profile-toggle"
            disabled={saving}
            onClick={() => handleToggle("loadUserProfileForAgent")}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-50 ${
              effectiveConfig.loadUserProfileForAgent
                ? "bg-[var(--ds-accent)]"
                : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                effectiveConfig.loadUserProfileForAgent ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        <div className="flex items-center justify-between gap-4 py-3">
          <div className="flex min-w-0 flex-col gap-0.5">
            <div className="flex items-center gap-1.5">
              <Shield className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]" strokeWidth={1.6} />
              <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                OS-level containment for agent terminals
              </span>
            </div>
            <span className="text-[11.5px] text-[var(--ds-text-muted)]">
              Windows Job Object UI limits · macOS Seatbelt SBPL · Linux Landlock write scoping.
            </span>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={effectiveConfig.osContainmentEnabled}
            aria-label="OS-level containment for agent terminals"
            data-testid="terminal-os-containment-toggle"
            disabled={saving}
            onClick={() => handleToggle("osContainmentEnabled")}
            className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-50 ${
              effectiveConfig.osContainmentEnabled
                ? "bg-[var(--ds-accent)]"
                : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              aria-hidden="true"
              className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                effectiveConfig.osContainmentEnabled ? "translate-x-[16px]" : "translate-x-[2px]"
              }`}
            />
          </button>
        </div>

        {showWslToggle && (
          <div className="flex items-center justify-between gap-4 py-3">
            <div className="flex min-w-0 flex-col gap-0.5">
              <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                Allow agent to launch WSL distros
              </span>
              <span className="text-[11.5px] text-[var(--ds-text-muted)]">
                Manual user tabs can always pick detected WSL distributions from the shell menu.
              </span>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={effectiveConfig.allowWslForAgent}
              aria-label="Allow agent to launch WSL distros"
              data-testid="terminal-allow-wsl-toggle"
              disabled={saving}
              onClick={() => handleToggle("allowWslForAgent")}
              className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors disabled:opacity-50 ${
                effectiveConfig.allowWslForAgent
                  ? "bg-[var(--ds-accent)]"
                  : "bg-[var(--ds-bg-active)]"
              }`}
            >
              <span
                aria-hidden="true"
                className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
                  effectiveConfig.allowWslForAgent ? "translate-x-[16px]" : "translate-x-[2px]"
                }`}
              />
            </button>
          </div>
        )}
      </section>

      {/* Custom shell profile */}
      <section className="flex flex-col gap-2.5">
        <div className="flex items-center justify-between">
          <div>
            <h4 className="text-[12.5px] font-semibold text-[var(--ds-text-primary)]">
              Custom Shell Profile
            </h4>
            <p className="text-[11.5px] text-[var(--ds-text-muted)]">
              Register an additional shell binary (e.g. Nushell, Nix shell, or custom path).
            </p>
          </div>
          {!customEditing && (
            <Button
              variant="ghost"
              size="sm"
              data-testid="terminal-custom-shell-edit-btn"
              onClick={() => setCustomEditing(true)}
            >
              {effectiveConfig.customShell ? "Edit" : "Configure"}
            </Button>
          )}
        </div>

        {customEditing ? (
          <div className="flex flex-col gap-2 rounded-[12px] bg-[var(--ds-bg-surface)] p-3.5">
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <Input
                value={customLabel}
                data-testid="terminal-custom-shell-label"
                aria-label="Custom shell label"
                placeholder="Label (e.g. Nushell)"
                onChange={(e) => setCustomLabel(e.target.value)}
                className="h-8 text-xs"
              />
              <Input
                value={customArgs}
                data-testid="terminal-custom-shell-args"
                aria-label="Custom shell arguments"
                placeholder="Optional args (space-separated)"
                onChange={(e) => setCustomArgs(e.target.value)}
                className="h-8 font-mono text-xs"
              />
            </div>
            <Input
              value={customExe}
              data-testid="terminal-custom-shell-path"
              aria-label="Custom shell executable path"
              placeholder="Absolute path to shell executable"
              onChange={(e) => setCustomExe(e.target.value)}
              className="h-8 font-mono text-xs"
            />
            <div className="flex items-center justify-end gap-2 pt-1">
              {effectiveConfig.customShell && (
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={saving}
                  onClick={() => {
                    setCustomExe("");
                    setCustomLabel("");
                    setCustomArgs("");
                    void commitConfig(
                      { ...effectiveConfig, customShell: null },
                      "Cleared custom shell profile.",
                    ).then(() => {
                      setCustomEditing(false);
                      void loadTerminalShells(true);
                    });
                  }}
                >
                  <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                  Remove
                </Button>
              )}
              <Button variant="ghost" size="sm" onClick={() => setCustomEditing(false)}>
                Cancel
              </Button>
              <Button
                variant="primary"
                size="sm"
                data-testid="terminal-custom-shell-save-btn"
                disabled={saving}
                onClick={() => void handleSaveCustomShell()}
              >
                Save
              </Button>
            </div>
          </div>
        ) : (
          effectiveConfig.customShell && (
            <div className="flex items-center justify-between rounded-[12px] bg-[var(--ds-bg-surface)] px-3.5 py-2.5 text-[12px]">
              <div className="min-w-0">
                <div className="font-medium text-[var(--ds-text-primary)]">
                  {effectiveConfig.customShell.label || "Custom Shell"}
                </div>
                <div className="truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                  {effectiveConfig.customShell.executable}{" "}
                  {(effectiveConfig.customShell.args ?? []).join(" ")}
                </div>
              </div>
            </div>
          )
        )}
      </section>

      {/* Detected OS Shells inventory */}
      <section className="flex flex-col gap-2">
        <h4 className="text-[12.5px] font-semibold text-[var(--ds-text-primary)]">
          Detected OS Shells
        </h4>
        <div
          data-testid="terminal-detected-shells-list"
          className="flex flex-col gap-1.5 rounded-[12px] bg-[var(--ds-bg-surface)] p-2"
        >
          {terminalShells.length === 0 ? (
            <div className="px-2 py-3 text-center text-[12px] text-[var(--ds-text-muted)]">
              {terminalShellsLoading ? "Scanning installed shells…" : "No host shells detected."}
            </div>
          ) : (
            terminalShells.map((shell) => (
              <div
                key={shell.id}
                data-testid={`terminal-detected-shell-${shell.id}`}
                className="flex items-center justify-between gap-3 rounded-[8px] bg-[var(--ds-bg-elevated)] px-3 py-2"
              >
                <div className="flex min-w-0 items-center gap-2.5">
                  <Terminal
                    className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
                    strokeWidth={1.6}
                  />
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                        {shell.label}
                      </span>
                      {shell.isOsDefault && <Badge variant="muted">Default</Badge>}
                    </div>
                    <div className="truncate font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      {shell.executable}
                    </div>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  {shell.supportsOsc133 && <Badge variant="muted">OSC 133</Badge>}
                  {shell.supportsCleanMode && <Badge variant="muted">Clean</Badge>}
                </div>
              </div>
            ))
          )}
        </div>
      </section>
    </div>
  );
}
