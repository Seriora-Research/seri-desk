import { AlertCircle, ArrowUpRight, Check, Loader2, Lock, Plus, Search, X } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import type { McpKeyValueInput, McpRegistryServerEntry } from "../../bindings/tauri";
import { Button, InfoTooltip, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon, getConnectorBrandTheme } from "../connectors/ConnectorIcon";
import { findManagedConnectorForRegistryEntry } from "../connectors/mcpOverlap";

export interface McpRegistryBrowserProps {
  onInstalled?: () => void;
  onOpenManagedConnector?: (connectorId: string) => void;
  externalQuery?: string;
  hideSearchBar?: boolean;
  catalogStyle?: boolean;
}

export function McpRegistryBrowser({
  onInstalled,
  onOpenManagedConnector,
  externalQuery,
  hideSearchBar = false,
  catalogStyle = false,
}: McpRegistryBrowserProps) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const mcpServers = useAppSelector((s) => s.mcpServers);
  const connectorDescriptors = useAppSelector((s) => s.connectorDescriptors);
  const connectorAccounts = useAppSelector((s) => s.connectorAccounts);
  const searchMcpRegistry = useAppSelector((s) => s.searchMcpRegistry);
  const saveUserMcpServer = useAppSelector((s) => s.saveUserMcpServer);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);

  const [query, setQuery] = useState("");
  const [entries, setEntries] = useState<McpRegistryServerEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [configuringName, setConfiguringName] = useState<string | null>(null);
  const [fieldValues, setFieldValues] = useState<Record<string, string>>({});
  const [installingName, setInstallingName] = useState<string | null>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const externalMountedRef = useRef(false);

  const runSearch = useCallback(
    async (q: string) => {
      setLoading(true);
      setError(null);
      try {
        const results = await searchMcpRegistry(q, 25);
        setEntries(results);
      } catch (err) {
        setError(formatError(err));
      } finally {
        setLoading(false);
      }
    },
    [searchMcpRegistry],
  );

  useEffect(() => {
    if (!hideSearchBar) {
      searchInputRef.current?.focus();
    }
    if (externalQuery === undefined) {
      void runSearch("");
    }
  }, [externalQuery, hideSearchBar, runSearch]);

  useEffect(() => {
    if (externalQuery === undefined) return;
    if (!externalMountedRef.current) {
      externalMountedRef.current = true;
      void runSearch(externalQuery);
      return;
    }
    const handle = globalThis.setTimeout(() => {
      void runSearch(externalQuery);
    }, 180);
    return () => globalThis.clearTimeout(handle);
  }, [externalQuery, runSearch]);

  const installedNames = new Set(mcpServers.map((s) => s.name));

  const installEntry = async (entry: McpRegistryServerEntry, values: Record<string, string>) => {
    setInstallingName(entry.registryName);
    setError(null);
    try {
      const kvs: McpKeyValueInput[] = entry.fields
        .map((field) => ({
          key: field.name,
          value: (values[field.name] ?? "").trim(),
          isSecret: field.isSecret,
        }))
        .filter((item) => item.value.length > 0);

      await saveUserMcpServer(activeProjectId, {
        name: entry.suggestedName,
        transportKind: entry.transportKind,
        url: entry.url,
        command: entry.command,
        args: entry.args,
        headers: entry.transportKind === "http" ? kvs : [],
        env: entry.transportKind === "stdio" ? kvs : [],
        sourceLabel: `registry:${entry.registryName}`,
      });
      setConfiguringName(null);
      setFieldValues({});
      onInstalled?.();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setInstallingName(null);
    }
  };

  const handleInstallClick = (entry: McpRegistryServerEntry) => {
    if (entry.fields.length === 0) {
      void installEntry(entry, {});
      return;
    }
    if (configuringName === entry.registryName) {
      setConfiguringName(null);
      setFieldValues({});
      return;
    }
    setConfiguringName(entry.registryName);
    setFieldValues({});
  };

  const handleSearchSubmit = (event: FormEvent) => {
    event.preventDefault();
    void runSearch(query);
  };

  return (
    <div data-testid="mcp-registry-browser" className="flex flex-col gap-4">
      {!hideSearchBar && (
        <form onSubmit={handleSearchSubmit} className="flex items-center gap-2">
          <div className="ds-input flex flex-1 items-center gap-2 px-3 py-1.5 transition-shadow focus-within:shadow-[var(--ds-focus-input)]">
            <Search
              className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
            <input
              ref={searchInputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search MCP servers (e.g. context7, stripe, playwright, postgres)..."
              aria-label="Search MCP registry"
              data-testid="mcp-registry-search"
              className="w-full bg-transparent text-xs text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
            />
            {query.length > 0 && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => {
                  setQuery("");
                  void runSearch("");
                }}
                className="ds-focus-ring rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>
            )}
          </div>
          <Button type="submit" variant="secondary" size="sm" disabled={loading}>
            {loading ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : "Search"}
          </Button>
          <InfoTooltip
            label="MCP Registry"
            text="Searches registry.modelcontextprotocol.io. HTTP servers connect immediately; stdio servers require explicit approval."
          />
        </form>
      )}

      {error && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{error}</span>
        </div>
      )}

      {loading && entries.length === 0 ? (
        <div className="flex items-center gap-2 py-8 text-xs text-[var(--ds-text-muted)]">
          <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.6} />
          <span>Searching registry...</span>
        </div>
      ) : entries.length === 0 ? (
        <p className="py-8 text-center text-xs text-[var(--ds-text-muted)]">
          No matching MCP servers found.
        </p>
      ) : (
        <div
          className={
            catalogStyle
              ? "grid grid-cols-1 gap-x-8 gap-y-1.5 md:grid-cols-2"
              : "divide-y divide-[var(--ds-border-color)]"
          }
        >
          {entries.map((entry) => {
            const isInstalled = installedNames.has(entry.suggestedName);
            const isConfiguring = configuringName === entry.registryName;
            const isInstalling = installingName === entry.registryName;
            const overlap = findManagedConnectorForRegistryEntry(
              entry,
              connectorDescriptors,
              connectorAccounts,
            );
            const target =
              entry.transportKind === "http"
                ? (entry.url ?? "")
                : [entry.command ?? "", ...entry.args].filter(Boolean).join(" ");
            const iconKey = overlap ? overlap.descriptor.iconKey : "mcp-custom";
            const theme = getConnectorBrandTheme(iconKey);

            return (
              <div
                key={entry.registryName}
                data-testid={`mcp-registry-item-${entry.suggestedName}`}
                className={
                  catalogStyle
                    ? "flex flex-col gap-2.5 rounded-[10px] px-2.5 py-2.5 transition-colors hover:bg-[var(--ds-bg-hover)]/65"
                    : "flex flex-col gap-2.5 py-3 first:pt-1 last:pb-1"
                }
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="flex min-w-0 flex-1 items-center gap-3">
                    {catalogStyle && (
                      <span
                        className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[10px]"
                        style={{ backgroundColor: theme.tint }}
                      >
                        <ConnectorIcon iconKey={iconKey} variant="brand" className="h-5 w-5" />
                      </span>
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="truncate text-[13.5px] font-medium tracking-[-0.015em] text-[var(--ds-text-primary)]">
                          {entry.title}
                        </span>
                        <span className="rounded-full bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-muted)]">
                          {entry.transportKind === "http" ? "HTTP" : "stdio"}
                        </span>
                        {!catalogStyle && (
                          <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                            v{entry.version}
                          </span>
                        )}
                      </div>
                      {entry.description ? (
                        <p className="mt-0.5 line-clamp-1 text-[12px] text-[var(--ds-text-muted)]">
                          {entry.description}
                        </p>
                      ) : (
                        <p className="mt-0.5 truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                          {target}
                        </p>
                      )}
                      {!catalogStyle && entry.description && (
                        <p className="mt-1 truncate font-mono text-[11px] text-[var(--ds-text-muted)]">
                          {target}
                        </p>
                      )}
                    </div>
                  </div>

                  {isInstalled ? (
                    <span className="inline-flex h-7 shrink-0 items-center gap-1 px-2 text-[11.5px] text-[var(--ds-success-text)]">
                      <Check className="h-3.5 w-3.5" strokeWidth={2} />
                      <span>Installed</span>
                    </span>
                  ) : overlap ? (
                    <div className="flex shrink-0 items-center gap-1">
                      {!catalogStyle && (
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          disabled={isInstalling}
                          data-testid={`mcp-registry-install-${entry.suggestedName}`}
                          onClick={() => handleInstallClick(entry)}
                        >
                          {isInstalling ? (
                            <Loader2 className="h-3 w-3 animate-spin" />
                          ) : isConfiguring ? (
                            "Cancel"
                          ) : (
                            "Manual"
                          )}
                        </Button>
                      )}
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        data-testid={`mcp-registry-integrations-${entry.suggestedName}`}
                        onClick={() => {
                          if (onOpenManagedConnector) {
                            onOpenManagedConnector(overlap.descriptor.id);
                          } else {
                            openIntegrations({
                              tab: "catalog",
                              connectorId: overlap.descriptor.id,
                            });
                          }
                        }}
                      >
                        {overlap.connectedAccount ? (
                          <>
                            <Check
                              className="h-3 w-3 text-[var(--ds-success-text)]"
                              strokeWidth={2}
                            />
                            <span>Connected</span>
                          </>
                        ) : (
                          <>
                            <span>Built-in</span>
                            <ArrowUpRight className="h-3 w-3" strokeWidth={1.7} />
                          </>
                        )}
                      </Button>
                    </div>
                  ) : catalogStyle ? (
                    <button
                      type="button"
                      disabled={isInstalling}
                      aria-label={
                        isConfiguring ? `Cancel ${entry.title}` : `Install ${entry.title}`
                      }
                      title={isConfiguring ? "Cancel" : `Install ${entry.title}`}
                      data-testid={`mcp-registry-install-${entry.suggestedName}`}
                      onClick={() => handleInstallClick(entry)}
                      className="ds-focus-ring inline-flex h-8 w-8 shrink-0 cursor-pointer items-center justify-center rounded-full text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)] disabled:opacity-45"
                    >
                      {isInstalling ? (
                        <Loader2 className="h-4 w-4 animate-spin" />
                      ) : isConfiguring ? (
                        <X className="h-4 w-4" strokeWidth={1.75} />
                      ) : (
                        <Plus className="h-4 w-4" strokeWidth={1.75} />
                      )}
                    </button>
                  ) : (
                    <Button
                      type="button"
                      variant={isConfiguring ? "ghost" : "secondary"}
                      size="sm"
                      disabled={isInstalling}
                      data-testid={`mcp-registry-install-${entry.suggestedName}`}
                      onClick={() => handleInstallClick(entry)}
                    >
                      {isInstalling ? (
                        <Loader2 className="h-3 w-3 animate-spin" />
                      ) : isConfiguring ? (
                        "Cancel"
                      ) : (
                        "Install"
                      )}
                    </Button>
                  )}
                </div>

                {isConfiguring && (
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      void installEntry(entry, fieldValues);
                    }}
                    className="flex flex-col gap-2 rounded-[10px] bg-[var(--ds-bg-recessed)] p-3"
                  >
                    {entry.fields.map((field) => {
                      const inputId = `mcp-reg-${entry.suggestedName}-${field.name}`;
                      return (
                        <div key={field.name} className="flex flex-col gap-1">
                          <label
                            htmlFor={inputId}
                            className="flex items-center gap-1.5 text-[11px] text-[var(--ds-text-secondary)]"
                          >
                            {field.isSecret && (
                              <Lock className="h-3 w-3 text-[var(--ds-text-muted)]" />
                            )}
                            <span className="font-mono">{field.name}</span>
                            {field.isRequired ? (
                              <span className="text-[var(--ds-danger-text)]">*</span>
                            ) : (
                              <span className="text-[var(--ds-text-muted)]">(optional)</span>
                            )}
                          </label>
                          <Input
                            id={inputId}
                            type={field.isSecret ? "password" : "text"}
                            value={fieldValues[field.name] ?? ""}
                            data-testid={`mcp-registry-field-${field.name}`}
                            placeholder={field.description ?? field.name}
                            required={field.isRequired}
                            onChange={(e) =>
                              setFieldValues((prev) => ({
                                ...prev,
                                [field.name]: e.target.value,
                              }))
                            }
                            className="h-7 font-mono text-xs"
                          />
                        </div>
                      );
                    })}
                    <div className="flex items-center justify-end gap-2 pt-1">
                      <Button
                        type="submit"
                        variant="primary"
                        size="sm"
                        disabled={isInstalling}
                        data-testid={`mcp-registry-confirm-${entry.suggestedName}`}
                      >
                        Connect
                      </Button>
                    </div>
                  </form>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
