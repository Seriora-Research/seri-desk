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
import type {
  ReflexAssertion,
  ReflexIsolationMode,
  ReflexParam,
  ReflexStep_Serialize,
} from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm, Modal } from "../../components/ui";
import { type LiveReflexStepProgress, useAppSelector } from "../../stores/appStore";
import { SubagentDotsSpinner } from "../chat/SubagentCard";

function StepStatusGlyph({ status }: { status: LiveReflexStepProgress["status"] }) {
  if (status === "running" || status === "healing") {
    return (
      <SubagentDotsSpinner
        className={`mt-0.5 h-3.5 w-3.5 ${
          status === "healing" ? "text-[var(--ds-status-orange)]" : "text-[var(--ds-text-primary)]"
        }`}
      />
    );
  }
  if (status === "passed") {
    return (
      <Check
        className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-status-green-mid)]"
        strokeWidth={1.9}
      />
    );
  }
  if (status === "healed") {
    return (
      <Sparkles
        className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-status-orange)]"
        strokeWidth={1.7}
      />
    );
  }
  if (status === "failed") {
    return (
      <XCircle
        className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-status-red)]"
        strokeWidth={1.7}
      />
    );
  }
  return (
    <Circle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
  );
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
  const reflexSuggestions = useAppSelector((s) => s.reflexSuggestions);
  const reflexOverlayBusy = useAppSelector((s) => s.reflexOverlayBusy);

  const closeReflexes = useAppSelector((s) => s.closeReflexes);
  const compileSessionToReflex = useAppSelector((s) => s.compileSessionToReflex);
  const dismissReflexCompileDraft = useAppSelector((s) => s.dismissReflexCompileDraft);
  const saveReflex = useAppSelector((s) => s.saveReflex);
  const deleteReflex = useAppSelector((s) => s.deleteReflex);
  const runReflex = useAppSelector((s) => s.runReflex);
  const cancelReflexRun = useAppSelector((s) => s.cancelReflexRun);
  const loadReflexRuns = useAppSelector((s) => s.loadReflexRuns);
  const dismissReflexSuggestion = useAppSelector((s) => s.dismissReflexSuggestion);
  const applyReflexOverlay = useAppSelector((s) => s.applyReflexOverlay);
  const discardReflexOverlay = useAppSelector((s) => s.discardReflexOverlay);
  const openSettings = useAppSelector((s) => s.openSettings);

  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [paramDrafts, setParamDrafts] = useState<Record<string, string>>({});
  const [isolationMode, setIsolationMode] = useState<ReflexIsolationMode>("live");
  const [expandedStepId, setExpandedStepId] = useState<string | null>(null);
  const [expandedCompileStepId, setExpandedCompileStepId] = useState<string | null>(null);
  const [expandedOverlayDiff, setExpandedOverlayDiff] = useState(false);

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
  const overlayRun = activeRunForSelected?.completedRun?.overlay
    ? activeRunForSelected.completedRun
    : (runs.find((r) => r.overlay?.status === "pending") ?? null);

  return (
    <Modal
      open={reflexesOpen}
      onClose={closeReflexes}
      titleId="reflex-modal-title"
      testId="reflex-modal"
      className="max-w-4xl"
    >
      <div className="flex h-[620px] max-h-[85vh] flex-col overflow-hidden bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]">
        {/* Header */}
        <div className="flex shrink-0 items-center justify-between border-b border-[var(--ds-border-color)] px-6 pt-5 pb-3.5">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-[6px] bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]">
              <Zap className="h-4 w-4" strokeWidth={1.7} />
            </div>
            <div className="flex items-center gap-2">
              <h2
                id="reflex-modal-title"
                className="text-[14.5px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]"
              >
                {reflexCompileDraft ? "Compile to Reflex" : "Reflexes"}
              </h2>
              <span className="rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 font-mono text-[10px] text-[var(--ds-text-secondary)]">
                0-token
              </span>
              <InfoTooltip
                label="Reflexes"
                text="Local deterministic procedures compiled from chats that replay in milliseconds at 0 tokens through your permission rails."
              />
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
                <Zap className="h-3.5 w-3.5 text-[var(--ds-text-primary)]" strokeWidth={1.6} />
                <span>Compile current chat</span>
              </Button>
            )}
            <button
              type="button"
              aria-label="Close Reflex"
              onClick={closeReflexes}
              className="ds-focus-ring cursor-pointer rounded-[6px] p-1.5 text-[var(--ds-text-muted)] transition-colors duration-150 hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <X className="h-4 w-4" strokeWidth={1.6} />
            </button>
          </div>
        </div>

        {reflexCompileDraft ? (
          <>
            <div
              data-testid="reflex-compile-view"
              className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-4"
            >
              {/* Name + description */}
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="space-y-1.5">
                  <label
                    htmlFor="reflex-name-field"
                    className="block text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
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
                    className="ds-input w-full px-3.5 py-2 text-[13px]"
                  />
                </div>
                <div className="space-y-1.5">
                  <label
                    htmlFor="reflex-desc-field"
                    className="block text-[11.5px] font-medium text-[var(--ds-text-secondary)]"
                  >
                    Description{" "}
                    <span className="font-normal text-[var(--ds-text-muted)]">(optional)</span>
                  </label>
                  <input
                    id="reflex-desc-field"
                    type="text"
                    value={draftDescription}
                    onChange={(e) => setDraftDescription(e.target.value)}
                    placeholder="What this procedure verifies"
                    className="ds-input w-full px-3.5 py-2 text-[13px]"
                  />
                </div>
              </div>

              {/* Parameters */}
              {draftParams.length > 0 && (
                <div className="space-y-2">
                  <span className="block text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                    Parameters · {draftParams.length}
                  </span>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    {draftParams.map((param, idx) => (
                      <div
                        key={param.name}
                        className="flex items-center gap-2.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-3 py-2"
                      >
                        <span className="ds-border shrink-0 rounded-[6px] bg-[var(--ds-bg-elevated)] px-1.5 py-0.5 font-mono text-[10.5px] text-[var(--ds-text-primary)]">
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
                          className="min-w-0 flex-1 bg-transparent text-[12px] text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
                        />
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* Clean unified step list */}
              <div className="space-y-2">
                <div className="flex items-center justify-between">
                  <span className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                    Steps · {draftSteps.length}
                    {reflexCompileDraft.skippedSteps > 0 && (
                      <span className="ml-2 font-normal text-[var(--ds-text-muted)]">
                        ({reflexCompileDraft.skippedSteps} non-replayable excluded)
                      </span>
                    )}
                  </span>
                </div>

                <ol className="ds-border divide-y divide-[var(--ds-border-color)] overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)]">
                  {draftSteps.map((step, idx) => {
                    const { Icon, title, detail } = describeReflexStep(step);
                    const isOpen = expandedCompileStepId === step.id;
                    const parsedArgs = parseStepArgs(step.argumentsJson);
                    return (
                      <li
                        key={step.id}
                        data-testid={`compile-step-${step.id}`}
                        className="group transition-colors duration-100 hover:bg-[var(--ds-bg-subtle)]"
                      >
                        <div className="flex items-center gap-3 px-3.5 py-2.5">
                          <span className="w-5 shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                            {String(idx + 1).padStart(2, "0")}
                          </span>
                          <Icon
                            className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
                            strokeWidth={1.6}
                          />

                          <button
                            type="button"
                            onClick={() =>
                              setExpandedCompileStepId((prev) =>
                                prev === step.id ? null : step.id,
                              )
                            }
                            className="ds-focus-ring flex min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-[6px] text-left"
                          >
                            <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                              {title}
                            </span>
                            {detail && (
                              <span className="hidden truncate font-mono text-[11px] text-[var(--ds-text-muted)] sm:inline">
                                {detail}
                              </span>
                            )}
                          </button>

                          {step.assertions.length > 0 && (
                            <span
                              title={step.assertions.map(formatAssertionLabel).join(" · ")}
                              className="hidden shrink-0 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10px] text-[var(--ds-text-secondary)] md:inline"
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
                            className="ds-focus-ring cursor-pointer rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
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
                              className="ds-focus-ring cursor-pointer rounded-[6px] p-1 text-[var(--ds-text-muted)] opacity-60 transition-[color,opacity,background-color] group-hover:opacity-100 hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
                            >
                              <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} />
                            </button>
                          )}
                        </div>

                        {isOpen && (
                          <div className="space-y-2 border-t border-[var(--ds-border-color)] bg-[var(--ds-bg-recessed)] px-11 py-2.5 text-[11.5px]">
                            {parsedArgs ? (
                              <div className="grid grid-cols-1 gap-1 sm:grid-cols-2">
                                {Object.entries(parsedArgs)
                                  .filter(([, v]) => v !== "" && v !== null && v !== undefined)
                                  .map(([k, v]) => (
                                    <div key={k} className="flex min-w-0 items-baseline gap-2">
                                      <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                                        {k}:
                                      </span>
                                      <span className="truncate font-mono text-[11px] text-[var(--ds-text-secondary)]">
                                        {typeof v === "string" ? v : JSON.stringify(v)}
                                      </span>
                                    </div>
                                  ))}
                              </div>
                            ) : (
                              <div className="font-mono text-[11px] text-[var(--ds-text-muted)]">
                                {step.argumentsJson}
                              </div>
                            )}
                            {step.assertions.length > 0 && (
                              <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                                {step.assertions.map((a) => (
                                  <span
                                    key={`${step.id}-${a.kind}-${a.value ?? ""}`}
                                    className="ds-border inline-flex items-center gap-1 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2 py-0.5 text-[10.5px] text-[var(--ds-text-secondary)]"
                                  >
                                    <Check
                                      className="h-2.5 w-2.5 text-[var(--ds-status-green-mid)]"
                                      strokeWidth={2}
                                    />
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
              <div className="flex items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-recessed)] px-4 py-3">
                <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                  <span>Surgical Self-Healing</span>
                  <InfoTooltip
                    label="Surgical Self-Healing"
                    text="If a step breaks, repair only that step with AI and stage the patch in Pending Review."
                  />
                </div>
                <input
                  type="checkbox"
                  aria-label="Surgical Self-Healing"
                  checked={draftSelfHeal}
                  onChange={(e) => setDraftSelfHeal(e.target.checked)}
                  className="h-4 w-4 shrink-0 cursor-pointer accent-[var(--ds-accent)]"
                />
              </div>
            </div>

            {/* Footer */}
            <div className="flex shrink-0 items-center justify-end border-t border-[var(--ds-border-color)] bg-[var(--ds-bg-subtle)] px-6 py-3.5">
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
            <aside className="flex w-60 shrink-0 flex-col border-r border-[var(--ds-border-color)] bg-[var(--ds-bg-recessed)] p-3">
              <div className="px-2.5 pb-2 text-[11px] font-medium text-[var(--ds-text-muted)]">
                Saved Reflexes
              </div>
              {reflexesLoading && reflexes.length === 0 ? (
                <p className="px-2.5 py-4 text-[12px] text-[var(--ds-text-muted)]">Loading…</p>
              ) : reflexes.length === 0 ? (
                <p className="px-2.5 py-4 text-[12px] text-[var(--ds-text-muted)]">
                  No Reflexes yet.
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
                          className={`ds-focus-ring flex w-full cursor-pointer flex-col gap-0.5 rounded-[6px] px-3 py-2 text-left transition-colors duration-150 ${
                            active
                              ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                              : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                          }`}
                        >
                          <div className="flex items-center justify-between gap-2">
                            <span className="truncate text-[12.5px] font-medium">
                              {reflex.name}
                            </span>
                            <span className="shrink-0 font-mono text-[10px] text-[var(--ds-text-muted)]">
                              v{reflex.version}
                            </span>
                          </div>
                          <div className="flex items-center gap-1.5 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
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
              {reflexSuggestions.length > 0 && (
                <section
                  data-testid="reflex-suggestions-card"
                  aria-label="Hot workflows detected"
                  className="ds-border flex flex-col gap-2.5 rounded-[12px] bg-[var(--ds-bg-recessed)] px-4 py-3"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <Sparkles
                        className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]"
                        strokeWidth={1.6}
                      />
                      <span className="text-[12px] font-semibold tracking-[-0.01em] text-[var(--ds-text-primary)]">
                        Hot workflows detected
                      </span>
                      <Badge variant="muted">{reflexSuggestions.length}</Badge>
                    </div>
                    <span className="text-[11px] text-[var(--ds-text-muted)]">
                      Repeated multi-step tool paths ready to compile at 0 tokens
                    </span>
                  </div>
                  <ul className="divide-y divide-[var(--ds-border-color)]">
                    {reflexSuggestions.map((suggestion) => {
                      const uniqueTools = Array.from(new Set(suggestion.toolNames)).slice(0, 4);
                      return (
                        <li
                          key={suggestion.signature}
                          data-testid={`reflex-suggestion-${suggestion.signature}`}
                          className="flex flex-wrap items-center justify-between gap-2.5 py-2 first:pt-1 last:pb-0.5"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-primary)]">
                                {suggestion.suggestedName}
                              </span>
                              <span className="font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                                {suggestion.occurrenceCount}× seen · {suggestion.stepCount} steps
                              </span>
                            </div>
                            <div className="mt-1 flex flex-wrap items-center gap-1">
                              {uniqueTools.map((tool) => (
                                <span
                                  key={`${suggestion.signature}-${tool}`}
                                  className="rounded-[5px] bg-[var(--ds-bg-elevated)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--ds-text-secondary)]"
                                >
                                  {tool}
                                </span>
                              ))}
                            </div>
                          </div>
                          <div className="flex shrink-0 items-center gap-1">
                            <Button
                              variant="secondary"
                              size="sm"
                              data-testid={`reflex-suggestion-compile-${suggestion.signature}`}
                              onClick={() =>
                                void compileSessionToReflex(suggestion.sampleSessionId)
                              }
                            >
                              <Zap className="h-3 w-3" strokeWidth={1.6} />
                              <span>Compile</span>
                            </Button>
                            <button
                              type="button"
                              aria-label={`Dismiss ${suggestion.suggestedName}`}
                              data-testid={`reflex-suggestion-dismiss-${suggestion.signature}`}
                              onClick={() => void dismissReflexSuggestion(suggestion.signature)}
                              className="ds-focus-ring cursor-pointer rounded-[6px] p-1 text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                            >
                              <X className="h-3.5 w-3.5" strokeWidth={1.6} />
                            </button>
                          </div>
                        </li>
                      );
                    })}
                  </ul>
                </section>
              )}

              {!selectedReflex ? (
                <div className="flex flex-1 flex-col items-center justify-center gap-2.5 text-center">
                  <div className="flex h-10 w-10 items-center justify-center rounded-[12px] bg-[var(--ds-bg-recessed)]">
                    <Zap className="h-5 w-5 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
                  </div>
                  <p className="text-[12.5px] text-[var(--ds-text-muted)]">
                    Select a Reflex or compile the current chat.
                  </p>
                </div>
              ) : (
                <>
                  <div className="flex items-start justify-between gap-3">
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <h3 className="truncate text-[15px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]">
                          {selectedReflex.name}
                        </h3>
                        <span className="rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 font-mono text-[10px] text-[var(--ds-text-secondary)]">
                          v{selectedReflex.version}
                        </span>
                        {selectedReflex.allowSelfHeal && (
                          <span className="rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10px] text-[var(--ds-text-secondary)]">
                            Self-healing
                          </span>
                        )}
                      </div>
                      {selectedReflex.description && (
                        <p className="mt-1 text-[12px] text-[var(--ds-text-secondary)]">
                          {selectedReflex.description}
                        </p>
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-1.5">
                      <fieldset
                        aria-label="Reflex execution mode"
                        className="m-0 inline-flex items-center gap-0.5 rounded-[7px] border-0 bg-[var(--ds-bg-recessed)] p-0.5"
                      >
                        <button
                          type="button"
                          data-testid="reflex-isolation-live"
                          aria-pressed={isolationMode === "live"}
                          disabled={Boolean(activeRunForSelected?.running)}
                          onClick={() => setIsolationMode("live")}
                          className={`ds-focus-ring cursor-pointer rounded-[5px] px-2 py-1 text-[11px] font-medium transition-colors disabled:opacity-50 ${
                            isolationMode === "live"
                              ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                              : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                          }`}
                        >
                          Live
                        </button>
                        <button
                          type="button"
                          data-testid="reflex-isolation-cow"
                          aria-pressed={isolationMode === "overlay-cow"}
                          disabled={Boolean(activeRunForSelected?.running)}
                          onClick={() => setIsolationMode("overlay-cow")}
                          className={`ds-focus-ring cursor-pointer rounded-[5px] px-2 py-1 text-[11px] font-medium transition-colors disabled:opacity-50 ${
                            isolationMode === "overlay-cow"
                              ? "ds-border-small bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                              : "text-[var(--ds-text-secondary)] hover:text-[var(--ds-text-primary)]"
                          }`}
                        >
                          CoW Preview
                        </button>
                      </fieldset>
                      {activeRunForSelected?.running && activeRunForSelected.runId ? (
                        <Button
                          variant="secondary"
                          size="sm"
                          data-testid="reflex-cancel-btn"
                          onClick={() => void cancelReflexRun(activeRunForSelected.runId as string)}
                          className="cursor-pointer hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
                        >
                          <Square
                            className="h-3 w-3 fill-[var(--ds-danger-bg-hover)] text-[var(--ds-danger-text)]"
                            strokeWidth={1.8}
                          />
                          <span>Stop</span>
                        </Button>
                      ) : (
                        <Button
                          variant="primary"
                          size="sm"
                          data-testid="reflex-run-btn"
                          onClick={() => {
                            setExpandedOverlayDiff(false);
                            void runReflex(selectedReflex.id, paramDrafts, isolationMode);
                          }}
                        >
                          <Play className="h-3 w-3" strokeWidth={2} />
                          <span>{isolationMode === "overlay-cow" ? "Preview" : "Run (0 tok)"}</span>
                        </Button>
                      )}
                      <InlineConfirm
                        warning="Cannot be undone."
                        confirmLabel="Delete"
                        confirmAriaLabel={`Confirm delete ${selectedReflex.name}`}
                        confirmTestId="confirm-reflex-delete-btn"
                        resetKey={selectedReflex.id}
                        onConfirm={async () => {
                          await deleteReflex(selectedReflex.id);
                        }}
                      >
                        {({ arm, disabled }) => (
                          <Button
                            variant="ghost"
                            size="icon"
                            data-testid="reflex-delete-btn"
                            aria-label={`Delete ${selectedReflex.name}`}
                            disabled={disabled}
                            onClick={arm}
                          >
                            <Trash2 className="h-3.5 w-3.5 text-[var(--ds-text-muted)] hover:text-[var(--ds-danger-text)]" />
                          </Button>
                        )}
                      </InlineConfirm>
                    </div>
                  </div>

                  {selectedReflex.params.length > 0 && (
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
                      {selectedReflex.params.map((param) => (
                        <div key={param.name} className="space-y-1">
                          <label
                            htmlFor={`reflex-param-${param.name}`}
                            className="block text-[11px] font-medium text-[var(--ds-text-secondary)]"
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
                            className="ds-input w-full px-3 py-2 text-[12.5px]"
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
                        <span className="text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                          Steps · {selectedReflex.steps.length}
                        </span>
                        {activeRunForSelected && (
                          <span
                            className={`rounded-full px-2 py-0.5 text-[11px] font-medium ${
                              activeRunForSelected.running
                                ? "bg-[var(--ds-bg-recessed)] text-[var(--ds-text-primary)]"
                                : activeRunForSelected.completedRun?.status === "healed"
                                  ? "bg-[var(--ds-warning-bg)] text-[var(--ds-warning-text)]"
                                  : activeRunForSelected.completedRun?.status === "failed"
                                    ? "bg-[var(--ds-danger-bg)] text-[var(--ds-danger-text)]"
                                    : "bg-[var(--ds-success-bg)] text-[var(--ds-success-text)]"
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
                        <div className="flex items-center gap-2 font-mono text-[11px] text-[var(--ds-text-muted)]">
                          <span
                            className={
                              activeRunForSelected.completedRun.totalTokens === 0
                                ? "text-[var(--ds-success-text)]"
                                : "text-[var(--ds-text-secondary)]"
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

                    {overlayRun?.overlay && (
                      <div
                        data-testid="reflex-overlay-summary"
                        className="ds-border flex flex-col gap-2.5 rounded-[12px] bg-[var(--ds-bg-recessed)] px-3.5 py-2.5 text-[12px]"
                      >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-medium text-[var(--ds-text-primary)]">
                              CoW Preview
                            </span>
                            <span className="font-mono text-[11px] text-[var(--ds-text-secondary)]">
                              {overlayRun.overlay.filesChanged}{" "}
                              {overlayRun.overlay.filesChanged === 1 ? "file" : "files"}
                            </span>
                            <span className="font-mono text-[11px] text-[var(--ds-success-text)]">
                              +{overlayRun.overlay.additions}
                            </span>
                            <span className="font-mono text-[11px] text-[var(--ds-danger-text)]">
                              -{overlayRun.overlay.deletions}
                            </span>
                            <Badge
                              data-testid="reflex-overlay-status"
                              dotColor={
                                overlayRun.overlay.status === "applied"
                                  ? "var(--ds-status-green-mid)"
                                  : overlayRun.overlay.status === "discarded"
                                    ? "var(--ds-text-muted)"
                                    : "var(--ds-status-orange)"
                              }
                            >
                              {overlayRun.overlay.status}
                            </Badge>
                          </div>

                          <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
                            {overlayRun.overlay.files.length > 0 && (
                              <Button
                                variant="ghost"
                                size="sm"
                                data-testid="reflex-overlay-diff-toggle"
                                onClick={() => setExpandedOverlayDiff((prev) => !prev)}
                              >
                                {expandedOverlayDiff ? "Hide diff" : "View diff"}
                              </Button>
                            )}
                            {overlayRun.overlay.status === "pending" && (
                              <>
                                <InlineConfirm
                                  warning="Discards staged edits."
                                  confirmLabel="Discard"
                                  confirmAriaLabel="Confirm discard reflex overlay"
                                  confirmTestId="confirm-reflex-overlay-discard-btn"
                                  busy={reflexOverlayBusy}
                                  resetKey={overlayRun.id}
                                  onConfirm={async () => {
                                    await discardReflexOverlay(overlayRun.id);
                                  }}
                                >
                                  {({ arm, disabled }) => (
                                    <Button
                                      variant="secondary"
                                      size="sm"
                                      data-testid="reflex-overlay-discard-btn"
                                      disabled={disabled}
                                      onClick={arm}
                                    >
                                      Discard
                                    </Button>
                                  )}
                                </InlineConfirm>
                                <Button
                                  variant="primary"
                                  size="sm"
                                  data-testid="reflex-overlay-apply-btn"
                                  disabled={reflexOverlayBusy}
                                  onClick={() => void applyReflexOverlay(overlayRun.id)}
                                >
                                  <Check className="h-3 w-3" strokeWidth={1.8} />
                                  <span>Apply Changes</span>
                                </Button>
                              </>
                            )}
                          </div>
                        </div>

                        {expandedOverlayDiff && overlayRun.overlay.files.length > 0 && (
                          <div
                            data-testid="reflex-overlay-diff-preview"
                            className="flex flex-col gap-2 border-t border-[var(--ds-border-color)] pt-2"
                          >
                            {overlayRun.overlay.files.map((file) => (
                              <div key={file.path} className="space-y-1">
                                <div className="flex items-center justify-between font-mono text-[10.5px] text-[var(--ds-text-secondary)]">
                                  <span>{file.path}</span>
                                  <span>
                                    +{file.additions} / -{file.deletions}
                                  </span>
                                </div>
                                <pre className="max-h-40 overflow-auto rounded-[8px] bg-[var(--ds-bg-elevated)] p-2.5 font-mono text-[10.5px] whitespace-pre-wrap break-words text-[var(--ds-text-secondary)]">
                                  {file.unifiedDiff}
                                </pre>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    )}

                    {activeRunForSelected?.completedRun?.patchProposalId && (
                      <div className="ds-border flex items-center justify-between gap-3 rounded-[12px] bg-[var(--ds-bg-recessed)] px-3.5 py-2.5 text-[12px] text-[var(--ds-text-primary)]">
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

                    <ol className="ds-border divide-y divide-[var(--ds-border-color)] overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)]">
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
                            className="transition-colors duration-100 hover:bg-[var(--ds-bg-subtle)]"
                          >
                            <button
                              type="button"
                              onClick={() =>
                                (hasEvidence || !activeRunForSelected) &&
                                setExpandedStepId((prev) => (prev === step.id ? null : step.id))
                              }
                              className="ds-focus-ring flex w-full cursor-pointer items-center gap-3 px-3.5 py-2.5 text-left"
                            >
                              <span className="w-5 shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                                {String(idx + 1).padStart(2, "0")}
                              </span>

                              {liveStep ? (
                                <StepStatusGlyph status={liveStep.status} />
                              ) : runEndedWithoutStep ? (
                                <Circle
                                  className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]"
                                  strokeWidth={1.5}
                                />
                              ) : (
                                <Icon
                                  className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-secondary)]"
                                  strokeWidth={1.6}
                                />
                              )}

                              <span
                                className={`min-w-0 truncate text-[12.5px] ${
                                  liveStep?.status === "running" || liveStep?.status === "healing"
                                    ? "font-medium text-[var(--ds-text-primary)]"
                                    : liveStep?.status === "failed"
                                      ? "font-medium text-[var(--ds-danger-text)]"
                                      : runEndedWithoutStep
                                        ? "text-[var(--ds-text-muted)]"
                                        : "text-[var(--ds-text-primary)]"
                                }`}
                              >
                                {title}
                              </span>

                              {detail && !activeRunForSelected && (
                                <span className="ml-auto hidden truncate font-mono text-[11px] text-[var(--ds-text-muted)] sm:inline">
                                  {detail}
                                </span>
                              )}

                              {statusLabel && (
                                <span
                                  className={`ml-auto shrink-0 font-mono text-[10.5px] ${
                                    liveStep?.status === "failed"
                                      ? "text-[var(--ds-danger-text)]"
                                      : liveStep?.status === "healing" ||
                                          liveStep?.status === "healed"
                                        ? "text-[var(--ds-warning-text)]"
                                        : "text-[var(--ds-text-muted)]"
                                  }`}
                                >
                                  {statusLabel}
                                </span>
                              )}

                              {hasEvidence &&
                                (open ? (
                                  <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" />
                                ) : (
                                  <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[var(--ds-text-muted)]" />
                                ))}
                            </button>

                            {/* Always surface failure reason inline so the user immediately sees why it failed */}
                            {liveStep?.status === "failed" && liveStep.error && !open && (
                              <div
                                data-testid={`reflex-step-error-${step.id}`}
                                className="mx-3.5 mb-2.5 ml-11 rounded-[12px] bg-[var(--ds-danger-bg)] px-3 py-2 text-[11.5px] leading-relaxed text-[var(--ds-danger-text)]"
                              >
                                {liveStep.error}
                                {liveStep.healReason && (
                                  <div className="mt-1 text-[11px] text-[var(--ds-warning-text)]">
                                    Self-heal: {liveStep.healReason}
                                  </div>
                                )}
                              </div>
                            )}

                            {open && liveStep && hasEvidence && (
                              <div className="mx-3.5 mb-2.5 ml-11 flex flex-col gap-1.5 rounded-[12px] bg-[var(--ds-bg-recessed)] p-3 text-[11px]">
                                {liveStep.assertionSummary && (
                                  <div
                                    className={
                                      liveStep.status === "failed"
                                        ? "text-[var(--ds-danger-text)]"
                                        : "text-[var(--ds-success-text)]"
                                    }
                                  >
                                    {liveStep.assertionSummary}
                                  </div>
                                )}
                                {liveStep.healReason && (
                                  <div className="text-[var(--ds-warning-text)]">
                                    Self-heal: {liveStep.healReason}
                                  </div>
                                )}
                                {liveStep.error && (
                                  <div
                                    data-testid={`reflex-step-error-${step.id}`}
                                    className="text-[var(--ds-danger-text)]"
                                  >
                                    {liveStep.error}
                                  </div>
                                )}
                                {liveStep.outputPreview && (
                                  <pre className="max-h-36 overflow-auto font-mono text-[10.5px] whitespace-pre-wrap break-words text-[var(--ds-text-secondary)]">
                                    {liveStep.outputPreview}
                                  </pre>
                                )}
                              </div>
                            )}

                            {open && !activeRunForSelected && (
                              <div className="mx-3.5 mb-2.5 ml-11 space-y-1.5 rounded-[12px] bg-[var(--ds-bg-recessed)] p-3 text-[11px]">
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
                                            <span className="shrink-0 font-mono text-[10.5px] text-[var(--ds-text-muted)]">
                                              {k}:
                                            </span>
                                            <span className="truncate font-mono text-[11px] text-[var(--ds-text-secondary)]">
                                              {typeof v === "string" ? v : JSON.stringify(v)}
                                            </span>
                                          </div>
                                        ))}
                                    </div>
                                  ) : (
                                    <div className="font-mono text-[var(--ds-text-muted)]">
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
                      <span className="block text-[11.5px] font-medium text-[var(--ds-text-secondary)]">
                        Recent runs · {runs.length}
                      </span>
                      <ul className="ds-border divide-y divide-[var(--ds-border-color)] overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)]">
                        {runs.slice(0, 6).map((run) => (
                          <li
                            key={run.id}
                            className="flex items-center justify-between px-3.5 py-2 font-mono text-[11px] text-[var(--ds-text-secondary)]"
                          >
                            <span
                              className={
                                run.status === "succeeded"
                                  ? "text-[var(--ds-success-text)]"
                                  : run.status === "healed"
                                    ? "text-[var(--ds-warning-text)]"
                                    : "text-[var(--ds-danger-text)]"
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
