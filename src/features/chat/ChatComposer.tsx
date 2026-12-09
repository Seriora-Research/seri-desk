import { ArrowUp, ImagePlus, Square, X } from "lucide-react";
import {
  type ClipboardEvent,
  type DragEvent,
  type KeyboardEvent,
  useEffect,
  useRef,
  useState,
} from "react";
import type { AttachedImageView } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import { MAX_IMAGE_BYTES } from "./chatModels";
import { EffortSelector } from "./EffortSelector";
import { ModelSwitcher } from "./ModelSwitcher";

export function ChatComposer() {
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const streamingBySession = useAppSelector((s) => s.streamingBySession);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedEffort = useAppSelector((s) => s.selectedEffort);

  const setSelectedEffort = useAppSelector((s) => s.setSelectedEffort);
  const createSession = useAppSelector((s) => s.createSession);
  const sendMessage = useAppSelector((s) => s.sendMessage);
  const cancelActiveTurn = useAppSelector((s) => s.cancelActiveTurn);
  const attachImage = useAppSelector((s) => s.attachImage);

  const [draft, setDraft] = useState("");
  const [attachments, setAttachments] = useState<AttachedImageView[]>([]);
  const [attachmentError, setAttachmentError] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);

  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const lastSessionIdRef = useRef<string | null>(activeSessionId);

  const turnActive = activeSessionId
    ? Boolean(streamingBySession[activeSessionId]?.turnActive)
    : false;

  const resizeTextarea = (el: HTMLTextAreaElement | null) => {
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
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

  const handleSubmit = async () => {
    if (turnActive) return;
    const trimmed = draft.trim();
    if (trimmed.length === 0 && attachments.length === 0) return;

    const currentAttachments = attachments;
    const shas = currentAttachments.map((a) => a.sha256);
    setDraft("");
    if (textareaRef.current) {
      textareaRef.current.style.height = "auto";
    }
    setAttachments([]);
    setAttachmentError(null);
    await sendMessage(trimmed, shas, currentAttachments);
  };

  const handleKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && !event.shiftKey && !event.nativeEvent.isComposing) {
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

  const canSend =
    !turnActive && selectedModel !== null && (draft.trim().length > 0 || attachments.length > 0);

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        void handleSubmit();
      }}
      onDragOver={handleDragOver}
      onDragLeave={handleDragLeave}
      onDrop={handleDrop}
      className={`rounded-xl border bg-[var(--bg-surface)] transition-colors ${
        dragging
          ? "border-[#71717a] bg-[var(--bg-elevated)]"
          : "border-[var(--border-hairline)] focus-within:border-[#3a3a44]"
      }`}
    >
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
        <textarea
          ref={textareaRef}
          rows={1}
          value={draft}
          data-testid="chat-input"
          aria-label="Message input"
          placeholder={
            selectedModel
              ? `Ask ${selectedModel.displayName}...`
              : "Configure a model in Settings to start chatting..."
          }
          onChange={(event) => {
            setDraft(event.target.value);
            resizeTextarea(event.target);
          }}
          onKeyDown={handleKeyDown}
          onPaste={handlePaste}
          className="max-h-[200px] min-h-[24px] w-full resize-none bg-transparent text-[14px] leading-relaxed text-[var(--text-primary)] placeholder:text-[var(--text-muted)] focus:outline-none"
        />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 px-2.5 pb-2.5 pt-1">
        <div className="flex flex-wrap items-center gap-1.5">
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
            className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-transparent text-[var(--text-secondary)] transition-colors hover:border-[var(--border-hairline)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)] disabled:pointer-events-none disabled:opacity-45"
          >
            <ImagePlus className="h-3.5 w-3.5" strokeWidth={1.5} />
          </button>

          <ModelSwitcher disabled={turnActive} />

          {selectedModel && (
            <EffortSelector
              reasoning={selectedModel.reasoning}
              value={selectedEffort}
              onChange={setSelectedEffort}
              disabled={turnActive}
            />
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
              className="inline-flex h-7 items-center gap-1.5 rounded-md border border-[#3f2226] bg-[#1a1113] px-2.5 text-xs font-medium text-[#fca5a5] transition-colors hover:border-[#692b32] hover:bg-[#241316]"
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
              className="inline-flex h-7 w-7 items-center justify-center rounded-md border border-[var(--text-primary)] bg-[var(--text-primary)] text-[var(--bg-primary)] transition-colors hover:bg-[#e4e4e7] disabled:pointer-events-none disabled:border-[var(--border-hairline)] disabled:bg-[var(--bg-elevated)] disabled:text-[var(--text-muted)]"
            >
              <ArrowUp className="h-3.5 w-3.5" strokeWidth={2} />
            </button>
          )}
        </div>
      </div>
    </form>
  );
}
