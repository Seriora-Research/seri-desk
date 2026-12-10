import {
  ArrowUp,
  Eye,
  FoldVertical,
  ImagePlus,
  ListChecks,
  type LucideIcon,
  Plus,
  Shield,
  Sparkles,
  Square,
  Undo2,
  X,
  Zap,
} from "lucide-react";
import {
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { AttachedImageView, PermissionMode } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import { ContextSelector } from "./ContextSelector";
import { MAX_IMAGE_BYTES } from "./chatModels";
import { EffortSelector } from "./EffortSelector";
import { ModelSwitcher } from "./ModelSwitcher";
import { SpeedSelector } from "./SpeedSelector";
import {
  buildSlashCommands,
  filterSlashCommands,
  isStandaloneBuiltinSlash,
  parseSlashInput,
  type SlashCommandDef,
  type SlashCommandIcon,
} from "./slashCommands";

const SLASH_COMMAND_ICONS: Record<SlashCommandIcon, LucideIcon> = {
  plan: ListChecks,
  ask: Shield,
  auto: Zap,
  readonly: Eye,
  compact: FoldVertical,
  undo: Undo2,
  new: Plus,
  skill: Sparkles,
};

const COMPOSER_TEXT_CLASSES =
  "w-full text-[14.5px] leading-[1.6] tracking-[-0.006em] whitespace-pre-wrap break-words";

export function ChatComposer() {
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const streamingBySession = useAppSelector((s) => s.streamingBySession);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedEffort = useAppSelector((s) => s.selectedEffort);
  const selectedContextWindow = useAppSelector((s) => s.selectedContextWindow);
  const selectedSpeedMode = useAppSelector((s) => s.selectedSpeedMode);
  const globalPermissionPolicy = useAppSelector((s) => s.globalPermissionPolicy);
  const projectPermissionPolicyByProject = useAppSelector(
    (s) => s.projectPermissionPolicyByProject,
  );
  const planMode = useAppSelector((s) => s.planMode);
  const activeSkills = useAppSelector((s) => s.activeSkills);

  const setSelectedEffort = useAppSelector((s) => s.setSelectedEffort);
  const setSelectedContextWindow = useAppSelector((s) => s.setSelectedContextWindow);
  const setSelectedSpeedMode = useAppSelector((s) => s.setSelectedSpeedMode);
  const setActiveProjectPermissionMode = useAppSelector((s) => s.setActiveProjectPermissionMode);
  const setPlanMode = useAppSelector((s) => s.setPlanMode);
  const togglePlanMode = useAppSelector((s) => s.togglePlanMode);
  const createSession = useAppSelector((s) => s.createSession);
  const compactActiveSession = useAppSelector((s) => s.compactActiveSession);
  const undoLastCheckpoint = useAppSelector((s) => s.undoLastCheckpoint);
  const sendMessage = useAppSelector((s) => s.sendMessage);
  const cancelActiveTurn = useAppSelector((s) => s.cancelActiveTurn);
  const attachImage = useAppSelector((s) => s.attachImage);

  const activePermissionMode: PermissionMode =
    projectPermissionPolicyByProject[activeProjectId]?.mode ?? globalPermissionPolicy.mode;

  const [draft, setDraft] = useState("");
  const [attachments, setAttachments] = useState<AttachedImageView[]>([]);
  const [attachmentError, setAttachmentError] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const [menuDismissed, setMenuDismissed] = useState(false);
  const [selectedMenuIdx, setSelectedMenuIdx] = useState(0);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const mirrorRef = useRef<HTMLDivElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const lastSessionIdRef = useRef<string | null>(activeSessionId);

  const turnActive = activeSessionId
    ? Boolean(streamingBySession[activeSessionId]?.turnActive)
    : false;

  const slashCommands = useMemo(() => buildSlashCommands(activeSkills), [activeSkills]);
  const parsedSlash = useMemo(() => parseSlashInput(draft, slashCommands), [draft, slashCommands]);
  const filteredCommands = useMemo(
    () =>
      parsedSlash.isTypingCommand ? filterSlashCommands(slashCommands, parsedSlash.token) : [],
    [parsedSlash.isTypingCommand, parsedSlash.token, slashCommands],
  );
  const slashMenuOpen =
    !turnActive && parsedSlash.isTypingCommand && !menuDismissed && filteredCommands.length > 0;
  const activeMenuIdx =
    filteredCommands.length > 0 ? Math.min(selectedMenuIdx, filteredCommands.length - 1) : 0;

  const syncMirrorScroll = (el: HTMLTextAreaElement | null) => {
    if (el && mirrorRef.current) {
      mirrorRef.current.scrollTop = el.scrollTop;
    }
  };

  const resizeTextarea = (el: HTMLTextAreaElement | null) => {
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
    syncMirrorScroll(el);
  };

  const resetDraft = () => {
    setDraft("");
    setMenuDismissed(false);
    setSelectedMenuIdx(0);
    if (textareaRef.current) {
      textareaRef.current.style.height = "auto";
      textareaRef.current.scrollTop = 0;
    }
    if (mirrorRef.current) {
      mirrorRef.current.scrollTop = 0;
    }
  };

  useEffect(() => {
    if (lastSessionIdRef.current !== activeSessionId) {
      lastSessionIdRef.current = activeSessionId;
      setAttachments([]);
      setAttachmentError(null);
    }
  }, [activeSessionId]);

  const handleImageFiles = async (files: FileList | File[]) => {
    const list = Array.from(files).filter((file) => file.type.startsWith("image/"));
    if (list.length === 0) return;

    setAttachmentError(null);
    let sessionId = activeSessionId;
    if (!sessionId) {
      const created = await createSession();
      if (!created) return;
      sessionId = created.id;
    }

    for (const file of list) {
      if (file.size > MAX_IMAGE_BYTES) {
        setAttachmentError(`"${file.name}" exceeds the 4 MiB image limit.`);
        continue;
      }
      const attached = await attachImage(sessionId, file);
      if (attached) {
        setAttachments((prev) =>
          prev.some((item) => item.sha256 === attached.sha256) ? prev : [...prev, attached],
        );
      }
    }
  };

  const executeBuiltinSlash = async (
    cmd: SlashCommandDef,
    args: string,
    currentAttachments: AttachedImageView[],
  ): Promise<boolean> => {
    const shas = currentAttachments.map((a) => a.sha256);

    if (cmd.name === "plan") {
      if (args.length === 0) {
        resetDraft();
        togglePlanMode();
        return true;
      }
      if (!selectedModel) return true;
      setPlanMode(true);
      resetDraft();
      setAttachments([]);
      setAttachmentError(null);
      await sendMessage(args, shas, currentAttachments);
      return true;
    }

    if (cmd.permissionMode) {
      if (args.length === 0) {
        resetDraft();
        await setActiveProjectPermissionMode(cmd.permissionMode);
        return true;
      }
      if (!selectedModel) return true;
      resetDraft();
      setAttachments([]);
      setAttachmentError(null);
      await setActiveProjectPermissionMode(cmd.permissionMode);
      await sendMessage(args, shas, currentAttachments);
      return true;
    }

    if (cmd.name === "compact") {
      resetDraft();
      await compactActiveSession(args.length > 0 ? args : null);
      return true;
    }

    if (cmd.name === "undo") {
      resetDraft();
      if (activeSessionId) {
        await undoLastCheckpoint(activeSessionId);
      }
      return true;
    }

    if (cmd.name === "new") {
      resetDraft();
      await createSession();
      return true;
    }

    return false;
  };

  const acceptMenuCommand = (cmd: SlashCommandDef, preferInsert: boolean) => {
    if (!preferInsert && !cmd.takesArgs && cmd.kind === "builtin") {
      void executeBuiltinSlash(cmd, "", attachments);
      return;
    }
    const nextValue = `${cmd.command} `;
    setDraft(nextValue);
    setMenuDismissed(false);
    setSelectedMenuIdx(0);
    window.requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) {
        el.focus();
        el.setSelectionRange(nextValue.length, nextValue.length);
        resizeTextarea(el);
      }
    });
  };

  const handleSubmit = async () => {
    if (turnActive) return;
    const trimmed = draft.trim();
    if (trimmed.length === 0 && attachments.length === 0) return;

    const currentAttachments = attachments;

    if (parsedSlash.command?.kind === "builtin") {
      const handled = await executeBuiltinSlash(
        parsedSlash.command,
        parsedSlash.args,
        currentAttachments,
      );
      if (handled) return;
    }

    if (!selectedModel) return;

    const shas = currentAttachments.map((a) => a.sha256);
    resetDraft();
    setAttachments([]);
    setAttachmentError(null);
    await sendMessage(trimmed, shas, currentAttachments);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing) {
      return;
    }

    if (slashMenuOpen) {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        setSelectedMenuIdx((prev) => (prev + 1) % filteredCommands.length);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        setSelectedMenuIdx(
          (prev) => (prev - 1 + filteredCommands.length) % filteredCommands.length,
        );
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        setMenuDismissed(true);
        return;
      }
      if (event.key === "Tab") {
        const chosen = filteredCommands[activeMenuIdx];
        if (chosen) {
          event.preventDefault();
          acceptMenuCommand(chosen, true);
        }
        return;
      }
      if (event.key === "Enter" && !event.shiftKey) {
        const chosen = filteredCommands[activeMenuIdx];
        if (chosen) {
          event.preventDefault();
          const isExactTyped = parsedSlash.token.toLowerCase() === chosen.command.toLowerCase();
          if (isExactTyped) {
            void handleSubmit();
          } else {
            acceptMenuCommand(chosen, false);
          }
          return;
        }
      }
    }

    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void handleSubmit();
    }
  };

  const handlePaste = (event: ClipboardEvent<HTMLTextAreaElement>) => {
    const items = event.clipboardData?.items;
    if (!items) return;
    const imageFiles: File[] = [];
    for (const item of Array.from(items)) {
      if (item.type.startsWith("image/")) {
        const file = item.getAsFile();
        if (file) imageFiles.push(file);
      }
    }
    if (imageFiles.length > 0) {
      event.preventDefault();
      void handleImageFiles(imageFiles);
    }
  };

  const handleDragOver = (event: DragEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!dragging) setDragging(true);
  };

  const handleDragLeave = (event: DragEvent<HTMLFormElement>) => {
    if (event.currentTarget.contains(event.relatedTarget as Node | null)) {
      return;
    }
    setDragging(false);
  };

  const handleDrop = (event: DragEvent<HTMLFormElement>) => {
    event.preventDefault();
    setDragging(false);
    if (event.dataTransfer?.files && event.dataTransfer.files.length > 0) {
      void handleImageFiles(event.dataTransfer.files);
    }
  };

  const hasHighlightedSlash = parsedSlash.command !== null;
  const canSend =
    !turnActive &&
    (isStandaloneBuiltinSlash(parsedSlash) ||
      (selectedModel !== null && (draft.trim().length > 0 || attachments.length > 0)));

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void handleSubmit();
      }}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
      className={`relative rounded-xl border bg-[var(--bg-surface)] transition-colors ${
        dragging
          ? "border-[#71717a] bg-[var(--bg-elevated)]"
          : "border-[var(--border-hairline)] focus-within:border-[#3a3a44]"
      }`}
    >
      {slashMenuOpen && (
        <div
          role="listbox"
          aria-label="Slash commands"
          data-testid="slash-command-menu"
          className="absolute right-0 bottom-full left-0 z-40 mb-2 max-h-64 overflow-y-auto rounded-xl border border-white/[0.08] bg-[#16161A] py-1 shadow-2xl"
        >
          {filteredCommands.map((cmd, idx) => {
            const isSelected = idx === activeMenuIdx;
            const Icon = SLASH_COMMAND_ICONS[cmd.icon];
            return (
              <button
                key={cmd.command}
                type="button"
                role="option"
                aria-selected={isSelected}
                data-testid={`slash-command-item-${cmd.name}`}
                onMouseDown={(event) => event.preventDefault()}
                onMouseEnter={() => setSelectedMenuIdx(idx)}
                onClick={() => acceptMenuCommand(cmd, false)}
                className={`flex w-full items-center gap-2.5 px-3 py-1.5 text-left transition-colors ${
                  isSelected ? "bg-white/[0.08]" : "hover:bg-white/[0.04]"
                }`}
              >
                <Icon
                  aria-hidden="true"
                  className="h-3.5 w-3.5 shrink-0 text-[#8E8E99]"
                  strokeWidth={1.75}
                />
                <span className="shrink-0 text-[13px] font-semibold text-[#FAFAFA]">
                  {cmd.name}
                </span>
                <span className="truncate text-[12.5px] text-[#8E8E99]">{cmd.description}</span>
              </button>
            );
          })}
        </div>
      )}

      {attachments.length > 0 && (
        <div
          data-testid="composer-attachments"
          className="flex flex-wrap gap-2 border-b border-[var(--border-hairline)] px-3 pt-2.5 pb-2"
        >
          {attachments.map((att) => (
            <div
              key={att.sha256}
              className="group relative flex items-center gap-2 rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-elevated)] p-1 pr-2"
            >
              <img
                src={att.url}
                alt={`Pending ${att.mime}`}
                className="h-9 w-9 rounded object-cover"
              />
              <span className="font-mono text-[10px] text-[var(--text-secondary)]">
                {Math.max(1, Math.round(att.bytes / 1024))} KB
              </span>
              <button
                type="button"
                aria-label="Remove image attachment"
                onClick={() =>
                  setAttachments((prev) => prev.filter((item) => item.sha256 !== att.sha256))
                }
                className="rounded p-0.5 text-[var(--text-muted)] transition-colors hover:bg-[#222229] hover:text-[var(--text-primary)]"
              >
                <X className="h-3 w-3" strokeWidth={1.5} />
              </button>
            </div>
          ))}
        </div>
      )}

      {attachmentError && (
        <div className="border-b border-[#3f2226] bg-[#1a1113] px-3 py-1.5 text-[11px] text-[#fca5a5]">
          {attachmentError}
        </div>
      )}

      <div className="px-3.5 pt-3 pb-1">
        <div className="relative w-full">
          {hasHighlightedSlash && parsedSlash.command && (
            <div
              ref={mirrorRef}
              aria-hidden="true"
              className={`pointer-events-none absolute inset-0 max-h-[200px] min-h-[24px] overflow-hidden select-none ${COMPOSER_TEXT_CLASSES}`}
            >
              <span
                data-testid="composer-slash-highlight"
                className={`font-semibold ${parsedSlash.command.colorClass}`}
              >
                {parsedSlash.token}
              </span>
              <span className="text-[var(--text-primary)]">{parsedSlash.rawRest}</span>
              {draft.endsWith("\n") ? "\n" : null}
            </div>
          )}
          <textarea
            ref={textareaRef}
            rows={1}
            value={draft}
            data-testid="chat-input"
            aria-label="Message input"
            placeholder={
              selectedModel
                ? planMode
                  ? `Plan with ${selectedModel.displayName}... (type / for commands)`
                  : `Ask ${selectedModel.displayName}... (type / for commands)`
                : "Configure a model in Settings to start chatting..."
            }
            onChange={(event) => {
              setDraft(event.target.value);
              setMenuDismissed(false);
              setSelectedMenuIdx(0);
              resizeTextarea(event.target);
            }}
            onScroll={(event) => syncMirrorScroll(event.currentTarget)}
            onKeyDown={handleKeyDown}
            onPaste={handlePaste}
            className={`relative block max-h-[200px] min-h-[24px] resize-none overflow-y-auto bg-transparent p-0 placeholder:text-[var(--text-muted)] focus:outline-none ${COMPOSER_TEXT_CLASSES} ${
              hasHighlightedSlash
                ? "text-transparent caret-[var(--text-primary)] selection:bg-white/15"
                : "text-[var(--text-primary)]"
            }`}
          />
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 px-2.5 pt-1 pb-2.5">
        <div className="flex flex-wrap items-center gap-1">
          <input
            ref={fileInputRef}
            type="file"
            accept="image/png,image/jpeg,image/webp,image/gif"
            multiple
            className="hidden"
            onChange={(event) => {
              if (event.target.files) {
                void handleImageFiles(event.target.files);
                event.target.value = "";
              }
            }}
          />
          <button
            type="button"
            disabled={turnActive}
            data-testid="attach-image-btn"
            aria-label="Attach image"
            title="Attach image (up to 4 MiB)"
            onClick={() => fileInputRef.current?.click()}
            className="inline-flex h-7 w-7 items-center justify-center rounded-lg text-[var(--text-secondary)] transition-colors hover:bg-white/[0.05] hover:text-[var(--text-primary)] disabled:pointer-events-none disabled:opacity-45"
          >
            <ImagePlus className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>

          <ModelSwitcher disabled={turnActive} />

          {selectedModel && (
            <>
              <EffortSelector
                reasoning={selectedModel.reasoning}
                value={selectedEffort}
                onChange={setSelectedEffort}
                disabled={turnActive}
              />
              <ContextSelector
                contextTiers={selectedModel.contextTiers}
                value={selectedContextWindow}
                onChange={setSelectedContextWindow}
                disabled={turnActive}
              />
              <SpeedSelector
                speedTiers={selectedModel.speedTiers}
                value={selectedSpeedMode}
                onChange={setSelectedSpeedMode}
                disabled={turnActive}
              />
            </>
          )}

          {planMode && (
            <button
              type="button"
              disabled={turnActive}
              data-testid="active-plan-indicator"
              aria-label="Exit Plan Mode"
              title="Plan Mode active (Ctrl+Shift+P or click to exit)"
              onClick={() => setPlanMode(false)}
              className="inline-flex h-6 items-center gap-1.5 rounded-full bg-[#93c5fd]/10 px-2 text-[11px] font-medium text-[#93c5fd] transition-colors hover:bg-[#93c5fd]/15 disabled:pointer-events-none disabled:opacity-45"
            >
              <span aria-hidden="true" className="h-1.5 w-1.5 rounded-full bg-[#93c5fd]" />
              <span>Plan</span>
              <X className="h-2.5 w-2.5 opacity-75" strokeWidth={2} />
            </button>
          )}

          {activePermissionMode !== "ask" && (
            <button
              type="button"
              disabled={turnActive}
              data-testid="active-perm-indicator"
              aria-label={`Permission mode: ${activePermissionMode === "auto" ? "Auto" : "Read-only"}. Click to reset to Ask.`}
              title="Click to reset permission mode to Ask"
              onClick={() => void setActiveProjectPermissionMode("ask")}
              className={`inline-flex h-6 items-center gap-1.5 rounded-full px-2 text-[11px] font-medium transition-colors disabled:pointer-events-none disabled:opacity-45 ${
                activePermissionMode === "auto"
                  ? "bg-[#86efac]/10 text-[#86efac] hover:bg-[#86efac]/15"
                  : "bg-[#fcd34d]/10 text-[#fcd34d] hover:bg-[#fcd34d]/15"
              }`}
            >
              <span
                aria-hidden="true"
                className={`h-1.5 w-1.5 rounded-full ${
                  activePermissionMode === "auto" ? "bg-[#86efac]" : "bg-[#fcd34d]"
                }`}
              />
              <span>{activePermissionMode === "auto" ? "Auto" : "Read-only"}</span>
              <X className="h-2.5 w-2.5 opacity-75" strokeWidth={2} />
            </button>
          )}
        </div>

        <div className="flex items-center">
          {turnActive ? (
            <button
              type="button"
              data-testid="chat-stop-btn"
              aria-label="Stop generating"
              title="Stop generating"
              onClick={() => void cancelActiveTurn(activeSessionId ?? undefined)}
              className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-[#3f2226] bg-[#1a1113] px-2.5 text-xs font-medium text-[#fca5a5] transition-colors hover:border-[#692b32] hover:bg-[#241316]"
            >
              <Square className="h-3 w-3 fill-current" strokeWidth={1.5} />
              <span>Stop</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={!canSend}
              data-testid="chat-send-btn"
              aria-label="Send message"
              title="Send message (Enter)"
              onClick={() => void handleSubmit()}
              className="inline-flex h-7 w-7 items-center justify-center rounded-lg border border-[var(--text-primary)] bg-[var(--text-primary)] text-[var(--bg-primary)] transition-colors hover:bg-[#e4e4e7] disabled:pointer-events-none disabled:border-[var(--border-hairline)] disabled:bg-[var(--bg-elevated)] disabled:text-[var(--text-muted)]"
            >
              <ArrowUp className="h-3.5 w-3.5" strokeWidth={2} />
            </button>
          )}
        </div>
      </div>
    </form>
  );
}
