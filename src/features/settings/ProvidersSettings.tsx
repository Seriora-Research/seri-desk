import {
  AlertTriangle,
  Check,
  GitBranch,
  Globe,
  KeyRound,
  ShieldCheck,
  Trash2,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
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

function WebSearchSettingsCard() {
  const webSearchConfig = useAppSelector((s) => s.webSearchConfig);
  const loadWebSearchConfig = useAppSelector((s) => s.loadWebSearchConfig);
  const saveWebSearchConfig = useAppSelector((s) => s.saveWebSearchConfig);

  const [provider, setProvider] = useState("duckduckgo");
  const [searxngUrl, setSearxngUrl] = useState("");
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<ProviderRowFeedback | null>(null);

  useEffect(() => {
    void loadWebSearchConfig().catch(() => {});
  }, [loadWebSearchConfig]);

  useEffect(() => {
    if (!webSearchConfig) {
      return;
    }
    setProvider(webSearchConfig.provider);
    setSearxngUrl(webSearchConfig.searxngUrl ?? "");
  }, [webSearchConfig]);

  const activeKeyConfigured =
    provider === "tavily"
      ? Boolean(webSearchConfig?.hasTavilyKey)
      : provider === "brave"
        ? Boolean(webSearchConfig?.hasBraveKey)
        : false;
  const needsKey = provider === "tavily" || provider === "brave";

  const handleSave = async (clearKey = false) => {
    setBusy(true);
    setFeedback(null);
    try {
      const apiKeyPayload = needsKey
        ? clearKey
          ? ""
          : apiKeyDraft.trim().length > 0
            ? apiKeyDraft.trim()
            : null
        : null;
      const updated = await saveWebSearchConfig({
        provider,
        searxngUrl: provider === "searxng" ? searxngUrl.trim() : null,
        apiKey: apiKeyPayload,
      });
      setProvider(updated.provider);
      setSearxngUrl(updated.searxngUrl ?? "");
      setApiKeyDraft("");
      setFeedback({
        tone: "success",
        message: clearKey ? "Web search API key cleared." : "Web search provider saved.",
      });
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <article
      data-testid="web-search-settings"
      className="flex flex-col gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Globe className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
          <h4 className="text-xs font-medium text-[var(--text-primary)]">Web Search Provider</h4>
        </div>
        <Badge variant="muted">{provider}</Badge>
      </div>

      <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
        Choose the search backend used by the built-in <span className="font-mono">web_search</span>{" "}
        tool in chat and web-enabled automations. API keys are stored in your OS Keychain.
      </p>

      <div className="flex flex-col gap-2.5">
        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-[var(--text-secondary)]">Provider</span>
          <select
            value={provider}
            data-testid="web-search-provider-select"
            disabled={busy}
            onChange={(event) => {
              setProvider(event.target.value);
              setApiKeyDraft("");
              setFeedback(null);
            }}
            className="h-8 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)] focus:border-[#3f3f4a] focus:outline-none"
          >
            <option value="duckduckgo">DuckDuckGo (Default, no key required)</option>
            <option value="tavily">Tavily Search API</option>
            <option value="brave">Brave Search API</option>
            <option value="searxng">SearXNG (Self-hosted)</option>
          </select>
        </label>

        {needsKey && (
          <div className="flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <label
                htmlFor="web-search-key-input"
                className="text-[11px] text-[var(--text-secondary)]"
              >
                {provider === "tavily" ? "Tavily API Key" : "Brave Search API Key"}
              </label>
              {activeKeyConfigured && <Badge variant="default">Key stored in Keychain</Badge>}
            </div>
            <Input
              id="web-search-key-input"
              type="password"
              autoComplete="off"
              value={apiKeyDraft}
              data-testid="web-search-key-input"
              placeholder={
                activeKeyConfigured
                  ? "Enter a new key to replace the stored Keychain secret..."
                  : `Enter ${provider === "tavily" ? "Tavily" : "Brave"} API key...`
              }
              disabled={busy}
              onChange={(event) => setApiKeyDraft(event.target.value)}
            />
          </div>
        )}

        {provider === "searxng" && (
          <div className="flex flex-col gap-1">
            <label
              htmlFor="web-search-searxng-input"
              className="text-[11px] text-[var(--text-secondary)]"
            >
              SearXNG Base URL
            </label>
            <Input
              id="web-search-searxng-input"
              value={searxngUrl}
              data-testid="web-search-searxng-input"
              placeholder="https://search.example.com"
              disabled={busy}
              onChange={(event) => setSearxngUrl(event.target.value)}
              className="font-mono text-xs"
            />
          </div>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2 pt-0.5">
        <Button
          variant="primary"
          size="sm"
          data-testid="web-search-save-btn"
          disabled={busy}
          onClick={() => void handleSave(false)}
        >
          <Check className="h-3 w-3" strokeWidth={1.75} />
          <span>{busy ? "Saving..." : "Save Web Search"}</span>
        </Button>

        {needsKey && activeKeyConfigured && (
          <Button
            variant="danger"
            size="sm"
            data-testid="web-search-clear-key-btn"
            disabled={busy}
            onClick={() => void handleSave(true)}
          >
            <Trash2 className="h-3 w-3" strokeWidth={1.5} />
            <span>Clear key</span>
          </Button>
        )}
      </div>

      {feedback && (
        <div
          data-testid="web-search-feedback"
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`flex items-start gap-2 rounded-md border px-2.5 py-2 text-xs ${
            feedback.tone === "error"
              ? "border-[#3f2226] bg-[#1a1113] text-[#f87171]"
              : "border-[#223629] bg-[#101a14] text-[#86efac]"
          }`}
        >
          <span>{feedback.message}</span>
        </div>
      )}
    </article>
  );
}

function SubagentRoleRoutesCard() {
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const subagentRoleRoutes = useAppSelector((s) => s.subagentRoleRoutes);
  const loadSubagentRoleRoutes = useAppSelector((s) => s.loadSubagentRoleRoutes);
  const saveSubagentRoleRoutes = useAppSelector((s) => s.saveSubagentRoleRoutes);
  const refreshCatalog = useAppSelector((s) => s.refreshCatalog);

  const [exploreSpec, setExploreSpec] = useState("");
  const [planSpec, setPlanSpec] = useState("");
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<ProviderRowFeedback | null>(null);

  useEffect(() => {
    void loadSubagentRoleRoutes().catch(() => {});
    if (catalogModels.length === 0) {
      void refreshCatalog(false).catch(() => {});
    }
  }, [catalogModels.length, loadSubagentRoleRoutes, refreshCatalog]);

  useEffect(() => {
    const routes = subagentRoleRoutes?.routes ?? [];
    setExploreSpec(routes.find((r) => r.role === "explore")?.modelSpec ?? "");
    setPlanSpec(routes.find((r) => r.role === "plan")?.modelSpec ?? "");
  }, [subagentRoleRoutes]);

  const modelOptions = useMemo(() => {
    const seen = new Map<string, string>();
    for (const model of catalogModels) {
      const value = `${model.providerId}/${model.modelId}`;
      if (!seen.has(value)) {
        seen.set(value, `${model.displayName} (${model.providerId})`);
      }
    }
    for (const current of [exploreSpec, planSpec]) {
      if (current && !seen.has(current)) {
        seen.set(current, current);
      }
    }
    return Array.from(seen.entries()).map(([value, label]) => ({ value, label }));
  }, [catalogModels, exploreSpec, planSpec]);

  const handleSave = async () => {
    setBusy(true);
    setFeedback(null);
    try {
      const preservedOtherRoles = (subagentRoleRoutes?.routes ?? []).filter(
        (r) => r.role !== "explore" && r.role !== "plan",
      );
      await saveSubagentRoleRoutes({
        routes: [
          ...preservedOtherRoles,
          { role: "explore", modelSpec: exploreSpec },
          { role: "plan", modelSpec: planSpec },
        ],
      });
      setFeedback({ tone: "success", message: "Subagent role routes saved." });
    } catch (err) {
      setFeedback({ tone: "error", message: formatError(err) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <article
      data-testid="subagent-routes-settings"
      className="flex flex-col gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
    >
      <div className="flex items-center gap-2">
        <GitBranch className="h-3.5 w-3.5 text-[var(--text-secondary)]" strokeWidth={1.5} />
        <h4 className="text-xs font-medium text-[var(--text-primary)]">Subagent Role Routing</h4>
      </div>

      <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
        Optionally assign dedicated models to built-in subagent roles. Unset roles inherit the
        active chat model.
      </p>

      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-[var(--text-secondary)]">Explore subagent</span>
          <select
            value={exploreSpec}
            data-testid="subagent-route-explore"
            disabled={busy}
            onChange={(event) => {
              setExploreSpec(event.target.value);
              setFeedback(null);
            }}
            className="h-8 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)] focus:border-[#3f3f4a] focus:outline-none"
          >
            <option value="">Inherit active model</option>
            {modelOptions.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
        </label>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-[var(--text-secondary)]">Plan subagent</span>
          <select
            value={planSpec}
            data-testid="subagent-route-plan"
            disabled={busy}
            onChange={(event) => {
              setPlanSpec(event.target.value);
              setFeedback(null);
            }}
            className="h-8 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)] focus:border-[#3f3f4a] focus:outline-none"
          >
            <option value="">Inherit active model</option>
            {modelOptions.map((opt) => (
              <option key={opt.value} value={opt.value}>
                {opt.label}
              </option>
            ))}
          </select>
        </label>
      </div>

      <div className="flex items-center gap-2 pt-0.5">
        <Button
          variant="primary"
          size="sm"
          data-testid="subagent-routes-save-btn"
          disabled={busy}
          onClick={() => void handleSave()}
        >
          <Check className="h-3 w-3" strokeWidth={1.75} />
          <span>{busy ? "Saving..." : "Save Role Routes"}</span>
        </Button>
      </div>

      {feedback && (
        <div
          data-testid="subagent-routes-feedback"
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`flex items-start gap-2 rounded-md border px-2.5 py-2 text-xs ${
            feedback.tone === "error"
              ? "border-[#3f2226] bg-[#1a1113] text-[#f87171]"
              : "border-[#223629] bg-[#101a14] text-[#86efac]"
          }`}
        >
          <span>{feedback.message}</span>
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

      <WebSearchSettingsCard />
      <SubagentRoleRoutesCard />
    </div>
  );
}
