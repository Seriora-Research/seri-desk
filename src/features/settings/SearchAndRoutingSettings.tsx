import { Check, GitBranch, Globe, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

interface RowFeedback {
  tone: "success" | "warning" | "error";
  message: string;
}

function WebSearchSettingsCard() {
  const webSearchConfig = useAppSelector((s) => s.webSearchConfig);
  const loadWebSearchConfig = useAppSelector((s) => s.loadWebSearchConfig);
  const saveWebSearchConfig = useAppSelector((s) => s.saveWebSearchConfig);

  const [provider, setProvider] = useState("duckduckgo");
  const [searxngUrl, setSearxngUrl] = useState("");
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState<RowFeedback | null>(null);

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
    <article data-testid="web-search-settings" className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Globe className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
          <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
            Web Search Provider
          </h4>
          <InfoTooltip
            label="Web Search Provider"
            text="Search backend for the built-in web_search tool in chat and web-enabled automations. API keys are stored in your OS Keychain."
          />
        </div>
        <Badge variant="muted">{provider}</Badge>
      </div>

      <div className="flex flex-col gap-2.5">
        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-[var(--ds-text-secondary)]">Provider</span>
          <select
            value={provider}
            data-testid="web-search-provider-select"
            disabled={busy}
            onChange={(event) => {
              setProvider(event.target.value);
              setApiKeyDraft("");
              setFeedback(null);
            }}
            className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
          >
            <option
              value="duckduckgo"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              DuckDuckGo (Default, no key required)
            </option>
            <option
              value="tavily"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Tavily Search API
            </option>
            <option
              value="brave"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              Brave Search API
            </option>
            <option
              value="searxng"
              className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
            >
              SearXNG (Self-hosted)
            </option>
          </select>
        </label>

        {needsKey && (
          <div className="flex flex-col gap-1">
            <div className="flex items-center justify-between gap-2">
              <label
                htmlFor="web-search-key-input"
                className="text-[11px] text-[var(--ds-text-secondary)]"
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
              className="text-[11px] text-[var(--ds-text-secondary)]"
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
          <InlineConfirm
            warning="Removes saved key."
            confirmLabel="Clear key"
            confirmAriaLabel="Confirm clear web search API key"
            confirmTestId="confirm-web-search-clear-key-btn"
            busy={busy}
            resetKey={provider}
            onConfirm={() => handleSave(true)}
          >
            {({ arm, disabled }) => (
              <Button
                variant="danger"
                size="sm"
                data-testid="web-search-clear-key-btn"
                disabled={disabled}
                onClick={arm}
              >
                <Trash2 className="h-3 w-3" strokeWidth={1.5} />
                <span>Clear key</span>
              </Button>
            )}
          </InlineConfirm>
        )}
      </div>

      {feedback && (
        <div
          data-testid="web-search-feedback"
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`flex items-start gap-2 rounded-[6px] px-2.5 py-2 text-xs ${
            feedback.tone === "error"
              ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
              : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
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
  const [feedback, setFeedback] = useState<RowFeedback | null>(null);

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
      className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6"
    >
      <div className="flex items-center gap-2">
        <GitBranch className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
        <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
          Subagent Role Routing
        </h4>
        <InfoTooltip
          label="Subagent Role Routing"
          text="Assign dedicated models to built-in subagent roles. Unset roles inherit the active chat model."
        />
      </div>

      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-[var(--ds-text-secondary)]">Explore subagent</span>
          <select
            value={exploreSpec}
            data-testid="subagent-route-explore"
            disabled={busy}
            onChange={(event) => {
              setExploreSpec(event.target.value);
              setFeedback(null);
            }}
            className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
          >
            <option value="" className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
              Inherit active model
            </option>
            {modelOptions.map((opt) => (
              <option
                key={opt.value}
                value={opt.value}
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                {opt.label}
              </option>
            ))}
          </select>
        </label>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] text-[var(--ds-text-secondary)]">Plan subagent</span>
          <select
            value={planSpec}
            data-testid="subagent-route-plan"
            disabled={busy}
            onChange={(event) => {
              setPlanSpec(event.target.value);
              setFeedback(null);
            }}
            className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
          >
            <option value="" className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
              Inherit active model
            </option>
            {modelOptions.map((opt) => (
              <option
                key={opt.value}
                value={opt.value}
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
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
          className={`flex items-start gap-2 rounded-[6px] px-2.5 py-2 text-xs ${
            feedback.tone === "error"
              ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
              : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
          }`}
        >
          <span>{feedback.message}</span>
        </div>
      )}
    </article>
  );
}

export function SearchAndRoutingSettings() {
  return (
    <div data-testid="search-routing-settings" className="flex flex-col gap-6">
      <WebSearchSettingsCard />
      <SubagentRoleRoutesCard />
    </div>
  );
}
