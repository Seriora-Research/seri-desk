import { X } from "lucide-react";
import { type ReactNode, useCallback, useEffect, useId, useRef, useState } from "react";
import { Button } from "./Button";
import { Modal } from "./Modal";

type ConfirmPhase = "idle" | "submitting";
export type ConfirmTone = "danger" | "primary";

export interface ConfirmDialogProps {
  open: boolean;
  title: string;
  description: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  confirmAriaLabel?: string;
  tone?: ConfirmTone;
  busy?: boolean;
  testId?: string;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
}

export function ConfirmDialog({
  open,
  title,
  description,
  confirmLabel = "Confirm",
  cancelLabel = "Cancel",
  confirmAriaLabel,
  tone = "danger",
  busy = false,
  testId = "confirm-dialog",
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const titleId = useId();
  const [phase, setPhase] = useState<ConfirmPhase>("idle");
  const mountedRef = useRef(true);
  const submittingRef = useRef(false);
  const footerRef = useRef<HTMLDivElement>(null);

  const isBusy = Boolean(busy) || phase === "submitting";

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  useEffect(() => {
    if (!open) {
      submittingRef.current = false;
      setPhase("idle");
      return;
    }
    footerRef.current
      ?.querySelector<HTMLButtonElement>('[data-testid="confirm-dialog-confirm"]')
      ?.focus();
  }, [open]);

  const handleDismiss = useCallback(() => {
    if (!isBusy) {
      onCancel();
    }
  }, [isBusy, onCancel]);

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

  return (
    <Modal
      open={open}
      onClose={handleDismiss}
      titleId={titleId}
      testId={testId}
      portal
      captureEscape
      zIndexClass="z-[60]"
      className="max-w-[440px]"
    >
      <div className="flex flex-col">
        <div className="flex items-center justify-between gap-3 px-5 pt-5 pb-2.5">
          <h2
            id={titleId}
            className="text-[15px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]"
          >
            {title}
          </h2>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Close dialog"
            disabled={isBusy}
            onClick={handleDismiss}
          >
            <X className="h-4 w-4" strokeWidth={1.5} />
          </Button>
        </div>

        <div className="px-5 py-1.5 text-[13px] leading-relaxed text-[var(--ds-text-secondary)]">
          {description}
        </div>

        <div ref={footerRef} className="flex items-center justify-end gap-2 px-5 pt-4 pb-5">
          <Button
            variant="secondary"
            size="md"
            data-testid="confirm-dialog-cancel"
            disabled={isBusy}
            onClick={handleDismiss}
          >
            {cancelLabel}
          </Button>
          {tone === "primary" ? (
            <Button
              variant="primary"
              size="md"
              data-testid="confirm-dialog-confirm"
              aria-label={confirmAriaLabel}
              disabled={isBusy}
              onClick={() => void handleConfirm()}
            >
              {confirmLabel}
            </Button>
          ) : (
            <button
              type="button"
              data-testid="confirm-dialog-confirm"
              aria-label={confirmAriaLabel}
              disabled={isBusy}
              onClick={() => void handleConfirm()}
              className="ds-focus-ring inline-flex h-8 shrink-0 items-center justify-center gap-1.5 rounded-[6px] bg-[var(--ds-status-red)] px-3 text-xs font-medium text-white transition-opacity hover:opacity-90 disabled:pointer-events-none disabled:opacity-45"
            >
              {confirmLabel}
            </button>
          )}
        </div>
      </div>
    </Modal>
  );
}
