import {
  AlertCircle,
  ArrowLeft,
  Check,
  Copy,
  ExternalLink,
  Loader2,
  MessageCircle,
  Power,
  RefreshCw,
  ShieldCheck,
  Trash2,
  UserCheck,
  Wrench,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ConnectorAccountView_Serialize,
  ConnectorDescriptor_Serialize,
  ConnectorToolView,
  PairingChallengeView_Serialize,
  PendingPairingCandidate_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, InlineConfirm, Input } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { ConnectorIcon, getConnectorBrandTheme } from "./ConnectorIcon";

interface ConnectorConfigureViewProps {
  account: ConnectorAccountView_Serialize;
  descriptor: ConnectorDescriptor_Serialize | null;
  onBack: () => void;
}

interface ParsedBridgePolicy {
  allowedSenderIds: string[];
  ownerDmChatId: string | null;
  allowedChannelIds: string[];
  implicitPrivateOwner: boolean;
  remoteApprovalsEnabled: boolean;
  respectChatPermissions: boolean;
  parentSessionId: string | null;
  extraFields: Record<string, unknown>;
}

const KNOWN_POLICY_KEYS = new Set([
  "allowedSenderIds",
  "ownerDmChatId",
  "allowedChannelIds",
  "implicitPrivateOwner",
  "remoteApprovalsEnabled",
  "respectChatPermissions",
  "parentSessionId",
]);

function parseBridgePolicy(raw: string | undefined): ParsedBridgePolicy {
  if (!raw) {
    return {
      allowedSenderIds: [],
      ownerDmChatId: null,
      allowedChannelIds: [],
      implicitPrivateOwner: false,
      remoteApprovalsEnabled: true,
      respectChatPermissions: true,
      parentSessionId: null,
      extraFields: {},
    };
  }
  try {
    const parsed = JSON.parse(raw) as Record<string, unknown>;
    const extraFields: Record<string, unknown> = {};
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      for (const [key, val] of Object.entries(parsed)) {
        if (!KNOWN_POLICY_KEYS.has(key)) {
          extraFields[key] = val;
        }
      }
    }
    return {
      allowedSenderIds: Array.isArray(parsed.allowedSenderIds)
        ? parsed.allowedSenderIds.filter((s): s is string => typeof s === "string")
        : [],
      ownerDmChatId: typeof parsed.ownerDmChatId === "string" ? parsed.ownerDmChatId : null,
      allowedChannelIds: Array.isArray(parsed.allowedChannelIds)
        ? parsed.allowedChannelIds.filter((s): s is string => typeof s === "string")
        : [],
      implicitPrivateOwner: Boolean(parsed.implicitPrivateOwner),
      remoteApprovalsEnabled: parsed.remoteApprovalsEnabled !== false,
      respectChatPermissions: parsed.respectChatPermissions !== false,
      parentSessionId:
        typeof parsed.parentSessionId === "string" && parsed.parentSessionId.trim().length > 0
          ? parsed.parentSessionId
          : null,
      extraFields,
    };
  } catch {
    return {
      allowedSenderIds: [],
      ownerDmChatId: null,
      allowedChannelIds: [],
      implicitPrivateOwner: false,
      remoteApprovalsEnabled: true,
      respectChatPermissions: true,
      parentSessionId: null,
      extraFields: {},
    };
  }
}

function serializeBridgePolicy(policy: ParsedBridgePolicy): string {
  const { extraFields, ...known } = policy;
  return JSON.stringify({
    ...extraFields,
    ...known,
  });
}

function statusDotColor(status: ConnectorAccountView_Serialize["status"]): string {
  switch (status) {
    case "connected":
      return "var(--ds-status-green-mid)";
    case "connecting":
    case "reconnecting":
      return "var(--ds-status-blue)";
    case "paused":
    case "reauth-required":
      return "var(--ds-status-orange)";
    case "error":
      return "var(--ds-status-red)";
    default:
      return "var(--ds-text-muted)";
  }
}

