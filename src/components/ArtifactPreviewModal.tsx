import { X } from "lucide-react";
import { useState } from "react";
import { Modal } from "./ui";

const SERI_ARTIFACT_PREFIXES = [
  "seri-artifact://",
  "http://seri-artifact.localhost/",
  "https://seri-artifact.localhost/",
] as const;

export function isSeriArtifactUrl(url: string | null | undefined): boolean {
  if (!url) return false;
  const trimmed = url.trim().toLowerCase();
  return SERI_ARTIFACT_PREFIXES.some((prefix) => trimmed.startsWith(prefix));
}

export interface ArtifactPreviewModalProps {
  url: string;
  title?: string;
  onClose: () => void;
}

export function ArtifactPreviewModal({ url, title, onClose }: ArtifactPreviewModalProps) {
  const [loadFailed, setLoadFailed] = useState(false);

  return (
    <Modal
      open
      onClose={onClose}
      ariaLabel={title || "Artifact preview"}
      testId="artifact-preview-modal"
      zIndexClass="z-[100]"
      backdropLabel="Close preview backdrop"
      containerClassName="p-6"
      portal
      fitContent
      className="flex max-h-[90vh] max-w-[92vw] flex-col items-center gap-2 p-3"
    >
      <div className="flex w-full items-center justify-between gap-4 px-1">
        <span className="truncate text-xs text-[var(--ds-text-secondary)]">
          {title || "Artifact preview"}
        </span>
        <button
          type="button"
          data-testid="artifact-preview-close"
          aria-label="Close preview"
          onClick={onClose}
          className="ds-focus-ring inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-[6px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <X className="h-4 w-4" strokeWidth={1.75} />
        </button>
      </div>

      {loadFailed ? (
        <div className="rounded-[6px] bg-[var(--ds-bg-recessed)] px-5 py-4 text-xs text-[var(--ds-text-secondary)]">
          Could not load artifact image.
        </div>
      ) : (
        <img
          src={url}
          alt={title || "Artifact preview"}
          onError={() => setLoadFailed(true)}
          className="ds-border max-h-[82vh] max-w-[90vw] rounded-[6px] bg-[var(--ds-bg-recessed)] object-contain"
        />
      )}
    </Modal>
  );
}
