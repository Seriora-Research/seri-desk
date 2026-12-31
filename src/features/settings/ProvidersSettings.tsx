import { AlertTriangle, Check, KeyRound, RefreshCw, Sparkles, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ApiKeyAccountView,
  KeyValidationResult_Serialize,
  ProviderKind,
  ProviderStatusView_Serialize,
} from "../../bindings/tauri";
import { ProviderLogo } from "../../components/ProviderLogo";
import { Badge, Button, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { AccountLabelEditor } from "./AccountLabelEditor";

interface RowFeedback {
  tone: "success" | "warning" | "error";
  message: string;
}

interface ProviderOptionMeta {
  id: string;
  displayName: string;
  kind: ProviderKind;
  defaultBaseUrl: string;
  shadowedBySubscription: boolean;
}

const FALLBACK_PROVIDERS: readonly ProviderOptionMeta[] = [
  {
    id: "anthropic",
    displayName: "Anthropic",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.anthropic.com/v1",
    shadowedBySubscription: false,
  },
  {
    id: "openai",
    displayName: "OpenAI",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.openai.com/v1",
    shadowedBySubscription: false,
  },
  {
    id: "google",
    displayName: "Google",
    kind: "nativeCloud",
    defaultBaseUrl: "https://generativelanguage.googleapis.com/v1beta",
    shadowedBySubscription: false,
  },
  {
    id: "xai",
    displayName: "xAI",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.x.ai/v1",
    shadowedBySubscription: false,
  },
  {
    id: "groq",
    displayName: "Groq",
    kind: "nativeCloud",
    defaultBaseUrl: "https://api.groq.com/openai/v1",
    shadowedBySubscription: false,
  },
  {
    id: "openrouter",
    displayName: "OpenRouter",
    kind: "aggregator",
    defaultBaseUrl: "https://openrouter.ai/api/v1",
    shadowedBySubscription: false,
  },
  {
    id: "vercel",
    displayName: "Vercel AI Gateway",
    kind: "aggregator",
    defaultBaseUrl: "https://ai-gateway.vercel.sh/v1",
    shadowedBySubscription: false,
  },
];

export function detectProviderFromApiKey(raw: string): string | null {
  const v = raw.trim();
  if (v.startsWith("sk-ant-")) return "anthropic";
  if (v.startsWith("sk-or-")) return "openrouter";
  if (v.startsWith("xai-")) return "xai";
  if (v.startsWith("gsk_")) return "groq";
  if (v.startsWith("AIza")) return "google";
  if (v.startsWith("vck_")) return "vercel";
  if (v.startsWith("sk-proj-") || v.startsWith("sk-svcacct-") || v.startsWith("sk-")) {
    return "openai";
  }
  return null;
}

function feedbackFromValidation(
  result: KeyValidationResult_Serialize,
  mode: "save" | "test",
): RowFeedback {
  if (!result.ok) {
    return {
      tone: "error",
      message: result.error ?? "API key validation failed.",
    };
  }
  if (result.warning) {
    return {
      tone: "warning",
      message:
        mode === "save" ? `Saved with warning: ${result.warning}` : `Warning: ${result.warning}`,
    };
  }
  if (mode === "test") {
    return {
      tone: "success",
      message: "Live key probe succeeded.",
    };
  }
  return {
    tone: "success",
    message: result.checked
      ? "Verified and saved to Keychain."
      : "Saved to Keychain without live test.",
  };
}

interface ApiKeyAccountCardProps {
  account: ApiKeyAccountView;
  providerMeta?: ProviderOptionMeta;
}

function ApiKeyAccountCard({ account, providerMeta }: ApiKeyAccountCardProps) {
  const renameCredentialAccount = useAppSelector((s) => s.renameCredentialAccount);
  const setDefaultCredentialAccount = useAppSelector((s) => s.setDefaultCredentialAccount);
  const testApiKeyAccount = useAppSelector((s) => s.testApiKeyAccount);
  const deleteCredentialAccount = useAppSelector((s) => s.deleteCredentialAccount);

  const [busyAction, setBusyAction] = useState<"default" | "test" | "delete" | null>(null);
  const [feedback, setFeedback] = useState<RowFeedback | null>(null);
  const busy = busyAction !== null;

  const handleRename = async (nextLabel: string) => {
    setFeedback(null);
    try {
      await renameCredentialAccount(account.id, nextLabel);
      setFeedback({ tone: "success", message: `Renamed to "${nextLabel}".` });
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    }
  };

  const handleSetDefault = async () => {
    setBusyAction("default");
    setFeedback(null);
    try {
      await setDefaultCredentialAccount(account.id);
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusyAction(null);
    }
  };

  const handleTest = async () => {
    setBusyAction("test");
    setFeedback(null);
    try {
      const result = await testApiKeyAccount(account.id);
      setFeedback(feedbackFromValidation(result, "test"));
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusyAction(null);
    }
  };

  const handleDelete = async () => {
    setBusyAction("delete");
    setFeedback(null);
    try {
      await deleteCredentialAccount(account.id);
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
      setBusyAction(null);
    }
  };

  return (
    <article
      data-testid={`api-key-account-${account.id}`}
      className="flex flex-col gap-2 px-4 py-3.5"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-3">
          <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[8px] bg-[var(--ds-bg-recessed)]">
            <ProviderLogo
              providerId={account.providerId}
              credentialKind="apiKey"
              className="h-3.5 w-3.5"
            />
          </div>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                {account.providerDisplayName}
              </span>
              <span aria-hidden="true" className="text-xs text-[var(--ds-text-muted)]">
                ·
              </span>
              <AccountLabelEditor
                accountId={account.id}
                label={account.label}
                disabled={busy}
                onRename={handleRename}
              />
              {account.isDefault && (
                <Badge
                  data-testid={`default-account-badge-${account.id}`}
                  dotColor="var(--ds-status-green-mid)"
                >
                  Active
                </Badge>
              )}
            </div>
            <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px] text-[var(--ds-text-muted)]">
              <span data-testid={`api-key-masked-${account.id}`} className="font-mono">
                {account.maskedKey}
              </span>
              <span>·</span>
              <span>OS Keychain</span>
              {providerMeta?.kind === "aggregator" && (
                <>
                  <span>·</span>
                  <span>Aggregator</span>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-1">
          {!account.isDefault && (
            <Button
              variant="ghost"
              size="sm"
              disabled={busy}
              data-testid={`set-default-account-${account.id}`}
              onClick={() => void handleSetDefault()}
            >
              Set active
            </Button>
          )}
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            data-testid={`test-api-key-${account.id}`}
            onClick={() => void handleTest()}
          >
            <RefreshCw
              className={`h-3 w-3 ${busyAction === "test" ? "animate-spin" : ""}`}
              strokeWidth={1.5}
            />
            <span>{busyAction === "test" ? "Testing..." : "Test"}</span>
          </Button>
          <InlineConfirm
            warning="Removes saved API key."
            confirmLabel="Delete"
            confirmAriaLabel={`Confirm delete ${account.label}`}
            confirmTestId={`confirm-delete-account-${account.id}`}
            disabled={busy}
            busy={busyAction === "delete"}
            onConfirm={handleDelete}
          >
            {({ arm, disabled }) => (
              <Button
                variant="ghost"
                size="sm"
                disabled={disabled}
                data-testid={`delete-account-${account.id}`}
                onClick={arm}
              >
                <Trash2 className="h-3 w-3" strokeWidth={1.5} />
                <span>{busyAction === "delete" ? "Deleting..." : "Delete"}</span>
              </Button>
            )}
          </InlineConfirm>
        </div>
      </div>

      {feedback && (
        <div
          data-testid={`api-key-feedback-${account.id}`}
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`flex items-start gap-2 rounded-[8px] px-3 py-2 text-xs ${
            feedback.tone === "error"
              ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
              : feedback.tone === "warning"
                ? "bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]"
                : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
          }`}
        >
          {feedback.tone !== "success" && (
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          )}
          <span className="leading-relaxed">{feedback.message}</span>
        </div>
      )}
    </article>
  );
}

export function ProvidersSettings() {
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const providersLoading = useAppSelector((s) => s.providersLoading);
  const refreshProviderStatuses = useAppSelector((s) => s.refreshProviderStatuses);
  const addApiKeyAccount = useAppSelector((s) => s.addApiKeyAccount);

  const [loadError, setLoadError] = useState<string | null>(null);
  const [selectedProviderId, setSelectedProviderId] = useState("anthropic");
  const [providerManuallySelected, setProviderManuallySelected] = useState(false);
  const [labelDraft, setLabelDraft] = useState("");
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [busyAction, setBusyAction] = useState<"test" | "skip" | null>(null);
  const [feedback, setFeedback] = useState<RowFeedback | null>(null);

  useEffect(() => {
    let active = true;
    refreshProviderStatuses().catch((err) => {
      if (active) {
        setLoadError(formatError(err));
      }
    });
    return () => {
      active = false;
    };
  }, [refreshProviderStatuses]);

  const providerOptions: ProviderOptionMeta[] = useMemo(() => {
    if (providerStatuses.length > 0) {
      return providerStatuses.map((p: ProviderStatusView_Serialize) => ({
        id: p.id,
        displayName: p.displayName,
        kind: p.kind,
        defaultBaseUrl: p.defaultBaseUrl,
        shadowedBySubscription: p.shadowedBySubscription,
      }));
    }
    return [...FALLBACK_PROVIDERS];
  }, [providerStatuses]);

  const providerById = useMemo(
    () => new Map(providerOptions.map((p) => [p.id, p])),
    [providerOptions],
  );
  const activeProvider = providerById.get(selectedProviderId) ?? providerOptions[0];
  const detectedProviderId = detectProviderFromApiKey(apiKeyDraft);
  const detectedProvider = detectedProviderId ? providerById.get(detectedProviderId) : undefined;
  const apiKeys = credentialAccounts?.apiKeys ?? [];
  const busy = busyAction !== null;

  const handleKeyInputChange = (value: string) => {
    setApiKeyDraft(value);
    if (value.trim().length === 0) {
      setProviderManuallySelected(false);
      return;
    }
    if (!providerManuallySelected) {
      const detected = detectProviderFromApiKey(value);
      if (detected && providerById.has(detected)) {
        setSelectedProviderId(detected);
      }
    }
  };

  const handleAddKey = async (skipValidation: boolean) => {
    const trimmedKey = apiKeyDraft.trim();
    if (trimmedKey.length === 0) {
      setFeedback({ tone: "error", message: "API key cannot be empty." });
      return;
    }

    setBusyAction(skipValidation ? "skip" : "test");
    setFeedback(null);
    try {
      const result = await addApiKeyAccount(
        activeProvider?.id ?? selectedProviderId,
        labelDraft.trim() || null,
        trimmedKey,
        skipValidation,
      );
      setFeedback(feedbackFromValidation(result.validation, "save"));
      if (result.validation.ok) {
        setApiKeyDraft("");
        setLabelDraft("");
        setProviderManuallySelected(false);
      }
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <div className="flex flex-col gap-5" data-testid="providers-settings">
      {loadError && (
        <div
          role="alert"
          className="rounded-[10px] bg-[var(--ds-danger-bg)] px-3.5 py-2.5 text-xs text-[var(--ds-danger-text)]"
        >
          {loadError}
        </div>
      )}

      <section
        data-testid="add-api-key-card"
        className="flex flex-col gap-3.5 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <KeyRound className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Quick add API key
            </h4>
          </div>
          {detectedProvider && !providerManuallySelected ? (
            <span
              data-testid="smart-paste-detected"
              className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-success-bg)] px-2.5 py-0.5 text-[11px] font-medium text-[var(--ds-success-text)]"
            >
              <Sparkles className="h-3 w-3" strokeWidth={1.5} />
              Detected: {detectedProvider.displayName}
            </span>
          ) : (
            <span className="text-[11px] text-[var(--ds-text-muted)]">
              Paste any key — auto-detects Anthropic, OpenAI, OpenRouter, xAI, Groq, Google
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-end gap-2.5">
          <div className="min-w-[220px] flex-[2]">
            <Input
              type="password"
              autoComplete="off"
              label="API key"
              value={apiKeyDraft}
              onChange={(event) => handleKeyInputChange(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  void handleAddKey(false);
                }
              }}
              placeholder="Paste sk-ant-..., sk-or-..., xai-..., gsk_..., or sk-..."
              aria-label="API key secret"
              data-testid="api-key-secret-input"
              disabled={busy}
            />
          </div>

          <label className="flex min-w-[165px] flex-1 flex-col gap-1.5">
            <span className="text-xs font-normal text-[var(--ds-text-secondary)]">Provider</span>
            <select
              value={selectedProviderId}
              data-testid="api-key-provider-select"
              disabled={busy}
              onChange={(event) => {
                setSelectedProviderId(event.target.value);
                setProviderManuallySelected(true);
                setFeedback(null);
              }}
              className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
            >
              {providerOptions.map((provider) => (
                <option
                  key={provider.id}
                  value={provider.id}
                  className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                >
                  {provider.displayName}
                </option>
              ))}
            </select>
          </label>

          <div className="min-w-[140px] flex-1">
            <Input
              label="Label (optional)"
              value={labelDraft}
              onChange={(event) => setLabelDraft(event.target.value)}
              placeholder="Personal, Work..."
              aria-label="API key account label"
              data-testid="api-key-label-input"
              disabled={busy}
            />
          </div>
        </div>

        <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
          {activeProvider ? (
            <span
              data-testid="api-key-provider-base-url"
              className="font-mono text-[11px] text-[var(--ds-text-muted)]"
            >
              {activeProvider.defaultBaseUrl}
            </span>
          ) : (
            <span />
          )}

          <div className="flex items-center gap-1.5">
            <Button
              variant="ghost"
              size="sm"
              data-testid="api-key-save-btn"
              disabled={busy || apiKeyDraft.trim().length === 0}
              onClick={() => void handleAddKey(true)}
            >
              <span>{busyAction === "skip" ? "Saving..." : "Save without test"}</span>
            </Button>
            <Button
              variant="primary"
              size="sm"
              data-testid="api-key-test-save-btn"
              disabled={busy || apiKeyDraft.trim().length === 0}
              onClick={() => void handleAddKey(false)}
            >
              <Check className="h-3 w-3" strokeWidth={1.75} />
              <span>{busyAction === "test" ? "Testing..." : "Test & Save"}</span>
            </Button>
          </div>
        </div>

        {feedback && (
          <div
            data-testid="add-api-key-feedback"
            role={feedback.tone === "error" ? "alert" : "status"}
            className={`flex items-start gap-2 rounded-[8px] px-3 py-2 text-xs ${
              feedback.tone === "error"
                ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
                : feedback.tone === "warning"
                  ? "bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]"
                  : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
            }`}
          >
            {feedback.tone !== "success" && (
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
            )}
            <span className="leading-relaxed">{feedback.message}</span>
          </div>
        )}
      </section>

      <section className="flex flex-col gap-2.5" data-testid="connected-api-keys-list">
        <h4 className="px-0.5 text-xs font-medium text-[var(--ds-text-secondary)]">
          Connected API Keys ({apiKeys.length})
        </h4>

        {providersLoading && !credentialAccounts ? (
          <div className="rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-6 text-center text-xs text-[var(--ds-text-muted)]">
            Loading API keys...
          </div>
        ) : apiKeys.length === 0 ? (
          <div className="rounded-[12px] bg-[var(--ds-bg-surface)] px-4 py-6 text-center text-xs text-[var(--ds-text-muted)]">
            No API keys added yet. Paste a key above to get started.
          </div>
        ) : (
          <div className="divide-y divide-[var(--ds-border-color)] overflow-hidden rounded-[12px] bg-[var(--ds-bg-surface)]">
            {apiKeys.map((account) => (
              <ApiKeyAccountCard
                key={account.id}
                account={account}
                providerMeta={providerById.get(account.providerId)}
              />
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
