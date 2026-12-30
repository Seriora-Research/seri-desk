import { AlertCircle, ArrowUpRight, Lock, Plus, X } from "lucide-react";
import { type FormEvent, useMemo, useState } from "react";
import type { McpKeyValueInput } from "../../bindings/tauri";
import { Button, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import {
  findManagedConnectorForMcpUrl,
  findManagedConnectorInText,
} from "../connectors/mcpOverlap";

interface KeyValueDraft {
  id: number;
  key: string;
  value: string;
  isSecret: boolean;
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

export interface CustomMcpFormProps {
  onCancel: () => void;
  onSaved?: () => void;
  onOpenManagedConnector?: (connectorId: string) => void;
}

export function CustomMcpForm({ onCancel, onSaved, onOpenManagedConnector }: CustomMcpFormProps) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const connectorDescriptors = useAppSelector((s) => s.connectorDescriptors);
  const connectorAccounts = useAppSelector((s) => s.connectorAccounts);
  const saveUserMcpServer = useAppSelector((s) => s.saveUserMcpServer);
  const openIntegrations = useAppSelector((s) => s.openIntegrations);

  const [mcpTransport, setMcpTransport] = useState<"http" | "stdio">("http");
  const [mcpName, setMcpName] = useState("");
  const [mcpUrl, setMcpUrl] = useState("");
  const [mcpCommand, setMcpCommand] = useState("");
  const [mcpArgs, setMcpArgs] = useState("");
  const [kvRows, setKvRows] = useState<KeyValueDraft[]>([]);
  const [nextKvId, setNextKvId] = useState(1);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const draftOverlap = useMemo(() => {
    if (mcpTransport === "http") {
      return findManagedConnectorForMcpUrl(mcpUrl, connectorDescriptors, connectorAccounts);
    }
    return findManagedConnectorInText(
      `${mcpCommand} ${mcpArgs}`,
      connectorDescriptors,
      connectorAccounts,
    );
  }, [connectorAccounts, connectorDescriptors, mcpArgs, mcpCommand, mcpTransport, mcpUrl]);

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

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    setSaving(true);
    setError(null);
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
      setMcpName("");
      setMcpUrl("");
      setMcpCommand("");
      setMcpArgs("");
      setKvRows([]);
      onSaved?.();
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSaving(false);
    }
  };

  const canSave =
    !saving &&
    mcpName.trim().length > 0 &&
    (mcpTransport === "http" ? mcpUrl.trim().length > 0 : mcpCommand.trim().length > 0);

  return (
    <form
      data-testid="mcp-add-form"
      onSubmit={(e) => void handleSubmit(e)}
      className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-elevated)] p-4"
    >
      {error && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{error}</span>
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="inline-flex rounded-[7px] bg-[var(--ds-bg-recessed)] p-0.5">
          <button
            type="button"
            data-testid="mcp-transport-http"
            onClick={() => setMcpTransport("http")}
            className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
              mcpTransport === "http"
                ? "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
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
                ? "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            Stdio
          </button>
        </div>
        <span className="text-[11px] text-[var(--ds-text-muted)]">
          Secrets are stored in your OS Keychain
        </span>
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
            onClick={() => {
              if (onOpenManagedConnector) {
                onOpenManagedConnector(draftOverlap.descriptor.id);
              } else {
                openIntegrations({ tab: "catalog", connectorId: draftOverlap.descriptor.id });
              }
            }}
            className="ds-focus-ring inline-flex shrink-0 cursor-pointer items-center gap-1 rounded-[6px] font-medium text-[var(--ds-text-primary)] transition-colors hover:text-[var(--ds-accent)]"
          >
            <span>{draftOverlap.connectedAccount ? "Open Integrations" : "Use Integrations"}</span>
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
                title={row.isSecret ? "Stored in OS Keychain (secret)" : "Stored as plain config"}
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
          <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            size="sm"
            data-testid="mcp-save-submit"
            disabled={!canSave}
          >
            Save server
          </Button>
        </div>
      </div>
    </form>
  );
}
