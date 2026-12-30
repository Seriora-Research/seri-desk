import {
  AlertCircle,
  ArrowLeft,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  ExternalLink,
  KeyRound,
  Loader2,
  Lock,
  Terminal,
} from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import type {
  ConnectorAccountView_Serialize,
  ConnectorAuthMode_Serialize,
  ConnectorDescriptor_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon, getConnectorBrandTheme } from "./ConnectorIcon";

interface SetupFlowRunnerProps {
  descriptor: ConnectorDescriptor_Serialize;
  onBack: () => void;
  onConnected: (account: ConnectorAccountView_Serialize) => void;
}

export function SetupFlowRunner({ descriptor, onBack, onConnected }: SetupFlowRunnerProps) {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const authProgress = useAppSelector((s) => s.connectorAuthProgress);
  const startConnectorOauth = useAppSelector((s) => s.startConnectorOauth);
  const connectConnectorSecret = useAppSelector((s) => s.connectConnectorSecret);
  const importConnectorLocal = useAppSelector((s) => s.importConnectorLocal);
  const cancelConnectorAuth = useAppSelector((s) => s.cancelConnectorAuth);
  const clearConnectorAuthProgress = useAppSelector((s) => s.clearConnectorAuthProgress);

  const [selectedModeId, setSelectedModeId] = useState<string>(descriptor.authModes[0]?.id ?? "");
  const [label, setLabel] = useState<string>(descriptor.displayName);
  const [readOnly, setReadOnly] = useState(false);
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [customClientId, setCustomClientId] = useState("");
  const [customClientSecret, setCustomClientSecret] = useState("");
  const [secretValues, setSecretValues] = useState<Record<string, string>>({});
  const [configValues, setConfigValues] = useState<Record<string, string>>({});
  const [autoMatchedHint, setAutoMatchedHint] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    setSelectedModeId(descriptor.authModes[0]?.id ?? "");
    setLabel(descriptor.displayName);
    setReadOnly(false);
    setAdvancedOpen(false);
    setCustomClientId("");
    setCustomClientSecret("");
    setSecretValues({});
    setConfigValues({});
    setAutoMatchedHint(null);
    setError(null);
    clearConnectorAuthProgress();
  }, [clearConnectorAuthProgress, descriptor]);

  const activeMode: ConnectorAuthMode_Serialize | undefined =
    descriptor.authModes.find((m) => m.id === selectedModeId) ?? descriptor.authModes[0];

  const handleCopy = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey((prev) => (prev === key ? null : prev)), 1500);
    } catch {
      // Clipboard API may be unavailable in headless tests
    }
  };

  const handleOAuthLaunch = async () => {
    if (!activeMode) return;
    setBusy(true);
    setError(null);
    try {
      const account = await startConnectorOauth({
        connectorId: descriptor.id,
        authModeId: activeMode.id,
        label: label.trim() || descriptor.displayName,
        readOnly,
        customClientId: customClientId.trim() || null,
        customClientSecret: customClientSecret.trim() || null,
        projectId: activeProjectId,
      });
      onConnected(account);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleCancelOAuth = async () => {
    await cancelConnectorAuth(descriptor.id);
    setBusy(false);
  };

  const handleLocalImport = async () => {
    if (!activeMode) return;
    setBusy(true);
    setError(null);
    try {
      const account = await importConnectorLocal({
        connectorId: descriptor.id,
        authModeId: activeMode.id,
        label: label.trim() || descriptor.displayName,
        projectId: activeProjectId,
      });
      onConnected(account);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSecretFieldChange = (
    fieldKey: string,
    isSecret: boolean,
    rawVal: string,
    smartPrefixRouting: boolean,
    allFields: ReadonlyArray<{
      key: string;
      label: string;
      prefixHint: string | null;
      fieldType: { kind: string };
    }>,
  ) => {
    if (smartPrefixRouting && rawVal.trim().length > 6) {
      const trimmed = rawVal.trim();
      const matched = allFields.find(
        (f) => f.prefixHint && trimmed.startsWith(f.prefixHint) && f.key !== fieldKey,
      );
      if (matched) {
        if (matched.fieldType.kind === "secret") {
          setSecretValues((prev) => ({ ...prev, [matched.key]: trimmed }));
        } else {
          setConfigValues((prev) => ({ ...prev, [matched.key]: trimmed }));
        }
        setAutoMatchedHint(`Auto-matched into "${matched.label}"`);
        return;
      }
    }
    setAutoMatchedHint(null);
    if (isSecret) {
      setSecretValues((prev) => ({ ...prev, [fieldKey]: rawVal }));
    } else {
      setConfigValues((prev) => ({ ...prev, [fieldKey]: rawVal }));
    }
  };

  const handleSecretSubmit = async (e: FormEvent) => {
    e.preventDefault();
    if (!activeMode) return;
    setBusy(true);
    setError(null);
    try {
      const account = await connectConnectorSecret({
        connectorId: descriptor.id,
        authModeId: activeMode.id,
        label: label.trim() || descriptor.displayName,
        secrets: secretValues,
        config: configValues,
        projectId: activeProjectId,
      });
      onConnected(account);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const activeOAuthUrl =
    authProgress &&
    authProgress.kind === "oauth-url-ready" &&
    authProgress.connectorId === descriptor.id
      ? authProgress.authorizeUrl
      : null;

  return (
    <div className="space-y-4" data-testid={`connector-setup-${descriptor.id}`}>
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={onBack}
            data-testid="connector-setup-back"
            className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2 py-1 text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <ArrowLeft className="h-3.5 w-3.5" strokeWidth={1.6} />
            Integrations
          </button>
          <span className="text-[var(--ds-text-muted)]">/</span>
          <div className="flex items-center gap-2">
            <span
              className="flex h-7 w-7 items-center justify-center rounded-[7px]"
              style={{ backgroundColor: getConnectorBrandTheme(descriptor.iconKey).tint }}
            >
              <ConnectorIcon iconKey={descriptor.iconKey} variant="brand" className="h-4 w-4" />
            </span>
            <span className="text-[14px] font-medium text-[var(--ds-text-primary)]">
              Connect {descriptor.displayName}
            </span>
          </div>
        </div>
        {descriptor.docsUrl && (
          <a
            href={descriptor.docsUrl}
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center gap-1 text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
          >
            Docs
            <ExternalLink className="h-3 w-3" strokeWidth={1.6} />
          </a>
        )}
      </div>

      {descriptor.authModes.length > 1 && (
        <div
          role="tablist"
          aria-label="Connection methods"
          className="inline-flex flex-wrap gap-1 rounded-[8px] bg-[var(--ds-bg-recessed)] p-1"
        >
          {descriptor.authModes.map((mode) => {
            const active = mode.id === activeMode?.id;
            return (
              <button
                key={mode.id}
                type="button"
                role="tab"
                aria-selected={active}
                data-testid={`connector-auth-mode-${mode.id}`}
                onClick={() => {
                  setSelectedModeId(mode.id);
                  setError(null);
                }}
                className={`ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-[12px] transition-colors ${
                  active
                    ? "bg-[var(--ds-bg-hover)] font-medium text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <span>{mode.label}</span>
                {mode.badge && <Badge variant="default">{mode.badge}</Badge>}
              </button>
            );
          })}
        </div>
      )}

      {activeMode && (
        <div className="space-y-4 rounded-[14px] bg-[var(--ds-bg-elevated)] p-5">
          <div className="space-y-1">
            <div className="text-[13px] font-medium text-[var(--ds-text-primary)]">
              {activeMode.label}
            </div>
            <p className="text-[12px] text-[var(--ds-text-secondary)]">{activeMode.description}</p>
          </div>

          <div className="space-y-1.5">
            <label
              htmlFor="connector-account-label"
              className="block text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
            >
              Account label
            </label>
            <Input
              id="connector-account-label"
              data-testid="connector-account-label-input"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
              placeholder={descriptor.displayName}
            />
          </div>

          {(activeMode.flow.kind === "mcp-oauth" || activeMode.flow.kind === "oauth-pkce") && (
            <div className="space-y-3">
              {activeMode.flow.scopesSummary.length > 0 && (
                <ul className="space-y-1 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2.5 text-[12px] text-[var(--ds-text-secondary)]">
                  {activeMode.flow.scopesSummary.map((line) => (
                    <li key={line} className="flex items-start gap-2">
                      <Check
                        className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
                        strokeWidth={1.8}
                      />
                      <span>{line}</span>
                    </li>
                  ))}
                </ul>
              )}

              {((activeMode.flow.kind === "mcp-oauth" && activeMode.flow.readonlyEndpointUrl) ||
                activeMode.flow.kind === "oauth-pkce") && (
                <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2">
                  <div>
                    <div className="text-[12px] font-medium text-[var(--ds-text-primary)]">
                      Read-only mode
                    </div>
                    <div className="text-[11px] text-[var(--ds-text-muted)]">
                      {activeMode.flow.kind === "mcp-oauth"
                        ? "Connect to the read-only endpoint so write tools are never exposed."
                        : "Request read-only scopes and hide write tools."}
                    </div>
                  </div>
                  <input
                    type="checkbox"
                    data-testid="connector-oauth-readonly-toggle"
                    checked={readOnly}
                    onChange={(e) => setReadOnly(e.target.checked)}
                    className="h-4 w-4 accent-[var(--ds-accent)]"
                  />
                </label>
              )}

              <div>
                <button
                  type="button"
                  onClick={() => setAdvancedOpen((v) => !v)}
                  className="inline-flex cursor-pointer items-center gap-1 text-[11.5px] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                >
                  {advancedOpen ? (
                    <ChevronDown className="h-3.5 w-3.5" />
                  ) : (
                    <ChevronRight className="h-3.5 w-3.5" />
                  )}
                  Advanced OAuth options
                </button>
                {advancedOpen && (
                  <div className="mt-2 space-y-2.5">
                    <div className="space-y-1">
                      <label
                        htmlFor="connector-custom-client-id"
                        className="block text-[11.5px] text-[var(--ds-text-secondary)]"
                      >
                        {activeMode.flow.kind === "oauth-pkce"
                          ? "Custom Client ID (optional — uses Seri's Desktop OAuth app by default)"
                          : "Custom Client ID (optional — defaults to Seri CIMD / DCR)"}
                      </label>
                      <Input
                        id="connector-custom-client-id"
                        data-testid="connector-custom-client-id-input"
                        value={customClientId}
                        onChange={(e) => setCustomClientId(e.target.value)}
                        placeholder={
                          activeMode.flow.kind === "oauth-pkce"
                            ? "123456.apps.googleusercontent.com"
                            : "https://... or custom client_id"
                        }
                      />
                    </div>
                    {activeMode.flow.kind === "oauth-pkce" && (
                      <div className="space-y-1">
                        <label
                          htmlFor="connector-custom-client-secret"
                          className="block text-[11.5px] text-[var(--ds-text-secondary)]"
                        >
                          Custom Client Secret (optional — stored only in OS Keychain)
                        </label>
                        <Input
                          id="connector-custom-client-secret"
                          type="password"
                          data-testid="connector-custom-client-secret-input"
                          value={customClientSecret}
                          onChange={(e) => setCustomClientSecret(e.target.value)}
                          placeholder="Paste Desktop OAuth client secret..."
                        />
                      </div>
                    )}
                  </div>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-2 pt-1">
                <Button
                  type="button"
                  variant="primary"
                  disabled={busy}
                  data-testid="connector-oauth-launch-btn"
                  onClick={() => void handleOAuthLaunch()}
                >
                  {busy ? (
                    <>
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      Waiting for browser…
                    </>
                  ) : (
                    <>
                      <ExternalLink className="h-3.5 w-3.5" />
                      Continue with {descriptor.displayName}
                    </>
                  )}
                </Button>
                {busy && (
                  <Button
                    type="button"
                    variant="secondary"
                    onClick={() => void handleCancelOAuth()}
                  >
                    Cancel
                  </Button>
                )}
                {busy && activeOAuthUrl && (
                  <Button
                    type="button"
                    variant="ghost"
                    onClick={() => void handleCopy("oauth-url", activeOAuthUrl)}
                  >
                    <Copy className="h-3.5 w-3.5" />
                    {copiedKey === "oauth-url" ? "Copied URL" : "Copy URL"}
                  </Button>
                )}
              </div>
            </div>
          )}

          {activeMode.flow.kind === "public-mcp" && (
            <div className="space-y-3">
              {activeMode.flow.scopesSummary.length > 0 && (
                <ul className="space-y-1 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2.5 text-[12px] text-[var(--ds-text-secondary)]">
                  {activeMode.flow.scopesSummary.map((line) => (
                    <li key={line} className="flex items-start gap-2">
                      <Check
                        className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
                        strokeWidth={1.8}
                      />
                      <span>{line}</span>
                    </li>
                  ))}
                </ul>
              )}
              <div className="flex flex-wrap items-center gap-2 pt-1">
                <Button
                  type="button"
                  variant="primary"
                  disabled={busy}
                  data-testid="connector-public-connect-btn"
                  onClick={() => void handleOAuthLaunch()}
                >
                  {busy ? (
                    <>
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      Connecting…
                    </>
                  ) : (
                    <>
                      <Check className="h-3.5 w-3.5" />
                      Connect {descriptor.displayName}
                    </>
                  )}
                </Button>
              </div>
            </div>
          )}

          {activeMode.flow.kind === "local-import" && (
            <div className="space-y-3">
              <div className="flex items-center gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-[12px] text-[var(--ds-text-secondary)]">
                <Terminal className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" />
                <span className="font-mono text-[11.5px]">{activeMode.flow.commandHint}</span>
                <span className="text-[var(--ds-text-muted)]">·</span>
                <span>{activeMode.flow.description}</span>
              </div>
              <Button
                type="button"
                variant="primary"
                disabled={busy}
                data-testid="connector-local-import-btn"
                onClick={() => void handleLocalImport()}
              >
                {busy ? (
                  <>
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    Importing…
                  </>
                ) : (
                  <>
                    <Terminal className="h-3.5 w-3.5" />
                    Import from {activeMode.flow.sourceLabel}
                  </>
                )}
              </Button>
            </div>
          )}

          {activeMode.flow.kind === "secret-paste" && (
            <form onSubmit={handleSecretSubmit} className="space-y-3">
              {activeMode.flow.helperActions.length > 0 && (
                <div className="flex flex-wrap items-center gap-2">
                  {activeMode.flow.helperActions.map((action) =>
                    action.kind === "open-url" ? (
                      <a
                        key={action.label}
                        href={action.url}
                        target="_blank"
                        rel="noreferrer"
                        className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2.5 py-1.5 text-[12px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]"
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                        {action.label}
                      </a>
                    ) : (
                      <Button
                        key={action.label}
                        type="button"
                        variant="secondary"
                        onClick={() => void handleCopy(action.label, action.snippet)}
                      >
                        <Copy className="h-3.5 w-3.5" />
                        {copiedKey === action.label ? "Copied" : action.label}
                      </Button>
                    ),
                  )}
                </div>
              )}

              {activeMode.flow.numberedHints.length > 0 && (
                <ol className="list-decimal space-y-1 pl-4 text-[11.5px] text-[var(--ds-text-secondary)]">
                  {activeMode.flow.numberedHints.map((hint) => (
                    <li key={hint}>{hint}</li>
                  ))}
                </ol>
              )}

              <div className="space-y-2.5">
                {activeMode.flow.fields.map((field) => {
                  const isSecret = field.fieldType.kind === "secret";
                  const val = isSecret
                    ? (secretValues[field.key] ?? "")
                    : (configValues[field.key] ?? field.defaultValue ?? "");
                  const flow = activeMode.flow;
                  const smartRouting = flow.kind === "secret-paste" && flow.smartPrefixRouting;
                  const allFields = flow.kind === "secret-paste" ? flow.fields : [];
                  return (
                    <div key={field.key} className="space-y-1">
                      <label
                        htmlFor={`connector-field-${field.key}`}
                        className="flex items-center gap-1.5 text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
                      >
                        {isSecret && <Lock className="h-3 w-3 text-[var(--ds-text-muted)]" />}
                        <span>{field.label}</span>
                        {field.required && (
                          <span className="text-[var(--ds-text-muted)]">(required)</span>
                        )}
                      </label>
                      <Input
                        id={`connector-field-${field.key}`}
                        data-testid={`connector-field-${field.key}`}
                        type={isSecret ? "password" : "text"}
                        value={val}
                        onChange={(e) =>
                          handleSecretFieldChange(
                            field.key,
                            isSecret,
                            e.target.value,
                            smartRouting,
                            allFields,
                          )
                        }
                        placeholder={field.placeholder ?? ""}
                      />
                    </div>
                  );
                })}
              </div>

              {autoMatchedHint && (
                <div className="text-[11px] text-[var(--ds-status-green-mid)]">
                  {autoMatchedHint}
                </div>
              )}

              <div className="flex items-center gap-2 pt-1">
                <Button
                  type="submit"
                  variant="primary"
                  disabled={busy}
                  data-testid="connector-secret-submit-btn"
                >
                  {busy ? (
                    <>
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      Verifying…
                    </>
                  ) : (
                    <>
                      <KeyRound className="h-3.5 w-3.5" />
                      Verify &amp; Connect
                    </>
                  )}
                </Button>
              </div>
            </form>
          )}

          {error && (
            <div
              role="alert"
              data-testid="connector-setup-error"
              className="flex items-start gap-2 rounded-[8px] bg-[var(--ds-danger-bg)] px-3 py-2 text-[12px] text-[var(--ds-danger-text)]"
            >
              <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span className="min-w-0 break-words">{error}</span>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
