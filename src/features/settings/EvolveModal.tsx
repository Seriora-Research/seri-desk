import {
  AlertCircle,
  AlertTriangle,
  ArrowRight,
  Check,
  CheckCircle2,
  Loader2,
  Sparkles,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ModelTier,
  PolicyEvolvePreview_Serialize,
  PolicyEvolveProgress,
  PolicyEvolveReport_Serialize,
  PolicyEvolveStage,
} from "../../bindings/tauri";
import { Badge, Button, Modal } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { type AvailableModelOption, getAvailableCatalogModels } from "../chat/chatModels";

const TIER_OPTIONS: Array<{ id: ModelTier; label: string; hint: string }> = [
  {
    id: "frontier",
    label: "Frontier",
    hint: "Flagship reasoning models (GPT-5/6, Opus, Sonnet, Fable, Grok 4, Gemini Pro)",
  },
  { id: "standard", label: "Standard", hint: "Mini, Flash, Haiku, fast/mid-tier models" },
  { id: "local-small", label: "Local Small", hint: "Local models under 70B" },
];

const PROGRESS_STEPS: ReadonlyArray<{ id: PolicyEvolveStage; label: string }> = [
  { id: "compacting", label: "Compact session trajectories" },
  { id: "filtering", label: "Filter eligible tier traces" },
  { id: "analyzing", label: "Analyze recurring harness patterns" },
  { id: "validating", label: "Validate evidence & stage diff" },
];

const STAGE_ORDER: Record<PolicyEvolveStage, number> = {
  compacting: 0,
  filtering: 1,
  analyzing: 2,
  validating: 3,
  done: 4,
};

function formatUsdEstimate(cost: number | null): string {
  if (cost === null || !Number.isFinite(cost)) return "Included / unknown";
  if (cost < 0.001) return "< $0.001";
  return `~$${cost.toFixed(3)}`;
}

