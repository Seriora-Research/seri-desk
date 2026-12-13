import {
  Check,
  ChevronDown,
  ChevronRight,
  Circle,
  GitPullRequest,
  Play,
  Sparkles,
  Square,
  Trash2,
  X,
  XCircle,
  Zap,
} from "lucide-react";
import { useEffect, useState } from "react";
import type { ReflexParam, ReflexStep_Serialize } from "../../bindings/tauri";
import { Button, Input, Modal } from "../../components/ui";
import { type LiveReflexStepProgress, useAppSelector } from "../../stores/appStore";
import { SubagentDotsSpinner } from "../chat/SubagentCard";

function StepStatusGlyph({ status }: { status: LiveReflexStepProgress["status"] }) {
  if (status === "running" || status === "healing") {
    return (
      <SubagentDotsSpinner
        className={`mt-0.5 h-3.5 w-3.5 ${status === "healing" ? "text-[#fcd34d]" : "text-[#FAFAFA]"}`}
      />
    );
  }
  if (status === "passed") {
    return <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#4ade80]/85" strokeWidth={1.8} />;
  }
  if (status === "healed") {
    return <Sparkles className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#fcd34d]" strokeWidth={1.7} />;
  }
  if (status === "failed") {
    return <XCircle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.7} />;
  }
  return <Circle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#52525B]" strokeWidth={1.5} />;
}

function formatDurationMs(ms: number): string {
  if (ms < 1_000) return `${ms}ms`;
  return `${(ms / 1_000).toFixed(1)}s`;
}

