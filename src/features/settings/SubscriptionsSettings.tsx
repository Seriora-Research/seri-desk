import {
  AlertTriangle,
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  ExternalLink,
  FileDown,
  Loader2,
  LogOut,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type {
  CodexOAuthConfig,
  DeviceFlowChallenge,
  GrokOAuthConfig,
  SubscriptionStatus_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

interface CardFeedback {
  tone: "success" | "error";
  message: string;
}

const DEFAULT_GROK_CONFIG: GrokOAuthConfig = {
  issuer: "https://auth.x.ai",
  clientId: "b1a00492-073a-47ea-816f-4c329264a828",
  proxyBaseUrl: "https://cli-chat-proxy.grok.com/v1",
  clientVersion: "1.0.6",
};

const DEFAULT_CODEX_CONFIG: CodexOAuthConfig = {
  issuer: "https://auth.openai.com",
  clientId: "app_EMoamEEZ73f0CkXaXp7hrann",
  backendBaseUrl: "https://chatgpt.com/backend-api/codex",
  clientVersion: "0.148.0",
};

interface GrokCardProps {
  status: SubscriptionStatus_Serialize;
  config: GrokOAuthConfig;
}

function GrokSubscriptionCard({ status, config }: GrokCardProps) {
  const startGrokDeviceFlow = useAppSelector((s) => s.startGrokDeviceFlow);
  const completeGrokDeviceFlow = useAppSelector((s) => s.completeGrokDeviceFlow);
  const disconnectSubscription = useAppSelector((s) => s.disconnectSubscription);
  const cancelSubscriptionConnect = useAppSelector((s) => s.cancelSubscriptionConnect);
  const updateGrokOauthConfig = useAppSelector((s) => s.updateGrokOauthConfig);

  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const [connecting, setConnecting] = useState(false);
  const [challenge, setChallenge] = useState<DeviceFlowChallenge | null>(null);
  const [copied, setCopied] = useState(false);
  const [disconnecting, setDisconnecting] = useState(false);
  const [feedback, setFeedback] = useState<CardFeedback | null>(null);

  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [configDraft, setConfigDraft] = useState<GrokOAuthConfig>(config);
  const [savingConfig, setSavingConfig] = useState(false);

  useEffect(() => {
    setConfigDraft(config);
  }, [config]);

  const handleConnect = async () => {
    setConnecting(true);
    setFeedback(null);
    setChallenge(null);

    try {
      const nextChallenge = await startGrokDeviceFlow();
      if (!mountedRef.current) {
        return;
      }
      setChallenge(nextChallenge);

      await completeGrokDeviceFlow(
        nextChallenge.deviceCode,
        nextChallenge.intervalSecs,
        nextChallenge.expiresInSecs,
      );
      if (mountedRef.current) {
        setChallenge(null);
        setFeedback({ tone: "success", message: "Grok subscription connected." });
      }
    } catch (err) {
      if (mountedRef.current) {
        setChallenge(null);
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setConnecting(false);
      }
    }
  };

  const handleCancel = async () => {
    try {
      await cancelSubscriptionConnect("xai");
    } finally {
      if (mountedRef.current) {
        setChallenge(null);
        setConnecting(false);
      }
    }
  };

  const handleDisconnect = async () => {
    setDisconnecting(true);
    setFeedback(null);
    try {
      await disconnectSubscription("xai");
      if (mountedRef.current) {
        setFeedback({ tone: "success", message: "Grok subscription disconnected." });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setDisconnecting(false);
      }
    }
  };

  const handleCopyCode = async () => {
    if (!challenge) {
      return;
    }
    try {
      await navigator.clipboard?.writeText(challenge.userCode);
      setCopied(true);
      setTimeout(() => {
        if (mountedRef.current) {
          setCopied(false);
        }
      }, 1500);
    } catch {
      setCopied(false);
    }
  };

  const handleSaveConfig = async () => {
    setSavingConfig(true);
    setFeedback(null);
    try {
      await updateGrokOauthConfig(configDraft);
      if (mountedRef.current) {
        setFeedback({ tone: "success", message: "Grok OAuth config updated." });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setSavingConfig(false);
      }
    }
  };

  return (
    <article
      data-testid="subscription-card-xai"
      className="flex flex-col gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Sparkles className="h-4 w-4 text-[var(--text-secondary)]" strokeWidth={1.5} />
          <div>
            <div className="flex items-center gap-2">
              <h4 className="text-sm font-medium text-[var(--text-primary)]">Grok (xAI)</h4>
              <Badge
                data-testid="subscription-status-xai"
                className={
                  status.connected ? "border-[#26382b] bg-[#111c15] text-[#86efac]" : undefined
                }
                variant={status.connected ? "default" : "muted"}
              >
                {status.connected ? "Connected" : connecting ? "Authorizing..." : "Disconnected"}
              </Badge>
            </div>
            {status.connected && status.accountId && (
              <p
                data-testid="subscription-account-xai"
                className="mt-0.5 font-mono text-[11px] text-[var(--text-secondary)]"
              >
                Account: {status.accountId}
              </p>
            )}
          </div>
        </div>

        <div className="flex items-center gap-2">
          {connecting ? (
            <Button
              variant="secondary"
              size="sm"
              data-testid="cancel-grok-btn"
              onClick={() => void handleCancel()}
            >
              <X className="h-3 w-3" strokeWidth={1.5} />
              <span>Cancel</span>
            </Button>
          ) : status.connected ? (
            <Button
              variant="danger"
              size="sm"
              data-testid="disconnect-grok-btn"
              disabled={disconnecting}
              onClick={() => void handleDisconnect()}
            >
              <LogOut className="h-3 w-3" strokeWidth={1.5} />
              <span>{disconnecting ? "Disconnecting..." : "Disconnect"}</span>
            </Button>
          ) : (
            <Button
              variant="primary"
              size="sm"
              data-testid="connect-grok-btn"
              onClick={() => void handleConnect()}
            >
              <span>Connect Grok</span>
            </Button>
          )}
        </div>
      </div>

      {challenge && (
        <div
          data-testid="grok-device-challenge"
          className="flex flex-col gap-2.5 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-3"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-xs text-[var(--text-secondary)]">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--text-primary)]" />
              <span>Enter this code in your browser to authorize Seri:</span>
            </div>
            <Button variant="ghost" size="sm" onClick={() => void handleCopyCode()}>
              {copied ? (
                <>
                  <Check className="h-3 w-3" strokeWidth={1.75} />
                  <span>Copied</span>
                </>
              ) : (
                <>
                  <Copy className="h-3 w-3" strokeWidth={1.5} />
                  <span>Copy code</span>
                </>
              )}
            </Button>
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2">
            <code
              data-testid="grok-user-code"
              className="rounded border border-[var(--border-hairline)] bg-[var(--bg-primary)] px-3 py-1.5 font-mono text-sm font-medium tracking-widest text-[var(--text-primary)]"
            >
              {challenge.userCode}
            </code>
            <a
              href={challenge.verificationUriComplete}
              target="_blank"
              rel="noreferrer"
              data-testid="grok-verification-link"
              className="inline-flex items-center gap-1.5 text-xs text-[var(--text-primary)] underline decoration-[#3f3f4a] underline-offset-4 hover:decoration-[var(--text-primary)]"
            >
              <span>Open verification page</span>
              <ExternalLink className="h-3 w-3" strokeWidth={1.5} />
            </a>
          </div>
        </div>
      )}

      {status.borrowedClientWarning && (
        <div
          data-testid="grok-borrowed-warning"
          className="flex items-start gap-2 rounded-md border border-[#3f331d] bg-[#1a160f] px-3 py-2 text-[11px] leading-relaxed text-[#e4c47a]"
        >
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#fbbf24]" strokeWidth={1.5} />
          <span>{status.borrowedClientWarning}</span>
        </div>
      )}

      {feedback && (
        <div
          data-testid="grok-feedback"
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`rounded-md border px-2.5 py-2 text-xs ${
            feedback.tone === "error"
              ? "border-[#3f2226] bg-[#1a1113] text-[#f87171]"
              : "border-[#223629] bg-[#101a14] text-[#86efac]"
          }`}
        >
          {feedback.message}
        </div>
      )}

      <div className="border-t border-[var(--border-hairline)] pt-2.5">
        <button
          type="button"
          data-testid="grok-advanced-toggle"
          aria-expanded={advancedOpen}
          onClick={() => setAdvancedOpen((prev) => !prev)}
          className="flex items-center gap-1.5 text-xs text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
        >
          {advancedOpen ? (
            <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.5} />
          ) : (
            <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.5} />
          )}
          <span>Advanced OAuth config</span>
        </button>

        {advancedOpen && (
          <div className="mt-3 grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            <Input
              label="OIDC Issuer"
              value={configDraft.issuer}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, issuer: event.target.value }))
              }
              aria-label="Grok OIDC issuer"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />
            <Input
              label="Client ID"
              value={configDraft.clientId}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, clientId: event.target.value }))
              }
              aria-label="Grok client ID"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />
            <Input
              label="Proxy Base URL"
              value={configDraft.proxyBaseUrl}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, proxyBaseUrl: event.target.value }))
              }
              aria-label="Grok proxy base URL"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />
            <Input
              label="Client Version"
              value={configDraft.clientVersion}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, clientVersion: event.target.value }))
              }
              aria-label="Grok client version"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />

            <div className="flex items-center gap-2 pt-1 sm:col-span-2">
              <Button
                variant="primary"
                size="sm"
                data-testid="grok-config-save"
                disabled={savingConfig}
                onClick={() => void handleSaveConfig()}
              >
                {savingConfig ? "Saving..." : "Save config"}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={savingConfig}
                onClick={() => setConfigDraft({ ...DEFAULT_GROK_CONFIG })}
              >
                Reset defaults
              </Button>
            </div>
          </div>
        )}
      </div>
    </article>
  );
}

