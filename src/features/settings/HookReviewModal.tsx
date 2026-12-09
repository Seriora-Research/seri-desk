import { FileCode2, ShieldCheck, X } from "lucide-react";
import { useEffect } from "react";
import type { HookFileChangeKind, HooksTrustStatusView_Serialize } from "../../bindings/tauri";
import { Badge, Button } from "../../components/ui";

export interface HookReviewModalProps {
  hook: HooksTrustStatusView_Serialize | null;
  busy?: boolean;
  onApprove: () => void | Promise<void>;
  onClose: () => void;
}

function changeBadgeClass(kind: HookFileChangeKind): string {
  switch (kind) {
    case "added":
      return "border-[#254434] bg-[#102018] text-[#86efac]";
    case "modified":
      return "border-[#5b4b31] bg-[#1a1611] text-[#fcd34d]";
    case "removed":
      return "border-[#3f2226] bg-[#1a1113] text-[#fca5a5]";
    case "unchanged":
      return "border-[var(--border-hairline)] bg-[var(--bg-elevated)] text-[var(--text-muted)]";
  }
}

function truncateSha(sha: string | null): string {
  if (!sha) {
    return "—";
  }
  return sha.length > 12 ? `${sha.slice(0, 12)}…` : sha;
}

export function HookReviewModal({ hook, busy = false, onApprove, onClose }: HookReviewModalProps) {
  useEffect(() => {
    if (!hook) {
      return;
    }
    const handleCaptureKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", handleCaptureKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleCaptureKeyDown, true);
    };
  }, [hook, onClose]);

  if (!hook) {
    return null;
  }

  return (
    <div className="fixed inset-0 z-[60] flex items-center justify-center p-4">
      <button
        type="button"
        aria-label="Close hook review"
        tabIndex={-1}
        onClick={onClose}
        className="fixed inset-0 cursor-default bg-black/75 backdrop-blur-[2px]"
      />
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="hook-review-modal-title"
        data-testid="hook-review-modal"
        className="relative z-10 flex max-h-[85vh] w-full max-w-3xl flex-col overflow-hidden rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-primary)] shadow-2xl"
      >
        <div className="flex items-center justify-between gap-3 border-b border-[var(--border-hairline)] bg-[var(--bg-primary)] px-5 py-3.5">
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h3
                id="hook-review-modal-title"
                className="text-sm font-medium text-[var(--text-primary)]"
              >
                Audit Hook Scripts
              </h3>
              <Badge variant="default">{hook.source}</Badge>
              <Badge variant="muted" title={hook.currentAggregateSha256}>
                SHA-256: {truncateSha(hook.currentAggregateSha256)}
              </Badge>
            </div>
            <p className="mt-1 truncate font-mono text-[11px] text-[var(--text-muted)]">
              {hook.dirPath}
            </p>
          </div>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Close hook review dialog"
            onClick={onClose}
          >
            <X className="h-4 w-4" strokeWidth={1.5} />
          </Button>
        </div>

        <div className="flex-1 overflow-y-auto p-5">
          <p className="mb-4 text-xs leading-relaxed text-[var(--text-secondary)]">
            Hooks run locally during tool calls (<code className="font-mono">PreToolUse</code> /{" "}
            <code className="font-mono">PostToolUse</code>). Inspect every file below before
            approving. Any future 1-byte modification invalidates trust automatically.
          </p>

          <div className="flex flex-col gap-4">
            {hook.files.map((file) => (
              <div
                key={file.relativePath}
                data-testid={`hook-review-file-${file.relativePath}`}
                className="overflow-hidden rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)]"
              >
                <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-3 py-2">
                  <div className="flex min-w-0 items-center gap-2">
                    <FileCode2
                      className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                      strokeWidth={1.5}
                    />
                    <span className="truncate font-mono text-xs text-[var(--text-primary)]">
                      {file.relativePath}
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    <Badge className={changeBadgeClass(file.changeKind)}>{file.changeKind}</Badge>
                    {file.sha256 && (
                      <span
                        title={file.sha256}
                        className="font-mono text-[10px] text-[var(--text-muted)]"
                      >
                        {truncateSha(file.sha256)}
                      </span>
                    )}
                  </div>
                </div>

                {file.changeKind === "removed" || file.content === null ? (
                  <div className="px-3 py-2.5 font-mono text-[11px] text-[var(--text-muted)]">
                    {file.changeKind === "removed"
                      ? "File was removed since last approval."
                      : "Binary or unreadable file content."}
                  </div>
                ) : (
                  <pre className="max-h-56 overflow-auto px-3 py-2.5 font-mono text-[11px] leading-relaxed text-[var(--text-secondary)]">
                    <code>{file.content}</code>
                  </pre>
                )}
              </div>
            ))}
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-[var(--border-hairline)] bg-[var(--bg-primary)] px-5 py-3">
          <Button variant="secondary" size="sm" disabled={busy} onClick={onClose}>
            <span>Cancel</span>
          </Button>
          <Button
            variant="primary"
            size="sm"
            data-testid="hooks-approve-confirm"
            disabled={busy}
            onClick={() => void onApprove()}
          >
            <ShieldCheck className="h-3.5 w-3.5" strokeWidth={1.75} />
            <span>Trust these hooks</span>
          </Button>
        </div>
      </div>
    </div>
  );
}
