import { Bot, GitBranch, X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import type { SessionWorkspaceMode } from "../../bindings/tauri";
import { InfoTooltip, Modal } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { catalogModelKey } from "../arena/arenaModels";
import { SearchableModelPicker } from "../arena/SearchableModelPicker";
import { getAvailableCatalogModels, getVisibleCatalogModels } from "../chat/chatModels";

export function NewAgentSessionModal() {
  const newAgentModalOpen = useAppSelector((s) => s.newAgentModalOpen);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const projects = useAppSelector((s) => s.projects);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const externalRuntimes = useAppSelector((s) => s.externalRuntimes);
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
      externalRuntimes,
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
    externalRuntimes,
  ]);

  const defaultModelKey = selectedModel
    ? catalogModelKey(selectedModel)
    : availableModels[0]
      ? catalogModelKey(availableModels[0])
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
    if (newAgentModalOpen) {
      handleInputRef.current?.focus();
    }
  }, [newAgentModalOpen]);

  const chosenModel = availableModels.find((m) => catalogModelKey(m) === chosenModelKey);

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
    <Modal
      open={newAgentModalOpen}
      onClose={() => setNewAgentModalOpen(false)}
      ariaLabel="New agent session"
      testId="new-agent-modal"
      className="max-w-md overflow-visible"
    >
      <form onSubmit={(e) => void handleSubmit(e)} className="flex flex-col gap-4 p-5">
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
          <div className="flex flex-col gap-1">
            <span className="text-[11px] font-normal text-[var(--ds-text-secondary)]">
              Model &amp; Account
            </span>
            <SearchableModelPicker
              models={availableModels}
              value={chosenModelKey}
              onChange={setChosenModelKey}
              ariaLabel="Agent model"
              testId="new-agent-model-picker"
            />
          </div>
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
                    ? chosenModel &&
                      (chosenModel.providerId === "antigravity-acp" ||
                        chosenModel.providerId === "gemini-acp" ||
                        chosenModel.providerId === "kiro-acp" ||
                        chosenModel.providerId === "qwen-acp" ||
                        chosenModel.providerId === "opencode-acp" ||
                        chosenModel.providerId === "claude-cli" ||
                        chosenModel.providerId.startsWith("custom-acp:"))
                      ? "Recommended for external CLI/ACP agent sessions for guaranteed git rollback."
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
              worktreeEnabled ? "bg-[var(--ds-accent)]" : "bg-[var(--ds-bg-active)]"
            }`}
          >
            <span
              className={`inline-block h-3.5 w-3.5 rounded-full bg-[var(--ds-on-accent)] transition-transform ${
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
    </Modal>
  );
}
