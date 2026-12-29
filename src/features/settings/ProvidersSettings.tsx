import { AlertTriangle, Check, KeyRound, RefreshCw, ShieldCheck, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ApiKeyAccountView,
  KeyValidationResult_Serialize,
  ProviderKind,
  ProviderStatusView_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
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
      className="flex flex-col gap-2 py-3 first:pt-1 last:pb-1"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Badge dotColor="var(--ds-status-green-mid)">API</Badge>
          <span className="text-xs text-[var(--ds-text-secondary)]">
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
          {providerMeta && (
            <Badge variant={providerMeta.kind === "aggregator" ? "subtle" : "muted"}>
              {providerMeta.kind === "aggregator" ? "Aggregator" : "Native"}
            </Badge>
          )}
          {account.isDefault && (
            <Badge
              data-testid={`default-account-badge-${account.id}`}
              dotColor="var(--ds-status-green-mid)"
            >
              Active
            </Badge>
          )}
          <span
            data-testid={`api-key-masked-${account.id}`}
            className="rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-0.5 font-mono text-[11px] text-[var(--ds-text-secondary)]"
          >
            {account.maskedKey}
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          {!account.isDefault && (
            <Button
              variant="secondary"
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
                variant="danger"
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
          className={`flex items-start gap-2 rounded-[6px] px-2.5 py-2 text-xs ${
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
  const apiKeys = credentialAccounts?.apiKeys ?? [];
  const busy = busyAction !== null;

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
      }
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <div className="flex flex-col gap-6" data-testid="providers-settings">
      {loadError && (
        <div
          role="alert"
          className="rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          {loadError}
        </div>
      )}

      <section
        data-testid="add-api-key-card"
        className="ds-border flex flex-col gap-3.5 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <KeyRound className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Add API Key
            </h4>
            <InfoTooltip
              label="API Keys"
              text="Add one or more API keys per provider or aggregator. Secrets are stored in your OS Keychain, never in plaintext files."
            />
          </div>
          <Badge dotColor="var(--ds-status-green-mid)">API Key</Badge>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label className="flex flex-col gap-1.5">
            <span className="text-xs font-normal text-[var(--ds-text-secondary)]">Provider</span>
            <select
              value={selectedProviderId}
              data-testid="api-key-provider-select"
              disabled={busy}
              onChange={(event) => {
                setSelectedProviderId(event.target.value);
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
                  {provider.displayName} ({provider.kind === "aggregator" ? "Aggregator" : "Native"}
                  )
                </option>
              ))}
            </select>
          </label>

          <Input
            label="Account label (optional)"
            value={labelDraft}
            onChange={(event) => setLabelDraft(event.target.value)}
            placeholder="Production, Personal, Client X..."
            aria-label="API key account label"
            data-testid="api-key-label-input"
            disabled={busy}
          />
        </div>

        {activeProvider && (
          <div className="flex flex-wrap items-center gap-2">
            <Badge variant={activeProvider.kind === "aggregator" ? "subtle" : "default"}>
              {activeProvider.kind === "aggregator" ? "Aggregator" : "Native"}
            </Badge>
            <span
              data-testid="api-key-provider-base-url"
              className="font-mono text-[11px] text-[var(--ds-text-muted)]"
            >
              {activeProvider.defaultBaseUrl}
            </span>
            {activeProvider.shadowedBySubscription && (
              <Badge
                data-testid={`provider-shadowed-${activeProvider.id}`}
                dotColor="var(--ds-status-blue)"
              >
                <ShieldCheck className="h-2.5 w-2.5" strokeWidth={1.75} />
                <span>Subscription also connected</span>
              </Badge>
            )}
          </div>
        )}

        <div className="flex flex-wrap items-center gap-2">
          <div className="min-w-[220px] flex-1">
            <Input
              type="password"
              autoComplete="off"
              value={apiKeyDraft}
              onChange={(event) => setApiKeyDraft(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  void handleAddKey(false);
                }
              }}
              placeholder={`Enter ${activeProvider?.displayName ?? "provider"} API key...`}
              aria-label="API key secret"
              data-testid="api-key-secret-input"
              disabled={busy}
            />
          </div>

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

          <Button
            variant="secondary"
            size="sm"
            data-testid="api-key-save-btn"
            disabled={busy || apiKeyDraft.trim().length === 0}
            onClick={() => void handleAddKey(true)}
          >
            <span>{busyAction === "skip" ? "Saving..." : "Save without test"}</span>
          </Button>
        </div>

        {feedback && (
          <div
            data-testid="add-api-key-feedback"
            role={feedback.tone === "error" ? "alert" : "status"}
            className={`flex items-start gap-2 rounded-[6px] px-2.5 py-2 text-xs ${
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

      <section
        className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6"
        data-testid="connected-api-keys-list"
      >
        <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
          Connected API Keys ({apiKeys.length})
        </h4>

        {providersLoading && !credentialAccounts ? (
          <p className="py-2 text-xs text-[var(--ds-text-muted)]">Loading API keys...</p>
        ) : apiKeys.length === 0 ? (
          <p className="py-2 text-xs text-[var(--ds-text-muted)]">No API keys added.</p>
        ) : (
          <div className="divide-y divide-[var(--ds-border-color)]">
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
