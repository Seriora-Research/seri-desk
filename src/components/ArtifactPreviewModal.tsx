import { Check, Download, X } from "lucide-react";
import { useContext, useEffect, useRef, useState } from "react";
import { AppStoreContext } from "../stores/appStore";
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
  downloadSource?: string;
  suggestedFileName?: string;
  onClose: () => void;
}

export function ArtifactPreviewModal({
  url,
  title,
  downloadSource,
  suggestedFileName,
  onClose,
}: ArtifactPreviewModalProps) {
  const store = useContext(AppStoreContext);
  const [loadFailed, setLoadFailed] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const savedTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (savedTimerRef.current !== null && typeof window !== "undefined") {
        window.clearTimeout(savedTimerRef.current);
      }
    };
  }, []);

  const effectiveSource = downloadSource ?? (isSeriArtifactUrl(url) ? url : null);
  const canDownload = Boolean(effectiveSource && store);

  const handleDownload = async () => {
    if (!effectiveSource || !store || saving) return;
    setSaving(true);
    try {
      const state = store.getState();
      const dest = await state.saveLocalFileAs(
        state.activeProjectId,
        effectiveSource,
        suggestedFileName ?? null,
      );
      if (dest) {
        setSaved(true);
        if (savedTimerRef.current !== null && typeof window !== "undefined") {
          window.clearTimeout(savedTimerRef.current);
        }
        savedTimerRef.current = window.setTimeout(() => {
          savedTimerRef.current = null;
          setSaved(false);
        }, 2000);
      }
    } catch {
      // Errors surface via store or inline state if needed.
    } finally {
      setSaving(false);
    }
  };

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
      className="flex max-h-[90vh] max-w-[92vw] flex-col items-center gap-2.5 p-3.5"
    >
      <div className="flex w-full items-center justify-between gap-4 px-1">
        <span className="truncate text-[12.5px] font-medium text-[var(--ds-text-secondary)]">
          {title || "Image preview"}
        </span>
        <div className="flex shrink-0 items-center gap-1.5">
          {canDownload && (
            <button
              type="button"
              data-testid="artifact-preview-download"
              aria-label="Download image"
              disabled={saving}
              onClick={() => void handleDownload()}
              className="ds-focus-ring inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-[7px] bg-[var(--ds-bg-recessed)] px-2.5 text-[11.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-50"
            >
              {saved ? (
                <>
                  <Check className="h-3.5 w-3.5 text-[var(--ds-success-text)]" strokeWidth={1.8} />
                  <span>Saved</span>
                </>
              ) : (
                <>
                  <Download className="h-3.5 w-3.5" strokeWidth={1.65} />
                  <span>Save</span>
                </>
              )}
            </button>
          )}
          <button
            type="button"
            data-testid="artifact-preview-close"
            aria-label="Close preview"
            onClick={onClose}
            className="ds-focus-ring inline-flex h-7 w-7 shrink-0 cursor-pointer items-center justify-center rounded-[7px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-4 w-4" strokeWidth={1.75} />
          </button>
        </div>
      </div>

      {loadFailed ? (
        <div className="rounded-[8px] bg-[var(--ds-bg-recessed)] px-5 py-4 text-xs text-[var(--ds-text-secondary)]">
          Could not load image preview.
        </div>
      ) : (
        <img
          src={url}
          alt={title || "Artifact preview"}
          onError={() => setLoadFailed(true)}
          className="ds-border max-h-[80vh] max-w-[88vw] rounded-[10px] bg-[var(--ds-bg-recessed)] object-contain"
        />
      )}
    </Modal>
  );
}
