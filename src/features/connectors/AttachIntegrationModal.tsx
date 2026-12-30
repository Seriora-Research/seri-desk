import { Check, ExternalLink, Loader2, Lock, Plus, ShieldCheck, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { ConnectorDescriptor_Serialize } from "../../bindings/tauri";
import { Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon, getConnectorBrandTheme } from "./ConnectorIcon";

const DEFAULT_SCOPE_SUGGESTIONS: Readonly<Record<string, string>> = {
  telegram: "Personal DM",
  slack: "#dev-alerts",
  discord: "#releases",
  whatsapp: "Personal Chat",
  linear: "Current Cycle",
  github: "Pull Requests",
  sentry: "Production Issues",
  supabase: "Database (RO)",
  "google-workspace": "Gmail & Calendar",
  vercel: "Deployments",
  notion: "Workspace Docs",
  figma: "Design Tokens",
  cloudflare: "Workers & Edge",
  posthog: "Product Analytics",
  atlassian: "Jira Board",
};

export function AttachIntegrationModal() {
  const parentSessionId = useAppSelector((s) => s.attachIntegrationModalParentId);
  const parentSession = useAppSelector((s) =>
    s.attachIntegrationModalParentId
      ? (s.sessionsById[s.attachIntegrationModalParentId] ?? null)
      : null,
  );
  const descriptors = useAppSelector((s) => s.connectorDescriptors);
  const accounts = useAppSelector((s) => s.connectorAccounts);
  const connectorsLoading = useAppSelector((s) => s.connectorsLoading);
  const closeModal = useAppSelector((s) => s.closeAttachIntegrationModal);
  const attachIntegrationThread = useAppSelector((s) => s.attachIntegrationThread);
  const openSettings = useAppSelector((s) => s.openSettings);

  const bridges = useMemo(
    () => descriptors.filter((d) => d.capabilities.chatChannel),
    [descriptors],
  );
  const toolConnectors = useMemo(
    () => descriptors.filter((d) => !d.capabilities.chatChannel),
    [descriptors],
  );

  const accountsByConnector = useMemo(() => {
    const map = new Map<string, typeof accounts>();
    for (const acc of accounts) {
      if (!acc.enabled) continue;
      const list = map.get(acc.connectorId);
      if (list) list.push(acc);
      else map.set(acc.connectorId, [acc]);
    }
    return map;
  }, [accounts]);

  const defaultConnectorId = useMemo(() => {
    const firstConnected = descriptors.find(
      (d) => (accountsByConnector.get(d.id)?.length ?? 0) > 0,
    );
    return firstConnected?.id ?? descriptors[0]?.id ?? "linear";
  }, [accountsByConnector, descriptors]);

  const [pickedId, setPickedId] = useState<string>(defaultConnectorId);
  const [scopeLabel, setScopeLabel] = useState<string>("");
  const [scopedToolsOnly, setScopedToolsOnly] = useState<boolean>(true);
  const [readOnly, setReadOnly] = useState<boolean>(false);
  const [submitting, setSubmitting] = useState<boolean>(false);
  const [userPicked, setUserPicked] = useState<boolean>(false);
  const lastOpenedParentRef = useRef<string | null>(null);

  useEffect(() => {
    if (!parentSessionId) {
      lastOpenedParentRef.current = null;
      return;
    }
    const isFreshOpen = lastOpenedParentRef.current !== parentSessionId;
    if (isFreshOpen) {
      lastOpenedParentRef.current = parentSessionId;
      setUserPicked(false);
      setPickedId(defaultConnectorId);
      setScopeLabel(DEFAULT_SCOPE_SUGGESTIONS[defaultConnectorId] ?? "");
      const desc = descriptors.find((d) => d.id === defaultConnectorId);
      setScopedToolsOnly(!(desc?.capabilities.chatChannel ?? false));
      setReadOnly(false);
      setSubmitting(false);
      return;
    }
    if (!userPicked && descriptors.length > 0) {
      setPickedId(defaultConnectorId);
      setScopeLabel(DEFAULT_SCOPE_SUGGESTIONS[defaultConnectorId] ?? "");
      const desc = descriptors.find((d) => d.id === defaultConnectorId);
      setScopedToolsOnly(!(desc?.capabilities.chatChannel ?? false));
    }
  }, [defaultConnectorId, descriptors, parentSessionId, userPicked]);

  if (!parentSessionId) {
    return null;
  }

  const pickedDesc = descriptors.find((d) => d.id === pickedId) ?? descriptors[0] ?? null;
  const pickedAccounts = pickedDesc ? (accountsByConnector.get(pickedDesc.id) ?? []) : [];
  const pickedAccount = pickedAccounts[0] ?? null;
  const isBridge = Boolean(pickedDesc?.capabilities.chatChannel);

  const handleSelectConnector = (desc: ConnectorDescriptor_Serialize) => {
    setUserPicked(true);
    setPickedId(desc.id);
    setScopeLabel(DEFAULT_SCOPE_SUGGESTIONS[desc.id] ?? desc.displayName);
    setScopedToolsOnly(!desc.capabilities.chatChannel);
    if (desc.capabilities.chatChannel) {
      setReadOnly(false);
    }
  };

  const handleAttach = async () => {
    if (!pickedDesc || submitting) return;
    setSubmitting(true);
    try {
      await attachIntegrationThread({
        parentSessionId,
        connectorId: pickedDesc.id,
        accountId: pickedAccount?.id ?? null,
        scopeLabel: scopeLabel.trim() || pickedDesc.displayName,
        scopedToolsOnly: isBridge ? false : scopedToolsOnly,
        readOnly: isBridge ? false : readOnly,
        watchIntervalMins: null,
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleOpenSettingsForConnector = () => {
    closeModal();
    openSettings("integrations");
  };

  const renderConnectorButton = (desc: ConnectorDescriptor_Serialize) => {
    const isSelected = pickedDesc?.id === desc.id;
    const isConnected = (accountsByConnector.get(desc.id)?.length ?? 0) > 0;
    const theme = getConnectorBrandTheme(desc.iconKey);
    return (
      <button
        key={desc.id}
        type="button"
        data-testid={`attach-connector-option-${desc.id}`}
        onClick={() => handleSelectConnector(desc)}
        className={`ds-focus-ring flex min-w-0 items-center gap-2 rounded-[8px] px-2.5 py-1.5 text-left transition-colors ${
          isSelected
            ? "bg-[var(--ds-accent-soft)]"
            : "bg-[var(--ds-bg-recessed)] hover:bg-[var(--ds-bg-hover)]"
        }`}
      >
        <span
          className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px]"
          style={{
            backgroundColor: theme.tint,
          }}
        >
          <ConnectorIcon iconKey={desc.iconKey} variant="brand" className="h-3.5 w-3.5" />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex items-center justify-between gap-1.5">
            <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
              {desc.displayName}
            </span>
            <span className="flex shrink-0 items-center gap-1.5">
              {isConnected && (
                <span
                  title="Connected"
                  className="h-1.5 w-1.5 shrink-0 rounded-full bg-[var(--ds-status-green-mid)]"
                />
              )}
              {isSelected && (
                <Check className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={2.2} />
              )}
            </span>
          </div>
          <div className="truncate text-[10.5px] text-[var(--ds-text-muted)]">{desc.tagline}</div>
        </div>
      </button>
    );
  };

  return (
    <Modal
      open={Boolean(parentSessionId)}
      onClose={closeModal}
      ariaLabel="Attach integration sub-thread"
      testId="attach-integration-modal"
      className="max-w-[620px]"
    >
      <div className="flex max-h-[84vh] flex-col">
        <div className="flex items-start justify-between gap-3 px-4 pt-4 pb-2">
          <div className="min-w-0">
            <h2 className="truncate text-[14px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
              Attach integration to{" "}
              {parentSession ? `"${parentSession.title}"` : "new conversation"}
            </h2>
            <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-muted)]">
              Sub-threads keep context isolated while automatically syncing a live digest to the
              parent conversation.
            </p>
          </div>
          <button
            type="button"
            aria-label="Close attach integration modal"
            onClick={closeModal}
            className="ds-focus-ring inline-flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.7} />
          </button>
        </div>

        <div className="flex min-h-0 flex-1 flex-col gap-3.5 overflow-y-auto px-4 py-3.5">
          {connectorsLoading && descriptors.length === 0 ? (
            <div className="flex items-center justify-center gap-2 py-10 text-[12px] text-[var(--ds-text-muted)]">
              <Loader2 className="h-4 w-4 animate-spin" />
              <span>Loading integrations…</span>
            </div>
          ) : (
            <>
              {bridges.length > 0 && (
                <section>
                  <div className="mb-2 flex items-center justify-between text-[10.5px] font-semibold tracking-[0.06em] text-[var(--ds-text-muted)] uppercase">
                    <span>Bidirectional Chat Bridges (Live Sync)</span>
                    <span className="font-mono">{bridges.length}</span>
                  </div>
                  <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
                    {bridges.map(renderConnectorButton)}
                  </div>
                </section>
              )}

              {toolConnectors.length > 0 && (
                <section>
                  <div className="mb-2 flex items-center justify-between text-[10.5px] font-semibold tracking-[0.06em] text-[var(--ds-text-muted)] uppercase">
                    <span>Integrations (Scoped Sub-Chats)</span>
                    <span className="font-mono">{toolConnectors.length}</span>
                  </div>
                  <div className="grid grid-cols-1 gap-1.5 sm:grid-cols-2">
                    {toolConnectors.map(renderConnectorButton)}
                  </div>
                </section>
              )}

              {pickedDesc && (
                <div className="space-y-2.5 rounded-[10px] bg-[var(--ds-bg-recessed)] p-3">
                  <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px]">
                    <span className="font-medium text-[var(--ds-text-secondary)]">
                      {isBridge
                        ? `Channel or DM label for ${pickedDesc.displayName}`
                        : `Optional scope label for ${pickedDesc.displayName}`}
                    </span>
                    <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-success-bg)] px-2 py-0.5 text-[10px] font-medium text-[var(--ds-success-text)]">
                      <Check className="h-2.5 w-2.5" strokeWidth={2.2} />
                      Parent auto-aware
                    </span>
                  </div>

                  <div className="flex items-center gap-2">
                    <input
                      type="text"
                      data-testid="attach-integration-scope-input"
                      value={scopeLabel}
                      onChange={(e) => setScopeLabel(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          void handleAttach();
                        }
                      }}
                      placeholder={
                        DEFAULT_SCOPE_SUGGESTIONS[pickedDesc.id] ?? pickedDesc.displayName
                      }
                      className="ds-input h-8 min-w-0 flex-1 bg-[var(--ds-bg-canvas)] px-2.5 text-[12.5px]"
                    />
                    <button
                      type="button"
                      disabled={submitting}
                      data-testid="attach-integration-confirm-btn"
                      onClick={() => void handleAttach()}
                      className="ds-focus-ring inline-flex h-8 shrink-0 items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
                    >
                      {submitting ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Plus className="h-3.5 w-3.5" strokeWidth={2} />
                      )}
                      <span>Add sub-chat</span>
                    </button>
                  </div>

                  {!isBridge && (
                    <div className="flex flex-wrap items-center gap-4 pt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
                      <label className="inline-flex cursor-pointer items-center gap-1.5">
                        <input
                          type="checkbox"
                          data-testid="attach-integration-scoped-toggle"
                          checked={scopedToolsOnly}
                          onChange={(e) => setScopedToolsOnly(e.target.checked)}
                          className="h-3.5 w-3.5 accent-[var(--ds-accent)]"
                        />
                        <ShieldCheck className="h-3 w-3 text-[var(--ds-text-muted)]" />
                        <span>Scoped to {pickedDesc.displayName} tools only</span>
                      </label>
                      <label className="inline-flex cursor-pointer items-center gap-1.5">
                        <input
                          type="checkbox"
                          data-testid="attach-integration-readonly-toggle"
                          checked={readOnly}
                          onChange={(e) => setReadOnly(e.target.checked)}
                          className="h-3.5 w-3.5 accent-[var(--ds-accent)]"
                        />
                        <Lock className="h-3 w-3 text-[var(--ds-text-muted)]" />
                        <span>Read-only</span>
                      </label>
                    </div>
                  )}

                  {!pickedAccount && (
                    <div className="flex items-center justify-between gap-2 rounded-[7px] bg-[var(--ds-bg-canvas)] px-2.5 py-1.5 text-[11px] text-[var(--ds-text-muted)]">
                      <span>
                        {pickedDesc.displayName} is not connected yet — connect credentials in
                        Settings to activate live calls.
                      </span>
                      <button
                        type="button"
                        data-testid="attach-integration-open-settings-btn"
                        onClick={handleOpenSettingsForConnector}
                        className="ds-focus-ring inline-flex shrink-0 items-center gap-1 font-medium text-[var(--ds-accent)] hover:underline"
                      >
                        <span>Connect</span>
                        <ExternalLink className="h-3 w-3" />
                      </button>
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
