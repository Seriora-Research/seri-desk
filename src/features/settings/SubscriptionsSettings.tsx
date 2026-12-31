import {
  ChevronDown,
  ChevronRight,
  ExternalLink,
  Loader2,
  Plus,
  RefreshCw,
  Terminal,
  Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type {
  ExternalRuntimeAccountView_Serialize,
  ExternalRuntimeStatus_Serialize,
} from "../../bindings/tauri";
import { ProviderLogo } from "../../components/ProviderLogo";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { AccountLabelEditor } from "./AccountLabelEditor";

interface RuntimeFeedback {
  tone: "success" | "error";
  message: string;
}

function runtimeStatusBadge(runtime: ExternalRuntimeStatus_Serialize): {
  label: string;
  dotColor?: string;
  variant?: "default" | "muted" | "subtle";
} {
  if (!runtime.binaryFound) {
    return { label: "CLI not found", variant: "muted" };
  }
  if (runtime.authenticated || runtime.cachedModelCount > 0) {
    return { label: "Connected", dotColor: "var(--ds-status-green-mid)" };
  }
  return { label: "Sign in required", dotColor: "var(--ds-status-orange)" };
}

export function SubscriptionsSettings() {
  const externalRuntimes = useAppSelector((s) => s.externalRuntimes);
  const externalRuntimesLoading = useAppSelector((s) => s.externalRuntimesLoading);
  const refreshExternalRuntimes = useAppSelector((s) => s.refreshExternalRuntimes);
  const refreshExternalRuntimeModels = useAppSelector((s) => s.refreshExternalRuntimeModels);
  const startExternalRuntimeLogin = useAppSelector((s) => s.startExternalRuntimeLogin);
  const addExternalRuntimeAccount = useAppSelector((s) => s.addExternalRuntimeAccount);
  const renameExternalRuntimeAccount = useAppSelector((s) => s.renameExternalRuntimeAccount);
  const setDefaultExternalRuntimeAccount = useAppSelector(
    (s) => s.setDefaultExternalRuntimeAccount,
  );
  const removeExternalRuntimeAccount = useAppSelector((s) => s.removeExternalRuntimeAccount);
  const setExternalRuntimeBinaryPath = useAppSelector((s) => s.setExternalRuntimeBinaryPath);

  const mountedRef = useRef(true);
  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const [loadError, setLoadError] = useState<string | null>(null);
  const [busyKey, setBusyKey] = useState<string | null>(null);
  const [feedbackByRuntime, setFeedbackByRuntime] = useState<Record<string, RuntimeFeedback>>({});
  const [cliOpenByRuntime, setCliOpenByRuntime] = useState<Record<string, boolean>>({});
  const [pathDraftByRuntime, setPathDraftByRuntime] = useState<Record<string, string>>({});
  const [addingForRuntime, setAddingForRuntime] = useState<string | null>(null);
  const [newAccountLabel, setNewAccountLabel] = useState("");

  useEffect(() => {
    let active = true;
    refreshExternalRuntimes().catch((err) => {
      if (active) {
        setLoadError(formatError(err));
      }
    });
    return () => {
      active = false;
    };
  }, [refreshExternalRuntimes]);

  useEffect(() => {
    setPathDraftByRuntime((prev) => {
      const next = { ...prev };
      for (const rt of externalRuntimes) {
        if (next[rt.runtimeId] === undefined) {
          next[rt.runtimeId] = rt.customBinaryPath ?? "";
        }
      }
      return next;
    });
  }, [externalRuntimes]);

  const setRuntimeFeedback = (runtimeId: string, fb: RuntimeFeedback | null) => {
    setFeedbackByRuntime((prev) => {
      if (!fb) {
        const copy = { ...prev };
        delete copy[runtimeId];
        return copy;
      }
      return { ...prev, [runtimeId]: fb };
    });
  };

  const handleLogin = async (
    runtime: ExternalRuntimeStatus_Serialize,
    account: ExternalRuntimeAccountView_Serialize,
  ) => {
    const key = `login:${runtime.runtimeId}:${account.id}`;
    setBusyKey(key);
    setRuntimeFeedback(runtime.runtimeId, null);
    try {
      const outcome = await startExternalRuntimeLogin(
        runtime.runtimeId,
        account.id,
        account.authenticated,
      );
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: outcome.authenticated ? "success" : "error",
          message: outcome.message,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "error",
          message: formatError(err),
        });
      }
    } finally {
      if (mountedRef.current) {
        setBusyKey(null);
      }
    }
  };

  const handleRefreshModels = async (runtime: ExternalRuntimeStatus_Serialize) => {
    const key = `refresh:${runtime.runtimeId}`;
    setBusyKey(key);
    setRuntimeFeedback(runtime.runtimeId, null);
    try {
      const defaultAcc = runtime.accounts.find((a) => a.isDefault) ?? runtime.accounts[0];
      const models = await refreshExternalRuntimeModels(runtime.runtimeId, defaultAcc?.id ?? null);
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "success",
          message: `Loaded ${models.length} model(s) from ${runtime.displayName}.`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "error",
          message: formatError(err),
        });
      }
    } finally {
      if (mountedRef.current) {
        setBusyKey(null);
      }
    }
  };

  const handleAddAccount = async (runtime: ExternalRuntimeStatus_Serialize) => {
    const trimmed = newAccountLabel.trim();
    if (!trimmed) {
      return;
    }
    const key = `add:${runtime.runtimeId}`;
    setBusyKey(key);
    setRuntimeFeedback(runtime.runtimeId, null);
    try {
      await addExternalRuntimeAccount(runtime.runtimeId, trimmed);
      if (mountedRef.current) {
        setNewAccountLabel("");
        setAddingForRuntime(null);
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "success",
          message: `Added "${trimmed}" profile for ${runtime.displayName}. Click Sign in to authenticate it.`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "error",
          message: formatError(err),
        });
      }
    } finally {
      if (mountedRef.current) {
        setBusyKey(null);
      }
    }
  };

  const handleRenameAccount = async (
    runtime: ExternalRuntimeStatus_Serialize,
    accountId: string,
    nextLabel: string,
  ) => {
    setRuntimeFeedback(runtime.runtimeId, null);
    try {
      await renameExternalRuntimeAccount(runtime.runtimeId, accountId, nextLabel);
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "success",
          message: `Renamed account to "${nextLabel}".`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "error",
          message: formatError(err),
        });
      }
    }
  };

  const handleSetDefault = async (
    runtime: ExternalRuntimeStatus_Serialize,
    account: ExternalRuntimeAccountView_Serialize,
  ) => {
    const key = `default:${runtime.runtimeId}:${account.id}`;
    setBusyKey(key);
    setRuntimeFeedback(runtime.runtimeId, null);
    try {
      await setDefaultExternalRuntimeAccount(runtime.runtimeId, account.id);
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "success",
          message: `"${account.label}" is now the active ${runtime.displayName} account.`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "error",
          message: formatError(err),
        });
      }
    } finally {
      if (mountedRef.current) {
        setBusyKey(null);
      }
    }
  };

  const handleRemoveAccount = async (
    runtime: ExternalRuntimeStatus_Serialize,
    account: ExternalRuntimeAccountView_Serialize,
  ) => {
    const key = `remove:${runtime.runtimeId}:${account.id}`;
    setBusyKey(key);
    setRuntimeFeedback(runtime.runtimeId, null);
    try {
      await removeExternalRuntimeAccount(runtime.runtimeId, account.id);
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "success",
          message: `Removed "${account.label}" from ${runtime.displayName}.`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "error",
          message: formatError(err),
        });
      }
    } finally {
      if (mountedRef.current) {
        setBusyKey(null);
      }
    }
  };

  const handleSaveBinaryPath = async (
    runtime: ExternalRuntimeStatus_Serialize,
    path: string | null,
  ) => {
    const key = `path:${runtime.runtimeId}`;
    setBusyKey(key);
    setRuntimeFeedback(runtime.runtimeId, null);
    try {
      const updated = await setExternalRuntimeBinaryPath(runtime.runtimeId, path);
      if (mountedRef.current) {
        setPathDraftByRuntime((prev) => ({
          ...prev,
          [runtime.runtimeId]: updated.customBinaryPath ?? "",
        }));
        setRuntimeFeedback(runtime.runtimeId, {
          tone: updated.binaryFound ? "success" : "error",
          message: updated.binaryFound
            ? `Using CLI at ${updated.binaryPath}.`
            : `CLI not found. ${updated.installHint}`,
        });
      }
    } catch (err) {
      if (mountedRef.current) {
        setRuntimeFeedback(runtime.runtimeId, {
          tone: "error",
          message: formatError(err),
        });
      }
    } finally {
      if (mountedRef.current) {
        setBusyKey(null);
      }
    }
  };

  return (
    <div className="flex flex-col gap-4" data-testid="subscriptions-settings">
      {loadError && (
        <div
          role="alert"
          className="rounded-[8px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          {loadError}
        </div>
      )}

      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
            Official Subscription Runtimes
          </h4>
          <InfoTooltip
            label="Official Runtimes"
            text="Connect ChatGPT, Grok Build, and Google Antigravity via their official local CLIs (Codex App Server and ACP). Subscription requests never silently fall back to a paid API key."
          />
        </div>
        {externalRuntimesLoading && (
          <Loader2
            className="h-3.5 w-3.5 animate-spin text-[var(--ds-text-muted)]"
            strokeWidth={1.5}
          />
        )}
      </div>

      <div className="flex flex-col gap-3">
        {externalRuntimes.map((runtime) => {
          const badge = runtimeStatusBadge(runtime);
          const feedback = feedbackByRuntime[runtime.runtimeId];
          const cliOpen = Boolean(cliOpenByRuntime[runtime.runtimeId]);
          const pathDraft = pathDraftByRuntime[runtime.runtimeId] ?? runtime.customBinaryPath ?? "";
          const isAdding = addingForRuntime === runtime.runtimeId;
          const isAnyBusyForRuntime = busyKey?.includes(`:${runtime.runtimeId}`) ?? false;

          return (
            <section
              key={runtime.runtimeId}
              data-testid={`external-runtime-${runtime.runtimeId}`}
              className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2.5">
                  <ProviderLogo
                    providerId={runtime.providerId}
                    credentialKind="subscription"
                    className="h-4 w-4 shrink-0"
                  />
                  <span className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                    {runtime.displayName}
                  </span>
                  <Badge variant="subtle">{runtime.protocolBadge}</Badge>
                  <Badge
                    data-testid={`runtime-status-${runtime.runtimeId}`}
                    dotColor={badge.dotColor}
                    variant={badge.variant}
                  >
                    {badge.label}
                  </Badge>
                  {runtime.version && <Badge variant="muted">{runtime.version}</Badge>}
                </div>

                <div className="flex items-center gap-1.5">
                  {runtime.supportsMultipleAccounts && (
                    <Button
                      variant="ghost"
                      size="sm"
                      disabled={isAnyBusyForRuntime}
                      data-testid={`runtime-add-account-toggle-${runtime.runtimeId}`}
                      onClick={() => {
                        setAddingForRuntime(isAdding ? null : runtime.runtimeId);
                        setNewAccountLabel("");
                      }}
                    >
                      <Plus className="h-3.5 w-3.5" strokeWidth={1.5} />
                      Add account
                    </Button>
                  )}
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={!runtime.binaryFound || isAnyBusyForRuntime}
                    data-testid={`runtime-refresh-${runtime.runtimeId}`}
                    onClick={() => void handleRefreshModels(runtime)}
                  >
                    {busyKey === `refresh:${runtime.runtimeId}` ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" strokeWidth={1.5} />
                    ) : (
                      <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.5} />
                    )}
                    Refresh
                  </Button>
                </div>
              </div>

              {!runtime.binaryFound && (
                <div
                  data-testid={`runtime-install-hint-${runtime.runtimeId}`}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2 text-xs text-[var(--ds-text-secondary)]"
                >
                  <span>{runtime.installHint}</span>
                  <a
                    href={runtime.docsUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="inline-flex items-center gap-1 text-[var(--ds-accent)] hover:underline"
                  >
                    Docs
                    <ExternalLink className="h-3 w-3" strokeWidth={1.5} />
                  </a>
                </div>
              )}

              <div
                className="flex flex-col gap-1.5"
                data-testid={`runtime-accounts-${runtime.runtimeId}`}
              >
                {runtime.accounts.map((account) => {
                  const loginBusy = busyKey === `login:${runtime.runtimeId}:${account.id}`;
                  const rowBusy =
                    busyKey === `default:${runtime.runtimeId}:${account.id}` ||
                    busyKey === `remove:${runtime.runtimeId}:${account.id}`;
                  return (
                    <div
                      key={account.id}
                      data-testid={`runtime-account-${runtime.runtimeId}-${account.id}`}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2"
                    >
                      <div className="flex min-w-0 flex-wrap items-center gap-2">
                        <span
                          className="h-2 w-2 shrink-0 rounded-full"
                          style={{
                            backgroundColor: account.authenticated
                              ? "var(--ds-status-green-mid)"
                              : "var(--ds-text-muted)",
                          }}
                        />
                        {runtime.supportsMultipleAccounts ? (
                          <AccountLabelEditor
                            accountId={`${runtime.runtimeId}-${account.id}`}
                            label={account.label}
                            onRename={(nextLabel) =>
                              handleRenameAccount(runtime, account.id, nextLabel)
                            }
                          />
                        ) : (
                          <span className="text-xs font-medium text-[var(--ds-text-primary)]">
                            {account.label}
                          </span>
                        )}
                        {account.email && (
                          <span className="truncate text-[11px] text-[var(--ds-text-secondary)]">
                            {account.email}
                          </span>
                        )}
                        {account.planType && <Badge variant="subtle">{account.planType}</Badge>}
                        {account.isDefault && runtime.accounts.length > 1 && (
                          <Badge
                            dotColor="var(--ds-status-blue)"
                            data-testid={`runtime-default-badge-${runtime.runtimeId}-${account.id}`}
                          >
                            Default
                          </Badge>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5">
                        {runtime.supportsMultipleAccounts && !account.isDefault && (
                          <Button
                            variant="ghost"
                            size="sm"
                            disabled={rowBusy || loginBusy}
                            data-testid={`runtime-set-default-${runtime.runtimeId}-${account.id}`}
                            onClick={() => void handleSetDefault(runtime, account)}
                          >
                            Set default
                          </Button>
                        )}
                        <Button
                          variant={account.authenticated ? "secondary" : "primary"}
                          size="sm"
                          disabled={!runtime.binaryFound || loginBusy || rowBusy}
                          data-testid={`runtime-login-${runtime.runtimeId}-${account.id}`}
                          onClick={() => void handleLogin(runtime, account)}
                        >
                          {loginBusy ? (
                            <>
                              <Loader2 className="h-3 w-3 animate-spin" strokeWidth={1.5} />
                              Connecting…
                            </>
                          ) : account.authenticated ? (
                            "Reconnect"
                          ) : (
                            "Sign in"
                          )}
                        </Button>
                        {runtime.supportsMultipleAccounts &&
                          (runtime.accounts.length > 1 || !account.usesDefaultHome) && (
                            <InlineConfirm
                              warning="Removes profile."
                              confirmLabel="Remove"
                              confirmTestId={`confirm-runtime-remove-${runtime.runtimeId}-${account.id}`}
                              disabled={rowBusy || loginBusy}
                              onConfirm={() => void handleRemoveAccount(runtime, account)}
                            >
                              {({ arm, disabled }) => (
                                <Button
                                  variant="ghost"
                                  size="sm"
                                  disabled={disabled}
                                  aria-label={`Remove ${account.label}`}
                                  data-testid={`runtime-remove-${runtime.runtimeId}-${account.id}`}
                                  onClick={arm}
                                >
                                  <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                                </Button>
                              )}
                            </InlineConfirm>
                          )}
                      </div>
                    </div>
                  );
                })}
              </div>

              {isAdding && runtime.supportsMultipleAccounts && (
                <form
                  className="flex flex-wrap items-end gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] p-2.5"
                  onSubmit={(event) => {
                    event.preventDefault();
                    void handleAddAccount(runtime);
                  }}
                >
                  <div className="min-w-[180px] flex-1">
                    <Input
                      label="Profile label"
                      placeholder="Work, Team, Client..."
                      value={newAccountLabel}
                      data-testid={`runtime-add-account-input-${runtime.runtimeId}`}
                      onChange={(event) => setNewAccountLabel(event.target.value)}
                    />
                  </div>
                  <Button
                    type="submit"
                    variant="primary"
                    size="sm"
                    disabled={newAccountLabel.trim().length === 0 || isAnyBusyForRuntime}
                    data-testid={`runtime-add-account-submit-${runtime.runtimeId}`}
                  >
                    Create profile
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      setAddingForRuntime(null);
                      setNewAccountLabel("");
                    }}
                  >
                    Cancel
                  </Button>
                </form>
              )}

              {feedback && (
                <div
                  role={feedback.tone === "error" ? "alert" : "status"}
                  data-testid={`runtime-feedback-${runtime.runtimeId}`}
                  className={`rounded-[6px] px-2.5 py-1.5 text-xs ${
                    feedback.tone === "error"
                      ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
                      : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                  }`}
                >
                  {feedback.message}
                </div>
              )}

              <div className="flex flex-col gap-2 pt-0.5">
                <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-[var(--ds-text-muted)]">
                  <button
                    type="button"
                    data-testid={`runtime-cli-toggle-${runtime.runtimeId}`}
                    onClick={() =>
                      setCliOpenByRuntime((prev) => ({
                        ...prev,
                        [runtime.runtimeId]: !prev[runtime.runtimeId],
                      }))
                    }
                    className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 text-[11px] text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                  >
                    {cliOpen ? (
                      <ChevronDown className="h-3 w-3" strokeWidth={1.5} />
                    ) : (
                      <ChevronRight className="h-3 w-3" strokeWidth={1.5} />
                    )}
                    <Terminal className="h-3 w-3" strokeWidth={1.5} />
                    CLI settings
                  </button>
                  <span>
                    {runtime.cachedModelCount} cached model
                    {runtime.cachedModelCount === 1 ? "" : "s"}
                    {runtime.supportsMultipleAccounts && runtime.isolationEnvVar
                      ? ` · Isolated via ${runtime.isolationEnvVar}`
                      : " · Single machine login"}
                  </span>
                </div>

                {cliOpen && (
                  <div className="flex flex-col gap-2 rounded-[8px] bg-[var(--ds-bg-recessed)] p-3">
                    {runtime.binaryPath && (
                      <div className="truncate font-mono text-[11px] text-[var(--ds-text-secondary)]">
                        Detected: {runtime.binaryPath}
                      </div>
                    )}
                    <div className="flex flex-wrap items-end gap-2">
                      <div className="min-w-[200px] flex-1">
                        <Input
                          label="Custom binary path (optional)"
                          placeholder={runtime.loginCliCommand.split(" ")[0] ?? "cli"}
                          value={pathDraft}
                          data-testid={`runtime-binary-input-${runtime.runtimeId}`}
                          onChange={(event) =>
                            setPathDraftByRuntime((prev) => ({
                              ...prev,
                              [runtime.runtimeId]: event.target.value,
                            }))
                          }
                        />
                      </div>
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={busyKey === `path:${runtime.runtimeId}`}
                        data-testid={`runtime-binary-save-${runtime.runtimeId}`}
                        onClick={() => void handleSaveBinaryPath(runtime, pathDraft.trim() || null)}
                      >
                        Save path
                      </Button>
                      {runtime.customBinaryPath && (
                        <Button
                          variant="ghost"
                          size="sm"
                          disabled={busyKey === `path:${runtime.runtimeId}`}
                          onClick={() => void handleSaveBinaryPath(runtime, null)}
                        >
                          Reset
                        </Button>
                      )}
                    </div>
                  </div>
                )}
              </div>
            </section>
          );
        })}
      </div>
    </div>
  );
}
