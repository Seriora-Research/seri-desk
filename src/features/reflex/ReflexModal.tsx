import {
  Check,
  ChevronDown,
  ChevronRight,
  Circle,
  FilePenLine,
  FileText,
  FolderSearch,
  GitPullRequest,
  Globe,
  Play,
  Search,
  Sparkles,
  Square,
  Terminal,
  Trash2,
  Wrench,
  X,
  XCircle,
  Zap,
} from "lucide-react";
import { useEffect, useState } from "react";
import type { ReflexAssertion, ReflexParam, ReflexStep_Serialize } from "../../bindings/tauri";
import { Button, Modal } from "../../components/ui";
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
    return <Check className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.9} />;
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

function parseStepArgs(raw: string): Record<string, unknown> | null {
  try {
    const parsed = JSON.parse(raw) as unknown;
    return parsed && typeof parsed === "object" && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

function nonEmptyStr(val: unknown): string | null {
  return typeof val === "string" && val.trim().length > 0 ? val.trim() : null;
}

function positiveNum(val: unknown): number | null {
  return typeof val === "number" && Number.isFinite(val) && val > 0 ? Math.floor(val) : null;
}

function compactPath(raw: string): string {
  const norm = raw.replace(/\\/g, "/").replace(/\/+$/, "");
  const parts = norm.split("/").filter(Boolean);
  if (parts.length <= 2) return norm;
  return parts.slice(-2).join("/");
}

function truncateText(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function formatAssertionLabel(a: ReflexAssertion): string {
  switch (a.kind) {
    case "exit-code-zero":
      return "Exit code 0";
    case "non-empty-output":
      return "Non-empty output";
    case "output-contains":
      return a.value ? `Contains "${a.value}"` : "Contains expected text";
    default:
      return a.kind;
  }
}

function describeReflexStep(
  step: Pick<ReflexStep_Serialize, "toolName" | "label" | "argumentsJson">,
) {
  const args = parseStepArgs(step.argumentsJson);
  const pathVal = args ? nonEmptyStr(args.path) : null;
  const patternVal = args ? nonEmptyStr(args.pattern) : null;
  const globVal = args ? nonEmptyStr(args.glob) : null;
  const cmdVal = args ? (nonEmptyStr(args.command) ?? nonEmptyStr(args.cmd)) : null;
  const urlVal = args ? nonEmptyStr(args.url) : null;
  const queryVal = args ? nonEmptyStr(args.query) : null;

  switch (step.toolName) {
    case "read_file": {
      const offset = args ? (positiveNum(args.offset_line) ?? positiveNum(args.start_line)) : null;
      const limit = args ? positiveNum(args.limit_lines) : null;
      const range =
        offset && limit
          ? `lines ${offset}–${offset + limit - 1}`
          : offset
            ? `from line ${offset}`
            : null;
      return {
        Icon: FileText,
        title: pathVal ? `Read ${compactPath(pathVal)}` : step.label,
        detail: range,
      };
    }
    case "glob": {
      const target = pathVal ? ` in ${compactPath(pathVal)}` : "";
      return {
        Icon: FolderSearch,
        title: `Scan files${target}`,
        detail: patternVal ? truncateText(patternVal, 48) : null,
      };
    }
    case "grep": {
      const scopeParts = [pathVal ? compactPath(pathVal) : null, globVal].filter(Boolean);
      const scope = scopeParts.length > 0 ? scopeParts.join(" · ") : "workspace";
      return {
        Icon: Search,
        title: `Search ${scope}`,
        detail: patternVal ? truncateText(patternVal, 52) : null,
      };
    }
    case "shell":
      return {
        Icon: Terminal,
        title: "Run command",
        detail: cmdVal ? truncateText(cmdVal, 64) : step.label,
      };
    case "edit":
    case "write_file":
      return {
        Icon: FilePenLine,
        title: pathVal
          ? `${step.toolName === "edit" ? "Edit" : "Write"} ${compactPath(pathVal)}`
          : step.label,
        detail: null,
      };
    case "web_search":
    case "web_fetch":
      return {
        Icon: Globe,
        title: step.toolName === "web_search" ? "Search web" : "Fetch page",
        detail: truncateText(queryVal ?? urlVal ?? step.label, 60),
      };
    default:
      return {
        Icon: Wrench,
        title: truncateText(step.label, 58),
        detail: null,
      };
  }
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
  const [expandedCompileStepId, setExpandedCompileStepId] = useState<string | null>(null);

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
      setExpandedCompileStepId(null);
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
      className="max-w-4xl border-0 bg-transparent p-0 shadow-none"
    >
      <div className="flex h-[620px] max-h-[85vh] flex-col overflow-hidden rounded-2xl bg-[#101014] text-[#FAFAFA] shadow-[0_24px_80px_rgba(0,0,0,0.72)] ring-1 ring-white/[0.06]">
        {/* Header */}
        <div className="flex shrink-0 items-center justify-between px-6 pt-5 pb-3.5">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-white/[0.05]">
              <Zap className="h-4 w-4 text-[#EAEAEF]" strokeWidth={1.7} />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h2
                  id="reflex-modal-title"
                  className="text-[14.5px] font-semibold tracking-[-0.015em] text-[#FAFAFA]"
                >
                  {reflexCompileDraft ? "Compile to Reflex" : "Reflexes"}
                </h2>
                <span className="rounded-full bg-white/[0.05] px-2 py-0.5 font-mono text-[10px] text-[#8E8E99]">
                  0-token
                </span>
              </div>
              <p className="text-[11.5px] text-[#71717A]">
                {reflexCompileDraft
                  ? "Review and trim the deterministic steps before saving."
                  : "Local deterministic procedures that replay in milliseconds."}
              </p>
            </div>
          </div>

          <div className="flex items-center gap-2">
            {!reflexCompileDraft && activeSessionId && (
              <Button
                variant="secondary"
                size="sm"
                data-testid="reflex-compile-current-btn"
                onClick={() => void compileSessionToReflex(activeSessionId)}
              >
                <Zap className="h-3.5 w-3.5 text-[#EAEAEF]" strokeWidth={1.6} />
                <span>Compile current chat</span>
              </Button>
            )}
            <button
              type="button"
              aria-label="Close Reflex"
              onClick={closeReflexes}
              className="cursor-pointer rounded-xl p-1.5 text-[#71717A] transition-colors duration-150 hover:bg-white/[0.06] hover:text-[#FAFAFA]"
            >
              <X className="h-4 w-4" strokeWidth={1.6} />
            </button>
          </div>
        </div>

        {reflexCompileDraft ? (
          <>
            <div
              data-testid="reflex-compile-view"
              className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-2"
            >
              {/* Name + description */}
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="space-y-1.5">
                  <label
                    htmlFor="reflex-name-field"
                    className="block text-[11.5px] font-medium text-[#8E8E99]"
                  >
                    Name
                  </label>
                  <input
                    id="reflex-name-field"
                    data-testid="reflex-name-input"
                    type="text"
                    value={draftName}
                    onChange={(e) => setDraftName(e.target.value)}
                    placeholder="e.g. Daily repo health check"
                    className="w-full rounded-xl bg-white/[0.04] px-3.5 py-2 text-[13px] text-[#FAFAFA] placeholder:text-[#52525B] transition-colors duration-150 focus:bg-white/[0.06] focus:outline-none focus:ring-1 focus:ring-white/[0.12]"
                  />
                </div>
                <div className="space-y-1.5">
                  <label
                    htmlFor="reflex-desc-field"
                    className="block text-[11.5px] font-medium text-[#8E8E99]"
                  >
                    Description <span className="text-[#52525B]">(optional)</span>
                  </label>
                  <input
                    id="reflex-desc-field"
                    type="text"
                    value={draftDescription}
                    onChange={(e) => setDraftDescription(e.target.value)}
                    placeholder="What this procedure verifies"
                    className="w-full rounded-xl bg-white/[0.04] px-3.5 py-2 text-[13px] text-[#FAFAFA] placeholder:text-[#52525B] transition-colors duration-150 focus:bg-white/[0.06] focus:outline-none focus:ring-1 focus:ring-white/[0.12]"
                  />
                </div>
              </div>

              {/* Parameters */}
              {draftParams.length > 0 && (
                <div className="space-y-2">
                  <span className="block text-[11.5px] font-medium text-[#8E8E99]">
                    Parameters · {draftParams.length}
                  </span>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    {draftParams.map((param, idx) => (
                      <div
                        key={param.name}
                        className="flex items-center gap-2.5 rounded-xl bg-white/[0.035] px-3 py-2"
                      >
                        <span className="shrink-0 rounded-md bg-white/[0.06] px-1.5 py-0.5 font-mono text-[10.5px] text-[#D4D4D8]">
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
                          className="min-w-0 flex-1 bg-transparent text-[12px] text-[#EAEAEF] focus:outline-none"
                        />
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* Clean unified step list */}
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-[11.5px] font-medium text-[#8E8E99]">
                    Steps · {draftSteps.length}
                    {reflexCompileDraft.skippedSteps > 0 && (
                      <span className="ml-2 font-normal text-[#63636E]">
                        ({reflexCompileDraft.skippedSteps} non-replayable excluded)
                      </span>
                    )}
                  </span>
                  <span className="text-[11px] text-[#52525B]">Click any step to inspect</span>
                </div>

                <ol className="divide-y divide-white/[0.04] overflow-hidden rounded-2xl bg-white/[0.025]">
                  {draftSteps.map((step, idx) => {
                    const { Icon, title, detail } = describeReflexStep(step);
                    const isOpen = expandedCompileStepId === step.id;
                    const parsedArgs = parseStepArgs(step.argumentsJson);
                    return (
                      <li
                        key={step.id}
                        data-testid={`compile-step-${step.id}`}
                        className="group transition-colors duration-100 hover:bg-white/[0.03]"
                      >
                        <div className="flex items-center gap-3 px-3.5 py-2.5">
                          <span className="w-5 shrink-0 font-mono text-[10.5px] text-[#52525B]">
                            {String(idx + 1).padStart(2, "0")}
                          </span>
                          <Icon className="h-3.5 w-3.5 shrink-0 text-[#8E8E99]" strokeWidth={1.6} />

                          <button
                            type="button"
                            onClick={() =>
                              setExpandedCompileStepId((prev) =>
                                prev === step.id ? null : step.id,
                              )
                            }
                            className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left"
                          >
                            <span className="truncate text-[12.5px] font-medium text-[#EAEAEF]">
                              {title}
                            </span>
                            {detail && (
                              <span className="hidden truncate font-mono text-[11px] text-[#63636E] sm:inline">
                                {detail}
                              </span>
                            )}
                          </button>

                          {step.assertions.length > 0 && (
                            <span
                              title={step.assertions.map(formatAssertionLabel).join(" · ")}
                              className="hidden shrink-0 rounded-full bg-white/[0.04] px-2 py-0.5 text-[10px] text-[#8E8E99] md:inline"
                            >
                              {step.assertions.length === 1
                                ? formatAssertionLabel(step.assertions[0] as ReflexAssertion)
                                : `${step.assertions.length} checks`}
                            </span>
                          )}

                          <button
                            type="button"
                            aria-label={`Inspect ${title}`}
                            onClick={() =>
                              setExpandedCompileStepId((prev) =>
                                prev === step.id ? null : step.id,
                              )
                            }
                            className="cursor-pointer rounded-md p-1 text-[#52525B] transition-colors hover:text-[#D4D4D8]"
                          >
                            {isOpen ? (
                              <ChevronDown className="h-3.5 w-3.5" strokeWidth={1.6} />
                            ) : (
                              <ChevronRight className="h-3.5 w-3.5" strokeWidth={1.6} />
                            )}
                          </button>

                          {draftSteps.length > 1 && (
                            <button
                              type="button"
                              aria-label={`Remove ${step.label}`}
                              onClick={() =>
                                setDraftSteps((prev) => prev.filter((item) => item.id !== step.id))
                              }
                              className="cursor-pointer rounded-md p-1 text-[#52525B] opacity-60 transition-all group-hover:opacity-100 hover:bg-white/[0.06] hover:text-[#fca5a5]"
                            >
                              <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} />
                            </button>
                          )}
                        </div>

                        {isOpen && (
                          <div className="space-y-2 bg-black/20 px-11 py-2.5 text-[11.5px]">
                            {parsedArgs ? (
                              <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                                {Object.entries(parsedArgs)
                                  .filter(([, v]) => v !== "" && v !== null && v !== undefined)
                                  .map(([k, v]) => (
                                    <div key={k} className="flex min-w-0 items-baseline gap-2">
                                      <span className="shrink-0 font-mono text-[10.5px] text-[#63636E]">
                                        {k}:
                                      </span>
                                      <span className="truncate font-mono text-[11px] text-[#A1A1AA]">
                                        {typeof v === "string" ? v : JSON.stringify(v)}
                                      </span>
                                    </div>
                                  ))}
                              </div>
                            ) : (
                              <div className="font-mono text-[11px] text-[#71717A]">
                                {step.argumentsJson}
                              </div>
                            )}
                            {step.assertions.length > 0 && (
                              <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                                {step.assertions.map((a) => (
                                  <span
                                    key={`${step.id}-${a.kind}-${a.value ?? ""}`}
                                    className="inline-flex items-center gap-1 rounded-md bg-white/[0.04] px-2 py-0.5 text-[10.5px] text-[#A1A1AA]"
                                  >
                                    <Check className="h-2.5 w-2.5 text-[#4ade80]" strokeWidth={2} />
                                    {formatAssertionLabel(a)}
                                  </span>
                                ))}
                              </div>
                            )}
                          </div>
                        )}
                      </li>
                    );
                  })}
                </ol>
              </div>

              {/* Surgical Self-Healing toggle */}
              <label className="flex cursor-pointer items-center justify-between gap-3 rounded-xl bg-white/[0.03] px-4 py-3 transition-colors hover:bg-white/[0.045]">
                <div className="min-w-0">
                  <div className="text-[12.5px] font-medium text-[#EAEAEF]">
                    Surgical Self-Healing
                  </div>
                  <p className="text-[11px] text-[#71717A]">
                    If a step breaks, repair only that step with AI and stage the patch in Pending
                    Review.
                  </p>
                </div>
                <input
                  type="checkbox"
                  checked={draftSelfHeal}
                  onChange={(e) => setDraftSelfHeal(e.target.checked)}
                  className="h-4 w-4 shrink-0 cursor-pointer accent-[#FAFAFA]"
                />
              </label>
            </div>

            {/* Footer */}
            <div className="flex shrink-0 items-center justify-between bg-white/[0.02] px-6 py-3.5">
              <span className="text-[11.5px] text-[#63636E]">
                Runs locally through your permission rails at 0 tokens.
              </span>
              <div className="flex items-center gap-2">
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
                  {saving ? "Saving…" : "Save Reflex"}
                </Button>
              </div>
            </div>
          </>
        ) : (
          <div className="flex min-h-0 flex-1">
            {/* Sidebar list */}
            <aside className="flex w-60 shrink-0 flex-col bg-black/20 p-3">
              <div className="px-2.5 pb-2 text-[11px] font-medium text-[#63636E]">
                Saved Reflexes
              </div>
              {reflexesLoading && reflexes.length === 0 ? (
                <p className="px-2.5 py-4 text-[12px] text-[#63636E]">Loading…</p>
              ) : reflexes.length === 0 ? (
                <p className="px-2.5 py-4 text-[12px] leading-relaxed text-[#63636E]">
                  No Reflexes yet. Finish a multi-step task in chat and click{" "}
                  <span className="text-[#A1A1AA]">Compile current chat</span>.
                </p>
              ) : (
                <ul className="flex flex-1 flex-col gap-1 overflow-y-auto">
                  {reflexes.map((reflex) => {
                    const active = reflex.id === selectedReflex?.id;
                    return (
                      <li key={reflex.id}>
                        <button
                          type="button"
                          data-testid={`reflex-item-${reflex.id}`}
                          onClick={() => setSelectedId(reflex.id)}
                          className={`flex w-full cursor-pointer flex-col gap-0.5 rounded-xl px-3 py-2 text-left transition-colors duration-150 ${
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
                          <div className="flex items-center gap-1.5 font-mono text-[10.5px] text-[#63636E]">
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

            {/* Detail pane */}
            <div className="flex min-w-0 flex-1 flex-col gap-5 overflow-y-auto p-6">
              {!selectedReflex ? (
                <div className="flex flex-1 flex-col items-center justify-center gap-2.5 text-center">
                  <div className="flex h-10 w-10 items-center justify-center rounded-2xl bg-white/[0.04]">
                    <Zap className="h-5 w-5 text-[#52525B]" strokeWidth={1.5} />
                  </div>
                  <p className="max-w-sm text-[12.5px] leading-relaxed text-[#71717A]">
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
                        <span className="rounded-full bg-white/[0.05] px-2 py-0.5 font-mono text-[10px] text-[#8E8E99]">
                          v{selectedReflex.version}
                        </span>
                        {selectedReflex.allowSelfHeal && (
                          <span className="rounded-full bg-white/[0.05] px-2 py-0.5 text-[10px] text-[#A1A1AA]">
                            Self-healing
                          </span>
                        )}
                      </div>
                      {selectedReflex.description && (
                        <p className="mt-1 text-[12px] text-[#8E8E99]">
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
                        <div key={param.name} className="space-y-1">
                          <label
                            htmlFor={`reflex-param-${param.name}`}
                            className="block text-[11px] font-medium text-[#8E8E99]"
                          >
                            {param.label}
                          </label>
                          <input
                            id={`reflex-param-${param.name}`}
                            type="text"
                            value={paramDrafts[param.name] ?? ""}
                            onChange={(e) =>
                              setParamDrafts((prev) => ({
                                ...prev,
                                [param.name]: e.target.value,
                              }))
                            }
                            placeholder={param.defaultValue}
                            className="w-full rounded-xl bg-white/[0.04] px-3 py-2 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:bg-white/[0.06] focus:outline-none"
                          />
                        </div>
                      ))}
                    </div>
                  )}

                  {/* Unified Steps list — updates in-place during and after a run (zero duplication) */}
                  <section
                    data-testid={activeRunForSelected ? "reflex-live-run" : "reflex-steps-list"}
                    aria-label={activeRunForSelected ? "Live Reflex execution" : "Reflex steps"}
                    className="space-y-2.5"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-center gap-2">
                        <span className="text-[11.5px] font-medium text-[#8E8E99]">
                          Steps · {selectedReflex.steps.length}
                        </span>
                        {activeRunForSelected && (
                          <span
                            className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                              activeRunForSelected.running
                                ? "bg-white/[0.06] text-[#EAEAEF]"
                                : activeRunForSelected.completedRun?.status === "healed"
                                  ? "bg-[#fcd34d]/15 text-[#fcd34d]"
                                  : activeRunForSelected.completedRun?.status === "failed"
                                    ? "bg-[#f87171]/15 text-[#fca5a5]"
                                    : "bg-[#4ade80]/15 text-[#4ade80]"
                            }`}
                          >
                            {activeRunForSelected.running
                              ? "Running deterministically…"
                              : activeRunForSelected.completedRun?.status === "healed"
                                ? "Completed with Surgical Self-Healing"
                                : activeRunForSelected.completedRun?.status === "failed"
                                  ? "Run failed"
                                  : "Verified run complete"}
                          </span>
                        )}
                      </div>

                      {activeRunForSelected?.completedRun && (
                        <div className="flex items-center gap-2 font-mono text-[11px] text-[#71717A]">
                          <span
                            className={
                              activeRunForSelected.completedRun.totalTokens === 0
                                ? "text-[#4ade80]"
                                : "text-[#A1A1AA]"
                            }
                          >
                            {activeRunForSelected.completedRun.totalTokens} tok
                          </span>
                          <span>·</span>
                          <span>
                            {formatDurationMs(activeRunForSelected.completedRun.totalDurationMs)}
                          </span>
                        </div>
                      )}
                    </div>

                    {activeRunForSelected?.completedRun?.patchProposalId && (
                      <div className="flex items-center justify-between gap-3 rounded-xl bg-white/[0.05] px-3.5 py-2.5 text-[12px] text-[#E4E4E7]">
                        <span>
                          Self-healing staged a verified patch for this Reflex in Pending Review.
                        </span>
                        <Button
                          variant="primary"
                          size="sm"
                          onClick={() => {
                            closeReflexes();
                            openSettings("review");
                          }}
                        >
                          <GitPullRequest className="h-3.5 w-3.5" strokeWidth={1.7} />
                          <span>Review patch</span>
                        </Button>
                      </div>
                    )}

                    <ol className="divide-y divide-white/[0.04] overflow-hidden rounded-2xl bg-white/[0.025]">
                      {selectedReflex.steps.map((step, idx) => {
                        const { Icon, title, detail } = describeReflexStep(step);
                        const liveStep = activeRunForSelected
                          ? (activeRunForSelected.steps.find((s) => s.stepId === step.id) ??
                            activeRunForSelected.steps[idx] ??
                            null)
                          : null;
                        const runEndedWithoutStep = Boolean(
                          activeRunForSelected && !activeRunForSelected.running && !liveStep,
                        );
                        const open = expandedStepId === step.id;
                        const hasEvidence = Boolean(
                          liveStep &&
                            (liveStep.outputPreview ||
                              liveStep.error ||
                              liveStep.healReason ||
                              liveStep.assertionSummary),
                        );
                        const statusLabel = (() => {
                          if (!liveStep) return runEndedWithoutStep ? "skipped" : null;
                          if (liveStep.status === "healing") return "self-healing…";
                          if (liveStep.status === "running") return "running…";
                          if (liveStep.status === "passed" || liveStep.status === "healed") {
                            return `${liveStep.tokensUsed} tok · ${formatDurationMs(liveStep.durationMs)}`;
                          }
                          if (liveStep.status === "failed") {
                            return liveStep.tokensUsed > 0
                              ? `${liveStep.tokensUsed} tok · failed`
                              : "failed";
                          }
                          return liveStep.status;
                        })();

                        return (
                          <li
                            key={step.id}
                            data-testid={`reflex-step-row-${step.id}`}
                            className="transition-colors duration-100 hover:bg-white/[0.025]"
                          >
                            <button
                              type="button"
                              onClick={() =>
                                (hasEvidence || !activeRunForSelected) &&
                                setExpandedStepId((prev) => (prev === step.id ? null : step.id))
                              }
                              className="flex w-full cursor-pointer items-center gap-3 px-3.5 py-2.5 text-left"
                            >
                              <span className="w-5 shrink-0 font-mono text-[10.5px] text-[#52525B]">
                                {String(idx + 1).padStart(2, "0")}
                              </span>

                              {liveStep ? (
                                <StepStatusGlyph status={liveStep.status} />
                              ) : runEndedWithoutStep ? (
                                <Circle
                                  className="h-3.5 w-3.5 shrink-0 text-[#3F3F46]"
                                  strokeWidth={1.5}
                                />
                              ) : (
                                <Icon
                                  className="h-3.5 w-3.5 shrink-0 text-[#8E8E99]"
                                  strokeWidth={1.6}
                                />
                              )}

                              <span
                                className={`min-w-0 truncate text-[12.5px] ${
                                  liveStep?.status === "running" || liveStep?.status === "healing"
                                    ? "font-medium text-[#FAFAFA]"
                                    : liveStep?.status === "failed"
                                      ? "font-medium text-[#fca5a5]"
                                      : runEndedWithoutStep
                                        ? "text-[#52525B]"
                                        : "text-[#E4E4E7]"
                                }`}
                              >
                                {title}
                              </span>

                              {detail && !activeRunForSelected && (
                                <span className="ml-auto hidden truncate font-mono text-[11px] text-[#63636E] sm:inline">
                                  {detail}
                                </span>
                              )}

                              {statusLabel && (
                                <span
                                  className={`ml-auto shrink-0 font-mono text-[10.5px] ${
                                    liveStep?.status === "failed"
                                      ? "text-[#fca5a5]"
                                      : liveStep?.status === "healing" ||
                                          liveStep?.status === "healed"
                                        ? "text-[#fcd34d]"
                                        : "text-[#63636E]"
                                  }`}
                                >
                                  {statusLabel}
                                </span>
                              )}

                              {hasEvidence &&
                                (open ? (
                                  <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[#52525B]" />
                                ) : (
                                  <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[#52525B]" />
                                ))}
                            </button>

                            {/* Always surface failure reason inline so the user immediately sees why it failed */}
                            {liveStep?.status === "failed" && liveStep.error && !open && (
                              <div
                                data-testid={`reflex-step-error-${step.id}`}
                                className="mx-3.5 mb-2.5 ml-11 rounded-xl bg-[#241316] px-3 py-2 text-[11.5px] leading-relaxed text-[#fca5a5]"
                              >
                                {liveStep.error}
                                {liveStep.healReason && (
                                  <div className="mt-1 text-[11px] text-[#fcd34d]/90">
                                    Self-heal: {liveStep.healReason}
                                  </div>
                                )}
                              </div>
                            )}

                            {open && liveStep && hasEvidence && (
                              <div className="mx-3.5 mb-2.5 ml-11 flex flex-col gap-1.5 rounded-xl bg-black/25 p-3 text-[11px]">
                                {liveStep.assertionSummary && (
                                  <div
                                    className={
                                      liveStep.status === "failed"
                                        ? "text-[#fca5a5]"
                                        : "text-[#4ade80]/90"
                                    }
                                  >
                                    {liveStep.assertionSummary}
                                  </div>
                                )}
                                {liveStep.healReason && (
                                  <div className="text-[#fcd34d]">
                                    Self-heal: {liveStep.healReason}
                                  </div>
                                )}
                                {liveStep.error && (
                                  <div
                                    data-testid={`reflex-step-error-${step.id}`}
                                    className="text-[#fca5a5]"
                                  >
                                    {liveStep.error}
                                  </div>
                                )}
                                {liveStep.outputPreview && (
                                  <pre className="max-h-36 overflow-auto font-mono text-[10.5px] whitespace-pre-wrap break-words text-[#8E8E99]">
                                    {liveStep.outputPreview}
                                  </pre>
                                )}
                              </div>
                            )}

                            {open && !activeRunForSelected && (
                              <div className="mx-3.5 mb-2.5 ml-11 space-y-1.5 rounded-xl bg-black/20 p-3 text-[11px]">
                                {(() => {
                                  const parsedArgs = parseStepArgs(step.argumentsJson);
                                  return parsedArgs ? (
                                    <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                                      {Object.entries(parsedArgs)
                                        .filter(
                                          ([, v]) => v !== "" && v !== null && v !== undefined,
                                        )
                                        .map(([k, v]) => (
                                          <div
                                            key={k}
                                            className="flex min-w-0 items-baseline gap-2"
                                          >
                                            <span className="shrink-0 font-mono text-[10.5px] text-[#63636E]">
                                              {k}:
                                            </span>
                                            <span className="truncate font-mono text-[11px] text-[#A1A1AA]">
                                              {typeof v === "string" ? v : JSON.stringify(v)}
                                            </span>
                                          </div>
                                        ))}
                                    </div>
                                  ) : (
                                    <div className="font-mono text-[#71717A]">
                                      {step.argumentsJson}
                                    </div>
                                  );
                                })()}
                              </div>
                            )}
                          </li>
                        );
                      })}
                    </ol>
                  </section>

                  {runs.length > 0 && (
                    <div className="space-y-2">
                      <span className="block text-[11.5px] font-medium text-[#8E8E99]">
                        Recent runs · {runs.length}
                      </span>
                      <ul className="divide-y divide-white/[0.04] overflow-hidden rounded-2xl bg-white/[0.025]">
                        {runs.slice(0, 6).map((run) => (
                          <li
                            key={run.id}
                            className="flex items-center justify-between px-3.5 py-2 font-mono text-[11px] text-[#8E8E99]"
                          >
                            <span
                              className={
                                run.status === "succeeded"
                                  ? "text-[#4ade80]"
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
