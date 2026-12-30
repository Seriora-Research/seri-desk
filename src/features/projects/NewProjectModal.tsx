import { Folder, Plus, X } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { Modal } from "../../components/ui";
import { dedupeRoots } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

function deriveNameFromPath(folderPath: string): string {
  const cleaned = folderPath.trim().replace(/[\\/]+$/, "");
  if (cleaned.length === 0) return "";
  const segments = cleaned.split(/[\\/]/).filter(Boolean);
  return segments[segments.length - 1] ?? cleaned;
}

function deriveUntitledProjectName(existingNames: readonly string[]): string {
  const used = new Set(existingNames.map((n) => n.trim().toLowerCase()));
  if (!used.has("untitled project")) {
    return "Untitled Project";
  }
  let idx = 2;
  while (used.has(`untitled project ${idx}`)) {
    idx += 1;
  }
  return `Untitled Project ${idx}`;
}

export function NewProjectModal() {
  const open = useAppSelector((s) => s.newProjectModalOpen);
  const setOpen = useAppSelector((s) => s.setNewProjectModalOpen);
  const projects = useAppSelector((s) => s.projects);
  const createProject = useAppSelector((s) => s.createProject);
  const pickFolders = useAppSelector((s) => s.pickFolders);

  const [name, setName] = useState("");
  const [nameEditedManually, setNameEditedManually] = useState(false);
  const [roots, setRoots] = useState<string[]>([]);
  const [manualRoot, setManualRoot] = useState("");
  const [showManualOptions, setShowManualOptions] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (!open) {
      setName("");
      setNameEditedManually(false);
      setRoots([]);
      setManualRoot("");
      setShowManualOptions(false);
      setSubmitting(false);
    }
  }, [open]);

  const handleClose = () => {
    if (!submitting) {
      setOpen(false);
    }
  };

  const applyAddedRoots = (incoming: readonly string[]) => {
    if (incoming.length === 0) return;
    setRoots((prev) => {
      const next = dedupeRoots([...prev, ...incoming]);
      if (!nameEditedManually && name.trim().length === 0 && next[0]) {
        const derived = deriveNameFromPath(next[0]);
        if (derived.length > 0) {
          setName(derived);
        }
      }
      return next;
    });
  };

  const handleAddManualRoot = () => {
    const trimmed = manualRoot.trim();
    if (trimmed.length === 0) return;
    applyAddedRoots([trimmed]);
    setManualRoot("");
  };

  const handlePickFolders = async () => {
    const picked = await pickFolders();
    if (picked.length > 0) {
      applyAddedRoots(picked);
    }
  };

  const finalRoots = dedupeRoots(
    manualRoot.trim().length > 0 ? [...roots, manualRoot.trim()] : roots,
  );
  const resolvedName =
    name.trim().length > 0 ? name.trim() : finalRoots[0] ? deriveNameFromPath(finalRoots[0]) : "";
  const hasContent = resolvedName.length > 0 || finalRoots.length > 0;

  const submitProject = async (projectName: string, projectRoots: string[]) => {
    if (submitting) return;
    setSubmitting(true);
    const created = await createProject({ name: projectName, roots: projectRoots });
    setSubmitting(false);
    if (created) {
      setOpen(false);
    }
  };

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    const targetName =
      resolvedName.length > 0
        ? resolvedName
        : deriveUntitledProjectName(projects.map((p) => p.name));
    await submitProject(targetName, finalRoots);
  };

  const handleSkip = async () => {
    const targetName =
      name.trim().length > 0 ? name.trim() : deriveUntitledProjectName(projects.map((p) => p.name));
    await submitProject(targetName, []);
  };

  return (
    <Modal
      open={open}
      onClose={handleClose}
      titleId="new-project-title"
      testId="new-project-modal"
      className="max-w-[448px] rounded-[14px]"
    >
      <form onSubmit={(event) => void handleSubmit(event)} className="flex flex-col px-5 pt-4 pb-4">
        <div className="flex items-center justify-between pb-3.5">
          <h2
            id="new-project-title"
            className="text-[15px] font-semibold tracking-[-0.02em] text-[var(--ds-text-primary)]"
          >
            Create Project
          </h2>
          <button
            type="button"
            aria-label="Close modal"
            onClick={handleClose}
            className="ds-focus-ring inline-flex h-7 w-7 items-center justify-center rounded-full bg-[var(--ds-bg-recessed)] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3.5 w-3.5" strokeWidth={1.75} />
          </button>
        </div>

        <div className="flex flex-col gap-2.5">
          <span className="text-[12px] font-normal text-[var(--ds-text-secondary)]">
            Select Folder(s)
          </span>

          <button
            type="button"
            data-testid="add-folder-btn"
            onClick={() => void handlePickFolders()}
            disabled={submitting}
            className="ds-focus-ring flex h-10 w-full items-center justify-center gap-2 rounded-[9px] bg-[var(--ds-bg-recessed)] text-[13px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)] disabled:opacity-50"
          >
            <Plus className="h-3.5 w-3.5 text-[var(--ds-text-secondary)]" strokeWidth={1.9} />
            <span>Add Folder</span>
          </button>

          {roots.length > 0 && (
            <ul className="flex flex-wrap gap-1.5 pt-0.5">
              {roots.map((root) => (
                <li
                  key={root}
                  className="flex max-w-full items-center gap-1.5 rounded-[7px] bg-[var(--ds-bg-recessed)] px-2.5 py-1 font-mono text-[11px] text-[var(--ds-text-secondary)]"
                >
                  <Folder
                    className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]"
                    strokeWidth={1.6}
                  />
                  <span className="truncate">{root}</span>
                  <button
                    type="button"
                    aria-label={`Remove ${root}`}
                    onClick={() => setRoots((prev) => prev.filter((item) => item !== root))}
                    className="shrink-0 text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                  >
                    <X className="h-3 w-3" strokeWidth={1.6} />
                  </button>
                </li>
              ))}
            </ul>
          )}

          {(roots.length > 0 || showManualOptions) && (
            <div className="flex flex-col gap-2 pt-1">
              <input
                id="new-project-name"
                type="text"
                data-testid="project-name-input"
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                  setNameEditedManually(true);
                }}
                placeholder="Project name"
                aria-label="Project name"
                className="ds-input h-9 w-full px-3 text-[13px]"
              />
              {showManualOptions && (
                <div className="flex items-center gap-1.5">
                  <input
                    type="text"
                    value={manualRoot}
                    onChange={(event) => setManualRoot(event.target.value)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        handleAddManualRoot();
                      }
                    }}
                    placeholder="Paste folder path..."
                    aria-label="Manual folder path"
                    className="ds-input h-8 flex-1 px-2.5 font-mono text-[11.5px]"
                  />
                  <button
                    type="button"
                    onClick={handleAddManualRoot}
                    disabled={manualRoot.trim().length === 0}
                    className="ds-focus-ring h-8 rounded-[6px] bg-[var(--ds-bg-recessed)] px-3 text-[12px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-40"
                  >
                    Add
                  </button>
                </div>
              )}
            </div>
          )}
        </div>

        <div className="mt-4 flex items-center justify-between gap-2">
          <button
            type="button"
            data-testid="new-project-manual-toggle"
            onClick={() => setShowManualOptions((prev) => !prev)}
            className="ds-focus-ring rounded-[6px] px-1.5 py-1 text-[11.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-secondary)]"
          >
            {showManualOptions ? "Hide manual path" : "Enter name or path"}
          </button>

          <div className="flex items-center gap-2">
            {!hasContent ? (
              <button
                type="button"
                data-testid="new-project-skip"
                disabled={submitting}
                onClick={() => void handleSkip()}
                className="ds-focus-ring h-8 rounded-full bg-[var(--ds-bg-recessed)] px-3.5 text-[12.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-50"
              >
                {submitting ? "Creating..." : "Skip"}
              </button>
            ) : (
              <button
                type="submit"
                data-testid="create-project-submit"
                disabled={submitting}
                className="ds-focus-ring h-8 rounded-full bg-[var(--ds-bg-inverted)] px-4 text-[12.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-50"
              >
                {submitting ? "Creating..." : "Create"}
              </button>
            )}
          </div>
        </div>
      </form>
    </Modal>
  );
}
