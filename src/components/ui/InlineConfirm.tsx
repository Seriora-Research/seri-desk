import { AlertTriangle } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Button } from "./Button";

type InlineConfirmPhase = "idle" | "armed" | "submitting";

export interface InlineConfirmProps {
  warning?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  confirmAriaLabel?: string;
  confirmTestId?: string;
  cancelTestId?: string;
  disabled?: boolean;
  busy?: boolean;
  resetKey?: string | number | null;
  onConfirm: () => void | Promise<void>;
  children: (ctx: { arm: () => void; disabled: boolean }) => ReactNode;
}

export function InlineConfirm({
  warning,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  confirmAriaLabel,
  confirmTestId,
  cancelTestId,
  disabled = false,
  busy = false,
  resetKey,
  onConfirm,
  children,
}: InlineConfirmProps) {
  const [phase, setPhase] = useState<InlineConfirmPhase>("idle");
  const mountedRef = useRef(true);
  const submittingRef = useRef(false);
  const confirmButtonRef = useRef<HTMLButtonElement>(null);
  const prevResetKeyRef = useRef(resetKey);

  const isBusy = Boolean(busy) || phase === "submitting";
  const isDisabled = Boolean(disabled) || isBusy;

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (prevResetKeyRef.current !== resetKey) {
      prevResetKeyRef.current = resetKey;
      submittingRef.current = false;
      setPhase("idle");
    }
  }, [resetKey]);

  useEffect(() => {
    if (phase !== "armed") {
      return;
    }
    confirmButtonRef.current?.focus();
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        setPhase("idle");
      }
    };
    window.addEventListener("keydown", handleKeyDown, true);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, true);
    };
  }, [phase]);

  const arm = () => {
    if (!isDisabled) {
      setPhase("armed");
    }
  };

  const handleCancel = () => {
    if (!isBusy) {
      setPhase("idle");
    }
  };

  const handleConfirm = async () => {
    if (isBusy || submittingRef.current) {
      return;
    }
    submittingRef.current = true;
    setPhase("submitting");
    try {
      await onConfirm();
    } finally {
      submittingRef.current = false;
      if (mountedRef.current) {
        setPhase("idle");
      }
    }
  };

  if (phase === "idle") {
    return <>{children({ arm, disabled: isDisabled })}</>;
  }

  return (
    <fieldset
      aria-label={warning ?? "Confirm action"}
      className="m-0 inline-flex min-w-0 flex-wrap items-center justify-end gap-1.5 rounded-[6px] border-0 bg-[var(--ds-danger-bg)] px-2 py-0.5"
    >
      {warning && (
        <span className="inline-flex items-center gap-1 text-[11px] font-medium text-[var(--ds-danger-text)]">
          <AlertTriangle className="h-3 w-3 shrink-0" strokeWidth={1.75} />
          <span>{warning}</span>
        </span>
      )}
      <Button
        variant="ghost"
        size="sm"
        className="h-6 px-2 text-[11px]"
        data-testid={cancelTestId}
        disabled={isBusy}
        onClick={handleCancel}
      >
        {cancelLabel}
      </Button>
      <button
        ref={confirmButtonRef}
        type="button"
        data-testid={confirmTestId}
        aria-label={confirmAriaLabel}
        disabled={isBusy}
        onClick={() => void handleConfirm()}
        className="ds-focus-ring inline-flex h-6 shrink-0 items-center rounded-[5px] bg-[var(--ds-status-red)] px-2.5 text-[11px] font-medium text-white transition-opacity hover:opacity-90 disabled:pointer-events-none disabled:opacity-45"
      >
        {confirmLabel}
      </button>
    </fieldset>
  );
}