export function ConnectorConfigureView({
  account,
  descriptor,
  onBack,
}: ConnectorConfigureViewProps) {
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const bindings = useAppSelector((s) => s.connectorBindings);
  const authProgress = useAppSelector((s) => s.connectorAuthProgress);
  const testConnectorAccount = useAppSelector((s) => s.testConnectorAccount);
  const updateConnectorAccount = useAppSelector((s) => s.updateConnectorAccount);
  const deleteConnectorAccount = useAppSelector((s) => s.deleteConnectorAccount);
  const upsertConnectorBinding = useAppSelector((s) => s.upsertConnectorBinding);
  const listConnectorTools = useAppSelector((s) => s.listConnectorTools);
  const startConnectorPairing = useAppSelector((s) => s.startConnectorPairing);
  const listPendingPairings = useAppSelector((s) => s.listPendingPairings);
  const confirmConnectorPairing = useAppSelector((s) => s.confirmConnectorPairing);

  const [label, setLabel] = useState(account.label);
  const [testing, setTesting] = useState(false);
  const [saving, setSaving] = useState(false);
  const [tools, setTools] = useState<ConnectorToolView[]>([]);
  const [toolsLoading, setToolsLoading] = useState(false);
  const [pairingChallenge, setPairingChallenge] = useState<PairingChallengeView_Serialize | null>(
    null,
  );
  const [pendingCandidates, setPendingCandidates] = useState<PendingPairingCandidate_Serialize[]>(
    [],
  );
  const [pairingBusy, setPairingBusy] = useState(false);
  const [copiedCode, setCopiedCode] = useState(false);
  const [feedback, setFeedback] = useState<{ kind: "ok" | "error"; text: string } | null>(null);

  const accountBindings = useMemo(
    () => bindings.filter((b) => b.accountId === account.id),
    [account.id, bindings],
  );
  const channelBinding = useMemo(
    () => accountBindings.find((b) => b.kind === "channel") ?? null,
    [accountBindings],
  );
  const bridgePolicy = useMemo(
    () => parseBridgePolicy(channelBinding?.routingPolicyJson),
    [channelBinding?.routingPolicyJson],
  );
  const [bridgeProjectId, setBridgeProjectId] = useState<string>(
    channelBinding?.projectId ?? activeProjectId ?? projects[0]?.id ?? "general",
  );

  useEffect(() => {
    setLabel(account.label);
  }, [account.label]);

  useEffect(() => {
    if (channelBinding?.projectId) {
      setBridgeProjectId(channelBinding.projectId);
    }
  }, [channelBinding?.projectId]);

  useEffect(() => {
    if (!descriptor?.capabilities.tools) return;
    let active = true;
    setToolsLoading(true);
    void listConnectorTools(account.id)
      .then((list) => {
        if (active) setTools(list);
      })
      .catch(() => {})
      .finally(() => {
        if (active) setToolsLoading(false);
      });
    return () => {
      active = false;
    };
  }, [account.id, descriptor?.capabilities.tools, listConnectorTools]);

  useEffect(() => {
    if (!descriptor?.capabilities.chatChannel) return;
    let active = true;
    const refresh = () => {
      void listPendingPairings()
        .then((list) => {
          if (active) {
            setPendingCandidates(list.filter((c) => c.accountId === account.id));
          }
        })
        .catch(() => {});
    };
    refresh();
    if (
      authProgress?.kind === "pairing-candidate-received" &&
      authProgress.accountId === account.id
    ) {
      refresh();
    }
    if (!pairingChallenge) {
      return () => {
        active = false;
      };
    }
    const timer = window.setInterval(refresh, 2_000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [
    account.id,
    authProgress,
    descriptor?.capabilities.chatChannel,
    listPendingPairings,
    pairingChallenge,
  ]);

  const handleTest = async () => {
    setTesting(true);
    setFeedback(null);
    try {
      const res = await testConnectorAccount(account.id);
      setFeedback({
        kind: res.ok ? "ok" : "error",
        text: res.ok ? `${res.message} (${res.toolCount} tools)` : res.message,
      });
      if (res.ok && descriptor?.capabilities.tools) {
        const refreshed = await listConnectorTools(account.id);
        setTools(refreshed);
      }
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setTesting(false);
    }
  };

  const handleSaveLabel = async () => {
    const trimmed = label.trim();
    if (!trimmed || trimmed === account.label) return;
    setSaving(true);
    setFeedback(null);
    try {
      await updateConnectorAccount({
        accountId: account.id,
        label: trimmed,
        enabled: null,
        configJson: null,
      });
      setFeedback({ kind: "ok", text: "Account label updated." });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setSaving(false);
    }
  };

  const handleToggleEnabled = async () => {
    setSaving(true);
    setFeedback(null);
    try {
      await updateConnectorAccount({
        accountId: account.id,
        label: null,
        enabled: !account.enabled,
        configJson: null,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setSaving(false);
    }
  };

  const handleToggleProjectTools = async (projectId: string) => {
    const existing = accountBindings.find((b) => b.projectId === projectId && b.kind === "tools");
    try {
      await upsertConnectorBinding({
        id: existing?.id ?? null,
        accountId: account.id,
        projectId,
        kind: "tools",
        enabled: !(existing?.enabled ?? false),
        externalScopeJson: existing?.externalScopeJson ?? "{}",
        routingPolicyJson: existing?.routingPolicyJson ?? "{}",
      });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    }
  };

  const saveChannelBindingPolicy = async (
    nextProjectId: string,
    nextPolicy: ParsedBridgePolicy,
    enabled = channelBinding?.enabled ?? true,
  ) => {
    setSaving(true);
    setFeedback(null);
    try {
      await upsertConnectorBinding({
        id: channelBinding?.id ?? null,
        accountId: account.id,
        projectId: nextProjectId,
        kind: "channel",
        enabled,
        externalScopeJson: channelBinding?.externalScopeJson ?? "{}",
        routingPolicyJson: serializeBridgePolicy(nextPolicy),
      });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setSaving(false);
    }
  };

  const handleStartPairing = async () => {
    setPairingBusy(true);
    setFeedback(null);
    try {
      const challenge = await startConnectorPairing(account.id);
      setPairingChallenge(challenge);
      const pending = await listPendingPairings();
      setPendingCandidates(pending.filter((c) => c.accountId === account.id));
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setPairingBusy(false);
    }
  };

  const handleConfirmCandidate = async (candidate: PendingPairingCandidate_Serialize) => {
    setPairingBusy(true);
    setFeedback(null);
    try {
      await confirmConnectorPairing(account.id, candidate.senderId, bridgeProjectId);
      setPairingChallenge(null);
      setPendingCandidates((prev) => prev.filter((c) => c.senderId !== candidate.senderId));
      setFeedback({
        kind: "ok",
        text: `Paired ${candidate.senderDisplayName ?? candidate.senderId} as authorized owner.`,
      });
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
    } finally {
      setPairingBusy(false);
    }
  };

  const handleRemoveOwner = async (senderId: string) => {
    const nextOwners = bridgePolicy.allowedSenderIds.filter((id) => id !== senderId);
    await saveChannelBindingPolicy(bridgeProjectId, {
      ...bridgePolicy,
      allowedSenderIds: nextOwners,
      ownerDmChatId: nextOwners.length > 0 ? bridgePolicy.ownerDmChatId : null,
      allowedChannelIds: nextOwners.length > 0 ? bridgePolicy.allowedChannelIds : [],
    });
  };

  const handleRemoveChannel = async (channelId: string) => {
    const nextChannels = bridgePolicy.allowedChannelIds.filter((id) => id !== channelId);
    await saveChannelBindingPolicy(bridgeProjectId, {
      ...bridgePolicy,
      allowedChannelIds: nextChannels,
    });
  };

  const handleCopyCode = async (code: string) => {
    try {
      await navigator.clipboard.writeText(`/pair ${code}`);
      setCopiedCode(true);
      window.setTimeout(() => setCopiedCode(false), 1500);
    } catch {
      // Clipboard unavailable in headless environments
    }
  };

  const handleDisconnect = async () => {
    setSaving(true);
    try {
      await deleteConnectorAccount(account.id);
      onBack();
    } catch (err) {
      setFeedback({ kind: "error", text: formatError(err) });
      setSaving(false);
    }
  };

  return (
    <div className="space-y-4" data-testid={`connector-config-${account.id}`}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={onBack}
            data-testid="connector-config-back"
            className="ds-focus-ring inline-flex cursor-pointer items-center gap-1 rounded-[6px] px-2 py-1 text-[12px] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <ArrowLeft className="h-3.5 w-3.5" strokeWidth={1.6} />
            Integrations
          </button>
          <span className="text-[var(--ds-text-muted)]">/</span>
          <span
            className="flex h-7 w-7 items-center justify-center rounded-[7px]"
            style={{
              backgroundColor: getConnectorBrandTheme(descriptor?.iconKey ?? account.connectorId)
                .tint,
            }}
          >
            <ConnectorIcon
              iconKey={descriptor?.iconKey ?? account.connectorId}
              variant="brand"
              className="h-4 w-4"
            />
          </span>
          <span className="text-[14px] font-medium text-[var(--ds-text-primary)]">
            {account.label}
          </span>
          <Badge variant="default" dotColor={statusDotColor(account.status)}>
            {account.status}
          </Badge>
        </div>

        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            variant="secondary"
            disabled={testing}
            data-testid="connector-test-btn"
            onClick={() => void handleTest()}
          >
            {testing ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
            Test
          </Button>
          <Button
            type="button"
            variant="secondary"
            disabled={saving}
            data-testid="connector-toggle-enabled-btn"
            onClick={() => void handleToggleEnabled()}
          >
            <Power className="h-3.5 w-3.5" />
            {account.enabled ? "Pause" : "Enable"}
          </Button>
        </div>
      </div>

      {feedback && (
        <div
          role={feedback.kind === "error" ? "alert" : "status"}
          data-testid="connector-config-feedback"
          className={`flex items-center gap-2 rounded-[8px] px-3 py-2 text-[12px] ${
            feedback.kind === "error"
              ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
              : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]"
          }`}
        >
          {feedback.kind === "error" ? (
            <AlertCircle className="h-3.5 w-3.5 shrink-0" />
          ) : (
            <Check className="h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]" />
          )}
          <span>{feedback.text}</span>
        </div>
      )}

      <div className="space-y-3 rounded-[14px] bg-[var(--ds-bg-elevated)] p-5">
        <div className="text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
          Account
        </div>
        <div className="flex items-end gap-2">
          <div className="min-w-0 flex-1 space-y-1">
            <label
              htmlFor="connector-rename-input"
              className="block text-[11.5px] text-[var(--ds-text-secondary)]"
            >
              Label
            </label>
            <Input
              id="connector-rename-input"
              value={label}
              onChange={(e) => setLabel(e.target.value)}
            />
          </div>
          <Button
            type="button"
            variant="secondary"
            disabled={saving || !label.trim() || label.trim() === account.label}
            onClick={() => void handleSaveLabel()}
          >
            Save
          </Button>
        </div>
        <div className="flex flex-wrap items-center gap-3 text-[11.5px] text-[var(--ds-text-muted)]">
          <span>Auth: {account.authKind}</span>
          {account.maskedHint && <span>Credential: {account.maskedHint}</span>}
        </div>
        {account.lastError && (
          <div className="text-[11.5px] text-[var(--ds-danger-text)]">
            Last error: {account.lastError}
          </div>
        )}
      </div>

      {descriptor?.capabilities.chatChannel && (
        <div
          data-testid="connector-chat-bridge-section"
          className="space-y-3.5 rounded-[14px] bg-[var(--ds-bg-elevated)] p-5"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
              <MessageCircle className="h-3.5 w-3.5" />
              Chat Bridge &amp; Owner Pairing
            </div>
            {bridgePolicy.allowedSenderIds.length > 0 || bridgePolicy.implicitPrivateOwner ? (
              <Badge variant="default" dotColor="var(--ds-status-green-mid)">
                Paired
              </Badge>
            ) : (
              <Badge variant="default" dotColor="var(--ds-status-orange)">
                Pairing needed
              </Badge>
            )}
          </div>

          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
            <div className="space-y-1">
              <label
                htmlFor="connector-bridge-project"
                className="block text-[11.5px] text-[var(--ds-text-secondary)]"
              >
                Target Project
              </label>
              <select
                id="connector-bridge-project"
                data-testid="connector-bridge-project-select"
                value={bridgeProjectId}
                onChange={(e) => {
                  const nextPid = e.target.value;
                  setBridgeProjectId(nextPid);
                  if (channelBinding) {
                    void saveChannelBindingPolicy(nextPid, bridgePolicy);
                  }
                }}
                className="ds-input h-8 w-full px-2.5 text-[12px]"
              >
                {projects.map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
              </select>
            </div>

            {descriptor.capabilities.remoteApprovals && (
              <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2">
                <div>
                  <div className="flex items-center gap-1 text-[12px] font-medium text-[var(--ds-text-primary)]">
                    <ShieldCheck className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]" />
                    Remote approvals
                  </div>
                  <div className="text-[11px] text-[var(--ds-text-muted)]">
                    1:1 DM only · Allow Once or Deny
                  </div>
                </div>
                <input
                  type="checkbox"
                  data-testid="connector-remote-approvals-toggle"
                  checked={bridgePolicy.remoteApprovalsEnabled}
                  onChange={(e) => {
                    const next = {
                      ...bridgePolicy,
                      remoteApprovalsEnabled: e.target.checked,
                    };
                    if (channelBinding) {
                      void saveChannelBindingPolicy(bridgeProjectId, next);
                    }
                  }}
                  className="h-4 w-4 accent-[var(--ds-accent)]"
                />
              </label>
            )}
          </div>

          <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[8px] bg-[var(--ds-bg-recessed)] px-3 py-2">
            <div>
              <div className="flex items-center gap-1 text-[12px] font-medium text-[var(--ds-text-primary)]">
                <ShieldCheck className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]" />
                Follow chat permissions
              </div>
              <div className="text-[11px] text-[var(--ds-text-muted)]">
                Use the conversation&apos;s Ask, Auto, or Turbo mode and rules. Turn off to always
                prompt (Allow once).
              </div>
            </div>
            <input
              type="checkbox"
              data-testid="connector-respect-chat-permissions-toggle"
              checked={bridgePolicy.respectChatPermissions}
              onChange={(e) => {
                const next = {
                  ...bridgePolicy,
                  respectChatPermissions: e.target.checked,
                };
                void saveChannelBindingPolicy(bridgeProjectId, next);
              }}
              className="h-4 w-4 accent-[var(--ds-accent)]"
            />
          </label>

          <div className="space-y-2 rounded-[8px] bg-[var(--ds-bg-recessed)] p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <div className="text-[12px] font-medium text-[var(--ds-text-primary)]">
                  Authorized Owners
                </div>
                <div className="text-[11px] text-[var(--ds-text-muted)]">
                  Default-deny: only paired platform user IDs can message Seri.
                </div>
              </div>
              <Button
                type="button"
                variant="primary"
                disabled={pairingBusy}
                data-testid="connector-start-pairing-btn"
                onClick={() => void handleStartPairing()}
              >
                {pairingBusy ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <UserCheck className="h-3.5 w-3.5" />
                )}
                Pair Owner
              </Button>
            </div>

            {bridgePolicy.allowedSenderIds.length > 0 && (
              <div className="flex flex-wrap gap-1.5 pt-1">
                {bridgePolicy.allowedSenderIds.map((senderId) => (
                  <span
                    key={senderId}
                    data-testid={`paired-owner-${senderId}`}
                    className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 font-mono text-[11px] text-[var(--ds-text-primary)]"
                  >
                    <span>ID {senderId}</span>
                    <button
                      type="button"
                      aria-label={`Remove owner ${senderId}`}
                      onClick={() => void handleRemoveOwner(senderId)}
                      className="cursor-pointer text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                    >
                      <X className="h-3 w-3" />
                    </button>
                  </span>
                ))}
              </div>
            )}

            {bridgePolicy.allowedChannelIds.length > 0 && (
              <div className="space-y-1 pt-1.5" data-testid="connector-paired-channels">
                <div className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
                  Paired Channels
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {bridgePolicy.allowedChannelIds.map((channelId) => (
                    <span
                      key={channelId}
                      data-testid={`paired-channel-${channelId}`}
                      className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 font-mono text-[11px] text-[var(--ds-text-primary)]"
                    >
                      <span>#{channelId}</span>
                      <button
                        type="button"
                        aria-label={`Remove channel ${channelId}`}
                        onClick={() => void handleRemoveChannel(channelId)}
                        className="cursor-pointer text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    </span>
                  ))}
                </div>
              </div>
            )}

            <div className="pt-1 text-[11px] text-[var(--ds-text-muted)]">
              Mobile switchboard:{" "}
              <code className="rounded bg-[var(--ds-bg-elevated)] px-1 py-0.5 font-mono text-[10.5px] text-[var(--ds-text-secondary)]">
                /threads
              </code>
              ,{" "}
              <code className="rounded bg-[var(--ds-bg-elevated)] px-1 py-0.5 font-mono text-[10.5px] text-[var(--ds-text-secondary)]">
                /switch &lt;n&gt;
              </code>
              , or{" "}
              <code className="rounded bg-[var(--ds-bg-elevated)] px-1 py-0.5 font-mono text-[10.5px] text-[var(--ds-text-secondary)]">
                @handle &lt;message&gt;
              </code>{" "}
              to route one bot across any parent conversation.
            </div>

            {pairingChallenge && (
              <div
                data-testid="connector-pairing-challenge"
                className="space-y-2 rounded-[10px] bg-[var(--ds-bg-elevated)] p-3"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="text-[12px] text-[var(--ds-text-secondary)]">
                    Send{" "}
                    <code className="rounded bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[12px] font-semibold text-[var(--ds-text-primary)]">
                      /pair {pairingChallenge.code}
                    </code>{" "}
                    in a DM or channel with your bot, then confirm below.
                  </div>
                  <div className="flex items-center gap-1.5">
                    <Button
                      type="button"
                      variant="ghost"
                      onClick={() => void handleCopyCode(pairingChallenge.code)}
                    >
                      <Copy className="h-3.5 w-3.5" />
                      {copiedCode ? "Copied" : "Copy"}
                    </Button>
                    {pairingChallenge.deepLinkUrl && (
                      <a
                        href={pairingChallenge.deepLinkUrl}
                        target="_blank"
                        rel="noreferrer"
                        data-testid="connector-pairing-deeplink"
                        className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2.5 py-1 text-[11.5px] font-medium text-[var(--ds-text-primary)] hover:bg-[var(--ds-bg-hover)]"
                      >
                        <ExternalLink className="h-3.5 w-3.5" />
                        Open in {descriptor.displayName}
                      </a>
                    )}
                  </div>
                </div>
              </div>
            )}

            {pendingCandidates.length > 0 && (
              <div className="space-y-1.5 pt-1" data-testid="connector-pending-pairings">
                {pendingCandidates.map((cand) => (
                  <div
                    key={`${cand.accountId}-${cand.senderId}`}
                    className="flex items-center justify-between gap-2 rounded-[10px] bg-[var(--ds-bg-elevated)] px-3 py-2"
                  >
                    <div className="min-w-0">
                      <div className="truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
                        {cand.senderDisplayName ?? "Pending user"}
                      </div>
                      <div className="font-mono text-[11px] text-[var(--ds-text-muted)]">
                        {cand.isDirectMessage ? "DM" : "Channel"} · User ID: {cand.senderId}
                      </div>
                    </div>
                    <Button
                      type="button"
                      variant="primary"
                      disabled={pairingBusy}
                      data-testid={`connector-confirm-pairing-${cand.senderId}`}
                      onClick={() => void handleConfirmCandidate(cand)}
                    >
                      <Check className="h-3.5 w-3.5" />
                      Confirm Owner
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      )}

      {descriptor?.capabilities.tools && (
        <div className="space-y-3 rounded-[14px] bg-[var(--ds-bg-elevated)] p-5">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
                Project tool access
              </div>
              <p className="mt-0.5 text-[11.5px] text-[var(--ds-text-secondary)]">
                Choose which projects can call {descriptor.displayName} tools. Mutating calls always
                go through your Permission Gate.
              </p>
            </div>
          </div>

          <div className="divide-y divide-[var(--ds-border-color)] rounded-[10px] bg-[var(--ds-bg-recessed)]">
            {projects.map((project) => {
              const binding = accountBindings.find(
                (b) => b.projectId === project.id && b.kind === "tools",
              );
              const enabled = Boolean(binding?.enabled);
              return (
                <label
                  key={project.id}
                  data-testid={`connector-project-binding-${project.id}`}
                  className="flex cursor-pointer items-center justify-between gap-3 px-3 py-2 text-[12.5px]"
                >
                  <span className="truncate text-[var(--ds-text-primary)]">{project.name}</span>
                  <input
                    type="checkbox"
                    checked={enabled}
                    onChange={() => void handleToggleProjectTools(project.id)}
                    className="h-4 w-4 accent-[var(--ds-accent)]"
                  />
                </label>
              );
            })}
          </div>
        </div>
      )}

      {descriptor?.capabilities.tools && (
        <div className="space-y-2.5 rounded-[14px] bg-[var(--ds-bg-elevated)] p-5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-1.5 text-[11px] font-medium tracking-[0.05em] text-[var(--ds-text-muted)] uppercase">
              <Wrench className="h-3.5 w-3.5" />
              Discovered tools ({tools.length})
            </div>
            {toolsLoading && (
              <Loader2 className="h-3.5 w-3.5 animate-spin text-[var(--ds-text-muted)]" />
            )}
          </div>
          {tools.length === 0 ? (
            <p className="text-[12px] text-[var(--ds-text-muted)]">
              {toolsLoading ? "Discovering tools…" : "Click Test to refresh discovered tools."}
            </p>
          ) : (
            <div className="max-h-48 divide-y divide-[var(--ds-border-color)] overflow-y-auto rounded-[10px] bg-[var(--ds-bg-recessed)]">
              {tools.map((tool) => (
                <div
                  key={tool.qualifiedName}
                  className="flex items-start justify-between gap-3 px-3 py-2"
                >
                  <div className="min-w-0">
                    <div className="font-mono text-[11.5px] text-[var(--ds-text-primary)]">
                      {tool.name}
                    </div>
                    {tool.description && (
                      <div className="truncate text-[11px] text-[var(--ds-text-muted)]">
                        {tool.description}
                      </div>
                    )}
                  </div>
                  <Badge variant="default">{tool.readOnly ? "Read" : "Write"}</Badge>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      <div className="flex items-center justify-end pt-1">
        <InlineConfirm
          warning="Remove Keychain credentials?"
          confirmLabel="Disconnect"
          confirmTestId="connector-disconnect-confirm"
          busy={saving}
          resetKey={account.id}
          onConfirm={handleDisconnect}
        >
          {({ arm, disabled }) => (
            <Button
              type="button"
              variant="danger"
              disabled={disabled}
              data-testid="connector-disconnect-btn"
              onClick={arm}
            >
              <Trash2 className="h-3.5 w-3.5" />
              Disconnect
            </Button>
          )}
        </InlineConfirm>
      </div>
    </div>
  );
}
