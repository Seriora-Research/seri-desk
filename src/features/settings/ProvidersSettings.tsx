import { AlertTriangle, Check, KeyRound, ShieldCheck, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";
import type {
  KeyValidationResult_Serialize,
  ProviderStatusView_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

interface ProviderRowFeedback {
  tone: "success" | "warning" | "error";
  message: string;
}

function feedbackFromValidation(result: KeyValidationResult_Serialize): ProviderRowFeedback {
  if (!result.ok) {
    return {
      tone: "error",
      message: result.error ?? "API key validation failed.",
    };
  }
  if (result.warning) {
    return {
      tone: "warning",
      message: `Saved with warning: ${result.warning}`,
    };
  }
  return {
    tone: "success",
    message: result.checked
      ? "Verified and saved to Keychain."
      : "Saved to Keychain without live test.",
  };
}

interface ProviderRowProps {
  provider: ProviderStatusView_Serialize;
}

function ProviderRow({ provider }: ProviderRowProps) {
  const saveProviderApiKey = useAppSelector((s) => s.saveProviderApiKey);
  const deleteProviderApiKey = useAppSelector((s) => s.deleteProviderApiKey);

  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [busyAction, setBusyAction] = useState<"test" | "skip" | "delete" | null>(null);
  const [feedback, setFeedback] = useState<ProviderRowFeedback | null>(null);

  const busy = busyAction !== null;

  const handleSave = async (skipValidation: boolean) => {
    const trimmed = apiKeyDraft.trim();
    if (trimmed.length === 0) {
      setFeedback({ tone: "error", message: "API key cannot be empty." });
      return;
    }

    setBusyAction(skipValidation ? "skip" : "test");
    setFeedback(null);
    try {
      const result = await saveProviderApiKey(provider.id, trimmed, skipValidation);
      setFeedback(feedbackFromValidation(result));
      if (result.ok) {
        setApiKeyDraft("");
      }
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
      await deleteProviderApiKey(provider.id);
      setFeedback({ tone: "success", message: "API key removed from Keychain." });
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <article
      data-testid={`provider-row-${provider.id}`}
      className="flex flex-col gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-2">
          <KeyRound
            className="h-3.5 w-3.5 shrink-0 text-[var(--text-secondary)]"
            strokeWidth={1.5}
          />
          <span className="truncate text-sm font-medium text-[var(--text-primary)]">
            {provider.displayName}
          </span>
          <Badge variant={provider.kind === "aggregator" ? "subtle" : "default"}>
            {provider.kind === "aggregator" ? "Aggregator" : "Native"}
          </Badge>
          {provider.shadowedBySubscription && (
            <Badge
              data-testid={`provider-shadowed-${provider.id}`}
              className="border-[#26382b] bg-[#111c15] text-[#86efac]"
            >
              <ShieldCheck className="h-2.5 w-2.5" strokeWidth={1.75} />
              <span>Covered by subscription</span>
            </Badge>
          )}
        </div>

        <div className="flex items-center gap-2">
          {provider.configured && provider.maskedKey ? (
            <span
              data-testid={`provider-masked-key-${provider.id}`}
              className="rounded border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-secondary)]"
            >
              {provider.maskedKey}
            </span>
          ) : (
            <Badge variant="muted">Not configured</Badge>
          )}
        </div>
      </div>

      <p className="font-mono text-[11px] text-[var(--text-muted)]">{provider.defaultBaseUrl}</p>

      {provider.configured && provider.shadowedBySubscription && (
        <p className="text-[11px] text-[var(--text-muted)]">
          API key is stored but unused while the {provider.displayName} subscription is connected.
          Failed subscription requests never fall back to this key.
        </p>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <div className="min-w-[200px] flex-1">
          <Input
            type="password"
            autoComplete="off"
            value={apiKeyDraft}
            onChange={(event) => setApiKeyDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                void handleSave(false);
              }
            }}
            placeholder={
              provider.configured
                ? `Replace ${provider.displayName} API key...`
                : `Enter ${provider.displayName} API key...`
            }
            aria-label={`${provider.displayName} API key`}
            data-testid={`provider-key-input-${provider.id}`}
            disabled={busy}
          />
        </div>

        <Button
          variant="primary"
          size="sm"
          data-testid={`provider-key-save-${provider.id}`}
          disabled={busy || apiKeyDraft.trim().length === 0}
          onClick={() => void handleSave(false)}
        >
          <Check className="h-3 w-3" strokeWidth={1.75} />
          <span>{busyAction === "test" ? "Testing..." : "Test & Save"}</span>
        </Button>

        <Button
          variant="secondary"
          size="sm"
          data-testid={`provider-key-save-offline-${provider.id}`}
          disabled={busy || apiKeyDraft.trim().length === 0}
          onClick={() => void handleSave(true)}
        >
          <span>{busyAction === "skip" ? "Saving..." : "Save without test"}</span>
        </Button>

        {provider.configured && (
          <Button
            variant="danger"
            size="sm"
            data-testid={`provider-key-delete-${provider.id}`}
            aria-label={`Remove ${provider.displayName} API key`}
            disabled={busy}
            onClick={() => void handleDelete()}
          >
            <Trash2 className="h-3 w-3" strokeWidth={1.5} />
            <span>{busyAction === "delete" ? "Removing..." : "Remove"}</span>
          </Button>
        )}
      </div>

      {feedback && (
        <div
          data-testid={`provider-feedback-${provider.id}`}
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`flex items-start gap-2 rounded-md border px-2.5 py-2 text-xs ${
            feedback.tone === "error"
              ? "border-[#3f2226] bg-[#1a1113] text-[#f87171]"
              : feedback.tone === "warning"
                ? "border-[#3f331d] bg-[#1a160f] text-[#fbbf24]"
                : "border-[#223629] bg-[#101a14] text-[#86efac]"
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
  const providersLoading = useAppSelector((s) => s.providersLoading);
  const refreshProviderStatuses = useAppSelector((s) => s.refreshProviderStatuses);

  const [loadError, setLoadError] = useState<string | null>(null);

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

  return (
    <div className="flex flex-col gap-5" data-testid="providers-settings">
      <div>
        <h3 className="text-sm font-medium text-[var(--text-primary)]">API Keys & Aggregators</h3>
        <p className="mt-0.5 text-xs text-[var(--text-secondary)]">
          Keys are validated with a minimal probe and stored in your OS Keychain, never in plaintext
          config files.
        </p>
      </div>

      {loadError && (
        <div
          role="alert"
          className="rounded-md border border-[#3f2226] bg-[#1a1113] px-3 py-2 text-xs text-[#f87171]"
        >
          {loadError}
        </div>
      )}

      {providersLoading && providerStatuses.length === 0 ? (
        <p className="text-xs text-[var(--text-muted)]">Loading providers...</p>
      ) : (
        <div className="flex flex-col gap-3">
          {providerStatuses.map((provider) => (
            <ProviderRow key={provider.id} provider={provider} />
          ))}
        </div>
      )}
    </div>
  );
}
