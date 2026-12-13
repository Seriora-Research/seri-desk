import {
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  GitMerge,
  Layers,
  Play,
  Plus,
  Search,
  ShieldCheck,
  Sparkles,
  Square,
  Swords,
  Terminal,
  Trash2,
  Undo2,
  X,
  XCircle,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type {
  ArenaContenderSpec_Deserialize,
  CredentialKind,
  IsolationLevel,
  ModeLaneState,
} from "../../bindings/tauri";
import { Button, Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { DiffViewer } from "../artifacts/DiffViewer";
import {
  type AvailableModelOption,
  getAvailableCatalogModels,
  getVisibleCatalogModels,
} from "../chat/chatModels";
import { SubagentDotsSpinner } from "../chat/SubagentCard";

interface ContenderSlot {
  key: string;
  modelKey: string;
}

interface ModelRef {
  providerId: string;
  modelId: string;
  credentialKind: CredentialKind;
  credentialId?: string | null;
  accountLabel?: string | null;
  displayName?: string;
}

function catalogModelKey(m: ModelRef): string {
  return `${m.credentialKind}::${m.credentialId ?? "default"}::${m.providerId}::${m.modelId}`;
}

function modelToContenderSpec(m: ModelRef): ArenaContenderSpec_Deserialize {
  const baseName = m.displayName || m.modelId;
  const redundantAccount =
    !m.accountLabel ||
    m.accountLabel.toLowerCase().includes("antigravity") ||
    baseName.toLowerCase().includes(m.accountLabel.toLowerCase());
  return {
    label: redundantAccount ? baseName : `${baseName} · ${m.accountLabel}`,
    providerId: m.providerId,
    modelId: m.modelId,
    credentialKind: m.credentialKind,
    credentialId: m.credentialId ?? null,
    reasoningEffort: null,
  };
}

function formatProviderBadge(m: AvailableModelOption): string {
  if (m.providerId === "antigravity-acp") {
    return "Antigravity";
  }
  if (m.accountLabel) {
    return `${m.providerId} · ${m.accountLabel}`;
  }
  return m.providerId;
}

function formatDurationMs(ms: number): string {
  if (ms < 1_000) return `${ms}ms`;
  return `${(ms / 1_000).toFixed(1)}s`;
}

function formatTokens(input: number, output: number): string {
  const total = input + output;
  if (total === 0) return "0 tok";
  if (total >= 1_000) return `${(total / 1_000).toFixed(1)}k tok`;
  return `${total} tok`;
}

function LaneStatusGlyph({ status }: { status: ModeLaneState }) {
  if (status === "running" || status === "verifying") {
    return (
      <SubagentDotsSpinner
        className={`h-3.5 w-3.5 ${status === "verifying" ? "text-[#D4D4D8]" : "text-[#FAFAFA]"}`}
      />
    );
  }
  if (status === "succeeded") {
    return <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.9} />;
  }
  if (status === "failed") {
    return <XCircle className="h-3.5 w-3.5 shrink-0 text-[#fca5a5]" strokeWidth={1.8} />;
  }
  return <span className="h-2 w-2 shrink-0 rounded-full bg-[#52525B]" />;
}

interface SearchableModelPickerProps {
  models: AvailableModelOption[];
  value: string;
  onChange: (nextKey: string) => void;
  prefixLabel?: string;
  ariaLabel: string;
  testId?: string;
}

function SearchableModelPicker({
  models,
  value,
  onChange,
  prefixLabel,
  ariaLabel,
  testId,
}: SearchableModelPickerProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const containerRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  const selected = useMemo(
    () => models.find((m) => catalogModelKey(m) === value) ?? models[0] ?? null,
    [models, value],
  );

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return models;
    return models.filter((m) => {
      const hay =
        `${m.displayName} ${m.modelId} ${m.providerId} ${m.accountLabel ?? ""}`.toLowerCase();
      return hay.includes(q);
    });
  }, [models, query]);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    const raf = window.requestAnimationFrame(() => inputRef.current?.focus());
    const onPointerDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.cancelAnimationFrame(raf);
      window.removeEventListener("mousedown", onPointerDown);
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [open]);

  return (
    <div ref={containerRef} className="relative min-w-0 flex-1">
      <button
        type="button"
        aria-label={ariaLabel}
        aria-expanded={open}
        data-testid={testId}
        onClick={() => setOpen((prev) => !prev)}
        className="flex w-full cursor-pointer items-center justify-between gap-2 rounded-xl bg-white/[0.04] px-3 py-2 text-left transition-colors duration-150 hover:bg-white/[0.07]"
      >
        <div className="flex min-w-0 items-center gap-2">
          {prefixLabel && (
            <span className="shrink-0 font-mono text-[10.5px] text-[#63636E]">{prefixLabel}</span>
          )}
          <span className="truncate text-[12.5px] font-medium text-[#EAEAEF]">
            {selected ? selected.displayName || selected.modelId : "Select model"}
          </span>
          {selected && (
            <span className="hidden truncate rounded-md bg-white/[0.05] px-1.5 py-0.5 font-mono text-[10px] text-[#8E8E99] sm:inline">
              {formatProviderBadge(selected)}
            </span>
          )}
        </div>
        <ChevronDown
          className={`h-3.5 w-3.5 shrink-0 text-[#71717A] transition-transform duration-150 ${
            open ? "rotate-180 text-[#D4D4D8]" : ""
          }`}
          strokeWidth={1.6}
        />
      </button>

      {open && (
        <div
          data-testid={testId ? `${testId}-popover` : undefined}
          className="absolute left-0 z-50 mt-1.5 w-full min-w-[260px] overflow-hidden rounded-xl bg-[#18181E] p-1.5 shadow-[0_18px_48px_rgba(0,0,0,0.6)] ring-1 ring-white/[0.08]"
        >
          <div className="mb-1.5 flex items-center gap-2 rounded-lg bg-white/[0.045] px-2.5 py-1.5">
            <Search className="h-3.5 w-3.5 shrink-0 text-[#71717A]" strokeWidth={1.6} />
            <input
              ref={inputRef}
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search models…"
              className="min-w-0 flex-1 bg-transparent text-[12px] text-[#FAFAFA] placeholder:text-[#63636E] focus:outline-none"
            />
            {query && (
              <button
                type="button"
                aria-label="Clear search"
                onClick={() => setQuery("")}
                className="cursor-pointer rounded p-0.5 text-[#71717A] transition-colors hover:text-[#FAFAFA]"
              >
                <X className="h-3 w-3" strokeWidth={1.7} />
              </button>
            )}
          </div>

          <div className="max-h-56 overflow-y-auto pr-0.5">
            {filtered.length === 0 ? (
              <div className="px-2.5 py-4 text-center text-[11.5px] text-[#71717A]">
                No models match "{query}"
              </div>
            ) : (
              filtered.map((m) => {
                const key = catalogModelKey(m);
                const isSelected = key === value;
                return (
                  <button
                    key={key}
                    type="button"
                    onClick={() => {
                      onChange(key);
                      setOpen(false);
                    }}
                    className={`flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors duration-100 ${
                      isSelected
                        ? "bg-white/[0.09] text-[#FAFAFA]"
                        : "text-[#D4D4D8] hover:bg-white/[0.05] hover:text-[#FAFAFA]"
                    }`}
                  >
                    <div className="min-w-0">
                      <div className="truncate text-[12.5px] font-medium">
                        {m.displayName || m.modelId}
                      </div>
                      <div className="truncate font-mono text-[10px] text-[#71717A]">
                        {formatProviderBadge(m)}
                      </div>
                    </div>
                    {isSelected && (
                      <Check className="h-3.5 w-3.5 shrink-0 text-[#FAFAFA]" strokeWidth={1.9} />
                    )}
                  </button>
                );
              })
            )}
          </div>
        </div>
      )}
    </div>
  );
}

