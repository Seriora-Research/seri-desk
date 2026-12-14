import { Bot, GitBranch, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { SessionWorkspaceMode } from "../../bindings/tauri";
import { InfoTooltip } from "../../components/ui";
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
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--ds-backdrop)] p-4 backdrop-blur-[2px]"
    >
      <form
        onSubmit={(e) => void handleSubmit(e)}
        className="ds-modal ds-animate-modal flex w-full max-w-md flex-col gap-4 rounded-[12px] bg-[var(--ds-bg-elevated)] p-5 text-[var(--ds-text-primary)]"
      >
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Bot className="h-4 w-4 text-[var(--ds-text-secondary)]" strokeWidth={1.6} />
            <h2 className="text-[14px] font-medium tracking-[-0.02em] text-[var(--ds-text-primary)]">
              New Agent Session
            </h2>
          </div>
          <button
            type="button"
            aria-label="Close"
            onClick={() => setNewAgentModalOpen(false)}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>

        <div className="grid grid-cols-2 gap-3">
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">Handle</span>
            <input
              ref={handleInputRef}
              type="text"
              data-testid="new-agent-handle-input"
              placeholder="reviewer"
              value={agentName}
              onChange={(e) => setAgentName(e.target.value)}
              className="ds-input h-8 px-2.5 text-[12.5px]"
            />
          </label>
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
              Title (optional)
            </span>
            <input
              type="text"
              data-testid="new-agent-title-input"
              placeholder="Security Reviewer"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              className="ds-input h-8 px-2.5 text-[12.5px]"
            />
          </label>
        </div>

        {availableModels.length > 0 && (
          <label className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
              Model &amp; Account
            </span>
            <select
              data-testid="new-agent-model-select"
              value={chosenModelKey}
              onChange={(e) => setChosenModelKey(e.target.value)}
              className="ds-input h-8 px-2.5 text-[12px]"
            >
              {availableModels.map((m) => {
                const key = modelKey(m);
                const route = formatAccountRoutePill(m);
                return (
                  <option
                    key={key}
                    value={key}
                    className="bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)]"
                  >
                    {m.displayName} · {route}
                  </option>
                );
              })}
            </select>
          </label>
        )}

        <label className="flex flex-col gap-1">
          <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
            Role Prompt
          </span>
          <textarea
            rows={3}
            data-testid="new-agent-prompt-input"
            placeholder="Persistent instructions for this session (e.g. review diffs skeptically for race conditions and missing error handling)..."
            value={systemPrompt}
            onChange={(e) => setSystemPrompt(e.target.value)}
            className="ds-input px-2.5 py-2 text-[12.5px]"
          />
        </label>

        <label className="flex flex-col gap-1">
          <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
            Initial Mailbox Task (optional)
          </span>
          <input
            type="text"
            data-testid="new-agent-task-input"
            placeholder="Leave empty to create idle, or enter an opening task..."
            value={initialTask}
            onChange={(e) => setInitialTask(e.target.value)}
            className="ds-input h-8 px-2.5 text-[12.5px]"
          />
        </label>

        <div className="flex items-center justify-between rounded-[6px] bg-[var(--ds-bg-recessed)] px-3 py-2">
          <div className="flex items-center gap-2">
            <GitBranch className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]" strokeWidth={1.6} />
            <div className="flex items-center gap-1.5">
              <span className="text-[12px] font-medium text-[var(--ds-text-primary)]">
                Isolated Git Worktree
              </span>
              <InfoTooltip
                label="Isolated Git Worktree"
                text={
                  canUseWorktree
                    ? chosenModel?.providerId === "antigravity-acp"
                      ? "Recommended for Google Antigravity (ACP) sessions for guaranteed git rollback."
                      : "Edits a dedicated branch without touching the base working tree."
                    : "Attach a git folder to this project to enable worktrees."
                }
              />
            </div>
          </div>
          <button
            type="button"
            role="switch"
            aria-checked={worktreeEnabled}
            disabled={!canUseWorktree}
            data-testid="new-agent-worktree-toggle"
            onClick={() => setWorktreeEnabled((prev) => !prev)}
            className={`ds-focus-ring relative inline-flex h-5 w-9 shrink-0 items-center rounded-full transition-colors disabled:opacity-35 ${
              worktreeEnabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-border-strong)]"
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                worktreeEnabled ? "translate-x-[18px]" : "translate-x-[3px]"
              }`}
            />
          </button>
        </div>

        {localError && <p className="text-[11.5px] text-[var(--ds-danger-text)]">{localError}</p>}

        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={() => setNewAgentModalOpen(false)}
            className="ds-focus-ring h-8 rounded-[6px] px-3 text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            Cancel
          </button>
          <button
            type="submit"
            disabled={submitting}
            data-testid="new-agent-submit-btn"
            className="ds-focus-ring h-8 rounded-[6px] bg-[var(--ds-bg-inverted)] px-3.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
          >
            {submitting ? "Creating..." : "Create Agent"}
          </button>
        </div>
      </form>
    </div>
  );
}
