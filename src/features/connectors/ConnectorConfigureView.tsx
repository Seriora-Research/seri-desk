import {
  AlertCircle,
  ArrowLeft,
  Check,
  Loader2,
  Power,
  RefreshCw,
  Trash2,
  Wrench,
} from "lucide-react";
import { useEffect, useState } from "react";
import type {
  ConnectorAccountView_Serialize,
  ConnectorDescriptor_Serialize,
  ConnectorToolView,
} from "../../bindings/tauri";
import { Badge, Button, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon } from "./ConnectorIcon";

interface ConnectorConfigureViewProps {
  account: ConnectorAccountView_Serialize;
  descriptor: ConnectorDescriptor_Serialize | null;
  onBack: () => void;
}

function statusDotColor(status: ConnectorAccountView_Serialize["status"]): string {
  switch (status) {
    case "connected":
      return "var(--ds-status-green-mid)";
    case "connecting":
    case "reconnecting":
      return "var(--ds-status-blue)";
    case "paused":
    case "reauth-required":
      return "var(--ds-status-orange)";
    case "error":
      return "var(--ds-status-red)";
    default:
      return "var(--ds-text-muted)";
  }
}

export function ConnectorConfigureView({
  account,
  descriptor,
  onBack,
}: ConnectorConfigureViewProps) {
  const projects = useAppSelector((s) => s.projects);
  const bindings = useAppSelector((s) => s.connectorBindings);
  const testConnectorAccount = useAppSelector((s) => s.testConnectorAccount);
  const updateConnectorAccount = useAppSelector((s) => s.updateConnectorAccount);
  const deleteConnectorAccount = useAppSelector((s) => s.deleteConnectorAccount);
  const upsertConnectorBinding = useAppSelector((s) => s.upsertConnectorBinding);
  const listConnectorTools = useAppSelector((s) => s.listConnectorTools);

  const [label, setLabel] = useState(account.label);
  const [testing, setTesting] = useState(false);
  const [saving, setSaving] = useState(false);
  const [tools, setTools] = useState<ConnectorToolView[]>([]);
  const [toolsLoading, setToolsLoading] = useState(false);
  const [feedback, setFeedback] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  useEffect(() => {
    setLabel(account.label);
  }, [account.label]);

  useEffect(() => {
    if (!descriptor?.capabilities.tools) return;
    let active = true;
    setToolsLoading(true);
    void listConnectorTools(account.id)
      .then((list) => {
        if (active) setTools(list);
      })
      .catch(() => {})
      .finally(() => {
        if (active) setToolsLoading(false);
      });
    return () => {
      active = false;
    };
  }, [account.id, descriptor?.capabilities.tools, listConnectorTools]);

  const accountBindings = bindings.filter((b) => b.accountId === account.id);

  const handleTest = async () => {
    setTesting(true);
    setFeedback(null);
    try {
      const res = await testConnectorAccount(account.id);
      setFeedback({
        kind: res.ok ? "ok" : "error",
        text: res.ok ? `${res.message} (${res.toolCount} tools)` : res.message,
      });
      if (res.ok && descriptor?.capabilities.tools) {
        const refreshed = await listConnectorTools(account.id);
        setTools(refreshed);
      }
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setTesting(false);
    }
  };

  const handleSaveLabel = async () => {
    const trimmed = label.trim();
    if (!trimmed || trimmed === account.label) return;
    setSaving(true);
    setFeedback(null);
    try {
      await updateConnectorAccount({
        accountId: account.id,
        label: trimmed,
        enabled: null,
        configJson: null,
      });
      setFeedback({ kind: "ok", text: "Account label updated." });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setSaving(false);
    }
  };

  const handleToggleEnabled = async () => {
    setSaving(true);
    setFeedback(null);
    try {
      await updateConnectorAccount({
        accountId: account.id,
        label: null,
        enabled: !account.enabled,
        configJson: null,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setSaving(false);
    }
  };

  const handleToggleProjectTools = async (projectId: string) => {
    const existing = accountBindings.find((b) => b.projectId === projectId && b.kind === "tools");
    try {
      await upsertConnectorBinding({
        id: existing?.id ?? null,
        accountId: account.id,
        projectId,
        kind: "tools",
        enabled: !(existing?.enabled ?? false),
        externalScopeJson: existing?.externalScopeJson ?? "{}",
        routingPolicyJson: existing?.routingPolicyJson ?? "{}",
      });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    }
  };

  const handleDisconnect = async () => {
    setSaving(true);
    try {
      await deleteConnectorAccount(account.id);
      onBack();
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
      setSaving(false);
    }
  };

  return (
    <div className="space-y-4" data-testid={`connector-config-${account.id}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onBack}
            data-testid="connector-config-back"
            className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2 py-1 text-[12px] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <ArrowLeft className="h-3.5 w-3.5" strokeWidth={1.6} />
            Integrations
          </button>
          <span className="text-[var(--ds-text-muted)]">/</span>
          <span className="ds-border flex h-6 w-6 items-center justify-center rounded-[6px] bg-[var(--ds-bg-recessed)]">
            <ConnectorIcon
              iconKey={descriptor?.iconKey ?? account.connectorId}
              className="h-3.5 w-3.5"
            />
          </span>
          <span className="text-[13px] font-medium text-[var(--ds-text-primary)]">
            {account.label}
          </span>
          <Badge variant="default" dotColor={statusDotColor(account.status)}>
            {account.status}
          </Badge>
        </div>

        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            variant="secondary"
            disabled={testing}
            data-testid="connector-test-btn"
            onClick={() => void handleTest()}
          >
            {testing ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
            Test
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={saving}
            data-testid="connector-toggle-enabled-btn"
            onClick={() => void handleToggleEnabled()}
          >
            <Power className="h-3.5 w-3.5" />
            {account.enabled ? "Pause" : "Enable"}
          </Button>
        </div>
      </div>

      {feedback && (
        <div
          role={feedback.kind === "error" ? "alert" : "status"}
          data-testid="connector-config-feedback"
          className={`flex items-center gap-2 rounded-[8px] px-3 py-2 text-[12px] ${
            feedback.kind === "error"
              ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
              : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]"
          }`}
        >
          {feedback.kind === "error" ? (
            <AlertCircle className="h-3.5 w-3.5 shrink-0" />
          ) : (
            <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]" />
          )}
          <span>{feedback.text}</span>
        </div>
      )}

      <div className="ds-border space-y-3 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4">
        <div className="text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
          Account
        </div>
        <div className="flex items-end gap-2">
          <div className="min-w-0 flex-1 space-y-1">
            <label
              htmlFor="connector-rename-input"
              className="block text-[11.5px] text-[var(--ds-text-secondary)]"
            >
              Label
            </label>
            <Input
              id="connector-rename-input"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
            />
          </div>
          <Button
            type="button"
            variant="secondary"
            disabled={saving || !label.trim() || label.trim() === account.label}
            onClick={() => void handleSaveLabel()}
          >
            Save
          </Button>
        </div>
        <div className="flex flex-wrap items-center gap-3 text-[11.5px] text-[var(--ds-text-muted)]">
          <span>Auth: {account.authKind}</span>
          {account.maskedHint && <span>Credential: {account.maskedHint}</span>}
        </div>
        {account.lastError && (
          <div className="text-[11.5px] text-[var(--ds-danger-text)]">
            Last error: {account.lastError}
          </div>
        )}
      </div>

      {descriptor?.capabilities.tools && (
        <div className="ds-border space-y-3 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
                Project tool access
              </div>
              <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
                Choose which projects can call {descriptor.displayName} tools. Mutating calls always
                go through your Permission Gate.
              </p>
            </div>
          </div>

          <div className="divide-y divide-[var(--ds-border-color)] rounded-[8px] ds-border">
            {projects.map((project) => {
              const binding = accountBindings.find(
                (b) => b.projectId === project.id && b.kind === "tools",
              );
              const enabled = Boolean(binding?.enabled);
              return (
                <label
                  key={project.id}
                  data-testid={`connector-project-binding-${project.id}`}
                  className="flex cursor-pointer items-center justify-between gap-3 px-3 py-2 text-[12.5px]"
                >
                  <span className="truncate text-[var(--ds-text-primary)]">{project.name}</span>
                  <input
                    type="checkbox"
                    checked={enabled}
                    onChange={() => void handleToggleProjectTools(project.id)}
                    className="h-4 w-4 accent-[var(--ds-accent)]"
                  />
                </label>
              );
            })}
          </div>
        </div>
      )}

      {descriptor?.capabilities.tools && (
        <div className="ds-border space-y-2.5 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-1.5 text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
              <Wrench className="h-3.5 w-3.5" />
              Discovered tools ({tools.length})
            </div>
            {toolsLoading && (
              <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--ds-text-muted)]" />
            )}
          </div>
          {tools.length === 0 ? (
            <p className="text-[12px] text-[var(--ds-text-muted)]">
              {toolsLoading ? "Discovering tools…" : "Click Test to refresh discovered tools."}
            </p>
          ) : (
            <div className="max-h-48 divide-y divide-[var(--ds-border-color)] overflow-y-auto rounded-[8px] ds-border">
              {tools.map((tool) => (
                <div
                  key={tool.qualifiedName}
                  className="flex items-start justify-between gap-3 px-3 py-2"
                >
                  <div className="min-w-0">
                    <div className="font-mono text-[11.5px] text-[var(--ds-text-primary)]">
                      {tool.name}
                    </div>
                    {tool.description && (
                      <div className="truncate text-[11px] text-[var(--ds-text-muted)]">
                        {tool.description}
                      </div>
                    )}
                  </div>
                  <Badge variant="default">{tool.readOnly ? "Read" : "Write"}</Badge>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      <div className="flex items-center justify-end pt-1">
        <InlineConfirm
          warning="Remove Keychain credentials?"
          confirmLabel="Disconnect"
          confirmTestId="connector-disconnect-confirm"
          busy={saving}
          resetKey={account.id}
          onConfirm={handleDisconnect}
        >
          {({ arm, disabled }) => (
            <Button
              type="button"
              variant="danger"
              disabled={disabled}
              data-testid="connector-disconnect-btn"
              onClick={arm}
            >
              <Trash2 className="h-3.5 w-3.5" />
              Disconnect
            </Button>
          )}
        </InlineConfirm>
      </div>
    </div>
  );
}
