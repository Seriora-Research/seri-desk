import { AlertCircle, Check, Loader2, Lock, Search, X } from "lucide-react";
import { type FormEvent, useCallback, useEffect, useRef, useState } from "react";
import type { McpKeyValueInput, McpRegistryServerEntry } from "../../bindings/tauri";
import { Button, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

export interface McpRegistryBrowserProps {
  onInstalled?: () => void;
}

export function McpRegistryBrowser({ onInstalled }: McpRegistryBrowserProps) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const mcpServers = useAppSelector((s) => s.mcpServers);
  const searchMcpRegistry = useAppSelector((s) => s.searchMcpRegistry);
  const saveUserMcpServer = useAppSelector((s) => s.saveUserMcpServer);

  const [query, setQuery] = useState("");
  const [entries, setEntries] = useState<McpRegistryServerEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [configuringName, setConfiguringName] = useState<string | null>(null);
  const [fieldValues, setFieldValues] = useState<Record<string, string>>({});
  const [installingName, setInstallingName] = useState<string | null>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);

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
    searchInputRef.current?.focus();
    void runSearch("");
  }, [runSearch]);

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
      <div className="flex flex-col gap-2">
        <p className="text-xs text-[#8E8E99]">
          Search the Official MCP Registry (
          <code className="font-mono">registry.modelcontextprotocol.io</code>). HTTP servers connect
          immediately; stdio servers still require explicit approval.
        </p>

        <form onSubmit={handleSearchSubmit} className="flex items-center gap-2">
          <div className="flex flex-1 items-center gap-2 rounded-lg border border-white/[0.08] bg-white/[0.025] px-3 py-1.5 focus-within:border-white/[0.18]">
            <Search className="h-3.5 w-3.5 shrink-0 text-[#71717A]" strokeWidth={1.6} />
            <input
              ref={searchInputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search MCP servers (e.g. context7, stripe, github, supabase)..."
              aria-label="Search MCP registry"
              data-testid="mcp-registry-search"
              className="w-full bg-transparent text-xs text-[#FAFAFA] placeholder:text-[#71717A] focus:outline-none"
            />
            {query.length > 0 && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => {
                  setQuery("");
                  void runSearch("");
                }}
                className="text-[#71717A] hover:text-[#FAFAFA]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>
            )}
          </div>
          <Button type="submit" variant="secondary" size="sm" disabled={loading}>
            {loading ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : "Search"}
          </Button>
        </form>
      </div>

      {error && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-lg bg-[#1a1113] px-3 py-2 text-xs text-[#fca5a5]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{error}</span>
        </div>
      )}

      {loading && entries.length === 0 ? (
        <div className="flex items-center gap-2 py-8 text-xs text-[#71717A]">
          <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.6} />
          <span>Searching registry...</span>
        </div>
      ) : entries.length === 0 ? (
        <p className="py-8 text-center text-xs text-[#71717A]">No matching MCP servers found.</p>
      ) : (
        <div className="divide-y divide-white/[0.06]">
          {entries.map((entry) => {
            const isInstalled = installedNames.has(entry.suggestedName);
            const isConfiguring = configuringName === entry.registryName;
            const isInstalling = installingName === entry.registryName;
            const target =
              entry.transportKind === "http"
                ? (entry.url ?? "")
                : [entry.command ?? "", ...entry.args].filter(Boolean).join(" ");

            return (
              <div
                key={entry.registryName}
                data-testid={`mcp-registry-item-${entry.suggestedName}`}
                className="flex flex-col gap-2.5 py-3 first:pt-1 last:pb-1"
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-[13px] font-semibold tracking-[-0.01em] text-[#FAFAFA]">
                        {entry.title}
                      </span>
                      <span className="text-[11px] text-[#71717A]">
                        {entry.transportKind === "http" ? "HTTP" : "stdio"}
                      </span>
                      <span className="font-mono text-[10.5px] text-[#52525B]">
                        v{entry.version}
                      </span>
                    </div>
                    {entry.description && (
                      <p className="mt-0.5 line-clamp-2 text-xs text-[#8E8E99]">
                        {entry.description}
                      </p>
                    )}
                    <p className="mt-1 truncate font-mono text-[11px] text-[#52525B]">{target}</p>
                  </div>

                  {isInstalled ? (
                    <span className="inline-flex h-7 shrink-0 items-center gap-1 px-2 text-[11.5px] text-[#86efac]">
                      <Check className="h-3.5 w-3.5" strokeWidth={2} />
                      <span>Installed</span>
                    </span>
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
                    className="ml-1 flex flex-col gap-2 border-l border-white/[0.08] pl-3"
                  >
                    {entry.fields.map((field) => {
                      const inputId = `mcp-reg-${entry.suggestedName}-${field.name}`;
                      return (
                        <div key={field.name} className="flex flex-col gap-1">
                          <label
                            htmlFor={inputId}
                            className="flex items-center gap-1.5 text-[11px] text-[#A1A1AA]"
                          >
                            {field.isSecret && <Lock className="h-3 w-3 text-[#71717A]" />}
                            <span className="font-mono">{field.name}</span>
                            {field.isRequired ? (
                              <span className="text-[#fca5a5]">*</span>
                            ) : (
                              <span className="text-[#52525B]">(optional)</span>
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