interface CodexCardProps {
  status: SubscriptionStatus_Serialize;
  config: CodexOAuthConfig;
}

function CodexSubscriptionCard({ status, config }: CodexCardProps) {
  const connectCodexSubscription = useAppSelector((s) => s.connectCodexSubscription);
  const importExternalCodexAuth = useAppSelector((s) => s.importExternalCodexAuth);
  const disconnectSubscription = useAppSelector((s) => s.disconnectSubscription);
  const cancelSubscriptionConnect = useAppSelector((s) => s.cancelSubscriptionConnect);
  const updateCodexOauthConfig = useAppSelector((s) => s.updateCodexOauthConfig);

  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const [connecting, setConnecting] = useState(false);
  const [importing, setImporting] = useState(false);
  const [disconnecting, setDisconnecting] = useState(false);
  const [feedback, setFeedback] = useState<CardFeedback | null>(null);

  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [configDraft, setConfigDraft] = useState<CodexOAuthConfig>(config);
  const [savingConfig, setSavingConfig] = useState(false);

  useEffect(() => {
    setConfigDraft(config);
  }, [config]);

  const handleConnect = async () => {
    setConnecting(true);
    setFeedback(null);
    try {
      await connectCodexSubscription();
      if (mountedRef.current) {
        setFeedback({ tone: "success", message: "ChatGPT subscription connected." });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setConnecting(false);
      }
    }
  };

  const handleCancel = async () => {
    try {
      await cancelSubscriptionConnect("openai");
    } finally {
      if (mountedRef.current) {
        setConnecting(false);
      }
    }
  };

  const handleImport = async () => {
    setImporting(true);
    setFeedback(null);
    try {
      await importExternalCodexAuth();
      if (mountedRef.current) {
        setFeedback({
          tone: "success",
          message: "Imported ChatGPT session from ~/.codex/auth.json.",
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setImporting(false);
      }
    }
  };

  const handleDisconnect = async () => {
    setDisconnecting(true);
    setFeedback(null);
    try {
      await disconnectSubscription("openai");
      if (mountedRef.current) {
        setFeedback({
          tone: "success",
          message: "Disconnected in Seri. ~/.codex/auth.json was not modified.",
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setDisconnecting(false);
      }
    }
  };

  const handleSaveConfig = async () => {
    setSavingConfig(true);
    setFeedback(null);
    try {
      await updateCodexOauthConfig(configDraft);
      if (mountedRef.current) {
        setFeedback({ tone: "success", message: "ChatGPT OAuth config updated." });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setSavingConfig(false);
      }
    }
  };

  return (
    <article
      data-testid="subscription-card-openai"
      className="flex flex-col gap-3 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)] p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <Sparkles className="h-4 w-4 text-[var(--text-secondary)]" strokeWidth={1.5} />
          <div>
            <div className="flex items-center gap-2">
              <h4 className="text-sm font-medium text-[var(--text-primary)]">
                ChatGPT (OpenAI / Codex)
              </h4>
              <Badge
                data-testid="subscription-status-openai"
                className={
                  status.connected ? "border-[#26382b] bg-[#111c15] text-[#86efac]" : undefined
                }
                variant={status.connected ? "default" : "muted"}
              >
                {status.connected
                  ? "Connected"
                  : connecting
                    ? "Waiting for browser..."
                    : "Disconnected"}
              </Badge>
              {status.connected && status.planType && (
                <Badge variant="subtle" data-testid="subscription-plan-openai">
                  {status.planType}
                </Badge>
              )}
            </div>
            {status.connected && status.accountId && (
              <p
                data-testid="subscription-account-openai"
                className="mt-0.5 font-mono text-[11px] text-[var(--text-secondary)]"
              >
                Account: {status.accountId}
              </p>
            )}
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {connecting ? (
            <Button
              variant="secondary"
              size="sm"
              data-testid="cancel-codex-btn"
              onClick={() => void handleCancel()}
            >
              <X className="h-3 w-3" strokeWidth={1.5} />
              <span>Cancel</span>
            </Button>
          ) : status.connected ? (
            <Button
              variant="danger"
              size="sm"
              data-testid="disconnect-codex-btn"
              disabled={disconnecting}
              onClick={() => void handleDisconnect()}
            >
              <LogOut className="h-3 w-3" strokeWidth={1.5} />
              <span>{disconnecting ? "Disconnecting..." : "Disconnect"}</span>
            </Button>
          ) : (
            <>
              <Button
                variant="primary"
                size="sm"
                data-testid="connect-codex-btn"
                disabled={importing}
                onClick={() => void handleConnect()}
              >
                <span>Connect ChatGPT</span>
              </Button>
              <Button
                variant="secondary"
                size="sm"
                data-testid="import-codex-btn"
                disabled={importing}
                onClick={() => void handleImport()}
              >
                <FileDown className="h-3 w-3" strokeWidth={1.5} />
                <span>{importing ? "Importing..." : "Import ~/.codex/auth.json"}</span>
              </Button>
            </>
          )}
        </div>
      </div>

      {connecting && (
        <div className="flex items-center gap-2 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-3 py-2 text-xs text-[var(--text-secondary)]">
          <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--text-primary)]" />
          <span>Complete sign-in in your browser. Waiting for loopback callback...</span>
        </div>
      )}

      {status.borrowedClientWarning && (
        <div
          data-testid="codex-borrowed-warning"
          className="flex items-start gap-2 rounded-md border border-[#3f331d] bg-[#1a160f] px-3 py-2 text-[11px] leading-relaxed text-[#e4c47a]"
        >
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#fbbf24]" strokeWidth={1.5} />
          <span>{status.borrowedClientWarning}</span>
        </div>
      )}

      {feedback && (
        <div
          data-testid="codex-feedback"
          role={feedback.tone === "error" ? "alert" : "status"}
          className={`rounded-md border px-2.5 py-2 text-xs ${
            feedback.tone === "error"
              ? "border-[#3f2226] bg-[#1a1113] text-[#f87171]"
              : "border-[#223629] bg-[#101a14] text-[#86efac]"
          }`}
        >
          {feedback.message}
        </div>
      )}

      <div className="border-t border-[var(--border-hairline)] pt-2.5">
        <button
          type="button"
          data-testid="codex-advanced-toggle"
          aria-expanded={advancedOpen}
          onClick={() => setAdvancedOpen((prev) => !prev)}
          className="flex items-center gap-1.5 text-xs text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
        >
          {advancedOpen ? (
            <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.5} />
          ) : (
            <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.5} />
          )}
          <span>Advanced OAuth config</span>
        </button>

        {advancedOpen && (
          <div className="mt-3 grid grid-cols-1 gap-2.5 sm:grid-cols-2">
            <Input
              label="OAuth Issuer"
              value={configDraft.issuer}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, issuer: event.target.value }))
              }
              aria-label="ChatGPT OAuth issuer"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />
            <Input
              label="Client ID"
              value={configDraft.clientId}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, clientId: event.target.value }))
              }
              aria-label="ChatGPT client ID"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />
            <Input
              label="Backend Base URL"
              value={configDraft.backendBaseUrl}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, backendBaseUrl: event.target.value }))
              }
              aria-label="ChatGPT backend base URL"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />
            <Input
              label="Client Version"
              value={configDraft.clientVersion}
              onChange={(event) =>
                setConfigDraft((prev) => ({ ...prev, clientVersion: event.target.value }))
              }
              aria-label="ChatGPT client version"
              className="font-mono text-[11px]"
              disabled={savingConfig}
            />

            <div className="flex items-center gap-2 pt-1 sm:col-span-2">
              <Button
                variant="primary"
                size="sm"
                data-testid="codex-config-save"
                disabled={savingConfig}
                onClick={() => void handleSaveConfig()}
              >
                {savingConfig ? "Saving..." : "Save config"}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={savingConfig}
                onClick={() => setConfigDraft({ ...DEFAULT_CODEX_CONFIG })}
              >
                Reset defaults
              </Button>
            </div>
          </div>
        )}
      </div>
    </article>
  );
}

