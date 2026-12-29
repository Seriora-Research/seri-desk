import {
  AlertCircle,
  AlertTriangle,
  ArrowUpRight,
  Check,
  FolderOpen,
  Lock,
  Plus,
  RefreshCw,
  ShieldCheck,
  Trash2,
  X,
} from "lucide-react";
import { type FormEvent, useEffect, useMemo, useState } from "react";
import type {
  HooksTrustStatus,
  HooksTrustStatusView_Serialize,
  McpKeyValueInput,
} from "../../bindings/tauri";
import { Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import {
  findManagedConnectorForMcpServer,
  findManagedConnectorForMcpUrl,
  findManagedConnectorInText,
} from "../connectors/mcpOverlap";
import { HookReviewModal } from "./HookReviewModal";
import { McpRegistryBrowser } from "./McpRegistryBrowser";

interface KeyValueDraft {
  id: number;
  key: string;
  value: string;
  isSecret: boolean;
}

function hookStatusMeta(status: HooksTrustStatus): {
  label: string;
  dotColor: string;
  className: string;
} {
  switch (status) {
    case "trusted":
      return {
        label: "Trusted",
        dotColor: "var(--ds-status-green-mid)",
        className: "text-[var(--ds-success-text)]",
      };
    case "modified":
      return {
        label: "Modified",
        dotColor: "var(--ds-status-orange)",
        className: "text-[var(--ds-warning-text)]",
      };
    case "untrusted":
      return {
        label: "Untrusted",
        dotColor: "var(--ds-status-red)",
        className: "text-[var(--ds-danger-text)]",
      };
  }
}

function truncateSha(sha: string): string {
  return sha.length > 12 ? `${sha.slice(0, 12)}…` : sha;
}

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

function splitCommandArgs(raw: string): string[] {
  const args: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  for (const ch of raw.trim()) {
    if (quote) {
      if (ch === quote) {
        quote = null;
      } else {
        current += ch;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (/\s/.test(ch)) {
      if (current.length > 0) {
        args.push(current);
        current = "";
      }
      continue;
    }
    current += ch;
  }
  if (current.length > 0) {
    args.push(current);
  }
  return args;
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
  const connectorDescriptors = useAppSelector((s) => s.connectorDescriptors);
  const connectorAccounts = useAppSelector((s) => s.connectorAccounts);

  const pickFolders = useAppSelector((s) => s.pickFolders);
  const loadPluginsAndMcp = useAppSelector((s) => s.loadPluginsAndMcp);
  const loadProjectHooks = useAppSelector((s) => s.loadProjectHooks);
  const loadConnectorsOverview = useAppSelector((s) => s.loadConnectorsOverview);
  const setActiveSettingsSection = useAppSelector((s) => s.setActiveSettingsSection);
  const approveHooksDir = useAppSelector((s) => s.approveHooksDir);
  const revokeHooksDir = useAppSelector((s) => s.revokeHooksDir);
  const installPluginFromFolder = useAppSelector((s) => s.installPluginFromFolder);
  const installPluginFromGithub = useAppSelector((s) => s.installPluginFromGithub);
  const setPluginEnabled = useAppSelector((s) => s.setPluginEnabled);
  const uninstallPlugin = useAppSelector((s) => s.uninstallPlugin);
  const approveMcpStdioServer = useAppSelector((s) => s.approveMcpStdioServer);
  const refreshMcpServerTools = useAppSelector((s) => s.refreshMcpServerTools);
  const saveUserMcpServer = useAppSelector((s) => s.saveUserMcpServer);
  const setUserMcpServerEnabled = useAppSelector((s) => s.setUserMcpServerEnabled);
  const deleteUserMcpServer = useAppSelector((s) => s.deleteUserMcpServer);

  const [activeTab, setActiveTab] = useState<"installed" | "registry">("installed");
  const [installPath, setInstallPath] = useState("");
  const [reviewingHook, setReviewingHook] = useState<HooksTrustStatusView_Serialize | null>(null);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  const [addMcpOpen, setAddMcpOpen] = useState(false);
  const [mcpTransport, setMcpTransport] = useState<"http" | "stdio">("http");
  const [mcpName, setMcpName] = useState("");
  const [mcpUrl, setMcpUrl] = useState("");
  const [mcpCommand, setMcpCommand] = useState("");
  const [mcpArgs, setMcpArgs] = useState("");
  const [kvRows, setKvRows] = useState<KeyValueDraft[]>([]);
  const [nextKvId, setNextKvId] = useState(1);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0];

  useEffect(() => {
    void loadPluginsAndMcp(activeProjectId);
    void loadProjectHooks(activeProjectId);
  }, [activeProjectId, loadPluginsAndMcp, loadProjectHooks]);

  useEffect(() => {
    if (connectorDescriptors.length === 0) {
      void loadConnectorsOverview();
    }
  }, [connectorDescriptors.length, loadConnectorsOverview]);

  const draftOverlap = useMemo(() => {
    if (!addMcpOpen) return null;
    if (mcpTransport === "http") {
      return findManagedConnectorForMcpUrl(mcpUrl, connectorDescriptors, connectorAccounts);
    }
    return findManagedConnectorInText(
      `${mcpCommand} ${mcpArgs}`,
      connectorDescriptors,
      connectorAccounts,
    );
  }, [
    addMcpOpen,
    connectorAccounts,
    connectorDescriptors,
    mcpArgs,
    mcpCommand,
    mcpTransport,
    mcpUrl,
  ]);

  const resetMcpForm = () => {
    setMcpName("");
    setMcpUrl("");
    setMcpCommand("");
    setMcpArgs("");
    setKvRows([]);
    setAddMcpOpen(false);
  };

  const addKvRow = () => {
    const id = nextKvId;
    setNextKvId((prev) => prev + 1);
    setKvRows((prev) => [...prev, { id, key: "", value: "", isSecret: true }]);
  };

  const updateKvRow = (id: number, patch: Partial<Omit<KeyValueDraft, "id">>) => {
    setKvRows((prev) => prev.map((row) => (row.id === id ? { ...row, ...patch } : row)));
  };

  const removeKvRow = (id: number) => {
    setKvRows((prev) => prev.filter((row) => row.id !== id));
  };

  const handleSaveMcp = async (event: FormEvent) => {
    event.preventDefault();
    setBusyKey("mcp-save");
    setLocalError(null);
    try {
      const cleanedKv: McpKeyValueInput[] = kvRows
        .map((row) => ({
          key: row.key.trim(),
          value: row.value.trim(),
          isSecret: row.isSecret,
        }))
        .filter((row) => row.key.length > 0 && row.value.length > 0);

      await saveUserMcpServer(activeProjectId, {
        name: mcpName.trim(),
        transportKind: mcpTransport,
        url: mcpTransport === "http" ? mcpUrl.trim() : null,
        command: mcpTransport === "stdio" ? mcpCommand.trim() : null,
        args: mcpTransport === "stdio" ? splitCommandArgs(mcpArgs) : [],
        headers: mcpTransport === "http" ? cleanedKv : [],
        env: mcpTransport === "stdio" ? cleanedKv : [],
        sourceLabel: "user",
      });
      resetMcpForm();
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleToggleMcp = async (serverName: string, enabled: boolean) => {
    setBusyKey(`mcp-toggle:${serverName}`);
    setLocalError(null);
    try {
      await setUserMcpServerEnabled(activeProjectId, serverName, enabled);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleDeleteMcp = async (serverName: string) => {
    setBusyKey(`mcp-delete:${serverName}`);
    setLocalError(null);
    try {
      await deleteUserMcpServer(activeProjectId, serverName);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusyKey(null);
    }
  };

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

  const canSaveMcp =
    busyKey !== "mcp-save" &&
    mcpName.trim().length > 0 &&
    (mcpTransport === "http" ? mcpUrl.trim().length > 0 : mcpCommand.trim().length > 0);

  return (
    <section data-testid="plugins-settings" className="flex flex-col gap-6">
      <div className="flex items-center border-b border-[var(--ds-border-color)] pb-3">
        <div
          className="inline-flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5"
          role="tablist"
        >
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "installed"}
            data-testid="plugins-tab-installed"
            onClick={() => setActiveTab("installed")}
            className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              activeTab === "installed"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            Installed
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "registry"}
            data-testid="plugins-tab-registry"
            onClick={() => setActiveTab("registry")}
            className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              activeTab === "registry"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            MCP Registry
          </button>
        </div>
      </div>

      {activeTab === "registry" ? (
        <McpRegistryBrowser onInstalled={() => setActiveTab("installed")} />
      ) : (
        <div className="flex flex-col gap-7">
          {localError && (
            <div
              role="alert"
              className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
            >
              <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
              <span>{localError}</span>
            </div>
          )}

          {/* Custom MCP Servers */}
          <div className="flex flex-col gap-3">
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                  Custom MCP Servers
                </h4>
                <span className="text-[11px] text-[var(--ds-text-muted)]">{mcpServers.length}</span>
                <InfoTooltip
                  label="Custom MCP Servers"
                  text="Add local stdio tools, private endpoints, or .seri/mcp/ manifests. Built-in apps use 1-click OAuth in Integrations. Private secrets stay in your OS Keychain."
                />
              </div>
              <div className="flex items-center gap-1.5">
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  data-testid="mcp-add-toggle"
                  onClick={() => setAddMcpOpen((prev) => !prev)}
                >
                  {addMcpOpen ? (
                    <>
                      <X className="h-3 w-3" strokeWidth={1.75} />
                      <span>Close</span>
                    </>
                  ) : (
                    <>
                      <Plus className="h-3 w-3" strokeWidth={1.75} />
                      <span>Add MCP</span>
                    </>
                  )}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  disabled={pluginsLoading || mcpLoading || hooksLoading}
                  aria-label="Refresh extensions"
                  title="Refresh"
                  onClick={() => {
                    void loadPluginsAndMcp(activeProjectId);
                    void loadProjectHooks(activeProjectId);
                  }}
                >
                  <RefreshCw
                    className={`h-3.5 w-3.5 ${mcpLoading ? "animate-spin" : ""}`}
                    strokeWidth={1.5}
                  />
                </Button>
              </div>
            </div>

            {addMcpOpen && (
              <form
                data-testid="mcp-add-form"
                onSubmit={(e) => void handleSaveMcp(e)}
                className="ds-border flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-canvas)] p-3.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="inline-flex rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5">
                    <button
                      type="button"
                      data-testid="mcp-transport-http"
                      onClick={() => setMcpTransport("http")}
                      className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                        mcpTransport === "http"
                          ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                          : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      HTTP
                    </button>
                    <button
                      type="button"
                      data-testid="mcp-transport-stdio"
                      onClick={() => setMcpTransport("stdio")}
                      className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                        mcpTransport === "stdio"
                          ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                          : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      Stdio
                    </button>
                  </div>
                </div>

                <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
                  <Input
                    value={mcpName}
                    data-testid="mcp-name-input"
                    aria-label="MCP server name"
                    placeholder="Name (e.g. context7)"
                    onChange={(e) => setMcpName(e.target.value)}
                    className="h-8 font-mono text-xs"
                  />
                  {mcpTransport === "http" ? (
                    <Input
                      value={mcpUrl}
                      data-testid="mcp-url-input"
                      aria-label="MCP HTTP URL"
                      placeholder="https://mcp.example.com/mcp"
                      onChange={(e) => setMcpUrl(e.target.value)}
                      className="h-8 font-mono text-xs sm:col-span-2"
                    />
                  ) : (
                    <>
                      <Input
                        value={mcpCommand}
                        data-testid="mcp-command-input"
                        aria-label="MCP command"
                        placeholder="Command (e.g. npx)"
                        onChange={(e) => setMcpCommand(e.target.value)}
                        className="h-8 font-mono text-xs"
                      />
                      <Input
                        value={mcpArgs}
                        data-testid="mcp-args-input"
                        aria-label="MCP arguments"
                        placeholder="Args (e.g. -y @upstash/context7-mcp)"
                        onChange={(e) => setMcpArgs(e.target.value)}
                        className="h-8 font-mono text-xs"
                      />
                    </>
                  )}
                </div>

                {draftOverlap && (
                  <div
                    data-testid="mcp-overlap-notice"
                    className="flex flex-wrap items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-[11.5px]"
                  >
                    <span className="text-[var(--ds-text-secondary)]">
                      {draftOverlap.connectedAccount
                        ? `${draftOverlap.descriptor.displayName} is already connected in Integrations. Adding it here may duplicate tools.`
                        : `${draftOverlap.descriptor.displayName} supports 1-click setup in Integrations.`}
                    </span>
                    <button
                      type="button"
                      data-testid="mcp-overlap-open-integrations"
                      onClick={() => setActiveSettingsSection("integrations")}
                      className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[6px] font-medium text-[var(--ds-text-primary)] transition-colors hover:text-[var(--ds-accent)]"
                    >
                      <span>
                        {draftOverlap.connectedAccount ? "Open Integrations" : "Use Integrations"}
                      </span>
                      <ArrowUpRight className="h-3 w-3" strokeWidth={1.7} />
                    </button>
                  </div>
                )}

                {kvRows.length > 0 && (
                  <div className="flex flex-col gap-1.5">
                    {kvRows.map((row) => (
                      <div key={row.id} className="flex items-center gap-1.5">
                        <Input
                          value={row.key}
                          data-testid={`mcp-kv-key-${row.id}`}
                          placeholder={mcpTransport === "http" ? "Header name" : "ENV_VAR"}
                          onChange={(e) => updateKvRow(row.id, { key: e.target.value })}
                          className="h-7 flex-1 font-mono text-[11.5px]"
                        />
                        <Input
                          type={row.isSecret ? "password" : "text"}
                          value={row.value}
                          data-testid={`mcp-kv-value-${row.id}`}
                          placeholder="Value"
                          onChange={(e) => updateKvRow(row.id, { value: e.target.value })}
                          className="h-7 flex-1 font-mono text-[11.5px]"
                        />
                        <button
                          type="button"
                          title={
                            row.isSecret
                              ? "Stored in OS Keychain (secret)"
                              : "Stored as plain config"
                          }
                          onClick={() => updateKvRow(row.id, { isSecret: !row.isSecret })}
                          className={`ds-focus-ring inline-flex h-7 items-center gap-1 rounded-[6px] px-2 text-[11px] transition-colors ${
                            row.isSecret
                              ? "bg-[var(--ds-accent-soft)] font-medium text-[var(--ds-accent)]"
                              : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                          }`}
                        >
                          <Lock className="h-3 w-3" strokeWidth={1.6} />
                          <span>Secret</span>
                        </button>
                        <button
                          type="button"
                          aria-label="Remove entry"
                          onClick={() => removeKvRow(row.id)}
                          className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
                        >
                          <X className="h-3.5 w-3.5" strokeWidth={1.6} />
                        </button>
                      </div>
                    ))}
                  </div>
                )}

                <div className="flex items-center justify-between gap-2 pt-0.5">
                  <button
                    type="button"
                    data-testid="mcp-add-kv-btn"
                    onClick={addKvRow}
                    className="ds-focus-ring inline-flex items-center gap-1 rounded-[6px] text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
                  >
                    <Plus className="h-3 w-3" strokeWidth={1.75} />
                    <span>{mcpTransport === "http" ? "Add header" : "Add env var"}</span>
                  </button>
                  <div className="flex items-center gap-2">
                    <Button type="button" variant="ghost" size="sm" onClick={resetMcpForm}>
                      Cancel
                    </Button>
                    <Button
                      type="submit"
                      variant="primary"
                      size="sm"
                      data-testid="mcp-save-submit"
                      disabled={!canSaveMcp}
                    >
                      Save server
                    </Button>
                  </div>
                </div>
              </form>
            )}

            {mcpServers.length === 0 ? (
              <p className="py-3 text-xs text-[var(--ds-text-muted)]">No MCP servers configured.</p>
            ) : (
              <div className="divide-y divide-[var(--ds-border-color)]">
                {mcpServers.map((server) => {
                  const serverOverlap = findManagedConnectorForMcpServer(
                    server,
                    connectorDescriptors,
                    connectorAccounts,
                  );
                  return (
                    <article
                      key={server.name}
                      data-testid={`mcp-server-${server.name}`}
                      className="flex flex-col gap-2 py-3 first:pt-1 last:pb-1"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="min-w-[200px] flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-mono text-[13px] font-semibold text-[var(--ds-text-primary)]">
                              {server.name}
                            </span>
                            <span className="text-[11px] text-[var(--ds-text-muted)]">
                              {server.transportKind === "stdio" ? "stdio" : "HTTP"}
                            </span>
                            <span className="text-[11px] text-[var(--ds-text-muted)]">
                              · {server.toolCount} tools
                            </span>
                            {server.transportKind === "stdio" && server.approvedStdio && (
                              <span className="inline-flex items-center gap-0.5 text-[11px] text-[var(--ds-success-text)]">
                                <Check className="h-3 w-3" strokeWidth={2} />
                                <span>Approved</span>
                              </span>
                            )}
                            {serverOverlap?.connectedAccount && (
                              <button
                                type="button"
                                data-testid={`mcp-duplicate-badge-${server.name}`}
                                onClick={() => setActiveSettingsSection("integrations")}
                                title={`${serverOverlap.descriptor.displayName} is also connected in Integrations`}
                                className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10.5px] text-[var(--ds-warning-text)] transition-colors hover:bg-[var(--ds-bg-hover)]"
                              >
                                <span
                                  aria-hidden="true"
                                  className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-orange)]"
                                />
                                <span>Also in Integrations</span>
                              </button>
                            )}
                          </div>
                          <p className="mt-0.5 truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                            {server.displayTarget}
                          </p>
                        </div>

                        <div className="ml-auto flex flex-wrap items-center justify-end gap-2">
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

                          <button
                            type="button"
                            data-testid={`mcp-refresh-${server.name}`}
                            disabled={busyKey === `mcp-refresh:${server.name}`}
                            aria-label={`Refresh tools for ${server.name}`}
                            title="Refresh tools"
                            onClick={() => void handleRefreshTools(server.name)}
                            className="ds-focus-ring inline-flex h-7 items-center gap-1 rounded-[6px] px-2 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-45"
                          >
                            <RefreshCw className="h-3 w-3" strokeWidth={1.6} />
                            <span>Refresh</span>
                          </button>

                          {server.removable && (
                            <>
                              <button
                                type="button"
                                role="switch"
                                aria-checked={server.enabled}
                                aria-label={`Toggle ${server.name}`}
                                data-testid={`mcp-toggle-${server.name}`}
                                disabled={busyKey === `mcp-toggle:${server.name}`}
                                onClick={() => void handleToggleMcp(server.name, !server.enabled)}
                                className={`ds-focus-ring relative inline-flex h-[18px] w-[32px] shrink-0 cursor-pointer items-center rounded-full transition-colors ${
                                  server.enabled
                                    ? "bg-[var(--ds-accent)]"
                                    : "bg-[var(--ds-bg-active)]"
                                }`}
                              >
                                <span
                                  aria-hidden="true"
                                  className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-white shadow-sm transition-transform ${
                                    server.enabled ? "translate-x-[16px]" : "translate-x-[2px]"
                                  }`}
                                />
                              </button>
                              <InlineConfirm
                                warning="Removes MCP server."
                                confirmLabel="Delete"
                                confirmAriaLabel={`Confirm delete ${server.name}`}
                                confirmTestId={`confirm-mcp-delete-${server.name}`}
                                busy={busyKey === `mcp-delete:${server.name}`}
                                onConfirm={() => handleDeleteMcp(server.name)}
                              >
                                {({ arm, disabled }) => (
                                  <button
                                    type="button"
                                    data-testid={`mcp-delete-${server.name}`}
                                    aria-label={`Delete ${server.name}`}
                                    disabled={disabled}
                                    onClick={arm}
                                    className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)] disabled:opacity-45"
                                  >
                                    <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                                  </button>
                                )}
                              </InlineConfirm>
                            </>
                          )}
                        </div>
                      </div>

                      {server.tools.length > 0 && (
                        <ul className="ml-1 flex flex-col gap-1 border-l border-[var(--ds-border-color)] pl-3">
                          {server.tools.map((tool) => (
                            <li
                              key={`${server.name}:${tool.name}`}
                              className="flex flex-wrap items-center justify-between gap-2 py-0.5 text-[11.5px]"
                            >
                              <div className="flex min-w-0 flex-1 items-baseline gap-2">
                                <span className="shrink-0 font-mono font-medium text-[var(--ds-text-primary)]">
                                  {tool.name}
                                </span>
                                {tool.description && (
                                  <span className="truncate text-[var(--ds-text-secondary)]">
                                    {tool.description}
                                  </span>
                                )}
                              </div>
                              <span
                                data-testid={`mcp-tool-fp-${tool.name}`}
                                title={`Tool fingerprint: ${tool.fingerprint}`}
                                className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]"
                              >
                                {tool.fingerprint}
                              </span>
                            </li>
                          ))}
                        </ul>
                      )}
                    </article>
                  );
                })}
              </div>
            )}
          </div>

          {/* Plugins */}
          <div className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6">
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

            <form
              onSubmit={(e) => void handleInstall(e)}
              className="flex flex-wrap items-center gap-2"
            >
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

          {/* Hooks Trust */}
          <div
            data-testid="hooks-trust-section"
            className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6"
          >
            <div className="flex items-center gap-2">
              <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                Hooks Trust
              </h4>
              <span className="text-[11px] text-[var(--ds-text-muted)]">{projectHooks.length}</span>
              <InfoTooltip
                label="Hooks Trust"
                text="Discovers hook directories in .seri/hooks/ and enabled plugins. Every script is SHA-256 content-pinned before execution."
              />
            </div>

            {projectHooks.length === 0 ? (
              <p className="py-2 text-xs text-[var(--ds-text-muted)]">No hooks discovered.</p>
            ) : (
              <div className="divide-y divide-[var(--ds-border-color)]">
                {projectHooks.map((hook, index) => {
                  const status = hookStatusMeta(hook.status);
                  return (
                    <article
                      key={hook.dirPath}
                      data-testid={`hook-dir-card-${index}`}
                      className="flex flex-wrap items-center justify-between gap-2 py-3 first:pt-1 last:pb-1"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-2 text-[11.5px]">
                          <span
                            className={`inline-flex items-center gap-1.5 font-medium ${status.className}`}
                          >
                            <span
                              aria-hidden="true"
                              className="h-2 w-2 rounded-full"
                              style={{ backgroundColor: status.dotColor }}
                            />
                            <span>{status.label}</span>
                          </span>
                          <span className="text-[var(--ds-text-secondary)]">{hook.source}</span>
                          <span className="text-[var(--ds-text-muted)]">
                            · {hook.files.length} file{hook.files.length === 1 ? "" : "s"}
                          </span>
                          <span
                            title={hook.currentAggregateSha256}
                            className="font-mono text-[10.5px] text-[var(--ds-text-muted)]"
                          >
                            {truncateSha(hook.currentAggregateSha256)}
                          </span>
                        </div>
                        <p className="mt-0.5 truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                          {hook.dirPath}
                        </p>
                      </div>

                      <div className="flex items-center gap-1.5">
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
                            variant="danger"
                            size="sm"
                            data-testid={`hooks-revoke-btn-${index}`}
                            disabled={busyKey === `hooks-revoke:${hook.dirPath}`}
                            onClick={() => void handleRevokeHooks(hook.dirPath)}
                          >
                            <span>Revoke</span>
                          </Button>
                        )}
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
        </div>
      )}
    </section>
  );
}
