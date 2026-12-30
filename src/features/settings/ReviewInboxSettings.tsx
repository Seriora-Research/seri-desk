import {
  AlertCircle,
  AlertTriangle,
  Check,
  Clock,
  Edit3,
  History,
  Plug,
  RefreshCw,
  RotateCcw,
  Save,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ArchivistApprovalMode,
  ArchivistConfig_Deserialize,
  ModelTier,
  ReviewProposalKind,
  ReviewProposalView_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { catalogModelKey } from "../arena/arenaModels";
import { SearchableModelPicker } from "../arena/SearchableModelPicker";
import { DiffViewer } from "../artifacts/DiffViewer";
import { getAvailableCatalogModels, getVisibleCatalogModels } from "../chat/chatModels";
import { ConnectorIcon } from "../connectors/ConnectorIcon";

type ReviewTab = "pending" | "policy" | "active";
type PendingFilter = "all" | ReviewProposalKind;

const POLICY_TIERS: Array<{ id: ModelTier; label: string }> = [
  { id: "frontier", label: "Frontier" },
  { id: "standard", label: "Standard" },
  { id: "local-small", label: "Local Small" },
];

function kindBadgeMeta(kind: ReviewProposalKind): { label: string; dotColor: string } {
  switch (kind) {
    case "policy":
      return { label: "Policy", dotColor: "var(--ds-status-green-mid)" };
    case "memory":
      return { label: "Memory", dotColor: "var(--ds-status-blue)" };
    case "skill":
      return { label: "Skill", dotColor: "var(--ds-status-orange)" };
    case "reflex-patch":
      return { label: "Reflex Patch", dotColor: "var(--ds-status-purple)" };
    case "connector-action":
      return { label: "Automation Action", dotColor: "var(--ds-accent)" };
  }
}

function formatScopeLabel(kind: ReviewProposalKind, scope: string): string {
  if (kind === "connector-action") {
    return "Staged automation write · 1-click approval";
  }
  if (kind === "reflex-patch") {
    return "Self-healed Reflex step";
  }
  if (kind === "policy") {
    const tier = scope.replace(/^policy-/, "");
    return tier === "local-small"
      ? "Local Small tier"
      : `${tier.charAt(0).toUpperCase()}${tier.slice(1)} tier`;
  }
  switch (scope) {
    case "user":
      return "Personal preferences";
    case "memory-global":
      return "Global memory";
    case "memory-project":
      return "Project memory";
    case "skill-project":
      return "Project skill";
    case "skill-global":
      return "Global skill";
    default:
      return scope;
  }
}

function formatCompactTokens(tokens: number): string {
  if (!Number.isFinite(tokens) || tokens <= 0) return "0";
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(1)}M`;
  if (tokens >= 10_000) return `${(tokens / 1_000).toFixed(1)}k`;
  return Math.round(tokens).toLocaleString("en-US");
}

function formatTimestamp(ms: number): string {
  try {
    return new Date(ms).toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return "";
  }
}

function ProposalCard({
  view,
  onApprove,
  onReject,
}: {
  view: ReviewProposalView_Serialize;
  onApprove: (
    id: string,
    editedContent: string | null,
    expectedBaseSha256: string | null,
  ) => Promise<void>;
  onReject: (id: string) => Promise<void>;
}) {
  const { proposal } = view;
  const [editing, setEditing] = useState(false);
  const [draftContent, setDraftContent] = useState(proposal.proposedContent);
  const [busy, setBusy] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  const badge = kindBadgeMeta(proposal.kind);
  const scopeLabel = formatScopeLabel(proposal.kind, proposal.scope);
  const parsedConnectorAction = useMemo(() => {
    if (proposal.kind !== "connector-action") return null;
    try {
      return JSON.parse(proposal.proposedContent) as {
        kind?: string;
        scheduleName?: string;
        connectorId?: string | null;
        serverName?: string | null;
        toolName?: string;
        arguments?: unknown;
        expiresAtMs?: number;
      };
    } catch {
      return null;
    }
  }, [proposal.kind, proposal.proposedContent]);

  const handleApprove = async () => {
    if (busy) return;
    setBusy(true);
    setLocalError(null);
    try {
      await onApprove(proposal.id, editing ? draftContent : null, proposal.baseSha256 ?? null);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleReject = async () => {
    if (busy) return;
    setBusy(true);
    setLocalError(null);
    try {
      await onReject(proposal.id);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <article
      data-testid={`review-proposal-${proposal.id}`}
      className="flex flex-col gap-3 py-4 first:pt-1 last:pb-1"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge dotColor={badge.dotColor}>{badge.label}</Badge>
            <span className="text-[11px] text-[var(--ds-text-secondary)]">{scopeLabel}</span>
            {proposal.kind === "policy" && (
              <span className="text-[10.5px] text-[var(--ds-text-muted)]">
                · Manual approval required
              </span>
            )}
            {view.staleOnDisk && (
              <Badge data-testid={`review-stale-${proposal.id}`} dotColor="var(--ds-status-orange)">
                <AlertTriangle className="h-2.5 w-2.5" strokeWidth={1.75} />
                <span>{proposal.kind === "connector-action" ? "Expired" : "Changed on disk"}</span>
              </Badge>
            )}
          </div>
          <h4 className="mt-1.5 text-[13px] font-medium text-[var(--ds-text-primary)]">
            {proposal.title}
          </h4>
        </div>
      </div>

      {view.staleOnDisk && (
        <div className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-warning-bg)] px-3 py-2 text-[11px] text-[var(--ds-warning-text)]">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>
            {proposal.kind === "connector-action"
              ? "This staged action expired (>24h old). Reject it and let the automation run again."
              : "Target file changed on disk after this proposal was staged. Approving with stale state will be rejected to prevent overwriting edits."}
          </span>
        </div>
      )}

      {proposal.kind === "connector-action" && parsedConnectorAction ? (
        <div
          data-testid={`review-connector-action-${proposal.id}`}
          className="flex flex-col gap-2 rounded-[10px] bg-[var(--ds-bg-recessed)] p-3 text-[12px]"
        >
          <div className="flex flex-wrap items-center gap-2 text-[var(--ds-text-secondary)]">
            {parsedConnectorAction.connectorId ? (
              <span className="inline-flex items-center gap-1.5 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 font-medium text-[var(--ds-text-primary)]">
                <ConnectorIcon
                  iconKey={parsedConnectorAction.connectorId}
                  variant="brand"
                  className="h-3 w-3"
                />
                <span>{parsedConnectorAction.connectorId}</span>
              </span>
            ) : parsedConnectorAction.serverName ? (
              <span className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-elevated)] px-2.5 py-0.5 font-medium text-[var(--ds-text-primary)]">
                <Plug className="h-3 w-3" strokeWidth={1.6} />
                <span>MCP: {parsedConnectorAction.serverName}</span>
              </span>
            ) : null}
            <span className="font-mono text-[11.5px] text-[var(--ds-text-primary)]">
              {parsedConnectorAction.toolName ?? "action"}
            </span>
            {parsedConnectorAction.scheduleName && (
              <span className="inline-flex items-center gap-1 text-[11px] text-[var(--ds-text-muted)]">
                <Clock className="h-3 w-3" strokeWidth={1.6} />
                <span>from {parsedConnectorAction.scheduleName}</span>
              </span>
            )}
          </div>
          {parsedConnectorAction.arguments !== undefined && (
            <pre className="max-h-40 overflow-auto rounded-[6px] bg-[var(--ds-bg-canvas)] p-2.5 font-mono text-[11px] leading-relaxed text-[var(--ds-text-secondary)]">
              {JSON.stringify(parsedConnectorAction.arguments, null, 2)}
            </pre>
          )}
        </div>
      ) : (
        <DiffViewer diff={view.diff} />
      )}

      {editing && (
        <div className="flex flex-col gap-1.5">
          <label
            htmlFor={`edit-proposal-${proposal.id}`}
            className="text-[11px] font-medium text-[var(--ds-text-secondary)]"
          >
            Edit content before approving
          </label>
          <textarea
            id={`edit-proposal-${proposal.id}`}
            data-testid={`review-edit-input-${proposal.id}`}
            rows={6}
            value={draftContent}
            disabled={busy}
            onChange={(e) => setDraftContent(e.target.value)}
            className="ds-input w-full resize-y px-3 py-2 font-mono text-xs"
          />
        </div>
      )}

      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          data-testid={`review-approve-${proposal.id}`}
          disabled={busy || (proposal.kind === "connector-action" && view.staleOnDisk)}
          onClick={() => void handleApprove()}
        >
          <Check className="h-3.5 w-3.5" strokeWidth={1.75} />
          <span>
            {editing
              ? "Save & Approve"
              : proposal.kind === "connector-action"
                ? "Approve & Execute"
                : "Approve"}
          </span>
        </Button>

        <Button
          variant="secondary"
          size="sm"
          data-testid={`review-edit-toggle-${proposal.id}`}
          disabled={busy}
          onClick={() => {
            if (!editing) {
              setDraftContent(proposal.proposedContent);
            }
            setEditing((prev) => !prev);
          }}
        >
          <Edit3 className="h-3 w-3" strokeWidth={1.5} />
          <span>{editing ? "Cancel edit" : "Edit"}</span>
        </Button>

        <Button
          variant="danger"
          size="sm"
          data-testid={`review-reject-${proposal.id}`}
          disabled={busy}
          onClick={() => void handleReject()}
          className="ml-auto"
        >
          <X className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Reject</span>
        </Button>
      </div>
    </article>
  );
}

export function ReviewInboxSettings() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const projects = useAppSelector((s) => s.projects);
  const pendingReviews = useAppSelector((s) => s.pendingReviews);
  const reviewInboxLoading = useAppSelector((s) => s.reviewInboxLoading);
  const memoryContents = useAppSelector((s) => s.memoryContents);
  const archivistConfig = useAppSelector((s) => s.archivistConfig);
  const memoryAutoWrites = useAppSelector((s) => s.memoryAutoWrites);
  const activeSkills = useAppSelector((s) => s.activeSkills);
  const policyTier = useAppSelector((s) => s.policyTier);
  const policyOverview = useAppSelector((s) => s.policyOverview);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);

  const loadPendingReviews = useAppSelector((s) => s.loadPendingReviews);
  const approveReviewProposal = useAppSelector((s) => s.approveReviewProposal);
  const rejectReviewProposal = useAppSelector((s) => s.rejectReviewProposal);
  const loadMemoryAndSkills = useAppSelector((s) => s.loadMemoryAndSkills);
  const saveMemoryContent = useAppSelector((s) => s.saveMemoryContent);
  const updateArchivistConfig = useAppSelector((s) => s.updateArchivistConfig);
  const undoMemoryAutoWrite = useAppSelector((s) => s.undoMemoryAutoWrite);
  const consolidateMemory = useAppSelector((s) => s.consolidateMemory);
  const loadPolicyOverview = useAppSelector((s) => s.loadPolicyOverview);
  const savePolicyContent = useAppSelector((s) => s.savePolicyContent);
  const rollbackPolicyVersion = useAppSelector((s) => s.rollbackPolicyVersion);
  const openEvolveModal = useAppSelector((s) => s.openEvolveModal);

  const [tab, setTab] = useState<ReviewTab>("pending");
  const [filter, setFilter] = useState<PendingFilter>("all");
  const [userDraft, setUserDraft] = useState("");
  const [globalDraft, setGlobalDraft] = useState("");
  const [projectDraft, setProjectDraft] = useState("");
  const [policyDraft, setPolicyDraft] = useState("");
  const [savingScope, setSavingScope] = useState<string | null>(null);
  const [undoingWriteId, setUndoingWriteId] = useState<string | null>(null);
  const [consolidating, setConsolidating] = useState(false);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0];

  const curatorSelectableModels = useMemo(() => {
    const available = getAvailableCatalogModels(
      catalogModels,
      providerStatuses,
      subscriptionsOverview,
      credentialAccounts,
      localDiscoveries,
    ).filter((m) => m.providerId !== "antigravity-acp");
    const visible = getVisibleCatalogModels(available, modelVisibility);
    return visible.length > 0 ? visible : available;
  }, [
    catalogModels,
    providerStatuses,
    subscriptionsOverview,
    credentialAccounts,
    localDiscoveries,
    modelVisibility,
  ]);

  const curatorModelKey = useMemo(() => {
    const route = archivistConfig?.curatorModel;
    if (!route) return "";
    return catalogModelKey({
      providerId: route.providerId,
      modelId: route.modelId,
      credentialKind: route.credentialKind,
      credentialId: route.credentialId ?? null,
    });
  }, [archivistConfig?.curatorModel]);

  useEffect(() => {
    void loadPendingReviews();
    void loadMemoryAndSkills(activeProjectId);
    void loadPolicyOverview(policyTier);
  }, [activeProjectId, loadMemoryAndSkills, loadPendingReviews, loadPolicyOverview, policyTier]);

  useEffect(() => {
    if (!memoryContents) return;
    setUserDraft(memoryContents.user);
    setGlobalDraft(memoryContents.global);
    setProjectDraft(memoryContents.project ?? "");
  }, [memoryContents]);

  useEffect(() => {
    if (!policyOverview) return;
    setPolicyDraft(policyOverview.content);
  }, [policyOverview]);

  const counts = useMemo(() => {
    let policy = 0;
    let memory = 0;
    let skill = 0;
    let reflexPatch = 0;
    let connectorAction = 0;
    for (const item of pendingReviews) {
      if (item.proposal.kind === "policy") policy += 1;
      else if (item.proposal.kind === "memory") memory += 1;
      else if (item.proposal.kind === "skill") skill += 1;
      else if (item.proposal.kind === "reflex-patch") reflexPatch += 1;
      else if (item.proposal.kind === "connector-action") connectorAction += 1;
    }
    return {
      all: pendingReviews.length,
      policy,
      memory,
      skill,
      "reflex-patch": reflexPatch,
      "connector-action": connectorAction,
    };
  }, [pendingReviews]);

  const filteredReviews = useMemo(() => {
    if (filter === "all") return pendingReviews;
    return pendingReviews.filter((item) => item.proposal.kind === filter);
  }, [filter, pendingReviews]);

  useEffect(() => {
    if (filter !== "all" && counts[filter] === 0) {
      setFilter("all");
    }
  }, [counts, filter]);

  const handleSaveMemory = async (scope: "user" | "global" | "project", content: string) => {
    setSavingScope(scope);
    setLocalError(null);
    setFeedback(null);
    try {
      await saveMemoryContent(scope, scope === "project" ? activeProjectId : null, content);
      setFeedback(`Saved ${scope} memory.`);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setSavingScope(null);
    }
  };

  const handleSavePolicy = async () => {
    setSavingScope("policy");
    setLocalError(null);
    setFeedback(null);
    try {
      const updated = await savePolicyContent(policyTier, policyDraft, "Manual edit");
      setFeedback(
        updated.activeVersion
          ? `Saved ${policyTier} policy (v${updated.activeVersion}).`
          : `Saved ${policyTier} policy.`,
      );
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setSavingScope(null);
    }
  };

  const handleRollbackPolicy = async (version: number) => {
    setSavingScope(`rollback:${version}`);
    setLocalError(null);
    setFeedback(null);
    try {
      await rollbackPolicyVersion(policyTier, version);
      setFeedback(`Rolled back ${policyTier} policy to v${version}.`);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setSavingScope(null);
    }
  };

  const currentArchivistBase = (): ArchivistConfig_Deserialize => ({
    enabled: archivistConfig?.enabled ?? true,
    approvalRequired: archivistConfig?.approvalRequired ?? true,
    approvalMode: archivistConfig?.approvalMode ?? "review-all",
    toolCountThreshold: archivistConfig?.toolCountThreshold ?? 10,
    curatorModel: archivistConfig?.curatorModel ?? null,
    skipOnLocalSmall: archivistConfig?.skipOnLocalSmall ?? true,
  });

  const persistArchivistPatch = async (patch: Partial<ArchivistConfig_Deserialize>) => {
    setLocalError(null);
    setFeedback(null);
    try {
      const next = { ...currentArchivistBase(), ...patch };
      if (patch.approvalMode !== undefined) {
        next.approvalRequired = patch.approvalMode === "review-all";
      }
      await updateArchivistConfig(next);
    } catch (err) {
      setLocalError(formatError(err));
    }
  };

  const handleCuratorModelChange = (nextKey: string) => {
    if (!nextKey) {
      void persistArchivistPatch({ curatorModel: null });
      return;
    }
    const chosen = curatorSelectableModels.find((m) => catalogModelKey(m) === nextKey);
    if (!chosen) return;
    void persistArchivistPatch({
      curatorModel: {
        label: chosen.displayName || chosen.modelId,
        providerId: chosen.providerId,
        modelId: chosen.modelId,
        credentialKind: chosen.credentialKind,
        credentialId: chosen.credentialId ?? null,
      },
    });
  };

  const handleUndoAutoWrite = async (id: string) => {
    setUndoingWriteId(id);
    setLocalError(null);
    setFeedback(null);
    try {
      await undoMemoryAutoWrite(id);
      setFeedback("Reverted auto-saved memory update.");
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setUndoingWriteId(null);
    }
  };

  const handleConsolidateMemory = async () => {
    setConsolidating(true);
    setLocalError(null);
    setFeedback(null);
    try {
      const outcome = await consolidateMemory(activeProjectId);
      setFeedback(`${outcome.curatorModel}: ${outcome.summary}`);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setConsolidating(false);
    }
  };

  const draftRuleCount = policyDraft
    .split("\n")
    .filter((l) => l.trimStart().startsWith("- ") || l.trimStart().startsWith("* ")).length;

  return (
    <section data-testid="review-inbox-settings" className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--ds-border-color)] pb-3">
        <div className="inline-flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5">
          <button
            type="button"
            data-testid="review-tab-pending"
            aria-pressed={tab === "pending"}
            onClick={() => setTab("pending")}
            className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              tab === "pending"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            <span>Pending</span>
            <Badge variant={counts.all > 0 ? "subtle" : "muted"}>{counts.all}</Badge>
          </button>

          <button
            type="button"
            data-testid="review-tab-policy"
            aria-pressed={tab === "policy"}
            onClick={() => setTab("policy")}
            className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              tab === "policy"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            <span>Policy</span>
          </button>

          <button
            type="button"
            data-testid="review-tab-active"
            aria-pressed={tab === "active"}
            onClick={() => setTab("active")}
            className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
              tab === "active"
                ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            <span>Memory &amp; Skills</span>
          </button>
        </div>

        <div className="flex items-center gap-1.5">
          <Button
            variant="secondary"
            size="sm"
            data-testid="review-evolve-btn"
            onClick={openEvolveModal}
          >
            <Sparkles className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>Evolve</span>
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={reviewInboxLoading}
            onClick={() => {
              void loadPendingReviews();
              void loadMemoryAndSkills(activeProjectId);
              void loadPolicyOverview(policyTier);
            }}
          >
            <RefreshCw className="h-3.5 w-3.5" strokeWidth={1.5} />
          </Button>
        </div>
      </div>

      {localError && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
        >
          <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
          <span>{localError}</span>
        </div>
      )}

      {feedback && (
        <div className="rounded-[6px] bg-[var(--ds-success-bg)] px-3 py-2 text-xs text-[var(--ds-success-text)]">
          {feedback}
        </div>
      )}

      {tab === "pending" && (
        <>
          {pendingReviews.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5">
              {(
                [
                  { id: "all", label: "All", count: counts.all },
                  { id: "policy", label: "Policy", count: counts.policy },
                  { id: "memory", label: "Memory", count: counts.memory },
                  { id: "skill", label: "Skills", count: counts.skill },
                  { id: "reflex-patch", label: "Reflex", count: counts["reflex-patch"] },
                  {
                    id: "connector-action",
                    label: "Automations",
                    count: counts["connector-action"],
                  },
                ] as const
              )
                .filter((pill) => pill.id === "all" || pill.count > 0)
                .map((pill) => {
                  const active = filter === pill.id;
                  return (
                    <button
                      key={pill.id}
                      type="button"
                      data-testid={`review-filter-${pill.id}`}
                      aria-pressed={active}
                      onClick={() => setFilter(pill.id)}
                      className={`ds-focus-ring inline-flex items-center gap-1.5 rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                        active
                          ? "ds-border-small bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                          : "bg-[var(--ds-bg-subtle)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      <span>{pill.label}</span>
                      <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                        {pill.count}
                      </span>
                    </button>
                  );
                })}
            </div>
          )}

          {filteredReviews.length === 0 ? (
            <div className="py-8 text-center">
              <p className="text-xs font-medium text-[var(--ds-text-primary)]">All caught up.</p>
            </div>
          ) : (
            <div className="divide-y divide-[var(--ds-border-color)]">
              {filteredReviews.map((view) => (
                <ProposalCard
                  key={view.proposal.id}
                  view={view}
                  onApprove={approveReviewProposal}
                  onReject={rejectReviewProposal}
                />
              ))}
            </div>
          )}
        </>
      )}

      {tab === "policy" && (
        <div data-testid="policy-panel" className="flex flex-col gap-5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <div className="flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5">
                {POLICY_TIERS.map((item) => {
                  const active = policyTier === item.id;
                  return (
                    <button
                      key={item.id}
                      type="button"
                      data-testid={`policy-tier-${item.id}`}
                      aria-pressed={active}
                      onClick={() => void loadPolicyOverview(item.id)}
                      className={`ds-focus-ring rounded-[6px] px-2.5 py-1 text-xs font-medium transition-colors ${
                        active
                          ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                          : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                      }`}
                    >
                      {item.label}
                    </button>
                  );
                })}
              </div>
              <InfoTooltip
                label="Harness policy"
                text={`Global harness behavior rules for the ${policyTier} tier, injected into the frozen session prompt (provenance lines are stripped automatically).`}
              />
            </div>

            <span className="font-mono text-[11px] text-[var(--ds-text-muted)]">
              {policyDraft.length} / {policyOverview?.capChars ?? 2200} chars · {draftRuleCount} /{" "}
              {policyOverview?.maxRules ?? 12} rules
            </span>
          </div>

          {(() => {
            const verification = policyOverview?.verification ?? null;
            const activeMetrics = verification?.activeMetrics ?? null;
            const deltaErrorRate = verification?.deltaErrorRate ?? null;
            const isRegressed = Boolean(
              verification?.regressionFlagged || policyOverview?.regression?.regressed,
            );
            const regressionMessage =
              verification?.regressionReason ?? policyOverview?.regression?.summary ?? null;
            const rollbackVersion =
              verification?.previousMetrics?.version ??
              policyOverview?.regression?.previousVersion ??
              null;

            return (
              <>
                {activeMetrics && activeMetrics.turnCount > 0 ? (
                  <div
                    data-testid="policy-health-metrics"
                    className="ds-border grid grid-cols-2 gap-3 rounded-[10px] bg-[var(--ds-bg-recessed)] px-3.5 py-2.5 sm:grid-cols-4"
                  >
                    <div className="flex flex-col gap-0.5">
                      <span className="text-[10.5px] text-[var(--ds-text-muted)]">Turns</span>
                      <span className="font-mono text-[13px] font-semibold text-[var(--ds-text-primary)]">
                        {activeMetrics.turnCount}
                      </span>
                    </div>
                    <div className="flex flex-col gap-0.5">
                      <span className="text-[10.5px] text-[var(--ds-text-muted)]">
                        Tool Error Rate
                      </span>
                      <div className="flex items-center gap-1.5">
                        <span className="font-mono text-[13px] font-semibold text-[var(--ds-text-primary)]">
                          {((activeMetrics.toolErrorRate ?? 0) * 100).toFixed(1)}%
                        </span>
                        {deltaErrorRate !== null && Number.isFinite(deltaErrorRate) && (
                          <span
                            data-testid="policy-error-delta"
                            className={`rounded-full px-1.5 py-0.5 font-mono text-[10px] font-medium ${
                              deltaErrorRate > 0.001
                                ? "bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]"
                                : deltaErrorRate < -0.001
                                  ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                                  : "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-muted)]"
                            }`}
                          >
                            {deltaErrorRate >= 0 ? "+" : ""}
                            {(deltaErrorRate * 100).toFixed(1)} pp
                          </span>
                        )}
                      </div>
                    </div>
                    <div className="flex flex-col gap-0.5">
                      <span className="text-[10.5px] text-[var(--ds-text-muted)]">Retries</span>
                      <span className="font-mono text-[13px] font-semibold text-[var(--ds-text-primary)]">
                        {activeMetrics.retryCount}
                      </span>
                    </div>
                    <div className="flex flex-col gap-0.5">
                      <span className="text-[10.5px] text-[var(--ds-text-muted)]">Avg Tokens</span>
                      <span className="font-mono text-[13px] font-semibold text-[var(--ds-text-primary)]">
                        {formatCompactTokens(activeMetrics.avgTokens)}
                      </span>
                    </div>
                  </div>
                ) : (
                  <div
                    data-testid="policy-metrics-empty"
                    className="rounded-[10px] bg-[var(--ds-bg-recessed)] px-3.5 py-2 text-[11.5px] text-[var(--ds-text-muted)]"
                  >
                    No turns recorded under the active policy yet.
                  </div>
                )}

                {isRegressed && regressionMessage && (
                  <div
                    data-testid="policy-regression-banner"
                    className="flex flex-wrap items-center justify-between gap-3 rounded-[6px] bg-[var(--ds-warning-bg)] px-3.5 py-2.5 text-xs text-[var(--ds-warning-text)]"
                  >
                    <div className="flex min-w-0 flex-1 items-start gap-2">
                      <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                      <span>{regressionMessage}</span>
                    </div>
                    {rollbackVersion !== null && (
                      <Button
                        variant="secondary"
                        size="sm"
                        data-testid="policy-regression-rollback"
                        disabled={savingScope !== null}
                        onClick={() => void handleRollbackPolicy(rollbackVersion)}
                      >
                        <RotateCcw className="h-3 w-3" strokeWidth={1.5} />
                        <span>Rollback to v{rollbackVersion}</span>
                      </Button>
                    )}
                  </div>
                )}
              </>
            );
          })()}

          <div className="flex flex-col gap-2">
            <textarea
              id="policy-editor"
              data-testid="policy-editor"
              rows={8}
              value={policyDraft}
              onChange={(e) => setPolicyDraft(e.target.value)}
              placeholder="No harness policy rules for this tier yet. Run /evolve after a few sessions."
              className="ds-input w-full resize-y px-3 py-2.5 font-mono text-xs"
            />
            <div className="flex items-center justify-between gap-2">
              <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                {policyOverview?.activeVersion
                  ? `Active: v${policyOverview.activeVersion}`
                  : "No promoted version"}
              </span>
              <Button
                variant="secondary"
                size="sm"
                data-testid="policy-save-btn"
                disabled={savingScope === "policy"}
                onClick={() => void handleSavePolicy()}
              >
                <Save className="h-3 w-3" strokeWidth={1.5} />
                <span>Save</span>
              </Button>
            </div>
          </div>

          {policyOverview && policyOverview.versions.length > 0 && (
            <div className="border-t border-[var(--ds-border-color)] pt-4">
              <div className="mb-2 flex items-center gap-1.5 text-xs font-medium text-[var(--ds-text-primary)]">
                <History className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                <span>Version History</span>
              </div>
              <ul className="divide-y divide-[var(--ds-border-color)]">
                {policyOverview.versions.map((ver) => (
                  <li
                    key={ver.id}
                    data-testid={`policy-version-v${ver.version}`}
                    className="flex flex-wrap items-center justify-between gap-2 py-2 text-xs"
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <span className="font-mono font-medium text-[var(--ds-text-primary)]">
                        v{ver.version}
                      </span>
                      {ver.active && <Badge dotColor="var(--ds-status-green-mid)">Active</Badge>}
                      {ver.note && (
                        <span className="truncate text-[var(--ds-text-secondary)]">{ver.note}</span>
                      )}
                    </div>
                    <div className="flex items-center gap-2.5">
                      <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                        {formatTimestamp(ver.promotedAtMs)}
                      </span>
                      {!ver.active && (
                        <Button
                          variant="ghost"
                          size="sm"
                          data-testid={`policy-rollback-v${ver.version}`}
                          disabled={savingScope !== null}
                          onClick={() => void handleRollbackPolicy(ver.version)}
                        >
                          <RotateCcw className="h-3 w-3" strokeWidth={1.5} />
                          <span>Rollback</span>
                        </Button>
                      )}
                    </div>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      )}

      {tab === "active" && (
        <div className="flex flex-col gap-6">
          <div className="ds-border flex flex-col gap-4 rounded-[12px] bg-[var(--ds-bg-canvas)] px-4 py-3.5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 flex-1 items-center gap-1.5">
                <Sparkles className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                  Background Archivist
                </h4>
                <InfoTooltip
                  label="Background Archivist"
                  text="Quietly extracts durable project conventions, personal preferences, and reusable skills across sessions — decoupled from your chat model so weak models never pollute memory."
                />
              </div>

              <button
                type="button"
                data-testid="archivist-enabled-toggle"
                aria-pressed={archivistConfig?.enabled ?? true}
                onClick={() =>
                  void persistArchivistPatch({ enabled: !(archivistConfig?.enabled ?? true) })
                }
                className={`ds-focus-ring cursor-pointer rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors ${
                  (archivistConfig?.enabled ?? true)
                    ? "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
                    : "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                Archivist: {(archivistConfig?.enabled ?? true) ? "ON" : "OFF"}
              </button>
            </div>

            <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
              <div className="flex flex-col gap-1.5">
                <div className="flex items-center gap-1">
                  <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
                    Write policy
                  </span>
                  <InfoTooltip text="Review all stages every write in Pending Review. Smart auto saves durable memories from Strong/Frontier models with 1-click Undo while always staging Skills and Local Small models." />
                </div>
                <div className="inline-flex rounded-[6px] bg-[var(--ds-bg-recessed)] p-0.5">
                  {(
                    [
                      { id: "review-all", label: "Review all" },
                      { id: "smart-auto", label: "Smart auto" },
                      { id: "auto-all", label: "Auto all" },
                    ] as Array<{ id: ArchivistApprovalMode; label: string }>
                  ).map((opt) => {
                    const active = (archivistConfig?.approvalMode ?? "review-all") === opt.id;
                    return (
                      <button
                        key={opt.id}
                        type="button"
                        data-testid={`archivist-mode-${opt.id}`}
                        aria-pressed={active}
                        onClick={() => void persistArchivistPatch({ approvalMode: opt.id })}
                        className={`ds-focus-ring flex-1 cursor-pointer rounded-[6px] px-2 py-1 text-[11px] font-medium transition-colors ${
                          active
                            ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                            : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                        }`}
                      >
                        {opt.label}
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="flex flex-col gap-1.5">
                <div className="flex items-center gap-1">
                  <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
                    Curator model
                  </span>
                  <InfoTooltip text="Optional dedicated model used to write & prune memories. Also enables learning from Antigravity ACP, /persistent, and /swarm sessions." />
                </div>
                <SearchableModelPicker
                  models={curatorSelectableModels}
                  value={curatorModelKey}
                  onChange={handleCuratorModelChange}
                  allowAutoOption={{
                    label: "Auto (inherit active chat)",
                    subtitle: "Uses chat model on HTTP turns",
                  }}
                  ariaLabel="Archivist curator model"
                  testId="archivist-curator-picker"
                />
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
              {!archivistConfig?.curatorModel ? (
                <div className="inline-flex items-center gap-1.5">
                  <button
                    type="button"
                    data-testid="archivist-skip-small-toggle"
                    aria-pressed={archivistConfig?.skipOnLocalSmall ?? true}
                    onClick={() =>
                      void persistArchivistPatch({
                        skipOnLocalSmall: !(archivistConfig?.skipOnLocalSmall ?? true),
                      })
                    }
                    className="ds-focus-ring inline-flex cursor-pointer items-center gap-1.5 rounded-[6px] text-[11px] text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
                  >
                    <span
                      className="h-2 w-2 rounded-full transition-colors"
                      style={{
                        backgroundColor:
                          (archivistConfig?.skipOnLocalSmall ?? true)
                            ? "var(--ds-status-green-mid)"
                            : "var(--ds-text-muted)",
                      }}
                    />
                    <span>
                      Skip on Local Small models:{" "}
                      {(archivistConfig?.skipOnLocalSmall ?? true) ? "ON" : "OFF"}
                    </span>
                  </button>
                  <InfoTooltip text="Prevents weak local models (7B/8B) from writing noisy memories when no dedicated Curator Model is selected." />
                </div>
              ) : (
                <span />
              )}

              <Button
                variant="secondary"
                size="sm"
                data-testid="memory-consolidate-btn"
                disabled={consolidating || !archivistConfig?.curatorModel}
                title={
                  archivistConfig?.curatorModel
                    ? "Deduplicate and prune stale entries across active memory files"
                    : "Select a Curator Model first"
                }
                onClick={() => void handleConsolidateMemory()}
              >
                <Sparkles className="h-3 w-3" strokeWidth={1.5} />
                <span>{consolidating ? "Consolidating…" : "Consolidate & prune"}</span>
              </Button>
            </div>
          </div>

          {memoryAutoWrites.length > 0 && (
            <div
              data-testid="memory-auto-writes-section"
              className="ds-border flex flex-col gap-2 rounded-[12px] bg-[var(--ds-bg-canvas)] px-4 py-3"
            >
              <div className="flex items-center gap-1.5">
                <History className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                <h4 className="text-xs font-medium text-[var(--ds-text-primary)]">
                  Recent auto-saved memories ({memoryAutoWrites.filter((w) => !w.reverted).length})
                </h4>
              </div>
              <ul className="divide-y divide-[var(--ds-border-color)]">
                {memoryAutoWrites.slice(0, 6).map((entry) => (
                  <li
                    key={entry.id}
                    data-testid={`memory-auto-write-${entry.id}`}
                    className="flex flex-wrap items-center justify-between gap-2 py-2 text-xs first:pt-1 last:pb-0"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-mono text-[10.5px] text-[var(--ds-accent)]">
                          {entry.scopeLabel}
                        </span>
                        <span className="text-[10.5px] text-[var(--ds-text-muted)]">
                          · {entry.curatorModel}
                        </span>
                        <span className="font-mono text-[10px] text-[var(--ds-text-muted)]">
                          {formatTimestamp(entry.createdAtMs)}
                        </span>
                        {entry.reverted && <Badge variant="muted">Reverted</Badge>}
                      </div>
                      <p
                        className={`mt-0.5 truncate text-[11.5px] ${
                          entry.reverted
                            ? "text-[var(--ds-text-muted)] line-through"
                            : "text-[var(--ds-text-secondary)]"
                        }`}
                      >
                        {entry.reason || entry.addedLine || `${entry.action} memory`}
                      </p>
                    </div>
                    {!entry.reverted && (
                      <Button
                        variant="ghost"
                        size="sm"
                        data-testid={`memory-auto-undo-${entry.id}`}
                        disabled={undoingWriteId === entry.id}
                        onClick={() => void handleUndoAutoWrite(entry.id)}
                      >
                        <RotateCcw className="h-3 w-3" strokeWidth={1.5} />
                        <span>Undo</span>
                      </Button>
                    )}
                  </li>
                ))}
              </ul>
            </div>
          )}

          <div className="divide-y divide-[var(--ds-border-color)]">
            {[
              {
                scope: "user" as const,
                title: "Personal preferences",
                fileLabel: "USER.md",
                hint: "Your style, language, and personal preferences across all chats.",
                value: userDraft,
                onChange: setUserDraft,
                cap: memoryContents?.userCap ?? 1375,
              },
              {
                scope: "global" as const,
                title: "Global memory",
                fileLabel: "MEMORY.md",
                hint: "Your PC, environment, and general notes shared across all workspaces.",
                value: globalDraft,
                onChange: setGlobalDraft,
                cap: memoryContents?.globalCap ?? 2200,
              },
              ...(activeProject?.kind === "workspace"
                ? [
                    {
                      scope: "project" as const,
                      title: `Project: ${activeProject.name}`,
                      fileLabel: `${activeProject.id}/MEMORY.md`,
                      hint: "Notes scoped only to this project workspace.",
                      value: projectDraft,
                      onChange: setProjectDraft,
                      cap: memoryContents?.projectCap ?? 2200,
                    },
                  ]
                : []),
            ].map((item) => (
              <div key={item.scope} className="flex flex-col gap-2 py-4 first:pt-0 last:pb-0">
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2">
                    <label
                      htmlFor={`memory-editor-${item.scope}`}
                      className="text-xs font-medium text-[var(--ds-text-primary)]"
                    >
                      {item.title}
                    </label>
                    <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                      {item.fileLabel}
                    </span>
                    <InfoTooltip label={item.title} text={item.hint} />
                  </div>
                  <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                    {item.value.length} / {item.cap} chars
                  </span>
                </div>
                <textarea
                  id={`memory-editor-${item.scope}`}
                  data-testid={`memory-editor-${item.scope}`}
                  rows={4}
                  value={item.value}
                  onChange={(e) => item.onChange(e.target.value)}
                  placeholder="No entries yet."
                  className="ds-input w-full resize-y px-3 py-2 font-mono text-xs"
                />
                <div className="flex justify-end">
                  <Button
                    variant="secondary"
                    size="sm"
                    data-testid={`memory-save-${item.scope}`}
                    disabled={savingScope === item.scope}
                    onClick={() => void handleSaveMemory(item.scope, item.value)}
                  >
                    <Save className="h-3 w-3" strokeWidth={1.5} />
                    <span>Save</span>
                  </Button>
                </div>
              </div>
            ))}
          </div>

          <div className="border-t border-[var(--ds-border-color)] pt-6">
            <div className="flex items-center justify-between gap-2">
              <h4 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
                Active Skills ({activeSkills.length})
              </h4>
              <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                {activeProject?.name ?? activeProjectId}
              </span>
            </div>

            {activeSkills.length === 0 ? (
              <p className="mt-2 text-xs text-[var(--ds-text-muted)]">
                No skills discovered in this project or enabled plugins.
              </p>
            ) : (
              <ul className="mt-2 divide-y divide-[var(--ds-border-color)]">
                {activeSkills.map((skill) => (
                  <li key={skill.name} className="py-2.5 first:pt-1 last:pb-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-mono text-xs font-medium text-[var(--ds-text-primary)]">
                        {skill.name}
                      </span>
                      {skill.argumentHint && (
                        <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                          {skill.argumentHint}
                        </span>
                      )}
                      <Badge variant="muted">{skill.author}</Badge>
                      {skill.disableModelInvocation && <Badge variant="muted">Manual only</Badge>}
                    </div>
                    {skill.description && (
                      <p className="mt-1 text-xs text-[var(--ds-text-secondary)]">
                        {skill.description}
                      </p>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
