import { AlertCircle, AlertTriangle, FolderOpen, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { Button, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

function isGitHubPluginSource(raw: string): boolean {
  const trimmed = raw.trim();
  if (/^https:\/\/(www\.)?github\.com\/[^/\s]+\/[^/\s]+/i.test(trimmed)) {
    return true;
  }
  if (
    trimmed.startsWith("/") ||
    trimmed.startsWith(".") ||
    trimmed.startsWith("~") ||
    trimmed.includes("\\") ||
    trimmed.includes(":")
  ) {
    return false;
  }
  return /^[A-Za-z0-9][A-Za-z0-9_.-]*\/[A-Za-z0-9_.-]+(?:@[A-Za-z0-9._/-]+)?$/.test(trimmed);
}

function formatPluginSourceLabel(sourceUrl: string): string {
  return sourceUrl.replace(/^https?:\/\//i, "");
}

export function InstalledPluginsSection() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projects = useAppSelector((s) => s.projects);
  const plugins = useAppSelector((s) => s.plugins);

  const pickFolders = useAppSelector((s) => s.pickFolders);
  const installPluginFromFolder = useAppSelector((s) => s.installPluginFromFolder);
  const installPluginFromGithub = useAppSelector((s) => s.installPluginFromGithub);
  const setPluginEnabled = useAppSelector((s) => s.setPluginEnabled);
  const uninstallPlugin = useAppSelector((s) => s.uninstallPlugin);

  const [installPath, setInstallPath] = useState("");
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0];

  const handleBrowse = async () => {
    setLocalError(null);
    try {
      const picked = await pickFolders();
      if (picked[0]) {
        setInstallPath(picked[0]);
      }
    } catch (err) {
      setLocalError(formatError(err));
    }
  };

  const handleInstall = async (event: FormEvent) => {
    event.preventDefault();
    const trimmed = installPath.trim();
    if (!trimmed) return;
    setBusyKey("install");
    setLocalError(null);
    try {
      if (isGitHubPluginSource(trimmed)) {
        await installPluginFromGithub(trimmed);
      } else {
        await installPluginFromFolder(trimmed);
      }
      setInstallPath("");
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleTogglePlugin = async (pluginId: string, scopeKey: string, enabled: boolean) => {
    const key = `${pluginId}:${scopeKey}`;
    setBusyKey(key);
    setLocalError(null);
    try {
      await setPluginEnabled(pluginId, scopeKey, enabled);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleUninstall = async (pluginId: string) => {
    setBusyKey(`uninstall:${pluginId}`);
    setLocalError(null);
    try {
      await uninstallPlugin(pluginId);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <div className="flex flex-col gap-3">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex items-center justify-between gap-2">
        <div className="flex items-baseline gap-2">
          <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
            Plugins
          </h4>
          <span className="text-[11px] text-[var(--ds-text-muted)]">{plugins.length}</span>
        </div>
        <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
          Scope: {activeProject?.name ?? activeProjectId}
        </span>
      </div>

      <form onSubmit={(e) => void handleInstall(e)} className="flex flex-wrap items-center gap-2">
        <Input
          value={installPath}
          data-testid="plugin-install-path"
          aria-label="Plugin folder or GitHub repository"
          placeholder="Local folder or GitHub repo (owner/repo or https://github.com/...)"
          disabled={busyKey === "install"}
          onChange={(e) => setInstallPath(e.target.value)}
          className="h-8 min-w-[200px] flex-1 font-mono text-xs"
        />
        <Button
          variant="secondary"
          size="sm"
          type="button"
          disabled={busyKey === "install"}
          onClick={() => void handleBrowse()}
        >
          <FolderOpen className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Browse</span>
        </Button>
        <Button
          variant="primary"
          size="sm"
          type="submit"
          data-testid="plugin-install-submit"
          disabled={busyKey === "install" || installPath.trim().length === 0}
        >
          <span>{busyKey === "install" ? "Installing…" : "Install"}</span>
        </Button>
      </form>

      {plugins.length === 0 ? (
        <p className="py-2 text-xs text-[var(--ds-text-muted)]">No plugins installed yet.</p>
      ) : (
        <div className="divide-y divide-[var(--ds-border-color)]">
          {plugins.map((plugin) => {
            const effectiveProjectEnabled = plugin.projectEnabled ?? plugin.globalEnabled;
            const projectScopeKey = `project:${activeProjectId}`;
            return (
              <article
                key={plugin.id}
                data-testid={`plugin-card-${plugin.id}`}
                className="flex flex-col gap-2 py-3 first:pt-1 last:pb-1"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-[200px] flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-[13px] font-semibold text-[var(--ds-text-primary)]">
                        {plugin.name}
                      </span>
                      <span className="font-mono text-[11px] text-[var(--ds-text-muted)]">
                        v{plugin.version}
                      </span>
                      {plugin.requiresTrustReview && (
                        <span
                          data-testid={`plugin-trust-warning-${plugin.id}`}
                          className="inline-flex items-center gap-1 text-[11px] text-[var(--ds-warning-text)]"
                        >
                          <AlertTriangle className="h-3 w-3" strokeWidth={1.75} />
                          <span>Trust review</span>
                        </span>
                      )}
                    </div>
                    {plugin.description && (
                      <p className="mt-0.5 text-xs text-[var(--ds-text-secondary)]">
                        {plugin.description}
                      </p>
                    )}
                    <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-[var(--ds-text-muted)]">
                      <span>{plugin.skillCount} skills</span>
                      <span>· {plugin.ruleCount} rules</span>
                      <span>· {plugin.agentCount} agents</span>
                      <span>· {plugin.mcpServerCount} mcp</span>
                      {plugin.hasHooks && <span>· hooks</span>}
                      {plugin.sourceUrl && (
                        <span
                          data-testid={`plugin-source-${plugin.id}`}
                          title={plugin.sourceUrl}
                          className="truncate font-mono text-[var(--ds-text-muted)]"
                        >
                          · {formatPluginSourceLabel(plugin.sourceUrl)}
                        </span>
                      )}
                    </div>
                  </div>

                  <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
                    <button
                      type="button"
                      data-testid={`plugin-toggle-global-${plugin.id}`}
                      aria-pressed={plugin.globalEnabled}
                      disabled={busyKey === `${plugin.id}:global`}
                      onClick={() =>
                        void handleTogglePlugin(plugin.id, "global", !plugin.globalEnabled)
                      }
                      className={`ds-focus-ring rounded-[6px] px-2 py-1 text-[11px] font-medium transition-colors ${
                        plugin.globalEnabled
                          ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                          : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      Global: {plugin.globalEnabled ? "ON" : "OFF"}
                    </button>

                    <button
                      type="button"
                      data-testid={`plugin-toggle-project-${plugin.id}`}
                      aria-pressed={effectiveProjectEnabled}
                      disabled={busyKey === `${plugin.id}:${projectScopeKey}`}
                      onClick={() =>
                        void handleTogglePlugin(
                          plugin.id,
                          projectScopeKey,
                          !effectiveProjectEnabled,
                        )
                      }
                      className={`ds-focus-ring rounded-[6px] px-2 py-1 text-[11px] font-medium transition-colors ${
                        effectiveProjectEnabled
                          ? "bg-[var(--ds-accent-soft)] text-[var(--ds-accent)]"
                          : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      Project: {effectiveProjectEnabled ? "ON" : "OFF"}
                    </button>

                    <InlineConfirm
                      warning="Removes plugin files."
                      confirmLabel="Uninstall"
                      confirmAriaLabel={`Confirm uninstall ${plugin.name}`}
                      confirmTestId={`confirm-plugin-uninstall-${plugin.id}`}
                      busy={busyKey === `uninstall:${plugin.id}`}
                      onConfirm={() => handleUninstall(plugin.id)}
                    >
                      {({ arm, disabled }) => (
                        <button
                          type="button"
                          data-testid={`plugin-uninstall-${plugin.id}`}
                          aria-label={`Uninstall ${plugin.name}`}
                          disabled={disabled}
                          onClick={arm}
                          className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
                        >
                          <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                        </button>
                      )}
                    </InlineConfirm>
                  </div>
                </div>
              </article>
            );
          })}
        </div>
      )}
    </div>
  );
}
