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
  RefreshCw,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type {
  CodexOAuthConfig,
  DeviceFlowChallenge,
  GrokOAuthConfig,
  SubscriptionAccountView_Serialize,
} from "../../bindings/tauri";
import { ProviderLogo } from "../../components/ProviderLogo";
import { Badge, Button, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { AccountLabelEditor } from "./AccountLabelEditor";

type SubscriptionServiceId = "openai" | "xai";

interface CardFeedback {
  tone: "success" | "error";
  message: string;
}

const DEFAULT_GROK_CONFIG: GrokOAuthConfig = {
  issuer: "https://auth.x.ai",
  clientId: "b1a00492-073a-47ea-816f-4c329264a828",
  proxyBaseUrl: "https://cli-chat-proxy.grok.com/v1",
  clientVersion: "1.0.44",
};

const DEFAULT_CODEX_CONFIG: CodexOAuthConfig = {
  issuer: "https://auth.openai.com",
  clientId: "app_EMoamEEZ73f0CkXaXp7hrann",
  backendBaseUrl: "https://chatgpt.com/backend-api/codex",
  clientVersion: "0.148.0",
};

const GROK_NOTICE =
  "This uses Grok Build's OAuth client id, which seri does not own. Traffic from the connected account is attributed to that id. If xAI rate-limits, revokes, or rotates it, this subscription stops working, and every other harness using the same id breaks at the same moment.";

const CODEX_NOTICE =
  "This uses Codex CLI's OAuth client id, which seri does not own. Traffic from the connected account is attributed to that id. If OpenAI rate-limits, revokes, or rotates it, this subscription stops working, and every other harness using the same id breaks at the same moment.";

const EXPIRING_SOON_MS = 15 * 60 * 1000;

function subscriptionExpiryBadge(account: SubscriptionAccountView_Serialize): {
  label: string;
  dotColor?: string;
  variant?: "default" | "muted" | "subtle";
} {
  if (!account.connected) {
    return {
      label: "Disconnected",
      variant: "muted",
    };
  }
  if (account.expiresAtMs !== null) {
    const remaining = account.expiresAtMs - Date.now();
    if (remaining <= 0) {
      return {
        label: "Expired",
        dotColor: "var(--ds-status-red)",
      };
    }
    if (remaining <= EXPIRING_SOON_MS) {
      return {
        label: "Expiring soon",
        dotColor: "var(--ds-status-orange)",
      };
    }
  }
  return {
    label: "Connected",
    dotColor: "var(--ds-status-green-mid)",
  };
}

export function SubscriptionsSettings() {
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const overview = useAppSelector((s) => s.subscriptionsOverview);
  const subscriptionsLoading = useAppSelector((s) => s.subscriptionsLoading);
  const refreshSubscriptionsOverview = useAppSelector((s) => s.refreshSubscriptionsOverview);
  const startGrokDeviceFlow = useAppSelector((s) => s.startGrokDeviceFlow);
  const completeGrokDeviceFlowAccount = useAppSelector((s) => s.completeGrokDeviceFlowAccount);
  const connectCodexSubscriptionAccount = useAppSelector((s) => s.connectCodexSubscriptionAccount);
  const importExternalCodexAuthAccount = useAppSelector((s) => s.importExternalCodexAuthAccount);
  const cancelSubscriptionConnect = useAppSelector((s) => s.cancelSubscriptionConnect);
  const renameCredentialAccount = useAppSelector((s) => s.renameCredentialAccount);
  const setDefaultCredentialAccount = useAppSelector((s) => s.setDefaultCredentialAccount);
  const disconnectSubscriptionAccount = useAppSelector((s) => s.disconnectSubscriptionAccount);
  const updateGrokOauthConfig = useAppSelector((s) => s.updateGrokOauthConfig);
  const updateCodexOauthConfig = useAppSelector((s) => s.updateCodexOauthConfig);
  const acpStatus = useAppSelector((s) => s.acpStatus);
  const acpLoading = useAppSelector((s) => s.acpLoading);
  const refreshAcpStatus = useAppSelector((s) => s.refreshAcpStatus);
  const refreshAcpModels = useAppSelector((s) => s.refreshAcpModels);
  const startAcpLogin = useAppSelector((s) => s.startAcpLogin);
  const setAcpBinaryPath = useAppSelector((s) => s.setAcpBinaryPath);

  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const [loadError, setLoadError] = useState<string | null>(null);
  const [selectedService, setSelectedService] = useState<SubscriptionServiceId>("openai");
  const [labelDraft, setLabelDraft] = useState("");
  const [connectingService, setConnectingService] = useState<SubscriptionServiceId | null>(null);
  const [reconnectingId, setReconnectingId] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [busyAccountId, setBusyAccountId] = useState<string | null>(null);
  const [challenge, setChallenge] = useState<DeviceFlowChallenge | null>(null);
  const [copied, setCopied] = useState(false);
  const [feedback, setFeedback] = useState<CardFeedback | null>(null);

  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [grokDraft, setGrokDraft] = useState<GrokOAuthConfig>(
    credentialAccounts?.grokConfig ?? overview?.grokConfig ?? DEFAULT_GROK_CONFIG,
  );
  const [codexDraft, setCodexDraft] = useState<CodexOAuthConfig>(
    credentialAccounts?.codexConfig ?? overview?.codexConfig ?? DEFAULT_CODEX_CONFIG,
  );
  const [savingConfig, setSavingConfig] = useState(false);
  const [acpPathOpen, setAcpPathOpen] = useState(false);
  const [acpPathDraft, setAcpPathDraft] = useState(acpStatus?.customBinaryPath ?? "");
  const [acpBusy, setAcpBusy] = useState<"login" | "refresh" | "path" | null>(null);
  const [acpFeedback, setAcpFeedback] = useState<CardFeedback | null>(null);

  useEffect(() => {
    let active = true;
    refreshSubscriptionsOverview().catch((err) => {
      if (active) {
        setLoadError(formatError(err));
      }
    });
    refreshAcpStatus().catch(() => {
      // Non-fatal: card renders actionable status/error state.
    });
    return () => {
      active = false;
    };
  }, [refreshSubscriptionsOverview, refreshAcpStatus]);

  useEffect(() => {
    setAcpPathDraft(acpStatus?.customBinaryPath ?? "");
  }, [acpStatus?.customBinaryPath]);

  const effectiveGrokConfig =
    credentialAccounts?.grokConfig ?? overview?.grokConfig ?? DEFAULT_GROK_CONFIG;
  const effectiveCodexConfig =
    credentialAccounts?.codexConfig ?? overview?.codexConfig ?? DEFAULT_CODEX_CONFIG;

  useEffect(() => {
    setGrokDraft(effectiveGrokConfig);
  }, [effectiveGrokConfig]);

  useEffect(() => {
    setCodexDraft(effectiveCodexConfig);
  }, [effectiveCodexConfig]);

  const subscriptions = credentialAccounts?.subscriptions ?? [];
  const connecting = connectingService !== null;

  const startGrokFlow = async (label: string | null, existingAccountId: string | null) => {
    setConnectingService("xai");
    setReconnectingId(existingAccountId);
    setFeedback(null);
    setChallenge(null);

    try {
      const nextChallenge = await startGrokDeviceFlow();
      if (!mountedRef.current) {
        return;
      }
      setChallenge(nextChallenge);

      const connected = await completeGrokDeviceFlowAccount(
        nextChallenge.deviceCode,
        nextChallenge.intervalSecs,
        nextChallenge.expiresInSecs,
        label,
        existingAccountId,
      );
      if (mountedRef.current) {
        setChallenge(null);
        if (!existingAccountId) {
          setLabelDraft("");
        }
        setFeedback({
          tone: "success",
          message: existingAccountId
            ? `Reconnected Grok subscription "${connected.label}".`
            : `Connected Grok subscription "${connected.label}".`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setChallenge(null);
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setConnectingService(null);
        setReconnectingId(null);
      }
    }
  };

  const startCodexFlow = async (label: string | null, existingAccountId: string | null) => {
    setConnectingService("openai");
    setReconnectingId(existingAccountId);
    setFeedback(null);

    try {
      const connected = await connectCodexSubscriptionAccount(label, existingAccountId);
      if (mountedRef.current) {
        if (!existingAccountId) {
          setLabelDraft("");
        }
        setFeedback({
          tone: "success",
          message: existingAccountId
            ? `Reconnected ChatGPT subscription "${connected.label}".`
            : `Connected ChatGPT subscription "${connected.label}".`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setConnectingService(null);
        setReconnectingId(null);
      }
    }
  };

  const handleConnect = async () => {
    const trimmedLabel = labelDraft.trim() || null;
    if (selectedService === "xai") {
      await startGrokFlow(trimmedLabel, null);
    } else {
      await startCodexFlow(trimmedLabel, null);
    }
  };

  const handleImportCodex = async () => {
    setImporting(true);
    setFeedback(null);
    const trimmedLabel = labelDraft.trim() || null;
    try {
      const imported = await importExternalCodexAuthAccount(trimmedLabel);
      if (mountedRef.current) {
        setLabelDraft("");
        setFeedback({
          tone: "success",
          message: `Imported ChatGPT session "${imported.label}" from ~/.codex/auth.json.`,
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

  const handleCancel = async () => {
    const target = connectingService ?? selectedService;
    try {
      await cancelSubscriptionConnect(target);
    } finally {
      if (mountedRef.current) {
        setChallenge(null);
        setConnectingService(null);
        setReconnectingId(null);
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
      window.setTimeout(() => {
        if (mountedRef.current) {
          setCopied(false);
        }
      }, 1500);
    } catch {
      setCopied(false);
    }
  };

  const handleReconnect = async (account: SubscriptionAccountView_Serialize) => {
    if (account.providerId === "xai") {
      setSelectedService("xai");
      await startGrokFlow(null, account.id);
    } else {
      setSelectedService("openai");
      await startCodexFlow(null, account.id);
    }
  };

  const handleRename = async (accountId: string, nextLabel: string) => {
    setFeedback(null);
    try {
      const updated = await renameCredentialAccount(accountId, nextLabel);
      if (mountedRef.current) {
        setFeedback({
          tone: "success",
          message: `Renamed subscription to "${updated.label}".`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    }
  };

  const handleSetDefault = async (account: SubscriptionAccountView_Serialize) => {
    setBusyAccountId(account.id);
    setFeedback(null);
    try {
      await setDefaultCredentialAccount(account.id);
      if (mountedRef.current) {
        setFeedback({
          tone: "success",
          message: `"${account.label}" is now the active ${account.serviceDisplayName} subscription.`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setBusyAccountId(null);
      }
    }
  };

  const handleDisconnect = async (account: SubscriptionAccountView_Serialize) => {
    setBusyAccountId(account.id);
    setFeedback(null);
    try {
      await disconnectSubscriptionAccount(account.id);
      if (mountedRef.current) {
        setFeedback({
          tone: "success",
          message:
            account.providerId === "openai"
              ? `Disconnected "${account.label}" in Seri. ~/.codex/auth.json was not modified.`
              : `Disconnected "${account.label}".`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setFeedback({ tone: "error", message: formatError(err) });
      }
    } finally {
      if (mountedRef.current) {
        setBusyAccountId(null);
      }
    }
  };

  const handleSaveConfig = async () => {
    setSavingConfig(true);
    setFeedback(null);
    try {
      if (selectedService === "xai") {
        await updateGrokOauthConfig(grokDraft);
        if (mountedRef.current) {
          setFeedback({ tone: "success", message: "Grok OAuth config updated." });
        }
      } else {
        await updateCodexOauthConfig(codexDraft);
        if (mountedRef.current) {
          setFeedback({ tone: "success", message: "ChatGPT OAuth config updated." });
        }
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

  const activeBorrowedWarning =
    selectedService === "xai"
      ? (overview?.grok.borrowedClientWarning ?? GROK_NOTICE)
      : (overview?.codex.borrowedClientWarning ?? CODEX_NOTICE);

  return (
    <div className="flex flex-col gap-5" data-testid="subscriptions-settings">
      <div>
        <h3 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
          Consumer Subscriptions
        </h3>
        <p className="mt-0.5 text-xs text-[var(--ds-text-secondary)]">
          Connect one or more ChatGPT or Grok subscriptions via OAuth. Subscription requests never
          silently fall back to a metered API key.
        </p>
      </div>

      {loadError && (
        <div
          role="alert"
          className="rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          {loadError}
        </div>
      )}

      <section
        data-testid="add-subscription-card"
        className="ds-border flex flex-col gap-3.5 rounded-[12px] bg-[var(--ds-bg-canvas)] p-4"
      >
        <div className="flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Sparkles className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={1.5} />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Connect a Subscription
            </h4>
          </div>
          <Badge dotColor="var(--ds-status-blue)">OAuth Sub</Badge>
        </div>

        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
          <label className="flex flex-col gap-1.5">
            <span className="text-xs font-normal text-[var(--ds-text-secondary)]">Service</span>
            <select
              value={selectedService}
              data-testid="subscription-service-select"
              disabled={connecting || importing}
              onChange={(event) => {
                setSelectedService(event.target.value as SubscriptionServiceId);
                setFeedback(null);
              }}
              className="ds-input h-8 px-2.5 text-xs transition-shadow disabled:opacity-50"
            >
              <option
                value="openai"
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                ChatGPT (OpenAI / Codex)
              </option>
              <option
                value="xai"
                className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
              >
                Grok (xAI)
              </option>
            </select>
          </label>

          <Input
            label="Account label (optional)"
            value={labelDraft}
            onChange={(event) => setLabelDraft(event.target.value)}
            placeholder="Personal, Work, Team #2..."
            aria-label="Subscription account label"
            data-testid="subscription-label-input"
            disabled={connecting || importing}
          />
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {connecting ? (
            <Button
              variant="secondary"
              size="sm"
              data-testid="cancel-subscription-btn"
              onClick={() => void handleCancel()}
            >
              <X className="h-3 w-3" strokeWidth={1.5} />
              <span>Cancel</span>
            </Button>
          ) : selectedService === "openai" ? (
            <>
              <Button
                variant="primary"
                size="sm"
                data-testid="connect-subscription-btn"
                disabled={importing}
                onClick={() => void handleConnect()}
              >
                <span>Connect ChatGPT</span>
              </Button>
              <Button
                variant="secondary"
                size="sm"
                data-testid="import-codex-auth-btn"
                disabled={importing}
                onClick={() => void handleImportCodex()}
              >
                <FileDown className="h-3 w-3" strokeWidth={1.5} />
                <span>{importing ? "Importing..." : "Import ~/.codex/auth.json"}</span>
              </Button>
            </>
          ) : (
            <Button
              variant="primary"
              size="sm"
              data-testid="connect-subscription-btn"
              onClick={() => void handleConnect()}
            >
              <span>Connect Grok</span>
            </Button>
          )}
        </div>

        {connectingService === "openai" && (
          <div className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-xs text-[var(--ds-text-secondary)]">
            <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--ds-accent)]" />
            <span>Complete ChatGPT sign-in in your browser. Waiting for loopback callback...</span>
          </div>
        )}

        {challenge && (
          <div
            data-testid="grok-device-challenge"
            className="ds-border flex flex-col gap-2.5 rounded-[12px] bg-[var(--ds-bg-elevated)] p-3"
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 text-xs text-[var(--ds-text-secondary)]">
                <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--ds-accent)]" />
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
                className="rounded-[6px] bg-[var(--ds-bg-recessed)] px-3 py-1.5 font-mono text-sm font-medium tracking-widest text-[var(--ds-text-primary)]"
              >
                {challenge.userCode}
              </code>
              <a
                href={challenge.verificationUriComplete}
                target="_blank"
                rel="noreferrer"
                data-testid="grok-verification-link"
                className="inline-flex items-center gap-1.5 text-xs text-[var(--ds-accent)] hover:text-[var(--ds-accent-hover)] hover:underline"
              >
                <span>Open verification page</span>
                <ExternalLink className="h-3 w-3" strokeWidth={1.5} />
              </a>
            </div>
          </div>
        )}

        {feedback && (
          <div
            data-testid="subscription-feedback"
            role={feedback.tone === "error" ? "alert" : "status"}
            className={`rounded-[6px] px-2.5 py-2 text-xs ${
              feedback.tone === "error"
                ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
                : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
            }`}
          >
            {feedback.message}
          </div>
        )}

        <div className="border-t border-[var(--ds-border-color)] pt-2.5">
          <button
            type="button"
            data-testid="subscription-advanced-toggle"
            aria-expanded={advancedOpen}
            onClick={() => setAdvancedOpen((prev) => !prev)}
            className="ds-focus-ring flex items-center gap-1.5 rounded-[6px] text-xs text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
          >
            {advancedOpen ? (
              <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.5} />
            ) : (
              <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.5} />
            )}
            <span>Advanced OAuth config &amp; notice</span>
          </button>

          {advancedOpen && (
            <div className="mt-3 flex flex-col gap-3">
              <div
                data-testid="subscription-borrowed-warning"
                className="flex items-start gap-2 rounded-[6px] bg-[var(--ds-warning-bg)] px-3 py-2 text-[11px] leading-relaxed text-[var(--ds-warning-text)]"
              >
                <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                <span>{activeBorrowedWarning}</span>
              </div>

              {selectedService === "xai" ? (
                <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                  <Input
                    label="OIDC Issuer"
                    value={grokDraft.issuer}
                    onChange={(event) =>
                      setGrokDraft((prev) => ({ ...prev, issuer: event.target.value }))
                    }
                    aria-label="Grok OIDC issuer"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                  <Input
                    label="Client ID"
                    value={grokDraft.clientId}
                    onChange={(event) =>
                      setGrokDraft((prev) => ({ ...prev, clientId: event.target.value }))
                    }
                    aria-label="Grok client ID"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                  <Input
                    label="Proxy Base URL"
                    value={grokDraft.proxyBaseUrl}
                    onChange={(event) =>
                      setGrokDraft((prev) => ({ ...prev, proxyBaseUrl: event.target.value }))
                    }
                    aria-label="Grok proxy base URL"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                  <Input
                    label="Client Version"
                    value={grokDraft.clientVersion}
                    onChange={(event) =>
                      setGrokDraft((prev) => ({ ...prev, clientVersion: event.target.value }))
                    }
                    aria-label="Grok client version"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                </div>
              ) : (
                <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                  <Input
                    label="OAuth Issuer"
                    value={codexDraft.issuer}
                    onChange={(event) =>
                      setCodexDraft((prev) => ({ ...prev, issuer: event.target.value }))
                    }
                    aria-label="ChatGPT OAuth issuer"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                  <Input
                    label="Client ID"
                    value={codexDraft.clientId}
                    onChange={(event) =>
                      setCodexDraft((prev) => ({ ...prev, clientId: event.target.value }))
                    }
                    aria-label="ChatGPT client ID"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                  <Input
                    label="Backend Base URL"
                    value={codexDraft.backendBaseUrl}
                    onChange={(event) =>
                      setCodexDraft((prev) => ({ ...prev, backendBaseUrl: event.target.value }))
                    }
                    aria-label="ChatGPT backend base URL"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                  <Input
                    label="Client Version"
                    value={codexDraft.clientVersion}
                    onChange={(event) =>
                      setCodexDraft((prev) => ({ ...prev, clientVersion: event.target.value }))
                    }
                    aria-label="ChatGPT client version"
                    className="font-mono text-[11px]"
                    disabled={savingConfig}
                  />
                </div>
              )}

              <div className="flex items-center gap-2">
                <Button
                  variant="primary"
                  size="sm"
                  data-testid="subscription-config-save"
                  disabled={savingConfig}
                  onClick={() => void handleSaveConfig()}
                >
                  {savingConfig ? "Saving..." : "Save config"}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={savingConfig}
                  onClick={() => {
                    if (selectedService === "xai") {
                      setGrokDraft({ ...DEFAULT_GROK_CONFIG });
                    } else {
                      setCodexDraft({ ...DEFAULT_CODEX_CONFIG });
                    }
                  }}
                >
                  Reset defaults
                </Button>
              </div>
            </div>
          )}
        </div>
      </section>

      <section
        className="flex flex-col gap-2 border-t border-[var(--ds-border-color)] pt-6"
        data-testid="connected-subscriptions-list"
      >
        <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
          Connected Subscriptions ({subscriptions.length})
        </h4>

        {subscriptionsLoading && !credentialAccounts ? (
          <p className="py-2 text-xs text-[var(--ds-text-muted)]">Loading subscriptions...</p>
        ) : subscriptions.length === 0 ? (
          <p className="py-2 text-xs text-[var(--ds-text-muted)]">
            No subscriptions connected yet. Choose ChatGPT or Grok above to add an account.
          </p>
        ) : (
          <div className="divide-y divide-[var(--ds-border-color)]">
            {subscriptions.map((account) => {
              const expiry = subscriptionExpiryBadge(account);
              const isBusy = busyAccountId === account.id || reconnectingId === account.id;
              return (
                <article
                  key={account.id}
                  data-testid={`subscription-account-${account.id}`}
                  className="flex flex-col gap-1.5 py-3 first:pt-1 last:pb-1"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <Badge dotColor="var(--ds-status-blue)">Sub</Badge>
                      <span className="text-xs text-[var(--ds-text-secondary)]">
                        {account.serviceDisplayName}
                      </span>
                      <span aria-hidden="true" className="text-xs text-[var(--ds-text-muted)]">
                        ·
                      </span>
                      <AccountLabelEditor
                        accountId={account.id}
                        label={account.label}
                        disabled={isBusy}
                        onRename={(nextLabel) => handleRename(account.id, nextLabel)}
                      />
                      <Badge variant={expiry.variant} dotColor={expiry.dotColor}>
                        {expiry.label}
                      </Badge>
                      {account.planType && <Badge variant="subtle">{account.planType}</Badge>}
                      {account.isDefault && (
                        <Badge
                          data-testid={`default-account-badge-${account.id}`}
                          dotColor="var(--ds-status-blue)"
                        >
                          Active
                        </Badge>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5">
                      {!account.isDefault && (
                        <Button
                          variant="secondary"
                          size="sm"
                          disabled={isBusy || connecting}
                          data-testid={`set-default-account-${account.id}`}
                          onClick={() => void handleSetDefault(account)}
                        >
                          Set active
                        </Button>
                      )}
                      <Button
                        variant="ghost"
                        size="sm"
                        disabled={isBusy || connecting}
                        data-testid={`reconnect-subscription-${account.id}`}
                        onClick={() => void handleReconnect(account)}
                      >
                        <RefreshCw
                          className={`h-3 w-3 ${reconnectingId === account.id ? "animate-spin" : ""}`}
                          strokeWidth={1.5}
                        />
                        <span>
                          {reconnectingId === account.id ? "Reconnecting..." : "Reconnect"}
                        </span>
                      </Button>
                      <Button
                        variant="danger"
                        size="sm"
                        disabled={isBusy || connecting}
                        data-testid={`delete-account-${account.id}`}
                        onClick={() => void handleDisconnect(account)}
                      >
                        <LogOut className="h-3 w-3" strokeWidth={1.5} />
                        <span>Disconnect</span>
                      </Button>
                    </div>
                  </div>

                  {account.accountId && (
                    <p className="font-mono text-[11px] text-[var(--ds-text-muted)]">
                      Account ID: {account.accountId}
                    </p>
                  )}
                </article>
              );
            })}
          </div>
        )}
      </section>

      <section
        className="flex flex-col gap-3 border-t border-[var(--ds-border-color)] pt-6"
        data-testid="antigravity-acp-section"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <ProviderLogo
              providerId="antigravity-acp"
              credentialKind="subscription"
              className="h-4 w-4 shrink-0"
            />
            <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
              Google Antigravity
            </h4>
            <Badge dotColor="var(--ds-status-blue)">ACP</Badge>
            {acpStatus?.binaryFound ? (
              acpStatus.authenticated ? (
                <Badge data-testid="acp-status-badge" dotColor="var(--ds-status-green-mid)">
                  Connected
                </Badge>
              ) : (
                <Badge data-testid="acp-status-badge" dotColor="var(--ds-status-orange)">
                  Sign in required
                </Badge>
              )
            ) : (
              <Badge data-testid="acp-status-badge" variant="muted">
                {acpLoading && !acpStatus ? "Checking..." : "CLI not found"}
              </Badge>
            )}
            {acpStatus?.version && <Badge variant="subtle">{acpStatus.version}</Badge>}
          </div>

          <div className="flex flex-wrap items-center gap-1.5">
            <Button
              variant="secondary"
              size="sm"
              disabled={acpBusy !== null || !acpStatus?.binaryFound}
              data-testid="acp-login-btn"
              onClick={() => {
                setAcpBusy("login");
                setAcpFeedback(null);
                startAcpLogin()
                  .then((outcome) => {
                    if (!mountedRef.current) return;
                    setAcpFeedback({
                      tone: outcome.authenticated ? "success" : "error",
                      message: outcome.message,
                    });
                  })
                  .catch((err) => {
                    if (!mountedRef.current) return;
                    setAcpFeedback({ tone: "error", message: formatError(err) });
                  })
                  .finally(() => {
                    if (mountedRef.current) setAcpBusy(null);
                  });
              }}
            >
              {acpBusy === "login" ? (
                <Loader2 className="h-3 w-3 animate-spin" strokeWidth={1.6} />
              ) : (
                <Sparkles className="h-3 w-3" strokeWidth={1.6} />
              )}
              <span>
                {acpBusy === "login"
                  ? "Connecting..."
                  : acpStatus?.authenticated
                    ? "Reconnect"
                    : "Sign in"}
              </span>
            </Button>

            <Button
              variant="ghost"
              size="sm"
              disabled={acpBusy !== null || !acpStatus?.binaryFound}
              data-testid="acp-refresh-models-btn"
              onClick={() => {
                setAcpBusy("refresh");
                setAcpFeedback(null);
                refreshAcpModels()
                  .then((models) => {
                    if (!mountedRef.current) return;
                    setAcpFeedback({
                      tone: "success",
                      message: `Loaded ${models.length} model(s) from Google Antigravity (ACP).`,
                    });
                  })
                  .catch((err) => {
                    if (!mountedRef.current) return;
                    setAcpFeedback({ tone: "error", message: formatError(err) });
                  })
                  .finally(() => {
                    if (mountedRef.current) setAcpBusy(null);
                  });
              }}
            >
              <RefreshCw
                className={`h-3 w-3 ${acpBusy === "refresh" ? "animate-spin" : ""}`}
                strokeWidth={1.5}
              />
              <span>Refresh models</span>
            </Button>
          </div>
        </div>

        <p className="text-xs text-[var(--ds-text-secondary)]">
          Uses the official <code className="font-mono text-[var(--ds-text-primary)]">agy acp</code>{" "}
          runtime with your Google AI Ultra / Antigravity limits. Seri never extracts or stores
          Google OAuth tokens.
        </p>

        {acpStatus?.binaryFound ? (
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-[var(--ds-text-muted)]">
            {acpStatus.binaryPath && (
              <span className="truncate font-mono" title={acpStatus.binaryPath}>
                {acpStatus.binaryPath}
              </span>
            )}
            <span>
              Runtime: {acpStatus.running ? "running" : "idle (lazy)"} ·{" "}
              {acpStatus.cachedModelCount} cached model
              {acpStatus.cachedModelCount === 1 ? "" : "s"}
            </span>
          </div>
        ) : (
          acpStatus && (
            <p
              className="text-[11.5px] text-[var(--ds-text-secondary)]"
              data-testid="acp-install-hint"
            >
              {acpStatus.installHint}
            </p>
          )
        )}

        {acpStatus?.lastError && !acpFeedback && (
          <p className="text-[11.5px] text-[var(--ds-danger-text)]" data-testid="acp-last-error">
            {acpStatus.lastError}
          </p>
        )}

        {acpFeedback && (
          <p
            data-testid="acp-feedback"
            className={`text-[11.5px] ${
              acpFeedback.tone === "success"
                ? "text-[var(--ds-success-text)]"
                : "text-[var(--ds-danger-text)]"
            }`}
          >
            {acpFeedback.message}
          </p>
        )}

        <div className="flex flex-col gap-2">
          <button
            type="button"
            data-testid="acp-binary-path-toggle"
            onClick={() => setAcpPathOpen((prev) => !prev)}
            className="ds-focus-ring inline-flex w-fit items-center gap-1 rounded-[6px] text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
          >
            {acpPathOpen ? (
              <ChevronDown className="h-3 w-3" strokeWidth={1.6} />
            ) : (
              <ChevronRight className="h-3 w-3" strokeWidth={1.6} />
            )}
            <span>Custom `agy` binary path</span>
          </button>

          {acpPathOpen && (
            <div className="flex flex-wrap items-center gap-2">
              <Input
                value={acpPathDraft}
                onChange={(event) => setAcpPathDraft(event.target.value)}
                placeholder="Path to agy binary (leave blank to auto-detect from PATH)"
                data-testid="acp-binary-path-input"
                className="min-w-[260px] flex-1 font-mono text-xs"
              />
              <Button
                variant="secondary"
                size="sm"
                disabled={acpBusy !== null}
                data-testid="acp-binary-path-save"
                onClick={() => {
                  setAcpBusy("path");
                  setAcpFeedback(null);
                  setAcpBinaryPath(acpPathDraft.trim() || null)
                    .then((updated) => {
                      if (!mountedRef.current) return;
                      setAcpFeedback({
                        tone: "success",
                        message: updated.customBinaryPath
                          ? `Saved custom binary path (${updated.version ?? "detected"}).`
                          : "Cleared custom path; using PATH auto-detection.",
                      });
                    })
                    .catch((err) => {
                      if (!mountedRef.current) return;
                      setAcpFeedback({ tone: "error", message: formatError(err) });
                    })
                    .finally(() => {
                      if (mountedRef.current) setAcpBusy(null);
                    });
                }}
              >
                {acpBusy === "path" ? "Saving..." : "Save path"}
              </Button>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