export function ReflexModal() {
  const reflexesOpen = useAppSelector((s) => s.reflexesOpen);
  const reflexCompileDraft = useAppSelector((s) => s.reflexCompileDraft);
  const reflexes = useAppSelector((s) => s.reflexes);
  const reflexesLoading = useAppSelector((s) => s.reflexesLoading);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const liveReflexRun = useAppSelector((s) => s.liveReflexRun);
  const reflexRunsById = useAppSelector((s) => s.reflexRunsById);

  const closeReflexes = useAppSelector((s) => s.closeReflexes);
  const compileSessionToReflex = useAppSelector((s) => s.compileSessionToReflex);
  const dismissReflexCompileDraft = useAppSelector((s) => s.dismissReflexCompileDraft);
  const saveReflex = useAppSelector((s) => s.saveReflex);
  const deleteReflex = useAppSelector((s) => s.deleteReflex);
  const runReflex = useAppSelector((s) => s.runReflex);
  const cancelReflexRun = useAppSelector((s) => s.cancelReflexRun);
  const loadReflexRuns = useAppSelector((s) => s.loadReflexRuns);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [paramDrafts, setParamDrafts] = useState<Record<string, string>>({});
  const [expandedStepId, setExpandedStepId] = useState<string | null>(null);

  // Compile-draft editor state
  const [draftName, setDraftName] = useState("");
  const [draftDescription, setDraftDescription] = useState("");
  const [draftSelfHeal, setDraftSelfHeal] = useState(true);
  const [draftParams, setDraftParams] = useState<ReflexParam[]>([]);
  const [draftSteps, setDraftSteps] = useState<ReflexStep_Serialize[]>([]);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (reflexCompileDraft) {
      setDraftName(reflexCompileDraft.name);
      setDraftDescription(reflexCompileDraft.description);
      setDraftSelfHeal(reflexCompileDraft.allowSelfHeal);
      setDraftParams(reflexCompileDraft.params.map((p) => ({ ...p })));
      setDraftSteps(reflexCompileDraft.steps.map((s) => ({ ...s, assertions: [...s.assertions] })));
    }
  }, [reflexCompileDraft]);

  useEffect(() => {
    if (!reflexesOpen) return;
    if (selectedId && reflexes.some((r) => r.id === selectedId)) return;
    setSelectedId(reflexes[0]?.id ?? null);
  }, [reflexes, reflexesOpen, selectedId]);

  const selectedReflex = reflexes.find((r) => r.id === selectedId) ?? null;

  useEffect(() => {
    if (!selectedReflex) return;
    const defaults: Record<string, string> = {};
    for (const p of selectedReflex.params) {
      defaults[p.name] = p.defaultValue;
    }
    setParamDrafts(defaults);
    void loadReflexRuns(selectedReflex.id);
  }, [loadReflexRuns, selectedReflex]);

  const handleSaveCompiled = async () => {
    if (!reflexCompileDraft || !draftName.trim() || draftSteps.length === 0) return;
    setSaving(true);
    try {
      const saved = await saveReflex({
        id: null,
        projectId: reflexCompileDraft.projectId,
        name: draftName.trim(),
        description: draftDescription.trim(),
        sourceSessionId: reflexCompileDraft.sourceSessionId,
        params: draftParams,
        steps: draftSteps,
        allowSelfHeal: draftSelfHeal,
      });
      if (saved) {
        setSelectedId(saved.id);
      }
    } finally {
      setSaving(false);
    }
  };

  const runs = selectedReflex ? (reflexRunsById[selectedReflex.id] ?? []) : [];
  const activeRunForSelected =
    selectedReflex && liveReflexRun?.reflexId === selectedReflex.id ? liveReflexRun : null;

  return (
    <Modal
      open={reflexesOpen}
      onClose={closeReflexes}
      titleId="reflex-modal-title"
      testId="reflex-modal"
      className="max-w-4xl"
    >
      <div className="flex h-[600px] max-h-[85vh] flex-col bg-[#131317]">
        <div className="flex h-12 shrink-0 items-center justify-between px-5">
          <div className="flex items-center gap-2">
            <Zap className="h-4 w-4 text-[#86efac]" strokeWidth={1.7} />
            <h2
              id="reflex-modal-title"
              className="text-[14px] font-semibold tracking-[-0.014em] text-[#FAFAFA]"
            >
              {reflexCompileDraft ? "Compile to Reflex" : "Seri Reflex"}
            </h2>
            <span className="rounded bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#8E8E99]">
              0-token deterministic
            </span>
          </div>

          <div className="flex items-center gap-1.5">
            {!reflexCompileDraft && activeSessionId && (
              <Button
                variant="secondary"
                size="sm"
                data-testid="reflex-compile-current-btn"
                onClick={() => void compileSessionToReflex(activeSessionId)}
              >
                <Zap className="h-3.5 w-3.5 text-[#86efac]" strokeWidth={1.6} />
                <span>Compile current chat</span>
              </Button>
            )}
            <Button variant="ghost" size="icon" aria-label="Close Reflex" onClick={closeReflexes}>
              <X className="h-4 w-4" strokeWidth={1.5} />
            </Button>
          </div>
        </div>

        {reflexCompileDraft ? (
          <div
            data-testid="reflex-compile-view"
            className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-5 pb-5"
          >
            <p className="text-[12px] text-[#8E8E99]">
              Review every compiled step before saving. Runs execute locally through your normal
              permission rails at 0 LLM tokens, waking a model only if a step fails and{" "}
              <span className="text-[#D4D4D8]">Surgical Self-Healing</span> is enabled.
              {reflexCompileDraft.skippedSteps > 0 && (
                <span className="ml-1 text-[#71717A]">
                  ({reflexCompileDraft.skippedSteps} failed or meta step
                  {reflexCompileDraft.skippedSteps === 1 ? "" : "s"} excluded.)
                </span>
              )}
            </p>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <Input
                label="Reflex name"
                data-testid="reflex-name-input"
                value={draftName}
                onChange={(e) => setDraftName(e.target.value)}
                placeholder="e.g. Daily repo health check"
              />
              <Input
                label="Description"
                value={draftDescription}
                onChange={(e) => setDraftDescription(e.target.value)}
                placeholder="What this procedure verifies"
              />
            </div>

            {draftParams.length > 0 && (
              <div className="flex flex-col gap-2">
                <div className="text-[11px] font-medium tracking-wider text-[#63636E] uppercase">
                  Parameters
                </div>
                <div className="flex flex-col gap-2">
                  {draftParams.map((param, idx) => (
                    <div
                      key={param.name}
                      className="flex items-center gap-2 rounded-lg bg-white/[0.03] px-3 py-2"
                    >
                      <span className="shrink-0 font-mono text-[11px] text-[#93c5fd]">
                        {`{{${param.name}}}`}
                      </span>
                      <input
                        type="text"
                        aria-label={`Default value for ${param.name}`}
                        value={param.defaultValue}
                        onChange={(e) => {
                          const nextVal = e.target.value;
                          setDraftParams((prev) =>
                            prev.map((item, i) =>
                              i === idx ? { ...item, defaultValue: nextVal } : item,
                            ),
                          );
                        }}
                        className="min-w-0 flex-1 bg-transparent text-[12px] text-[#E4E4E7] focus:outline-none"
                      />
                    </div>
                  ))}
                </div>
              </div>
            )}

            <div className="flex flex-col gap-2">
              <div className="text-[11px] font-medium tracking-wider text-[#63636E] uppercase">
                Compiled steps ({draftSteps.length})
              </div>
              <ol className="flex flex-col gap-1.5">
                {draftSteps.map((step, idx) => (
                  <li
                    key={step.id}
                    data-testid={`compile-step-${step.id}`}
                    className="flex items-start justify-between gap-3 rounded-lg bg-white/[0.03] px-3 py-2"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 text-[12.5px]">
                        <span className="font-mono text-[11px] text-[#63636E]">{idx + 1}.</span>
                        <span className="truncate font-medium text-[#FAFAFA]">{step.label}</span>
                        <span className="rounded bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#8E8E99]">
                          {step.toolName}
                        </span>
                        {step.assertions.map((a) => (
                          <span
                            key={`${step.id}-${a.kind}-${a.value ?? ""}`}
                            className="rounded bg-[#102018] px-1.5 py-0.5 font-mono text-[10px] text-[#86efac]"
                          >
                            {a.kind}
                          </span>
                        ))}
                      </div>
                      <div className="mt-1 truncate pl-5 font-mono text-[11px] text-[#71717A]">
                        {step.argumentsJson}
                      </div>
                    </div>
                    {draftSteps.length > 1 && (
                      <button
                        type="button"
                        aria-label={`Remove ${step.label}`}
                        onClick={() =>
                          setDraftSteps((prev) => prev.filter((item) => item.id !== step.id))
                        }
                        className="shrink-0 rounded p-1 text-[#52525B] transition-colors hover:text-[#fca5a5]"
                      >
                        <Trash2 className="h-3.5 w-3.5" strokeWidth={1.5} />
                      </button>
                    )}
                  </li>
                ))}
              </ol>
            </div>

            <label className="flex items-center gap-2.5 text-[12.5px] text-[#D4D4D8]">
              <input
                type="checkbox"
                checked={draftSelfHeal}
                onChange={(e) => setDraftSelfHeal(e.target.checked)}
                className="h-3.5 w-3.5 accent-[#86efac]"
              />
              <span>
                Enable <strong className="font-medium text-[#FAFAFA]">Surgical Self-Healing</strong>{" "}
                (repair broken steps with AI and stage patch to Pending Review)
              </span>
            </label>

            <div className="mt-auto flex items-center justify-end gap-2 pt-2">
              <Button variant="ghost" size="sm" onClick={dismissReflexCompileDraft}>
                Cancel
              </Button>
              <Button
                variant="primary"
                size="sm"
                data-testid="reflex-save-btn"
                disabled={saving || !draftName.trim() || draftSteps.length === 0}
                onClick={() => void handleSaveCompiled()}
              >
                {saving ? "Saving..." : "Save Reflex"}
              </Button>
            </div>
          </div>
        ) : (
          <div className="flex min-h-0 flex-1">
            <aside className="flex w-60 shrink-0 flex-col bg-[#0D0D10] p-3">
              <div className="px-2 pb-2 text-[11px] font-medium tracking-wider text-[#63636E] uppercase">
                Saved Reflexes
              </div>
              {reflexesLoading && reflexes.length === 0 ? (
                <p className="px-2 py-4 text-[12px] text-[#63636E]">Loading...</p>
              ) : reflexes.length === 0 ? (
                <p className="px-2 py-4 text-[12px] leading-relaxed text-[#63636E]">
                  No Reflexes yet. Finish a multi-step task in chat and click{" "}
                  <span className="text-[#A1A1AA]">Compile current chat</span> to turn it into a
                  0-token procedure.
                </p>
              ) : (
                <ul className="flex flex-1 flex-col gap-0.5 overflow-y-auto">
                  {reflexes.map((reflex) => {
                    const active = reflex.id === selectedReflex?.id;
                    return (
                      <li key={reflex.id}>
                        <button
                          type="button"
                          data-testid={`reflex-item-${reflex.id}`}
                          onClick={() => setSelectedId(reflex.id)}
                          className={`flex w-full flex-col gap-0.5 rounded-lg px-2.5 py-2 text-left transition-colors ${
                            active
                              ? "bg-white/[0.08] text-[#FAFAFA]"
                              : "text-[#A1A1AA] hover:bg-white/[0.04] hover:text-[#FAFAFA]"
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="truncate text-[12.5px] font-medium">
                              {reflex.name}
                            </span>
                            <span className="shrink-0 font-mono text-[10px] text-[#63636E]">
                              v{reflex.version}
                            </span>
                          </div>
                          <div className="flex items-center gap-2 font-mono text-[10.5px] text-[#63636E]">
                            <span>{reflex.steps.length} steps</span>
                            <span>·</span>
                            <span>{reflex.runCount} runs</span>
                          </div>
                        </button>
                      </li>
                    );
                  })}
                </ul>
              )}
            </aside>

            <div className="flex min-w-0 flex-1 flex-col gap-4 overflow-y-auto p-5">
              {!selectedReflex ? (
                <div className="flex flex-1 flex-col items-center justify-center gap-2 text-center">
                  <Zap className="h-6 w-6 text-[#3F3F46]" strokeWidth={1.5} />
                  <p className="max-w-sm text-[12.5px] text-[#71717A]">
                    Compile any successful agent conversation into a repeatable local Reflex that
                    runs deterministically in milliseconds at 0 LLM tokens.
                  </p>
                </div>
              ) : (
                <>
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <h3 className="truncate text-[15px] font-semibold text-[#FAFAFA]">
                          {selectedReflex.name}
                        </h3>
                        <span className="rounded bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10.5px] text-[#8E8E99]">
                          v{selectedReflex.version}
                        </span>
                        {selectedReflex.allowSelfHeal && (
                          <span className="rounded bg-[#1f1910] px-1.5 py-0.5 text-[10.5px] text-[#fcd34d]">
                            Self-healing
                          </span>
                        )}
                      </div>
                      {selectedReflex.description && (
                        <p className="mt-0.5 text-[12px] text-[#8E8E99]">
                          {selectedReflex.description}
                        </p>
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-1.5">
                      {activeRunForSelected?.running && activeRunForSelected.runId ? (
                        <Button
                          variant="secondary"
                          size="sm"
                          data-testid="reflex-cancel-btn"
                          onClick={() => void cancelReflexRun(activeRunForSelected.runId as string)}
                        >
                          <Square className="h-3 w-3 text-[#fca5a5]" strokeWidth={1.8} />
                          <span>Stop</span>
                        </Button>
                      ) : (
                        <Button
                          variant="primary"
                          size="sm"
                          data-testid="reflex-run-btn"
                          onClick={() => void runReflex(selectedReflex.id, paramDrafts)}
                        >
                          <Play className="h-3 w-3" strokeWidth={2} />
                          <span>Run (0 tok)</span>
                        </Button>
                      )}
                      <Button
                        variant="ghost"
                        size="icon"
                        data-testid="reflex-delete-btn"
                        aria-label={`Delete ${selectedReflex.name}`}
                        onClick={() => void deleteReflex(selectedReflex.id)}
                      >
                        <Trash2 className="h-3.5 w-3.5 text-[#71717A] hover:text-[#fca5a5]" />
                      </Button>
                    </div>
                  </div>

                  {selectedReflex.params.length > 0 && (
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                      {selectedReflex.params.map((param) => (
                        <Input
                          key={param.name}
                          label={param.label}
                          value={paramDrafts[param.name] ?? ""}
                          onChange={(e) =>
                            setParamDrafts((prev) => ({ ...prev, [param.name]: e.target.value }))
                          }
                          placeholder={param.defaultValue}
                        />
                      ))}
                    </div>
                  )}

                  {activeRunForSelected && (
                    <section
                      data-testid="reflex-live-run"
                      aria-label="Live Reflex execution"
                      className="rounded-xl border border-white/[0.07] bg-[#0E0E12] px-4 py-3"
                    >
                      <div className="flex items-center justify-between gap-2 pb-2.5">
                        <span className="text-[12px] font-medium text-[#D4D4D8]">
                          {activeRunForSelected.running
                            ? "Running deterministically…"
                            : activeRunForSelected.completedRun?.status === "healed"
                              ? "Completed with Surgical Self-Healing"
                              : activeRunForSelected.completedRun?.status === "failed"
                                ? "Run failed"
                                : "Verified run complete"}
                        </span>
                        {activeRunForSelected.completedRun && (
                          <div className="flex items-center gap-2 font-mono text-[11px] text-[#71717A]">
                            <span className="text-[#86efac]">
                              {activeRunForSelected.completedRun.totalTokens} tok
                            </span>
                            <span>·</span>
                            <span>
                              {formatDurationMs(activeRunForSelected.completedRun.totalDurationMs)}
                            </span>
                          </div>
                        )}
                      </div>

                      <ul className="flex flex-col gap-1.5">
                        {activeRunForSelected.steps.map((step) => {
                          const open = expandedStepId === step.stepId;
                          const hasEvidence = Boolean(
                            step.outputPreview || step.error || step.healReason,
                          );
                          return (
                            <li key={step.stepId} className="flex flex-col">
                              <button
                                type="button"
                                onClick={() =>
                                  hasEvidence &&
                                  setExpandedStepId((prev) =>
                                    prev === step.stepId ? null : step.stepId,
                                  )
                                }
                                className="flex w-full items-start gap-2.5 py-0.5 text-left text-[12.5px]"
                              >
                                <StepStatusGlyph status={step.status} />
                                <span
                                  className={`min-w-0 flex-1 truncate ${
                                    step.status === "running" || step.status === "healing"
                                      ? "text-[#FAFAFA]"
                                      : step.status === "failed"
                                        ? "text-[#fca5a5]"
                                        : "text-[#D4D4D8]"
                                  }`}
                                >
                                  {step.label}
                                </span>
                                <span className="shrink-0 font-mono text-[10.5px] text-[#63636E]">
                                  {step.status === "healing"
                                    ? "self-healing…"
                                    : step.status === "passed" || step.status === "healed"
                                      ? `${step.tokensUsed} tok · ${formatDurationMs(step.durationMs)}`
                                      : step.status}
                                </span>
                                {hasEvidence &&
                                  (open ? (
                                    <ChevronDown className="mt-0.5 h-3 w-3 shrink-0 text-[#52525B]" />
                                  ) : (
                                    <ChevronRight className="mt-0.5 h-3 w-3 shrink-0 text-[#52525B]" />
                                  ))}
                              </button>

                              {open && hasEvidence && (
                                <div className="mt-1 mb-1 ml-6 flex flex-col gap-1 border-l border-white/[0.06] pl-3 text-[11px]">
                                  {step.assertionSummary && (
                                    <div className="text-[#86efac]/90">{step.assertionSummary}</div>
                                  )}
                                  {step.healReason && (
                                    <div className="text-[#fcd34d]">
                                      Self-healed: {step.healReason}
                                    </div>
                                  )}
                                  {step.error && <div className="text-[#fca5a5]">{step.error}</div>}
                                  {step.outputPreview && (
                                    <pre className="max-h-32 overflow-auto font-mono text-[10.5px] whitespace-pre-wrap break-words text-[#8E8E99]">
                                      {step.outputPreview}
                                    </pre>
                                  )}
                                </div>
                              )}
                            </li>
                          );
                        })}
                      </ul>

                      {activeRunForSelected.completedRun?.patchProposalId && (
                        <div className="mt-3 flex items-center justify-between gap-2 rounded-lg bg-[#1e1530]/60 px-3 py-2 text-[12px] text-[#c4b5fd]">
                          <span>
                            Self-healing staged a verified patch for this Reflex in Pending Review.
                          </span>
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => {
                              closeReflexes();
                              openSettings("review");
                            }}
                          >
                            <GitPullRequest className="h-3.5 w-3.5" strokeWidth={1.6} />
                            <span>Review patch</span>
                          </Button>
                        </div>
                      )}
                    </section>
                  )}

                  <div className="flex flex-col gap-1.5">
                    <div className="text-[11px] font-medium tracking-wider text-[#63636E] uppercase">
                      Procedure steps ({selectedReflex.steps.length})
                    </div>
                    <ol className="flex flex-col gap-1">
                      {selectedReflex.steps.map((step, idx) => (
                        <li
                          key={step.id}
                          className="flex items-center gap-2 rounded-lg bg-white/[0.025] px-3 py-1.5 text-[12px]"
                        >
                          <span className="font-mono text-[11px] text-[#63636E]">{idx + 1}.</span>
                          <span className="min-w-0 flex-1 truncate text-[#D4D4D8]">
                            {step.label}
                          </span>
                          <span className="shrink-0 font-mono text-[10.5px] text-[#63636E]">
                            {step.toolName}
                          </span>
                        </li>
                      ))}
                    </ol>
                  </div>

                  {runs.length > 0 && (
                    <div className="flex flex-col gap-1.5">
                      <div className="text-[11px] font-medium tracking-wider text-[#63636E] uppercase">
                        Recent runs ({runs.length})
                      </div>
                      <ul className="flex flex-col gap-1">
                        {runs.slice(0, 6).map((run) => (
                          <li
                            key={run.id}
                            className="flex items-center justify-between rounded-lg bg-white/[0.02] px-3 py-1.5 font-mono text-[11px] text-[#8E8E99]"
                          >
                            <span
                              className={
                                run.status === "succeeded"
                                  ? "text-[#86efac]"
                                  : run.status === "healed"
                                    ? "text-[#fcd34d]"
                                    : "text-[#fca5a5]"
                              }
                            >
                              {run.status}
                            </span>
                            <span>
                              {run.totalTokens} tok · {formatDurationMs(run.totalDurationMs)}
                            </span>
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                </>
              )}
            </div>
          </div>
        )}
      </div>
    </Modal>
  );
}
