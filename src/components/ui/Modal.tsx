import { type ReactNode, useEffect } from "react";
import { createPortal } from "react-dom";

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  titleId?: string;
  ariaLabel?: string;
  testId?: string;
  className?: string;
  positionClassName?: string;
  containerClassName?: string;
  zIndexClass?: string;
  backdropLabel?: string;
  portal?: boolean;
  captureEscape?: boolean;
  fitContent?: boolean;
  children: ReactNode;
}

export function Modal({
  open,
  onClose,
  titleId,
  ariaLabel,
  testId,
  className = "max-w-lg",
  positionClassName = "inset-0 p-4",
  containerClassName = "",
  zIndexClass = "z-50",
  backdropLabel = "Close dialog",
  portal = false,
  captureEscape = false,
  fitContent = false,
  children,
}: ModalProps) {
  useEffect(() => {
    if (!open) {
      return;
    }
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) {
        if (captureEscape) {
          event.preventDefault();
        }
        event.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown, captureEscape);
    return () => {
      window.removeEventListener("keydown", handleKeyDown, captureEscape);
    };
  }, [open, onClose, captureEscape]);

  if (!open) {
    return null;
  }

  const content = (
    <div
      className={`fixed ${positionClassName} ${zIndexClass} flex items-center justify-center ${containerClassName}`}
    >
      <button
        type="button"
        aria-label={backdropLabel}
        tabIndex={-1}
        onClick={onClose}
        className="fixed inset-0 cursor-default bg-[var(--ds-backdrop)]"
      />
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-label={ariaLabel}
        data-testid={testId}
        className={`ds-modal ds-animate-modal relative z-10 ${fitContent ? "w-fit" : "w-full"} overflow-hidden rounded-[12px] bg-[var(--ds-bg-elevated)] text-[var(--ds-text-primary)] ${className}`}
      >
        {children}
      </div>
    </div>
  );

  if (portal && typeof document !== "undefined") {
    return createPortal(content, document.body);
  }
  return content;
}