export function SubscriptionsSettings() {
  const overview = useAppSelector((s) => s.subscriptionsOverview);
  const subscriptionsLoading = useAppSelector((s) => s.subscriptionsLoading);
  const refreshSubscriptionsOverview = useAppSelector((s) => s.refreshSubscriptionsOverview);

  const [loadError, setLoadError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    refreshSubscriptionsOverview().catch((err) => {
      if (active) {
        setLoadError(formatError(err));
      }
    });
    return () => {
      active = false;
    };
  }, [refreshSubscriptionsOverview]);

  return (
    <div className="flex flex-col gap-5" data-testid="subscriptions-settings">
      <div>
        <h3 className="text-sm font-medium text-[var(--text-primary)]">Consumer Subscriptions</h3>
        <p className="mt-0.5 text-xs text-[var(--text-secondary)]">
          Use your existing Grok or ChatGPT plan via OAuth. When connected, requests never fall back
          to a paid API key.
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

      {subscriptionsLoading && !overview ? (
        <p className="text-xs text-[var(--text-muted)]">Loading subscriptions...</p>
      ) : overview ? (
        <div className="flex flex-col gap-3">
          <GrokSubscriptionCard status={overview.grok} config={overview.grokConfig} />
          <CodexSubscriptionCard status={overview.codex} config={overview.codexConfig} />
        </div>
      ) : null}
    </div>
  );
}
