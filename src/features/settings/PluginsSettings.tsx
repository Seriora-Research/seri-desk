import {
  AlertCircle,
  AlertTriangle,
  Check,
  FileCode2,
  FolderOpen,
  Plug,
  RefreshCw,
  Server,
  ShieldAlert,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import type { HooksTrustStatus, HooksTrustStatusView_Serialize } from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { HookReviewModal } from "./HookReviewModal";

function hookStatusBadge(status: HooksTrustStatus): { label: string; className: string } {
  switch (status) {
    case "trusted":
      return {
        label: "Trusted",
        className: "border-[#254434] bg-[#102018] text-[#86efac]",
      };
    case "modified":
      return {
        label: "Modified",
        className: "border-[#5b4b31] bg-[#1a1611] text-[#fcd34d]",
      };
    case "untrusted":
      return {
        label: "Untrusted",
        className: "border-[#3f2226] bg-[#1a1113] text-[#fca5a5]",
      };
  }
}

function truncateSha(sha: string): string {
  return sha.length > 12 ? `${sha.slice(0, 12)}…` : sha;
}

export function PluginsSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projects = useAppSelector((s) => s.projects);
  const plugins = useAppSelector((s) => s.plugins);
  const pluginsLoading = useAppSelector((s) => s.pluginsLoading);
  const mcpServers = useAppSelector((s) => s.mcpServers);
  const mcpLoading = useAppSelector((s) => s.mcpLoading);
  const projectHooks = useAppSelector((s) => s.projectHooks);
  const hooksLoading = useAppSelector((s) => s.hooksLoading);

  const pickFolders = useAppSelector((s) => s.pickFolders);
  const loadPluginsAndMcp = useAppSelector((s) => s.loadPluginsAndMcp);
  const loadProjectHooks = useAppSelector((s) => s.loadProjectHooks);
  const approveHooksDir = useAppSelector((s) => s.approveHooksDir);
  const revokeHooksDir = useAppSelector((s) => s.revokeHooksDir);
  const installPluginFromFolder = useAppSelector((s) => s.installPluginFromFolder);
  const setPluginEnabled = useAppSelector((s) => s.setPluginEnabled);
  const uninstallPlugin = useAppSelector((s) => s.uninstallPlugin);
  const approveMcpStdioServer = useAppSelector((s) => s.approveMcpStdioServer);
  const refreshMcpServerTools = useAppSelector((s) => s.refreshMcpServerTools);

  const [installPath, setInstallPath] = useState("");
  const [reviewingHook, setReviewingHook] = useState<HooksTrustStatusView_Serialize | null>(null);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0];

  useEffect(() => {
    void loadPluginsAndMcp(activeProjectId);
    void loadProjectHooks(activeProjectId);
  }, [activeProjectId, loadPluginsAndMcp, loadProjectHooks]);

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
      await installPluginFromFolder(trimmed);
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

  const handleApproveStdio = async (serverName: string) => {
    setBusyKey(`mcp-approve:${serverName}`);
    setLocalError(null);
    try {
      await approveMcpStdioServer(activeProjectId, serverName);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleRefreshTools = async (serverName: string) => {
    setBusyKey(`mcp-refresh:${serverName}`);
    setLocalError(null);
    try {
      await refreshMcpServerTools(activeProjectId, serverName);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleApproveHooks = async () => {
    if (!reviewingHook) return;
    setBusyKey(`hooks-approve:${reviewingHook.dirPath}`);
    setLocalError(null);
    try {
      await approveHooksDir(activeProjectId, reviewingHook.dirPath);
      setReviewingHook(null);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleRevokeHooks = async (dirPath: string) => {
    setBusyKey(`hooks-revoke:${dirPath}`);
    setLocalError(null);
    try {
      await revokeHooksDir(activeProjectId, dirPath);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <section data-testid="plugins-settings" className="flex flex-col gap-6">
      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-lg border border-[#3f2226] bg-[#1a1113] px-3 py-2 text-xs text-[#fca5a5]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex flex-col gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Plug className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
            <h4 className="text-xs font-medium text-[var(--text-primary)]">
              Install Plugin Bundle
            </h4>
          </div>
          <Button
            variant="ghost"
            size="sm"
            disabled={pluginsLoading || mcpLoading || hooksLoading}
            onClick={() => {
              void loadPluginsAndMcp(activeProjectId);
              void loadProjectHooks(activeProjectId);
            }}
          >
            <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>Refresh</span>
          </Button>
        </div>

        <p className="text-[11px] text-[var(--text-muted)]">
          Install a local folder containing a <code className="font-mono">plugin.json</code>{" "}
          manifest. Bundles that define hooks or stdio MCP servers start disabled until reviewed.
        </p>

        <form onSubmit={(e) => void handleInstall(e)} className="flex flex-wrap items-center gap-2">
          <Input
            value={installPath}
            data-testid="plugin-install-path"
            aria-label="Plugin folder path"
            placeholder="Path to plugin folder..."
            disabled={busyKey === "install"}
            onChange={(e) => setInstallPath(e.target.value)}
            className="min-w-[200px] flex-1 font-mono text-xs"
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
            <span>Install</span>
          </Button>
        </form>
      </div>

      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between">
          <h4 className="text-xs font-medium text-[var(--text-primary)]">
            Installed Plugins ({plugins.length})
          </h4>
          <span className="font-mono text-[10px] text-[var(--text-muted)]">
            Project scope: {activeProject?.name ?? activeProjectId}
          </span>
        </div>

        {plugins.length === 0 ? (
          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-5 text-center text-xs text-[var(--text-muted)]">
            No plugins installed yet.
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            {plugins.map((plugin) => {
              const effectiveProjectEnabled = plugin.projectEnabled ?? plugin.globalEnabled;
              const projectScopeKey = `project:${activeProjectId}`;
              return (
                <article
                  key={plugin.id}
                  data-testid={`plugin-card-${plugin.id}`}
                  className="flex flex-col gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-xs font-medium text-[var(--text-primary)]">
                          {plugin.name}
                        </span>
                        <Badge variant="muted">v{plugin.version}</Badge>
                        {plugin.requiresTrustReview && (
                          <Badge
                            data-testid={`plugin-trust-warning-${plugin.id}`}
                            className="border-[#5b4b31] bg-[#1a1611] text-[#fcd34d]"
                          >
                            <AlertTriangle className="h-2.5 w-2.5" strokeWidth={1.75} />
                            <span>Trust review</span>
                          </Badge>
                        )}
                      </div>
                      {plugin.description && (
                        <p className="mt-1 text-xs text-[var(--text-secondary)]">
                          {plugin.description}
                        </p>
                      )}
                      <div className="mt-2 flex flex-wrap items-center gap-1.5">
                        <Badge variant="muted">{plugin.skillCount} skills</Badge>
                        <Badge variant="muted">{plugin.ruleCount} rules</Badge>
                        <Badge variant="muted">{plugin.agentCount} agents</Badge>
                        <Badge variant="muted">{plugin.mcpServerCount} mcp</Badge>
                        {plugin.hasHooks && <Badge variant="default">hooks</Badge>}
                      </div>
                    </div>

                    <Button
                      variant="ghost"
                      size="icon"
                      data-testid={`plugin-uninstall-${plugin.id}`}
                      aria-label={`Uninstall ${plugin.name}`}
                      disabled={busyKey === `uninstall:${plugin.id}`}
                      onClick={() => void handleUninstall(plugin.id)}
                      className="text-[var(--text-muted)] hover:text-[#fca5a5]"
                    >
                      <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                    </Button>
                  </div>

                  <div className="flex flex-wrap items-center gap-2 border-t border-[var(--border-hairline)] pt-2.5">
                    <button
                      type="button"
                      data-testid={`plugin-toggle-global-${plugin.id}`}
                      aria-pressed={plugin.globalEnabled}
                      disabled={busyKey === `${plugin.id}:global`}
                      onClick={() =>
                        void handleTogglePlugin(plugin.id, "global", !plugin.globalEnabled)
                      }
                      className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                        plugin.globalEnabled
                          ? "border-[#254434] bg-[#102018] text-[#86efac]"
                          : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-muted)]"
                      }`}
                    >
                      <span>Global: {plugin.globalEnabled ? "ON" : "OFF"}</span>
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
                      className={`inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-[11px] font-medium transition-colors ${
                        effectiveProjectEnabled
                          ? "border-[#2c3a5e] bg-[#111726] text-[#93c5fd]"
                          : "border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-muted)]"
                      }`}
                    >
                      <span>Project: {effectiveProjectEnabled ? "ON" : "OFF"}</span>
                    </button>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>

      <div className="flex flex-col gap-3">
        <div className="flex items-center gap-2">
          <Server className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
          <h4 className="text-xs font-medium text-[var(--text-primary)]">
            MCP Servers ({mcpServers.length})
          </h4>
        </div>

        {mcpServers.length === 0 ? (
          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-5 text-center text-xs text-[var(--text-muted)]">
            No MCP servers discovered from enabled plugins or{" "}
            <code className="font-mono">.seri/mcp/</code>.
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            {mcpServers.map((server) => (
              <article
                key={server.name}
                data-testid={`mcp-server-${server.name}`}
                className="flex flex-col gap-3 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-mono text-xs font-medium text-[var(--text-primary)]">
                        {server.name}
                      </span>
                      <Badge variant="default">
                        {server.transportKind === "stdio" ? "stdio" : "HTTP"}
                      </Badge>
                      <Badge variant="muted">{server.toolCount} tools</Badge>
                      {server.transportKind === "stdio" && server.approvedStdio && (
                        <Badge className="border-[#254434] bg-[#102018] text-[#86efac]">
                          <Check className="h-2.5 w-2.5" strokeWidth={2} />
                          <span>Approved</span>
                        </Badge>
                      )}
                    </div>
                    <p className="mt-1 truncate font-mono text-[11px] text-[var(--text-secondary)]">
                      {server.displayTarget}
                    </p>
                  </div>

                  <div className="flex items-center gap-2">
                    {server.transportKind === "stdio" && !server.approvedStdio && (
                      <Button
                        variant="primary"
                        size="sm"
                        data-testid={`mcp-approve-${server.name}`}
                        disabled={busyKey === `mcp-approve:${server.name}`}
                        onClick={() => void handleApproveStdio(server.name)}
                      >
                        <ShieldCheck className="h-3.5 w-3.5" strokeWidth={1.5} />
                        <span>Approve stdio</span>
                      </Button>
                    )}

                    <Button
                      variant="secondary"
                      size="sm"
                      data-testid={`mcp-refresh-${server.name}`}
                      disabled={busyKey === `mcp-refresh:${server.name}`}
                      onClick={() => void handleRefreshTools(server.name)}
                    >
                      <RefreshCw className="h-3 w-3" strokeWidth={1.5} />
                      <span>Refresh tools</span>
                    </Button>
                  </div>
                </div>

                {server.tools.length > 0 && (
                  <ul className="flex flex-col gap-1.5 border-t border-[var(--border-hairline)] pt-2.5">
                    {server.tools.map((tool) => (
                      <li
                        key={`${server.name}:${tool.name}`}
                        className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2.5 py-1.5"
                      >
                        <div className="min-w-0 flex-1">
                          <span className="font-mono text-[11px] font-medium text-[var(--text-primary)]">
                            {tool.name}
                          </span>
                          {tool.description && (
                            <p className="truncate text-[11px] text-[var(--text-muted)]">
                              {tool.description}
                            </p>
                          )}
                        </div>
                        <Badge
                          data-testid={`mcp-tool-fp-${tool.name}`}
                          variant="muted"
                          title={`Tool fingerprint: ${tool.fingerprint}`}
                        >
                          {tool.fingerprint}
                        </Badge>
                      </li>
                    ))}
                  </ul>
                )}
              </article>
            ))}
          </div>
        )}
      </div>

      <div data-testid="hooks-trust-section" className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <ShieldAlert className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
            <h4 className="text-xs font-medium text-[var(--text-primary)]">
              Hooks Trust ({projectHooks.length})
            </h4>
          </div>
          <span className="font-mono text-[10px] text-[var(--text-muted)]">
            SHA-256 content-pinned
          </span>
        </div>

        {projectHooks.length === 0 ? (
          <div className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-5 text-center text-xs text-[var(--text-muted)]">
            No hook directories discovered in <code className="font-mono">.seri/hooks/</code> or
            enabled plugins.
          </div>
        ) : (
          <div className="flex flex-col gap-3">
            {projectHooks.map((hook, index) => {
              const badge = hookStatusBadge(hook.status);
              return (
                <article
                  key={hook.dirPath}
                  data-testid={`hook-dir-card-${index}`}
                  className="flex flex-col gap-2.5 rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Badge className={badge.className}>{badge.label}</Badge>
                        <Badge variant="default">{hook.source}</Badge>
                        <Badge variant="muted">
                          <FileCode2 className="h-2.5 w-2.5" strokeWidth={1.5} />
                          <span>
                            {hook.files.length} file{hook.files.length === 1 ? "" : "s"}
                          </span>
                        </Badge>
                        <Badge variant="muted" title={hook.currentAggregateSha256}>
                          {truncateSha(hook.currentAggregateSha256)}
                        </Badge>
                      </div>
                      <p className="mt-1.5 truncate font-mono text-[11px] text-[var(--text-secondary)]">
                        {hook.dirPath}
                      </p>
                    </div>

                    <div className="flex items-center gap-2">
                      <Button
                        variant={hook.status === "trusted" ? "secondary" : "primary"}
                        size="sm"
                        data-testid={`hooks-review-btn-${index}`}
                        onClick={() => setReviewingHook(hook)}
                      >
                        <ShieldCheck className="h-3.5 w-3.5" strokeWidth={1.5} />
                        <span>Review &amp; Trust</span>
                      </Button>

                      {hook.status === "trusted" && (
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid={`hooks-revoke-btn-${index}`}
                          disabled={busyKey === `hooks-revoke:${hook.dirPath}`}
                          onClick={() => void handleRevokeHooks(hook.dirPath)}
                          className="text-[var(--text-muted)] hover:text-[#fca5a5]"
                        >
                          <span>Revoke</span>
                        </Button>
                      )}
                    </div>
                  </div>
                </article>
              );
            })}
          </div>
        )}
      </div>

      <HookReviewModal
        hook={reviewingHook}
        busy={reviewingHook ? busyKey === `hooks-approve:${reviewingHook.dirPath}` : false}
        onApprove={handleApproveHooks}
        onClose={() => setReviewingHook(null)}
      />
    </section>
  );
}
