import { X } from "lucide-react";
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";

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

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [onClose]);

  const modal = (
    <div
      role="dialog"
      aria-modal="true"
      aria-label={title || "Artifact preview"}
      data-testid="artifact-preview-modal"
      className="fixed inset-0 z-[100] flex items-center justify-center bg-black/80 p-6 backdrop-blur-xs"
    >
      <button
        type="button"
        aria-label="Close preview backdrop"
        tabIndex={-1}
        onClick={onClose}
        className="fixed inset-0 cursor-default bg-transparent"
      />
      <div className="relative z-10 flex max-h-[90vh] max-w-[92vw] flex-col items-center gap-2">
        <div className="flex w-full items-center justify-between gap-4 px-1">
          <span className="truncate text-xs text-[#A1A1AA]">{title || "Artifact preview"}</span>
          <button
            type="button"
            data-testid="artifact-preview-close"
            aria-label="Close preview"
            onClick={onClose}
            className="inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-lg bg-white/[0.08] text-[#D4D4D8] transition-colors hover:bg-white/[0.15] hover:text-[#FAFAFA]"
          >
            <X className="h-4 w-4" strokeWidth={1.75} />
          </button>
        </div>

        {loadFailed ? (
          <div className="rounded-lg bg-[#141418] px-5 py-4 text-xs text-[#A1A1AA]">
            Could not load artifact image.
          </div>
        ) : (
          <img
            src={url}
            alt={title || "Artifact preview"}
            onError={() => setLoadFailed(true)}
            className="max-h-[82vh] max-w-[90vw] rounded-lg bg-[#0d0d10] object-contain shadow-2xl"
          />
        )}
      </div>
    </div>
  );

  return createPortal(modal, document.body);
}
