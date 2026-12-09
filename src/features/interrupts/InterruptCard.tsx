import { ShieldAlert } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type {
  InterruptRequest_Deserialize,
  InterruptResponse_Deserialize,
  PermissionDecisionKind,
} from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";

export interface InterruptCardProps {
  request: InterruptRequest_Deserialize;
  onResolve: (interruptId: string, response: InterruptResponse_Deserialize) => Promise<void>;
}

export function InterruptCard({ request, onResolve }: InterruptCardProps) {
  const [note, setNote] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const lastInterruptIdRef = useRef(request.interruptId);

  const permissionReq = request.kind === "permission-approval" ? request : null;

  const submitDecision = useCallback(
    async (decision: PermissionDecisionKind, grantedPrefix: string | null = null) => {
      if (!permissionReq || submitting) return;
      setSubmitting(true);
      try {
        const trimmedNote = note.trim();
        await onResolve(permissionReq.interruptId, {
          kind: "permission-decision",
          decision,
          note: trimmedNote.length > 0 ? trimmedNote : null,
          grantedPrefix,
        });
      } finally {
        setSubmitting(false);
      }
    },
    [note, onResolve, permissionReq, submitting],
  );

  useEffect(() => {
    if (lastInterruptIdRef.current !== request.interruptId) {
      lastInterruptIdRef.current = request.interruptId;
      setNote("");
      setSubmitting(false);
    }
  }, [request.interruptId]);

  useEffect(() => {
    if (!permissionReq) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing) return;
      const target = event.target as HTMLElement | null;
      const isOtherButton = target instanceof HTMLButtonElement;
      if (event.key === "Escape") {
        event.preventDefault();
        void submitDecision("deny");
      } else if (event.key === "Enter" && !event.shiftKey && !isOtherButton) {
        event.preventDefault();
        void submitDecision("allow-once");
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [permissionReq, submitDecision]);

  if (!permissionReq) {
    return null;
  }

  const suggestedPrefix = permissionReq.suggestedShellPrefix?.trim() || null;

  return (
    <section
      data-testid="interrupt-card"
      aria-label="Permission approval request"
      className="w-full rounded-xl border border-[#3f3422] bg-[var(--bg-surface)] p-4 shadow-lg"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <ShieldAlert className="h-4 w-4 text-[#fcd34d]" strokeWidth={1.5} />
          <span className="font-mono text-xs font-medium text-[var(--text-primary)]">
            {permissionReq.toolName}
          </span>
          <Badge variant="default">{permissionReq.category}</Badge>
        </div>
        <span className="font-mono text-[10px] text-[var(--text-muted)]">
          Enter to allow · Esc to deny
        </span>
      </div>

      <p className="mt-2.5 text-xs font-medium text-[var(--text-primary)]">
        {permissionReq.summary}
      </p>

      {permissionReq.detail.trim().length > 0 && (
        <pre className="mt-2 max-h-40 overflow-auto rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-primary)] px-3 py-2 font-mono text-[11px] leading-relaxed whitespace-pre-wrap break-all text-[var(--text-secondary)]">
          {permissionReq.detail}
        </pre>
      )}

      <div className="mt-3">
        <Input
          value={note}
          data-testid="interrupt-note-input"
          aria-label="Optional decision note"
          placeholder="Optional note or guidance..."
          disabled={submitting}
          onChange={(e) => setNote(e.target.value)}
          className="h-7 text-xs"
        />
      </div>

      <div className="mt-3 flex flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          data-testid="interrupt-allow-once"
          disabled={submitting}
          onClick={() => void submitDecision("allow-once")}
        >
          Allow once
        </Button>

        {permissionReq.allowProjectGrant && (
          <Button
            variant="secondary"
            size="sm"
            data-testid="interrupt-allow-project"
            disabled={submitting}
            onClick={() => void submitDecision("allow-project")}
          >
            Allow for project
          </Button>
        )}

        {suggestedPrefix && (
          <Button
            variant="secondary"
            size="sm"
            data-testid="interrupt-allow-prefix"
            disabled={submitting}
            onClick={() => void submitDecision("allow-prefix", suggestedPrefix)}
          >
            Allow prefix &ldquo;{suggestedPrefix}&rdquo;
          </Button>
        )}

        <Button
          variant="danger"
          size="sm"
          data-testid="interrupt-deny"
          disabled={submitting}
          onClick={() => void submitDecision("deny")}
          className="ml-auto"
        >
          Deny
        </Button>
      </div>
    </section>
  );
}
