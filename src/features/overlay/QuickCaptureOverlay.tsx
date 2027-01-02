import { ArrowUp, ClipboardPaste, Command, Server, Sparkles, X } from "lucide-react";
import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { useAppSelector } from "../../stores/appStore";
import { ComposerEnvironmentBar } from "../chat/ComposerEnvironmentBar";

export function QuickCaptureOverlay() {
  const open = useAppSelector((s) => s.quickOverlayOpen);
  const setQuickOverlayOpen = useAppSelector((s) => s.setQuickOverlayOpen);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const envView = useAppSelector(
    (s) => s.executionEnvironmentsByProject[s.activeProjectId] ?? null,
  );
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const setConversationExecutionTarget = useAppSelector((s) => s.setConversationExecutionTarget);
  const sendMessage = useAppSelector((s) => s.sendMessage);
  const queueComposerDraftText = useAppSelector((s) => s.queueComposerDraftText);
  const setActiveMainView = useAppSelector((s) => s.setActiveMainView);

  const [prompt, setPrompt] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [clipboardNotice, setClipboardNotice] = useState<string | null>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  const alwaysOnHost = useMemo(
    () =>
      envView?.environments.find(
        (env) => !env.isLocal && env.role === "always-on-host" && env.online,
      ) ?? null,
    [envView],
  );

  useEffect(() => {
    if (!open) return;
    setClipboardNotice(null);
    const id = window.requestAnimationFrame(() => {
      textareaRef.current?.focus();
    });
    const handleKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setQuickOverlayOpen(false);
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.cancelAnimationFrame(id);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [open, setQuickOverlayOpen]);

  if (!open) {
    return null;
  }

  const handlePasteClipboard = async () => {
    if (typeof navigator === "undefined" || !navigator.clipboard?.readText) {
      setClipboardNotice("Clipboard read unavailable.");
      return;
    }
    try {
      const text = (await navigator.clipboard.readText()).trim();
      if (!text) {
        setClipboardNotice("Clipboard is empty.");
        return;
      }
      setPrompt((prev) => (prev.trim() ? `${prev.trim()}\n\n${text}` : text));
      setClipboardNotice("Attached clipboard text.");
      textareaRef.current?.focus();
    } catch {
      setClipboardNotice("Clipboard access denied.");
    }
  };

  const dispatchPrompt = async (preferHost24x7: boolean) => {
    const trimmed = prompt.trim();
    if (!trimmed || submitting) return;
    setSubmitting(true);
    try {
      if (preferHost24x7 && alwaysOnHost) {
        await setConversationExecutionTarget(alwaysOnHost.deviceId, alwaysOnHost.name);
      }
      setActiveMainView("chat");
      if (selectedModel) {
        await sendMessage(trimmed);
      } else {
        queueComposerDraftText(trimmed);
      }
      setPrompt("");
      setQuickOverlayOpen(false);
    } finally {
      setSubmitting(false);
    }
  };

  const handleTextareaKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      void dispatchPrompt(true);
      return;
    }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      void dispatchPrompt(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="Quick Capture Overlay"
      data-testid="quick-capture-overlay"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          setQuickOverlayOpen(false);
        }
      }}
      className="fixed inset-0 z-50 flex items-start justify-center bg-[var(--ds-backdrop)] px-4 pt-[14vh] backdrop-blur-[2px]"
    >
      <div className="ds-menu ds-animate-popover flex w-full max-w-[620px] flex-col rounded-[16px] bg-[var(--ds-bg-elevated)] p-3.5 shadow-2xl">
        <div className="mb-2 flex items-center justify-between gap-2 px-0.5">
          <div className="flex items-center gap-1.5 text-[11.5px] font-medium text-[var(--ds-text-muted)]">
            <Sparkles className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={1.7} />
            <span>Quick Capture</span>
            <span className="rounded bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[10px]">
              Pull-on-invoke
            </span>
          </div>
          <button
            type="button"
            aria-label="Close quick capture"
            data-testid="quick-capture-close-btn"
            onClick={() => setQuickOverlayOpen(false)}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>

        <ComposerEnvironmentBar disabled={submitting} />

        <div className="rounded-[12px] bg-[var(--ds-bg-recessed)] p-2.5">
          <textarea
            ref={textareaRef}
            rows={3}
            value={prompt}
            data-testid="quick-capture-input"
            placeholder="Capture a quick task for this computer or a linked 24/7 host…"
            onChange={(e) => setPrompt(e.target.value)}
            onKeyDown={handleTextareaKeyDown}
            className="w-full resize-none bg-transparent text-[14px] leading-relaxed text-[var(--ds-text-primary)] placeholder:text-[var(--ds-text-muted)] focus:outline-none"
          />

          <div className="mt-2 flex flex-wrap items-center justify-between gap-2 border-t border-[var(--ds-border-color)] pt-2">
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                data-testid="quick-capture-paste-btn"
                onClick={() => void handlePasteClipboard()}
                className="ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-[7px] bg-[var(--ds-bg-elevated)] px-2 text-[11.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              >
                <ClipboardPaste className="h-3.5 w-3.5" strokeWidth={1.6} />
                <span>Paste clipboard</span>
              </button>
              {clipboardNotice && (
                <span className="text-[11px] text-[var(--ds-text-muted)]">{clipboardNotice}</span>
              )}
              {!clipboardNotice && activeProjectId && (
                <span className="hidden items-center gap-1 text-[10.5px] text-[var(--ds-text-muted)] sm:inline-flex">
                  <Command className="h-3 w-3" strokeWidth={1.5} />
                  <span>Enter local · Ctrl+Enter host</span>
                </span>
              )}
            </div>

            <div className="flex items-center gap-1.5">
              {alwaysOnHost && (
                <button
                  type="button"
                  disabled={!prompt.trim() || submitting}
                  data-testid="quick-capture-send-host-btn"
                  onClick={() => void dispatchPrompt(true)}
                  className="ds-focus-ring inline-flex h-7 items-center gap-1.5 rounded-[7px] bg-[var(--ds-bg-elevated)] px-2.5 text-[11.5px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)] disabled:opacity-45"
                >
                  <Server className="h-3.5 w-3.5 text-[var(--ds-accent)]" strokeWidth={1.6} />
                  <span>Send to {alwaysOnHost.name}</span>
                </button>
              )}
              <button
                type="button"
                disabled={!prompt.trim() || submitting}
                data-testid="quick-capture-send-btn"
                onClick={() => void dispatchPrompt(false)}
                className="ds-focus-ring inline-flex h-7 items-center gap-1 rounded-[7px] bg-[var(--ds-bg-inverted)] px-2.5 text-[11.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
              >
                <span>Dispatch</span>
                <ArrowUp className="h-3.5 w-3.5" strokeWidth={1.8} />
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
