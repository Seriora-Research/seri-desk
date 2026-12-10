import { AlertCircle, AlertTriangle, ArrowRight, CheckCircle2, Sparkles, X } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import type {
  ModelTier,
  PolicyEvolvePreview_Serialize,
  PolicyEvolveReport_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, Modal } from "../../components/ui";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { getAvailableCatalogModels, type SelectedModel } from "../chat/chatModels";

const TIER_OPTIONS: Array<{ id: ModelTier; label: string; hint: string }> = [
  { id: "frontier", label: "Frontier", hint: "Opus, Sonnet, GPT-5, Grok 4, Gemini Pro" },
  { id: "standard", label: "Standard", hint: "Mini, Flash, Haiku, fast models" },
  { id: "local-small", label: "Local Small", hint: "Local models under 70B" },
];

function isLikelyFrontierModel(model: SelectedModel): boolean {
  if (model.credentialKind === "local") return false;
  const slug = (model.modelId.split("/").pop() ?? model.modelId).toLowerCase();
  if (/\b(mini|nano|flash|haiku|lite|small|instant|fast)\b/.test(slug)) return false;
  return /(opus|sonnet|gpt-5|gpt-4\.5|\bo3\b|\bo4\b|codex|grok-4|grok-3|gemini-2\.5-pro|gemini-3|gemini-4|deepseek-r1|deepseek-v3|deepseek-v4|qwen3-max|qwen4-max|qwen-max|kimi-k2|glm-4\.5|glm-5)/.test(
    slug,
  );
}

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

  const availableModels = useMemo<SelectedModel[]>(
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

  const recommendedAnalyzer = useMemo<SelectedModel | null>(() => {
    const frontier = availableModels.find(isLikelyFrontierModel);
    if (frontier) return frontier;
    if (selectedModel) return selectedModel;
    return availableModels[0] ?? null;
  }, [availableModels, selectedModel]);

  const [targetTier, setTargetTier] = useState<ModelTier>(policyTier);
  const [analyzerKey, setAnalyzerKey] = useState<string>("");
  const [preview, setPreview] = useState<PolicyEvolvePreview_Serialize | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState<PolicyEvolveReport_Serialize | null>(null);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setTargetTier(policyTier);
    setReport(null);
    setLocalError(null);
    if (recommendedAnalyzer) {
      setAnalyzerKey(
        `${recommendedAnalyzer.credentialKind}:${recommendedAnalyzer.providerId}:${recommendedAnalyzer.modelId}`,
      );
    }
  }, [open, policyTier, recommendedAnalyzer]);

  const activeAnalyzer = useMemo<SelectedModel | null>(() => {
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
    try {
      const res = await runPolicyEvolve({
        targetTier,
        providerId: activeAnalyzer.providerId,
        modelId: activeAnalyzer.modelId,
        credentialKind: activeAnalyzer.credentialKind,
        credentialId: activeAnalyzer.credentialId ?? null,
      });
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
              className="text-[15px] font-semibold tracking-[-0.015em] text-[#FAFAFA]"
            >
              Evolve Harness Policy
            </h2>
            <p className="mt-0.5 text-xs text-[#71717A]">
              Analyze past sessions and propose global harness rules for manual review.
            </p>
          </div>
          <button
            type="button"
            aria-label="Close"
            onClick={closeEvolveModal}
            className="rounded-md p-1 text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <X className="h-4 w-4" strokeWidth={1.5} />
          </button>
        </div>
        <div className="flex flex-col gap-2">
          <span className="text-[11px] font-medium text-[#A1A1AA]">Target executor tier</span>
          <div className="grid grid-cols-3 gap-1.5 rounded-lg bg-white/[0.03] p-1">
            {TIER_OPTIONS.map((opt) => {
              const active = targetTier === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  data-testid={`evolve-tier-${opt.id}`}
                  onClick={() => setTargetTier(opt.id)}
                  className={`rounded-md px-2.5 py-1.5 text-left transition-colors ${
                    active
                      ? "bg-white/[0.1] text-[#FAFAFA]"
                      : "text-[#8E8E99] hover:bg-white/[0.04] hover:text-[#FAFAFA]"
                  }`}
                >
                  <div className="text-xs font-medium">{opt.label}</div>
                </button>
              );
            })}
          </div>
          <p className="text-[11px] text-[#71717A]">
            {TIER_OPTIONS.find((t) => t.id === targetTier)?.hint}. Trajectories from weaker tiers
            are never promoted into stronger tiers.
          </p>
        </div>

        <div className="flex flex-col gap-1.5">
          <div className="flex items-center justify-between gap-2">
            <label
              htmlFor="evolve-analyzer-select"
              className="text-[11px] font-medium text-[#A1A1AA]"
            >
              Analyzer model
            </label>
            <span className="text-[10.5px] text-[#71717A]">Frontier model recommended</span>
          </div>
          {availableModels.length > 0 ? (
            <select
              id="evolve-analyzer-select"
              data-testid="evolve-analyzer-select"
              value={analyzerKey}
              disabled={running}
              onChange={(e) => setAnalyzerKey(e.target.value)}
              className="w-full rounded-lg bg-white/[0.045] px-3 py-2 text-xs text-[#FAFAFA] focus:bg-white/[0.07] focus:outline-none focus:ring-1 focus:ring-white/[0.14]"
            >
              {availableModels.map((m) => {
                const key = `${m.credentialKind}:${m.providerId}:${m.modelId}`;
                return (
                  <option key={key} value={key} className="bg-[#111114] text-[#FAFAFA]">
                    {m.displayName} ({m.providerId})
                  </option>
                );
              })}
            </select>
          ) : (
            <p className="text-xs text-[#fca5a5]">
              Connect an API key, subscription, or local model first in Settings.
            </p>
          )}
        </div>

        {preview?.weakAnalyzerWarning && (
          <div
            data-testid="evolve-weak-warning"
            className="flex items-start gap-2 rounded-lg bg-[#1f1910] px-3 py-2.5 text-[11.5px] text-[#fcd34d]"
          >
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
            <span>{preview.weakAnalyzerWarning}</span>
          </div>
        )}

        {preview && (
          <div
            data-testid="evolve-preview-stats"
            className="grid grid-cols-3 gap-3 rounded-xl bg-white/[0.025] px-3.5 py-3 text-xs"
          >
            <div>
              <div className="text-[10.5px] text-[#71717A]">Eligible sessions</div>
              <div className="mt-0.5 font-mono text-[13px] font-medium text-[#FAFAFA]">
                {preview.eligibleCompactedSessions + preview.pendingUncompactedSessions}
                {preview.pendingUncompactedSessions > 0 && (
                  <span className="ml-1 text-[10.5px] text-[#71717A]">
                    ({preview.pendingUncompactedSessions} new)
                  </span>
                )}
              </div>
            </div>
            <div>
              <div className="text-[10.5px] text-[#71717A]">Contexts</div>
              <div className="mt-0.5 font-mono text-[13px] font-medium text-[#FAFAFA]">
                {preview.distinctProjects}
              </div>
            </div>
            <div>
              <div className="text-[10.5px] text-[#71717A]">Est. cost</div>
              <div className="mt-0.5 font-mono text-[13px] font-medium text-[#FAFAFA]">
                {formatUsdEstimate(preview.estimatedCostUsd)}
              </div>
            </div>
          </div>
        )}

        {preview?.blockedReason && (
          <p data-testid="evolve-blocked-reason" className="text-xs text-[#A1A1AA]">
            {preview.blockedReason}
          </p>
        )}

        <p className="text-[11px] leading-relaxed text-[#71717A]">
          Only secret-redacted, summarized tool traces (never raw file bodies) are sent to the
          selected model. Every proposed change lands in{" "}
          <strong className="text-[#D4D4D8]">Pending Review</strong> for manual approval.
        </p>

        {localError && (
          <div
            role="alert"
            className="flex items-center gap-2 rounded-lg bg-[#241316] px-3 py-2 text-xs text-[#fca5a5]"
          >
            <AlertCircle className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
            <span>{localError}</span>
          </div>
        )}

        {report && (
          <div
            data-testid="evolve-result-banner"
            className="flex flex-col gap-2 rounded-xl bg-[#102018] px-3.5 py-3 text-xs text-[#86efac]"
          >
            <div className="flex items-center gap-2 font-medium">
              <CheckCircle2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.75} />
              <span>{report.summary}</span>
            </div>
            <div className="flex flex-wrap items-center gap-2 text-[11px] text-[#A1A1AA]">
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

        <div className="flex items-center justify-end gap-2 pt-1">
          <Button variant="ghost" size="sm" onClick={closeEvolveModal} disabled={running}>
            Close
          </Button>
          <Button
            variant="primary"
            size="sm"
            data-testid="evolve-run-btn"
            disabled={running || previewLoading || !activeAnalyzer || !preview?.canRun}
            onClick={() => void handleRun()}
          >
            <Sparkles className="h-3.5 w-3.5" strokeWidth={1.5} />
            <span>{running ? "Analyzing..." : "Run Evolution"}</span>
          </Button>
        </div>
      </div>
    </Modal>
  );
}