export function EvolveModal() {
  const open = useAppSelector((s) => s.evolveModalOpen);
  const closeEvolveModal = useAppSelector((s) => s.closeEvolveModal);
  const openSettings = useAppSelector((s) => s.openSettings);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const policyTier = useAppSelector((s) => s.policyTier);
  const previewPolicyEvolve = useAppSelector((s) => s.previewPolicyEvolve);
  const runPolicyEvolve = useAppSelector((s) => s.runPolicyEvolve);

  const availableModels = useMemo<AvailableModelOption[]>(
    () =>
      getAvailableCatalogModels(
        catalogModels,
        providerStatuses,
        subscriptionsOverview,
        credentialAccounts,
        localDiscoveries,
      ),
    [catalogModels, credentialAccounts, localDiscoveries, providerStatuses, subscriptionsOverview],
  );

  const recommendedAnalyzer = useMemo<AvailableModelOption | null>(() => {
    const frontier = availableModels.find((model) => model.modelTier === "frontier");
    if (frontier) return frontier;
    if (selectedModel) {
      const selectedMatch = availableModels.find(
        (m) =>
          m.credentialKind === selectedModel.credentialKind &&
          m.providerId === selectedModel.providerId &&
          m.modelId === selectedModel.modelId,
      );
      if (selectedMatch) return selectedMatch;
    }
    return availableModels[0] ?? null;
  }, [availableModels, selectedModel]);

  const [targetTier, setTargetTier] = useState<ModelTier>(policyTier);
  const [analyzerKey, setAnalyzerKey] = useState<string>("");
  const [preview, setPreview] = useState<PolicyEvolvePreview_Serialize | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<PolicyEvolveProgress | null>(null);
  const [report, setReport] = useState<PolicyEvolveReport_Serialize | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setTargetTier(policyTier);
    setProgress(null);
    setReport(null);
    setLocalError(null);
    if (recommendedAnalyzer) {
      setAnalyzerKey(
        `${recommendedAnalyzer.credentialKind}:${recommendedAnalyzer.providerId}:${recommendedAnalyzer.modelId}`,
      );
    }
  }, [open, policyTier, recommendedAnalyzer]);

  const activeAnalyzer = useMemo<AvailableModelOption | null>(() => {
    const matched = availableModels.find(
      (m) => `${m.credentialKind}:${m.providerId}:${m.modelId}` === analyzerKey,
    );
    return matched ?? recommendedAnalyzer;
  }, [analyzerKey, availableModels, recommendedAnalyzer]);

  useEffect(() => {
    if (!open || !activeAnalyzer) return;
    let cancelled = false;
    setPreviewLoading(true);
    setLocalError(null);
    void previewPolicyEvolve({
      targetTier,
      providerId: activeAnalyzer.providerId,
      modelId: activeAnalyzer.modelId,
      credentialKind: activeAnalyzer.credentialKind,
      credentialId: activeAnalyzer.credentialId ?? null,
    })
      .then((res) => {
        if (!cancelled) setPreview(res);
      })
      .catch((err) => {
        if (!cancelled) setLocalError(formatError(err));
      })
      .finally(() => {
        if (!cancelled) setPreviewLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [activeAnalyzer, open, previewPolicyEvolve, targetTier]);

  const handleRun = async () => {
    if (!activeAnalyzer || running) return;
    setRunning(true);
    setLocalError(null);
    setReport(null);
    setProgress({
      stage: "compacting",
      current: 0,
      total: preview?.pendingUncompactedSessions ?? 0,
      percent: 5,
      message: "Preparing session trajectories...",
    });
    try {
      const res = await runPolicyEvolve(
        {
          targetTier,
          providerId: activeAnalyzer.providerId,
          modelId: activeAnalyzer.modelId,
          credentialKind: activeAnalyzer.credentialKind,
          credentialId: activeAnalyzer.credentialId ?? null,
        },
        (evt) => {
          setProgress(evt);
        },
      );
      setReport(res);
    } catch (err) {
      setLocalError(formatError(err));
    } finally {
      setRunning(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={closeEvolveModal}
      titleId="evolve-modal-title"
      testId="evolve-modal"
      className="max-w-lg"
    >
      <div className="flex flex-col gap-5 p-6">
        <div className="flex items-start justify-between gap-3">
          <div>
            <h2
              id="evolve-modal-title"
              className="text-[15px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]"
            >
              Evolve Harness Policy
            </h2>
            <p className="mt-0.5 text-xs text-[var(--ds-text-secondary)]">
              Analyze past sessions and propose global harness rules for manual review.
            </p>
          </div>
          <button
            type="button"
            aria-label="Close"
            onClick={closeEvolveModal}
            className="ds-focus-ring rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </div>
        <div className="flex flex-col gap-2">
          <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
            Target executor tier
          </span>
          <div className="grid grid-cols-3 gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] p-1">
            {TIER_OPTIONS.map((opt) => {
              const active = targetTier === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  disabled={running}
                  data-testid={`evolve-tier-${opt.id}`}
                  onClick={() => setTargetTier(opt.id)}
                  className={`ds-focus-ring rounded-[6px] px-2.5 py-1.5 text-left transition-colors ${
                    active
                      ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                      : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  }`}
                >
                  <div className="text-xs font-medium">{opt.label}</div>
                </button>
              );
            })}
          </div>
          <p className="text-[11px] text-[var(--ds-text-muted)]">
            {TIER_OPTIONS.find((t) => t.id === targetTier)?.hint}. Trajectories from weaker tiers
            are never promoted into stronger tiers.
          </p>
        </div>

        <div className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between gap-2">
            <label
              htmlFor="evolve-analyzer-select"
              className="text-[11px] font-medium text-[var(--ds-text-secondary)]"
            >
              Analyzer model
            </label>
            <span className="text-[10.5px] text-[var(--ds-text-muted)]">
              Frontier model recommended
            </span>
          </div>
          {availableModels.length > 0 ? (
            <select
              id="evolve-analyzer-select"
              data-testid="evolve-analyzer-select"
              value={analyzerKey}
              disabled={running}
              onChange={(e) => setAnalyzerKey(e.target.value)}
              className="ds-input h-8 w-full px-2.5 text-xs transition-shadow disabled:opacity-50"
            >
              {availableModels.map((m) => {
                const key = `${m.credentialKind}:${m.providerId}:${m.modelId}`;
                return (
                  <option
                    key={key}
                    value={key}
                    className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                  >
                    {m.displayName} ({m.providerId})
                  </option>
                );
              })}
            </select>
          ) : (
            <p className="text-xs text-[var(--ds-danger-text)]">
              Connect an API key, subscription, or local model first in Settings.
            </p>
          )}
        </div>

        {preview?.weakAnalyzerWarning && (
          <div
            data-testid="evolve-weak-warning"
            className="flex items-start gap-2 rounded-[6px] bg-[var(--ds-warning-bg)] px-3 py-2.5 text-[11.5px] text-[var(--ds-warning-text)]"
          >
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
            <span>{preview.weakAnalyzerWarning}</span>
          </div>
        )}

        {preview && (
          <div
            data-testid="evolve-preview-stats"
            className="ds-border grid grid-cols-3 gap-3 rounded-[12px] bg-[var(--ds-bg-canvas)] px-3.5 py-3 text-xs"
          >
            <div>
              <div className="text-[10.5px] text-[var(--ds-text-muted)]">Eligible sessions</div>
              <div className="mt-0.5 font-mono text-[13px] font-medium text-[var(--ds-text-primary)]">
                {preview.eligibleCompactedSessions + preview.pendingUncompactedSessions}
                {preview.pendingUncompactedSessions > 0 && (
                  <span className="ml-1 text-[10.5px] text-[var(--ds-text-muted)]">
                    ({preview.pendingUncompactedSessions} new)
                  </span>
                )}
              </div>
            </div>
            <div>
              <div className="text-[10.5px] text-[var(--ds-text-muted)]">Contexts</div>
              <div className="mt-0.5 font-mono text-[13px] font-medium text-[var(--ds-text-primary)]">
                {preview.distinctProjects}
              </div>
            </div>
            <div>
              <div className="text-[10.5px] text-[var(--ds-text-muted)]">Est. cost</div>
              <div className="mt-0.5 font-mono text-[13px] font-medium text-[var(--ds-text-primary)]">
                {formatUsdEstimate(preview.estimatedCostUsd)}
              </div>
            </div>
          </div>
        )}

        {preview?.blockedReason && (
          <p
            data-testid="evolve-blocked-reason"
            className="text-xs text-[var(--ds-text-secondary)]"
          >
            {preview.blockedReason}
          </p>
        )}

        <p className="text-[11px] leading-relaxed text-[var(--ds-text-muted)]">
          Only secret-redacted, summarized tool traces (never raw file bodies) are sent to the
          selected model. Every proposed change lands in{" "}
          <strong className="font-medium text-[var(--ds-text-primary)]">Pending Review</strong> for
          manual approval.
        </p>

        {localError && (
          <div
            role="alert"
            className="flex items-center gap-2 rounded-[6px] bg-[var(--ds-danger-bg)] px-3 py-2 text-xs text-[var(--ds-danger-text)]"
          >
            <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
            <span>{localError}</span>
          </div>
        )}

        {report && (
          <div
            data-testid="evolve-result-banner"
            className="flex flex-col gap-2 rounded-[12px] bg-[var(--ds-success-bg)] px-3.5 py-3 text-xs text-[var(--ds-success-text)]"
          >
            <div className="flex items-center gap-2 font-medium">
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.75} />
              <span>{report.summary}</span>
            </div>
            <div className="flex flex-wrap items-center gap-2 text-[11px] text-[var(--ds-text-secondary)]">
              <Badge variant="muted">{report.sessionsAnalyzed} sessions</Badge>
              <Badge variant="muted">{report.operationsAccepted} accepted</Badge>
              {report.operationsDropped > 0 && (
                <Badge variant="muted">{report.operationsDropped} dropped</Badge>
              )}
            </div>
            {report.stagedProposalId && (
              <div className="pt-1">
                <Button
                  variant="secondary"
                  size="sm"
                  data-testid="evolve-open-review-btn"
                  onClick={() => {
                    closeEvolveModal();
                    openSettings("review");
                  }}
                >
                  <span>Open Pending Review</span>
                  <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.5} />
                </Button>
              </div>
            )}
          </div>
        )}

        {running && progress ? (
          <div
            data-testid="evolve-progress"
            className="ds-border flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-canvas)] px-4 py-3.5"
          >
            <div className="flex items-center justify-between gap-3">
              <div className="flex min-w-0 items-center gap-2">
                <Loader2
                  className="h-3.5 w-3.5 shrink-0 animate-spin text-[var(--ds-accent)]"
                  strokeWidth={1.75}
                />
                <span className="truncate text-xs font-medium text-[var(--ds-text-primary)]">
                  {progress.message}
                </span>
              </div>
              <span className="shrink-0 font-mono text-[11px] text-[var(--ds-text-muted)]">
                {Math.min(100, Math.max(0, progress.percent))}%
              </span>
            </div>

            <div
              role="progressbar"
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={Math.min(100, Math.max(0, progress.percent))}
              className="h-1 w-full overflow-hidden rounded-full bg-[var(--ds-bg-active)]"
            >
              <div
                className="h-full rounded-full bg-[var(--ds-accent)] transition-[width,color,opacity,background-color] duration-300 ease-out"
                style={{ width: `${Math.min(100, Math.max(4, progress.percent))}%` }}
              />
            </div>

            <ol className="flex flex-col gap-1.5 pt-0.5">
              {PROGRESS_STEPS.map((step) => {
                const currentIdx = STAGE_ORDER[progress.stage];
                const stepIdx = STAGE_ORDER[step.id];
                const isDone = currentIdx > stepIdx;
                const isActive = currentIdx === stepIdx;
                const counter =
                  step.id === "compacting" && isActive && progress.total > 0
                    ? ` (${progress.current}/${progress.total})`
                    : "";
                return (
                  <li
                    key={step.id}
                    data-testid={`evolve-step-${step.id}`}
                    data-state={isDone ? "done" : isActive ? "active" : "pending"}
                    className={`flex items-center gap-2 text-[11.5px] transition-colors ${
                      isActive
                        ? "font-medium text-[var(--ds-text-primary)]"
                        : isDone
                          ? "text-[var(--ds-text-secondary)]"
                          : "text-[var(--ds-text-muted)]"
                    }`}
                  >
                    <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center">
                      {isDone ? (
                        <Check
                          className="h-3 w-3 text-[var(--ds-status-green-mid)]"
                          strokeWidth={2}
                        />
                      ) : isActive ? (
                        <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-accent)]" />
                      ) : (
                        <span className="h-1 w-1 rounded-full bg-[var(--ds-text-muted)]" />
                      )}
                    </span>
                    <span>
                      {step.label}
                      {counter}
                    </span>
                  </li>
                );
              })}
            </ol>
          </div>
        ) : (
          <div className="flex items-center justify-end gap-2 pt-1">
            <Button variant="ghost" size="sm" onClick={closeEvolveModal}>
              Close
            </Button>
            <Button
              variant="primary"
              size="sm"
              data-testid="evolve-run-btn"
              disabled={previewLoading || !activeAnalyzer || !preview?.canRun}
              onClick={() => void handleRun()}
            >
              <Sparkles className="h-3.5 w-3.5" strokeWidth={1.5} />
              <span>Run Evolution</span>
            </Button>
          </div>
        )}
      </div>
    </Modal>
  );
}