export function ArenaModal() {
  const arenaOpen = useAppSelector((s) => s.arenaOpen);
  const arenaInitialPrompt = useAppSelector((s) => s.arenaInitialPrompt);
  const arenaRunning = useAppSelector((s) => s.arenaRunning);
  const arenaGrafting = useAppSelector((s) => s.arenaGrafting);
  const arenaGraftStatus = useAppSelector((s) => s.arenaGraftStatus);
  const arenaApplying = useAppSelector((s) => s.arenaApplying);
  const arenaLiveProgress = useAppSelector((s) => s.arenaLiveProgress);
  const arenaRun = useAppSelector((s) => s.arenaRun);
  const arenaAppliedNotice = useAppSelector((s) => s.arenaAppliedNotice);
  const appError = useAppSelector((s) => s.error);
  const clearError = useAppSelector((s) => s.clearError);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);

  const closeArena = useAppSelector((s) => s.closeArena);
  const runArena = useAppSelector((s) => s.runArena);
  const cancelArenaRun = useAppSelector((s) => s.cancelArenaRun);
  const discardArenaRun = useAppSelector((s) => s.discardArenaRun);
  const applyArenaLane = useAppSelector((s) => s.applyArenaLane);
  const graftArenaLanes = useAppSelector((s) => s.graftArenaLanes);
  const applyArenaGraft = useAppSelector((s) => s.applyArenaGraft);

  const activeProject = useMemo(
    () => projects.find((p) => p.id === activeProjectId) ?? null,
    [projects, activeProjectId],
  );
  const hasWorkspaceRoots = (activeProject?.roots.length ?? 0) > 0;

  const selectableModels = useMemo(() => {
    const available = getAvailableCatalogModels(
      catalogModels,
      providerStatuses,
      subscriptionsOverview,
      credentialAccounts,
      localDiscoveries,
    );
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

  const modelByKey = useMemo(() => {
    const map = new Map<string, AvailableModelOption>();
    for (const model of selectableModels) {
      map.set(catalogModelKey(model), model);
    }
    return map;
  }, [selectableModels]);

  const [prompt, setPrompt] = useState(arenaInitialPrompt);
  const [isolation, setIsolation] = useState<IsolationLevel>(
    hasWorkspaceRoots ? "overlay-cow" : "shared-read-only",
  );
  const [verifyCommand, setVerifyCommand] = useState("");
  const [slots, setSlots] = useState<ContenderSlot[]>([]);
  const [selectedLaneId, setSelectedLaneId] = useState<string>("lane-1");
  const [traceOpen, setTraceOpen] = useState(false);
  const [graftOpen, setGraftOpen] = useState(false);
  const [judgeModelKey, setJudgeModelKey] = useState<string>("");
  const [graftInstructions, setGraftInstructions] = useState("");
  const [graftElapsedSec, setGraftElapsedSec] = useState(0);
  const bodyScrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!arenaGrafting) {
      setGraftElapsedSec(0);
      return;
    }
    const startedAt = Date.now();
    const timer = window.setInterval(() => {
      setGraftElapsedSec(Math.floor((Date.now() - startedAt) / 1000));
    }, 500);
    return () => window.clearInterval(timer);
  }, [arenaGrafting]);

  useEffect(() => {
    if (arenaOpen && arenaInitialPrompt) {
      setPrompt(arenaInitialPrompt);
    }
  }, [arenaOpen, arenaInitialPrompt]);

  useEffect(() => {
    if (!hasWorkspaceRoots && isolation !== "shared-read-only") {
      setIsolation("shared-read-only");
    }
  }, [hasWorkspaceRoots, isolation]);

  // Seed default 2 contender slots from configured selectable models.
  useEffect(() => {
    const firstModel = selectableModels[0];
    if (!firstModel) return;
    setSlots((prev) => {
      if (prev.length >= 2 && prev.every((s) => modelByKey.has(s.modelKey))) return prev;
      const selectedKey = selectedModel ? catalogModelKey(selectedModel) : null;
      const primary = (selectedKey && modelByKey.get(selectedKey)) || firstModel;
      const primaryKey = catalogModelKey(primary);
      const second = selectableModels.find((m) => catalogModelKey(m) !== primaryKey) ?? firstModel;
      return [
        { key: "slot-1", modelKey: primaryKey },
        { key: "slot-2", modelKey: catalogModelKey(second) },
      ];
    });
    setJudgeModelKey((prev) => {
      if (prev && modelByKey.has(prev)) return prev;
      const selectedKey = selectedModel ? catalogModelKey(selectedModel) : null;
      const primary = (selectedKey && modelByKey.get(selectedKey)) || firstModel;
      return catalogModelKey(primary);
    });
  }, [selectableModels, selectedModel, modelByKey]);

  useEffect(() => {
    if (arenaRun && !arenaRun.lanes.some((l) => l.laneId === selectedLaneId)) {
      setSelectedLaneId(arenaRun.lanes[0]?.laneId ?? "lane-1");
    }
  }, [arenaRun, selectedLaneId]);

  const canLaunch =
    !arenaRunning &&
    prompt.trim().length > 0 &&
    slots.length >= 2 &&
    slots.every((s) => modelByKey.has(s.modelKey));

  const handleAddSlot = () => {
    const firstModel = selectableModels[0];
    if (slots.length >= 3 || !firstModel) return;
    const used = new Set(slots.map((s) => s.modelKey));
    const next = selectableModels.find((m) => !used.has(catalogModelKey(m))) ?? firstModel;
    setSlots((prev) => [...prev, { key: `slot-${Date.now()}`, modelKey: catalogModelKey(next) }]);
  };

  const handleRemoveSlot = (key: string) => {
    if (slots.length <= 2) return;
    setSlots((prev) => prev.filter((s) => s.key !== key));
  };

  const handleLaunch = async () => {
    if (!canLaunch) return;
    const contenders = slots
      .map((s) => modelByKey.get(s.modelKey))
      .filter((m): m is AvailableModelOption => Boolean(m))
      .map(modelToContenderSpec);
    if (contenders.length < 2) return;
    setGraftOpen(false);
    setSelectedLaneId("lane-1");
    await runArena({
      prompt: prompt.trim(),
      isolation,
      contenders,
      verifyCommand: isolation === "overlay-cow" ? verifyCommand.trim() || null : null,
    });
  };

  const handleSynthesizeGraft = async () => {
    const judgeModel = modelByKey.get(judgeModelKey) ?? selectableModels[0];
    if (!judgeModel) return;
    await graftArenaLanes(modelToContenderSpec(judgeModel), graftInstructions);
  };

  const showResultsView = arenaRunning || arenaRun !== null;
  const selectedLane = arenaRun?.lanes.find((l) => l.laneId === selectedLaneId) ?? null;
  const hasAnyDiffs = Boolean(arenaRun?.lanes.some((l) => l.diffs.length > 0));

  return (
    <Modal
      open={arenaOpen}
      onClose={closeArena}
      ariaLabel="Multi-Model Arena"
      className="max-w-4xl border-0 bg-transparent p-0 shadow-none"
    >
      <div
        data-testid="arena-modal"
        className="flex max-h-[85vh] flex-col overflow-hidden rounded-2xl bg-[#101014] text-[#FAFAFA] shadow-[0_24px_80px_rgba(0,0,0,0.72)] ring-1 ring-white/[0.06]"
      >
        {/* Soft minimalist header */}
        <div className="flex items-center justify-between px-6 pt-5 pb-3.5">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-white/[0.05]">
              <Swords className="h-4 w-4 text-[#EAEAEF]" strokeWidth={1.7} />
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-[14.5px] font-semibold tracking-[-0.015em] text-[#FAFAFA]">
                  Arena
                </h2>
                <span className="rounded-full bg-white/[0.05] px-2 py-0.5 font-mono text-[10px] text-[#A1A1AA]">
                  {isolation === "overlay-cow" ? "Overlay CoW" : "Read-Only"}
                </span>
              </div>
              <p className="text-[11.5px] text-[#71717A]">
                Race models in isolated overlays, verify objectively, and apply or graft the best
                parts.
              </p>
            </div>
          </div>

          <button
            type="button"
            aria-label="Close Arena"
            onClick={closeArena}
            className="cursor-pointer rounded-xl p-1.5 text-[#71717A] transition-colors duration-150 hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <X className="h-4 w-4" strokeWidth={1.6} />
          </button>
        </div>

        {/* Body */}
        <div ref={bodyScrollRef} className="flex-1 overflow-y-auto px-6 py-2">
          {appError && (
            <div
              role="alert"
              data-testid="arena-error-banner"
              className="mb-3 flex items-start justify-between gap-3 rounded-xl bg-[#241316] px-3.5 py-2.5 text-[12px] text-[#fca5a5]"
            >
              <span className="leading-relaxed">{appError}</span>
              <button
                type="button"
                aria-label="Dismiss error"
                onClick={clearError}
                className="shrink-0 cursor-pointer rounded-md p-0.5 text-[#fca5a5]/70 transition-colors hover:text-[#fecaca]"
              >
                <X className="h-3.5 w-3.5" strokeWidth={1.6} />
              </button>
            </div>
          )}
          {!showResultsView ? (
            <div data-testid="arena-launcher" className="space-y-5 pb-3">
              {/* Prompt */}
              <div className="space-y-2">
                <label
                  htmlFor="arena-prompt-input"
                  className="block text-[11.5px] font-medium text-[#8E8E99]"
                >
                  Task Prompt
                </label>
                <textarea
                  id="arena-prompt-input"
                  data-testid="arena-prompt-input"
                  rows={3}
                  value={prompt}
                  onChange={(e) => setPrompt(e.target.value)}
                  placeholder="Describe the feature, refactor, bug fix, or analysis to race across models…"
                  className="w-full resize-none rounded-xl bg-white/[0.035] px-3.5 py-2.5 text-[13px] leading-relaxed text-[#FAFAFA] placeholder:text-[#52525B] transition-colors duration-150 focus:bg-white/[0.055] focus:outline-none focus:ring-1 focus:ring-white/[0.12]"
                />
              </div>

              {/* Contenders */}
              <div className="space-y-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[11.5px] font-medium text-[#8E8E99]">
                    Contenders · {slots.length}/3
                  </span>
                  {slots.length < 3 && selectableModels.length > 0 && (
                    <button
                      type="button"
                      data-testid="arena-add-contender-btn"
                      onClick={handleAddSlot}
                      className="inline-flex cursor-pointer items-center gap-1 rounded-lg px-2 py-1 text-[11.5px] font-medium text-[#D4D4D8] transition-colors duration-150 hover:bg-white/[0.06] hover:text-[#FAFAFA]"
                    >
                      <Plus className="h-3 w-3" strokeWidth={1.8} />
                      Add 3rd model
                    </button>
                  )}
                </div>

                {selectableModels.length === 0 ? (
                  <div className="rounded-xl bg-white/[0.03] px-4 py-3 text-[12px] text-[#71717A]">
                    Configure at least one provider, subscription, or local endpoint in Settings to
                    race models.
                  </div>
                ) : (
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    {slots.map((slot, idx) => (
                      <div key={slot.key} className="flex items-center gap-1.5">
                        <SearchableModelPicker
                          models={selectableModels}
                          value={slot.modelKey}
                          onChange={(val) => {
                            setSlots((prev) =>
                              prev.map((item) =>
                                item.key === slot.key ? { ...item, modelKey: val } : item,
                              ),
                            );
                          }}
                          prefixLabel={`#${idx + 1}`}
                          ariaLabel={`Contender ${idx + 1}`}
                          testId={`arena-contender-select-${idx}`}
                        />
                        {slots.length > 2 && (
                          <button
                            type="button"
                            aria-label={`Remove contender ${idx + 1}`}
                            onClick={() => handleRemoveSlot(slot.key)}
                            className="cursor-pointer rounded-xl p-2 text-[#63636E] transition-colors duration-150 hover:bg-white/[0.05] hover:text-[#fca5a5]"
                          >
                            <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} />
                          </button>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* Adaptive Isolation & Verification */}
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div className="space-y-2">
                  <span className="block text-[11.5px] font-medium text-[#8E8E99]">Isolation</span>
                  <div className="inline-flex w-full rounded-xl bg-white/[0.035] p-1">
                    <button
                      type="button"
                      data-testid="arena-isolation-cow"
                      disabled={!hasWorkspaceRoots}
                      onClick={() => setIsolation("overlay-cow")}
                      className={`flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-[12px] font-medium transition-all duration-150 ${
                        isolation === "overlay-cow"
                          ? "bg-white/[0.1] text-[#FAFAFA] shadow-sm"
                          : "text-[#8E8E99] hover:text-[#FAFAFA]"
                      } disabled:cursor-not-allowed disabled:opacity-35`}
                    >
                      <Layers className="h-3.5 w-3.5" strokeWidth={1.6} />
                      <span>Overlay CoW</span>
                    </button>
                    <button
                      type="button"
                      data-testid="arena-isolation-readonly"
                      onClick={() => setIsolation("shared-read-only")}
                      className={`flex flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-[12px] font-medium transition-all duration-150 ${
                        isolation === "shared-read-only"
                          ? "bg-white/[0.1] text-[#FAFAFA] shadow-sm"
                          : "text-[#8E8E99] hover:text-[#FAFAFA]"
                      }`}
                    >
                      <ShieldCheck className="h-3.5 w-3.5" strokeWidth={1.6} />
                      <span>Read-Only</span>
                    </button>
                  </div>
                  <p className="text-[11px] leading-relaxed text-[#63636E]">
                    {isolation === "overlay-cow"
                      ? "Copy-on-Write overlay per model (<5ms). Real files stay untouched until Apply or Graft."
                      : "Zero-copy read-only analysis across models. Ideal for reviews and design decisions."}
                  </p>
                </div>

                {isolation === "overlay-cow" && (
                  <div className="space-y-2">
                    <label
                      htmlFor="arena-verify-cmd"
                      className="block text-[11.5px] font-medium text-[#8E8E99]"
                    >
                      Verify Command <span className="text-[#52525B]">(optional)</span>
                    </label>
                    <input
                      id="arena-verify-cmd"
                      data-testid="arena-verify-cmd"
                      type="text"
                      value={verifyCommand}
                      onChange={(e) => setVerifyCommand(e.target.value)}
                      placeholder="cargo test  or  pnpm test"
                      className="w-full rounded-xl bg-white/[0.035] px-3.5 py-2 font-mono text-[12px] text-[#FAFAFA] placeholder:text-[#52525B] transition-colors duration-150 focus:bg-white/[0.055] focus:outline-none focus:ring-1 focus:ring-white/[0.12]"
                    />
                    <p className="text-[11px] leading-relaxed text-[#63636E]">
                      Runs in a warm shadow slot (inherits Cargo target &amp; links node_modules).
                    </p>
                  </div>
                )}
              </div>
            </div>
          ) : (
            <div data-testid="arena-scorecard-view" className="space-y-4 pb-3">
              {/* Applied confirmation banner */}
              {arenaAppliedNotice && (
                <div
                  data-testid="arena-applied-banner"
                  className="flex items-center justify-between gap-3 rounded-xl bg-[#4ade80]/10 px-4 py-2.5 text-[12px] text-[#bbf7d0]"
                >
                  <div className="flex items-center gap-2">
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-[#4ade80]" strokeWidth={1.75} />
                    <span>
                      Applied <strong>{arenaAppliedNotice.label}</strong> (
                      {arenaAppliedNotice.files.length} file
                      {arenaAppliedNotice.files.length === 1 ? "" : "s"}:{" "}
                      <span className="font-mono">{arenaAppliedNotice.files.join(", ")}</span>)
                    </span>
                  </div>
                  <span className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-white/[0.08] px-2 py-0.5 font-mono text-[10.5px] text-[#FAFAFA]">
                    <Undo2 className="h-3 w-3" strokeWidth={1.6} />
                    /undo ready
                  </span>
                </div>
              )}

              {/* Status Strip + Top Combine Action */}
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-white/[0.03] px-4 py-2.5 text-[12px]">
                <div className="flex min-w-0 items-center gap-2.5 text-[#EAEAEF]">
                  {arenaRunning ? (
                    <>
                      <SubagentDotsSpinner className="h-3.5 w-3.5 text-[#FAFAFA]" />
                      <span className="shrink-0 font-medium capitalize">
                        {arenaLiveProgress?.phase ?? "Racing"}…
                      </span>
                    </>
                  ) : (
                    <>
                      <Check className="h-3.5 w-3.5 shrink-0 text-[#4ade80]" strokeWidth={1.8} />
                      <span className="shrink-0 font-medium">
                        {arenaRun?.consensusSummary ?? "Arena completed"}
                      </span>
                    </>
                  )}
                  <span className="truncate text-[11.5px] text-[#71717A]">
                    · {arenaRun?.prompt ?? prompt}
                  </span>
                </div>

                {!arenaRunning && arenaRun && hasAnyDiffs && (
                  <Button
                    data-testid="arena-open-graft-btn"
                    variant={graftOpen ? "secondary" : "primary"}
                    size="sm"
                    onClick={() => {
                      const next = !graftOpen;
                      setGraftOpen(next);
                      if (next && typeof bodyScrollRef.current?.scrollTo === "function") {
                        bodyScrollRef.current.scrollTo({ top: 0, behavior: "smooth" });
                      }
                    }}
                  >
                    <GitMerge className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.7} />
                    {graftOpen ? "Hide Combine" : "Graft Best Parts"}
                  </Button>
                )}
              </div>

              {/* Objective Scorecard Grid */}
              <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
                {(arenaRun
                  ? arenaRun.lanes.map((l) => ({
                      laneId: l.laneId,
                      label: l.label,
                      modelId: l.modelId,
                      status: l.status,
                      currentActivity:
                        l.error ??
                        (l.status === "succeeded"
                          ? l.filesTouched > 0
                            ? `Ready · ${l.filesTouched} file${l.filesTouched === 1 ? "" : "s"} modified`
                            : "Completed"
                          : l.status === "cancelled"
                            ? "Cancelled"
                            : "Failed"),
                      filesTouched: l.filesTouched,
                      addedLines: l.addedLines,
                      removedLines: l.removedLines,
                      verifyPassed: l.verifyOutcome ? l.verifyOutcome.passed : null,
                      elapsedMs: l.elapsedMs,
                      inputTokens: l.inputTokens,
                      outputTokens: l.outputTokens,
                      costUsd: l.costUsd,
                      error: l.error,
                    }))
                  : (arenaLiveProgress?.lanes ?? [])
                ).map((lane) => {
                  const isSelected = lane.laneId === selectedLaneId;
                  const isApplied = arenaRun?.appliedLaneId === lane.laneId;
                  return (
                    <button
                      key={lane.laneId}
                      type="button"
                      data-testid={`arena-lane-card-${lane.laneId}`}
                      onClick={() => setSelectedLaneId(lane.laneId)}
                      className={`flex cursor-pointer flex-col gap-2.5 rounded-xl p-3.5 text-left transition-all duration-150 ${
                        isSelected
                          ? "bg-white/[0.08] ring-1 ring-white/[0.14]"
                          : "bg-white/[0.03] hover:bg-white/[0.055]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex min-w-0 items-center gap-2">
                          <LaneStatusGlyph status={lane.status} />
                          <span className="truncate text-[12.5px] font-medium text-[#FAFAFA]">
                            {lane.label}
                          </span>
                        </div>
                        {isApplied && (
                          <span className="shrink-0 rounded-full bg-[#4ade80]/15 px-2 py-0.5 font-mono text-[10px] text-[#4ade80]">
                            Applied
                          </span>
                        )}
                      </div>

                      <p
                        title={lane.error ?? lane.currentActivity}
                        className={`line-clamp-2 text-[11.5px] leading-snug ${
                          lane.error ? "font-mono text-[#fca5a5]" : "text-[#8E8E99]"
                        }`}
                      >
                        {lane.error ?? lane.currentActivity}
                      </p>

                      {/* Objective metrics */}
                      <div className="flex flex-wrap items-center gap-1.5 font-mono text-[10.5px]">
                        {lane.verifyPassed !== null && lane.verifyPassed !== undefined && (
                          <span
                            className={`rounded-md px-1.5 py-0.5 ${
                              lane.verifyPassed
                                ? "bg-[#4ade80]/15 text-[#4ade80]"
                                : "bg-[#f87171]/15 text-[#fca5a5]"
                            }`}
                          >
                            {lane.verifyPassed ? "verify ok" : "verify fail"}
                          </span>
                        )}
                        <span className="rounded-md bg-white/[0.05] px-1.5 py-0.5 text-[#D4D4D8]">
                          {lane.filesTouched}f{" "}
                          <span className="text-[#4ade80]">+{lane.addedLines}</span>{" "}
                          <span className="text-[#f87171]">-{lane.removedLines}</span>
                        </span>
                        <span className="text-[#71717A]">{formatDurationMs(lane.elapsedMs)}</span>
                        <span className="text-[#71717A]">
                          {formatTokens(lane.inputTokens, lane.outputTokens)}
                        </span>
                        {lane.costUsd !== null && lane.costUsd !== undefined && (
                          <span className="text-[#71717A]">${lane.costUsd.toFixed(4)}</span>
                        )}
                      </div>
                    </button>
                  );
                })}
              </div>

              {/* Semantic Graft Panel — pure Vercel monochrome */}
              {arenaRun && graftOpen && (
                <div
                  data-testid="arena-graft-panel"
                  className="space-y-3 rounded-2xl bg-white/[0.04] p-4 ring-1 ring-white/[0.08]"
                >
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      <GitMerge className="h-4 w-4 text-[#EAEAEF]" strokeWidth={1.7} />
                      <span className="text-[12.5px] font-semibold text-[#FAFAFA]">
                        Combine Best Parts
                      </span>
                    </div>
                    <button
                      type="button"
                      onClick={() => setGraftOpen(false)}
                      className="cursor-pointer text-[11px] text-[#71717A] transition-colors hover:text-[#FAFAFA]"
                    >
                      Hide
                    </button>
                  </div>

                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <SearchableModelPicker
                      models={selectableModels}
                      value={judgeModelKey}
                      onChange={setJudgeModelKey}
                      prefixLabel="Judge"
                      ariaLabel="Semantic Graft judge model"
                      testId="arena-graft-judge-select"
                    />
                    <input
                      data-testid="arena-graft-instructions"
                      type="text"
                      value={graftInstructions}
                      onChange={(e) => setGraftInstructions(e.target.value)}
                      placeholder="Optional: e.g. keep #1 architecture + #2 validation"
                      className="w-full rounded-xl bg-white/[0.04] px-3 py-2 text-[12px] text-[#FAFAFA] placeholder:text-[#52525B] transition-colors duration-150 focus:bg-white/[0.06] focus:outline-none"
                    />
                  </div>

                  <div className="flex flex-wrap items-center gap-2.5">
                    <Button
                      data-testid="arena-synthesize-graft-btn"
                      variant="primary"
                      size="sm"
                      disabled={arenaGrafting}
                      onClick={() => void handleSynthesizeGraft()}
                    >
                      <Sparkles className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.7} />
                      {arenaGrafting ? "Synthesizing…" : "Synthesize Combined Patch"}
                    </Button>
                    {arenaRun.graftPreview && !arenaRun.graftPreview.applied && (
                      <Button
                        data-testid="arena-apply-graft-btn"
                        variant="secondary"
                        size="sm"
                        disabled={arenaApplying}
                        onClick={() => void applyArenaGraft()}
                      >
                        <Check className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.8} />
                        {arenaApplying ? "Applying…" : "Apply Grafted Patch"}
                      </Button>
                    )}
                  </div>

                  {arenaGrafting && (
                    <div
                      data-testid="arena-graft-live-status"
                      className="flex items-center justify-between gap-3 rounded-xl bg-white/[0.03] px-3.5 py-2.5 text-[12px] text-[#D4D4D8]"
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        <SubagentDotsSpinner className="h-3.5 w-3.5 text-[#FAFAFA]" />
                        <span className="truncate">
                          {arenaGraftStatus ?? "Synthesizing combined patch…"}
                        </span>
                      </div>
                      <span className="shrink-0 font-mono text-[11px] text-[#71717A]">
                        {graftElapsedSec}s
                      </span>
                    </div>
                  )}

                  {arenaRun.graftPreview && (
                    <div data-testid="arena-graft-preview" className="space-y-2.5 pt-1">
                      <p className="rounded-xl bg-white/[0.035] px-3.5 py-2.5 text-[12px] text-[#D4D4D8]">
                        <strong className="text-[#FAFAFA]">
                          {arenaRun.graftPreview.judgeLabel}:
                        </strong>{" "}
                        {arenaRun.graftPreview.rationale}
                      </p>
                      {arenaRun.graftPreview.verifyOutcome && (
                        <div className="flex items-center gap-2 font-mono text-[11px] text-[#A1A1AA]">
                          <Terminal className="h-3.5 w-3.5" strokeWidth={1.6} />
                          <span
                            className={
                              arenaRun.graftPreview.verifyOutcome.passed
                                ? "text-[#4ade80]"
                                : "text-[#fca5a5]"
                            }
                          >
                            Graft verify{" "}
                            {arenaRun.graftPreview.verifyOutcome.passed ? "passed" : "failed"} (exit{" "}
                            {arenaRun.graftPreview.verifyOutcome.exitCode})
                          </span>
                        </div>
                      )}
                      <div className="space-y-2">
                        {arenaRun.graftPreview.diffs.map((diff) => (
                          <DiffViewer key={`graft-${diff.path}`} diff={diff} />
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              )}

              {/* Selected Lane Full Inspector */}
              {selectedLane && (
                <div
                  data-testid="arena-lane-inspector"
                  className="space-y-3.5 rounded-2xl bg-white/[0.025] p-4"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <h3 className="text-[13px] font-semibold text-[#FAFAFA]">
                        {selectedLane.label}
                      </h3>
                      <p className="font-mono text-[11px] text-[#71717A]">
                        {selectedLane.providerId} / {selectedLane.modelId}
                      </p>
                    </div>
                    {selectedLane.diffs.length > 0 && (
                      <Button
                        data-testid="arena-apply-winner-btn"
                        size="sm"
                        disabled={arenaApplying}
                        onClick={() => void applyArenaLane(selectedLane.laneId)}
                      >
                        <Check className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.8} />
                        {arenaApplying
                          ? "Applying…"
                          : arenaRun?.appliedLaneId === selectedLane.laneId
                            ? "Re-apply Winner"
                            : "Apply Winner"}
                      </Button>
                    )}
                  </div>

                  {selectedLane.error && (
                    <div className="rounded-xl bg-[#f87171]/10 px-3.5 py-2.5 text-[12px] text-[#fca5a5]">
                      {selectedLane.error}
                    </div>
                  )}

                  {selectedLane.finalText && (
                    <div className="whitespace-pre-wrap rounded-xl bg-white/[0.03] px-3.5 py-2.5 text-[12.5px] leading-relaxed text-[#E4E4E7]">
                      {selectedLane.finalText}
                    </div>
                  )}

                  {selectedLane.activityLog.length > 0 && (
                    <div className="space-y-1.5">
                      <button
                        type="button"
                        onClick={() => setTraceOpen((prev) => !prev)}
                        className="inline-flex cursor-pointer items-center gap-1 text-[11.5px] text-[#71717A] transition-colors hover:text-[#D4D4D8]"
                      >
                        {traceOpen ? (
                          <ChevronDown className="h-3 w-3" strokeWidth={1.7} />
                        ) : (
                          <ChevronRight className="h-3 w-3" strokeWidth={1.7} />
                        )}
                        <span>
                          Activity · {selectedLane.activityLog.length} step
                          {selectedLane.activityLog.length === 1 ? "" : "s"}
                        </span>
                      </button>
                      {traceOpen && (
                        <div className="flex flex-wrap gap-1.5 pt-0.5">
                          {selectedLane.activityLog
                            .reduce<Array<{ key: string; entry: string }>>((acc, entry) => {
                              const count = acc.filter((item) => item.entry === entry).length;
                              acc.push({
                                key: `${selectedLane.laneId}-act-${entry}-${count}`,
                                entry,
                              });
                              return acc;
                            }, [])
                            .map(({ key, entry }) => (
                              <span
                                key={key}
                                className="rounded-md bg-white/[0.04] px-2 py-0.5 text-[11px] text-[#A1A1AA]"
                              >
                                {entry}
                              </span>
                            ))}
                        </div>
                      )}
                    </div>
                  )}

                  {selectedLane.verifyOutcome && (
                    <div className="space-y-1.5">
                      <div className="flex items-center gap-2 text-[11.5px]">
                        <Terminal className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.6} />
                        <span className="font-mono text-[#D4D4D8]">
                          {selectedLane.verifyOutcome.command}
                        </span>
                        <span
                          className={`rounded-md px-1.5 py-0.5 font-mono text-[10px] ${
                            selectedLane.verifyOutcome.passed
                              ? "bg-[#4ade80]/15 text-[#4ade80]"
                              : "bg-[#f87171]/15 text-[#fca5a5]"
                          }`}
                        >
                          exit {selectedLane.verifyOutcome.exitCode} ·{" "}
                          {formatDurationMs(selectedLane.verifyOutcome.durationMs)}
                        </span>
                      </div>
                      {selectedLane.verifyOutcome.outputPreview && (
                        <pre className="max-h-36 overflow-auto rounded-xl bg-[#0B0B0E] p-3 font-mono text-[11px] text-[#A1A1AA]">
                          {selectedLane.verifyOutcome.outputPreview}
                        </pre>
                      )}
                    </div>
                  )}

                  {selectedLane.diffs.length > 0 && (
                    <div className="space-y-2">
                      <span className="text-[11px] font-medium text-[#71717A]">
                        Isolated Overlay Diffs ({selectedLane.diffs.length} file
                        {selectedLane.diffs.length === 1 ? "" : "s"})
                      </span>
                      {selectedLane.diffs.map((diff) => (
                        <DiffViewer key={`${selectedLane.laneId}-${diff.path}`} diff={diff} />
                      ))}
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>

        {/* Soft footer */}
        <div className="flex items-center justify-between bg-white/[0.02] px-6 py-3.5">
          {!showResultsView ? (
            <>
              <span className="text-[11.5px] text-[#63636E]">
                Zero mutation on disk until you explicitly click Apply or Graft.
              </span>
              <div className="flex items-center gap-2">
                <Button variant="ghost" size="sm" onClick={closeArena}>
                  Cancel
                </Button>
                <Button
                  data-testid="arena-launch-btn"
                  variant="primary"
                  size="sm"
                  disabled={!canLaunch}
                  onClick={() => void handleLaunch()}
                >
                  <Play className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.8} />
                  Launch Arena
                </Button>
              </div>
            </>
          ) : (
            <>
              <div className="flex items-center gap-2">
                {arenaRunning ? (
                  <Button
                    data-testid="arena-cancel-btn"
                    variant="ghost"
                    size="sm"
                    onClick={() => void cancelArenaRun()}
                  >
                    <Square className="mr-1.5 h-3 w-3" strokeWidth={1.8} />
                    Stop Race
                  </Button>
                ) : (
                  <Button
                    data-testid="arena-discard-btn"
                    variant="ghost"
                    size="sm"
                    onClick={() => {
                      setGraftOpen(false);
                      void discardArenaRun();
                    }}
                  >
                    <Trash2 className="mr-1.5 h-3.5 w-3.5" strokeWidth={1.6} />
                    New Race / Discard
                  </Button>
                )}
              </div>

              <div className="flex items-center gap-2">
                <Button variant="ghost" size="sm" onClick={closeArena}>
                  Close
                </Button>
              </div>
            </>
          )}
        </div>
      </div>
    </Modal>
  );
}
