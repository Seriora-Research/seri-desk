import { Bot, GitBranch, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { SessionWorkspaceMode } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import {
  formatAccountRoutePill,
  getAvailableCatalogModels,
  getVisibleCatalogModels,
  modelKey,
} from "../chat/chatModels";

export function NewAgentSessionModal() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const projects = useAppSelector((s) => s.projects);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedEffort = useAppSelector((s) => s.selectedEffort);

  const setNewAgentModalOpen = useAppSelector((s) => s.setNewAgentModalOpen);
  const createAgentSession = useAppSelector((s) => s.createAgentSession);

  const activeProject = projects.find((p) => p.id === activeProjectId) ?? projects[0];
  const canUseWorktree = Boolean(activeProject && activeProject.roots.length > 0);

  const availableModels = useMemo(() => {
    const avail = getAvailableCatalogModels(
      catalogModels,
      providerStatuses,
      subscriptionsOverview,
      credentialAccounts,
      localDiscoveries,
    );
    const visible = getVisibleCatalogModels(avail, modelVisibility);
    return visible.length > 0 ? visible : avail;
  }, [
    catalogModels,
    credentialAccounts,
    localDiscoveries,
    modelVisibility,
    providerStatuses,
    subscriptionsOverview,
  ]);

  const defaultModelKey = selectedModel
    ? modelKey(selectedModel)
    : availableModels[0]
      ? modelKey(availableModels[0])
      : "";

  const [agentName, setAgentName] = useState("");
  const [title, setTitle] = useState("");
  const [systemPrompt, setSystemPrompt] = useState("");
  const [chosenModelKey, setChosenModelKey] = useState(defaultModelKey);
  const [worktreeEnabled, setWorktreeEnabled] = useState(false);
  const [initialTask, setInitialTask] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);
  const handleInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    handleInputRef.current?.focus();
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setNewAgentModalOpen(false);
      }
    };
    window.addEventListener("keydown", handleKey);
    return () => window.removeEventListener("keydown", handleKey);
  }, [setNewAgentModalOpen]);

  const chosenModel = availableModels.find((m) => modelKey(m) === chosenModelKey);

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault();
    const cleanHandle = agentName.trim().replace(/^@/, "").toLowerCase();
    if (!cleanHandle) {
      setLocalError("Enter an agent handle (e.g. reviewer, researcher, backend).");
      return;
    }
    if (!/^[a-z0-9][a-z0-9_-]{0,31}$/.test(cleanHandle)) {
      setLocalError("Handle must use a-z, 0-9, '-' or '_' (max 32 chars).");
      return;
    }
    setLocalError(null);
    setSubmitting(true);
    try {
      const workspaceMode: SessionWorkspaceMode =
        worktreeEnabled && canUseWorktree ? "worktree" : "inherit";
      const created = await createAgentSession({
        projectId: activeProjectId,
        agentName: cleanHandle,
        title: title.trim() || null,
        systemPromptOverride: systemPrompt.trim() || null,
        parentSessionId: activeSessionId,
        modelProvider: chosenModel?.providerId ?? selectedModel?.providerId ?? null,
        modelId: chosenModel?.modelId ?? selectedModel?.modelId ?? null,
        credentialKind: chosenModel?.credentialKind ?? selectedModel?.credentialKind ?? null,
        credentialId: chosenModel?.credentialId ?? selectedModel?.credentialId ?? null,
        reasoningEffort: selectedEffort ?? null,
        workspaceMode,
        initialTask: initialTask.trim() || null,
        wake: Boolean(initialTask.trim()),
      });
      if (!created) {
        setSubmitting(false);
      }
    } catch {
      setSubmitting(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="New agent session"
      data-testid="new-agent-modal"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
    >
      <form
        onSubmit={(e) => void handleSubmit(e)}
        className="flex w-full max-w-md flex-col gap-4 rounded-xl bg-[#111114] p-5 shadow-2xl ring-1 ring-white/[0.08]"
      >
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Bot className="h-4 w-4 text-[#A1A1AA]" strokeWidth={1.6} />
            <h2 className="text-[14px] font-semibold text-[#FAFAFA]">New Agent Session</h2>
          </div>
          <button
            type="button"
            aria-label="Close"
            onClick={() => setNewAgentModalOpen(false)}
            className="inline-flex h-6 w-6 items-center justify-center rounded-md text-[#71717A] transition-colors hover:bg-white/[0.06] hover:text-[#FAFAFA]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-[#A1A1AA]">Handle</span>
            <input
              ref={handleInputRef}
              type="text"
              data-testid="new-agent-handle-input"
              placeholder="reviewer"
              value={agentName}
              onChange={(e) => setAgentName(e.target.value)}
              className="h-8 rounded-lg bg-white/[0.04] px-2.5 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:outline-none focus:ring-1 focus:ring-white/20"
            />
          </label>
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-[#A1A1AA]">Title (optional)</span>
            <input
              type="text"
              data-testid="new-agent-title-input"
              placeholder="Security Reviewer"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              className="h-8 rounded-lg bg-white/[0.04] px-2.5 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:outline-none focus:ring-1 focus:ring-white/20"
            />
          </label>
        </div>

        {availableModels.length > 0 && (
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-[#A1A1AA]">Model &amp; Account</span>
            <select
              data-testid="new-agent-model-select"
              value={chosenModelKey}
              onChange={(e) => setChosenModelKey(e.target.value)}
              className="h-8 rounded-lg bg-[#18181d] px-2.5 text-[12px] text-[#FAFAFA] focus:outline-none focus:ring-1 focus:ring-white/20"
            >
              {availableModels.map((m) => {
                const key = modelKey(m);
                const route = formatAccountRoutePill(m);
                return (
                  <option key={key} value={key} className="bg-[#18181d] text-[#FAFAFA]">
                    {m.displayName} · {route}
                  </option>
                );
              })}
            </select>
          </label>
        )}

        <label className="flex flex-col gap-1">
          <span className="text-[11px] font-medium text-[#A1A1AA]">Role Prompt</span>
          <textarea
            rows={3}
            data-testid="new-agent-prompt-input"
            placeholder="Persistent instructions for this session (e.g. review diffs skeptically for race conditions and missing error handling)..."
            value={systemPrompt}
            onChange={(e) => setSystemPrompt(e.target.value)}
            className="rounded-lg bg-white/[0.04] px-2.5 py-2 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:outline-none focus:ring-1 focus:ring-white/20"
          />
        </label>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] font-medium text-[#A1A1AA]">
            Initial Mailbox Task (optional)
          </span>
          <input
            type="text"
            data-testid="new-agent-task-input"
            placeholder="Leave empty to create idle, or enter an opening task..."
            value={initialTask}
            onChange={(e) => setInitialTask(e.target.value)}
            className="h-8 rounded-lg bg-white/[0.04] px-2.5 text-[12.5px] text-[#FAFAFA] placeholder:text-[#52525B] focus:outline-none focus:ring-1 focus:ring-white/20"
          />
        </label>

        <div className="flex items-center justify-between rounded-lg bg-white/[0.03] px-3 py-2">
          <div className="flex items-center gap-2">
            <GitBranch className="h-3.5 w-3.5 text-[#8E8E99]" strokeWidth={1.6} />
            <div className="flex flex-col">
              <span className="text-[12px] font-medium text-[#E4E4E7]">Isolated Git Worktree</span>
              <span className="text-[10.5px] text-[#71717A]">
                {canUseWorktree
                  ? chosenModel?.providerId === "antigravity-acp"
                    ? "Recommended for Google Antigravity (ACP) sessions for guaranteed git rollback."
                    : "Edits a dedicated branch without touching the base working tree."
                  : "Attach a git folder to this project to enable worktrees."}
              </span>
            </div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={worktreeEnabled}
            disabled={!canUseWorktree}
            data-testid="new-agent-worktree-toggle"
            onClick={() => setWorktreeEnabled((prev) => !prev)}
            className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors disabled:opacity-35 ${
              worktreeEnabled ? "bg-[#22c55e]/80" : "bg-white/[0.12]"
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                worktreeEnabled ? "translate-x-[18px]" : "translate-x-[3px]"
              }`}
            />
          </button>
        </div>

        {localError && <p className="text-[11.5px] text-[#fca5a5]">{localError}</p>}

        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={() => setNewAgentModalOpen(false)}
            className="h-8 rounded-lg px-3 text-[12px] text-[#A1A1AA] transition-colors hover:bg-white/[0.05] hover:text-[#FAFAFA]"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={submitting}
            data-testid="new-agent-submit-btn"
            className="h-8 rounded-lg bg-[#FAFAFA] px-3.5 text-[12px] font-medium text-[#09090B] transition-opacity hover:opacity-90 disabled:opacity-45"
          >
            {submitting ? "Creating..." : "Create Agent"}
          </button>
        </div>
      </form>
    </div>
  );
}
