import { AlertCircle, Check, Plus, RefreshCw, ShieldCheck, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { Button, InfoTooltip, InlineConfirm } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon } from "../connectors/ConnectorIcon";
import { findManagedConnectorForMcpServer } from "../connectors/mcpOverlap";
import { CustomMcpForm } from "./CustomMcpForm";

export interface CustomMcpSectionProps {
  onOpenManagedConnector?: (connectorId: string) => void;
  onRefreshAll?: () => void;
  refreshing?: boolean;
  defaultFormOpen?: boolean;
  openFormNonce?: number;
  showIcons?: boolean;
}

export function CustomMcpSection({
  onOpenManagedConnector,
  onRefreshAll,
  refreshing = false,
  defaultFormOpen = false,
  openFormNonce = 0,
  showIcons = false,
}: CustomMcpSectionProps) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const mcpServers = useAppSelector((s) => s.mcpServers);
  const mcpLoading = useAppSelector((s) => s.mcpLoading);
  const connectorDescriptors = useAppSelector((s) => s.connectorDescriptors);
  const connectorAccounts = useAppSelector((s) => s.connectorAccounts);

  const loadPluginsAndMcp = useAppSelector((s) => s.loadPluginsAndMcp);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);
  const approveMcpStdioServer = useAppSelector((s) => s.approveMcpStdioServer);
  const refreshMcpServerTools = useAppSelector((s) => s.refreshMcpServerTools);
  const setUserMcpServerEnabled = useAppSelector((s) => s.setUserMcpServerEnabled);
  const deleteUserMcpServer = useAppSelector((s) => s.deleteUserMcpServer);

  const [addMcpOpen, setAddMcpOpen] = useState(defaultFormOpen || openFormNonce > 0);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    if (openFormNonce > 0) {
      setAddMcpOpen(true);
    }
  }, [openFormNonce]);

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

  const openOverlapTarget = (connectorId: string) => {
    if (onOpenManagedConnector) {
      onOpenManagedConnector(connectorId);
    } else {
      openIntegrations({ tab: "catalog", connectorId });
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
            disabled={refreshing || mcpLoading}
            aria-label="Refresh extensions"
            title="Refresh"
            onClick={() => {
              if (onRefreshAll) {
                onRefreshAll();
              } else {
                void loadPluginsAndMcp(activeProjectId);
              }
            }}
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${mcpLoading || refreshing ? "animate-spin" : ""}`}
              strokeWidth={1.5}
            />
          </Button>
        </div>
      </div>

      {addMcpOpen && (
        <CustomMcpForm
          onCancel={() => setAddMcpOpen(false)}
          onSaved={() => setAddMcpOpen(false)}
          onOpenManagedConnector={onOpenManagedConnector}
        />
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
                  <div className="flex min-w-[200px] flex-1 items-center gap-3">
                    {showIcons && (
                      <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[10px] bg-[var(--ds-bg-recessed)]">
                        <ConnectorIcon
                          iconKey={`mcp:${server.name}`}
                          variant="brand"
                          className="h-4.5 w-4.5"
                        />
                      </span>
                    )}
                    <div className="min-w-0 flex-1">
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
                            onClick={() => openOverlapTarget(serverOverlap.descriptor.id)}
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
                            server.enabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
                          }`}
                        >
                          <span
                            aria-hidden="true"
                            className={`pointer-events-none block h-[14px] w-[14px] rounded-full bg-[var(--ds-on-accent)] shadow-sm transition-transform ${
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
  );
}
