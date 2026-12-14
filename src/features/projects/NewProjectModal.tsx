import { FolderPlus, X } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { Button, Input, Modal } from "../../components/ui";
import { dedupeRoots } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

export function NewProjectModal() {
  const open = useAppSelector((s) => s.newProjectModalOpen);
  const setOpen = useAppSelector((s) => s.setNewProjectModalOpen);
  const createProject = useAppSelector((s) => s.createProject);
  const pickFolders = useAppSelector((s) => s.pickFolders);

  const [name, setName] = useState("");
  const [roots, setRoots] = useState<string[]>([]);
  const [manualRoot, setManualRoot] = useState("");
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (!open) {
      setName("");
      setRoots([]);
      setManualRoot("");
      setSubmitting(false);
    }
  }, [open]);

  const handleClose = () => {
    if (!submitting) {
      setOpen(false);
    }
  };

  const handleAddManualRoot = () => {
    const trimmed = manualRoot.trim();
    if (trimmed.length === 0) {
      return;
    }
    setRoots((prev) => dedupeRoots([...prev, trimmed]));
    setManualRoot("");
  };

  const handlePickFolders = async () => {
    const picked = await pickFolders();
    if (picked.length > 0) {
      setRoots((prev) => dedupeRoots([...prev, ...picked]));
    }
  };

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault();
    const trimmedName = name.trim();
    if (trimmedName.length === 0 || submitting) {
      return;
    }
    const finalRoots = dedupeRoots(manualRoot.trim().length > 0 ? [...roots, manualRoot] : roots);
    setSubmitting(true);
    const created = await createProject({ name: trimmedName, roots: finalRoots });
    setSubmitting(false);
    if (created) {
      setOpen(false);
    }
  };

  return (
    <Modal
      open={open}
      onClose={handleClose}
      titleId="new-project-title"
      testId="new-project-modal"
      className="max-w-lg"
    >
      <form onSubmit={(event) => void handleSubmit(event)} className="flex flex-col">
        <div className="flex items-start justify-between px-5 pt-5 pb-3">
          <div>
            <h2
              id="new-project-title"
              className="text-[14px] font-medium tracking-[-0.02em] text-[var(--ds-text-primary)]"
            >
              New Project
            </h2>
            <p className="mt-0.5 text-xs text-[var(--ds-text-muted)]">
              Attach one or more local workspace folders.
            </p>
          </div>
          <Button variant="ghost" size="icon" aria-label="Close modal" onClick={handleClose}>
            <X className="h-4 w-4" strokeWidth={1.5} />
          </Button>
        </div>

        <div className="flex flex-col gap-4 px-5 py-2">
          <Input
            id="new-project-name"
            label="Project name"
            data-testid="project-name-input"
            value={name}
            onChange={(event) => setName(event.target.value)}
            placeholder="e.g. seri-desk"
            autoFocus
          />

          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between">
              <span className="text-xs font-normal text-[var(--ds-text-secondary)]">
                Workspace folders
              </span>
              <Button variant="ghost" size="sm" onClick={() => void handlePickFolders()}>
                <FolderPlus className="h-3.5 w-3.5" strokeWidth={1.5} />
                <span>Add Folder</span>
              </Button>
            </div>

            <div className="flex items-center gap-2">
              <Input
                value={manualRoot}
                onChange={(event) => setManualRoot(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    handleAddManualRoot();
                  }
                }}
                placeholder="Paste or type a folder path..."
                aria-label="Manual folder path"
                className="font-mono text-[11px]"
              />
              <Button
                variant="secondary"
                size="sm"
                onClick={handleAddManualRoot}
                disabled={manualRoot.trim().length === 0}
                className="h-8 px-3"
              >
                Add
              </Button>
            </div>

            {roots.length > 0 ? (
              <ul className="flex flex-wrap gap-1.5 pt-1">
                {roots.map((root) => (
                  <li
                    key={root}
                    className="flex max-w-full items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-1 font-mono text-[11px] text-[var(--ds-text-secondary)]"
                  >
                    <span className="truncate">{root}</span>
                    <button
                      type="button"
                      aria-label={`Remove ${root}`}
                      onClick={() => setRoots((prev) => prev.filter((item) => item !== root))}
                      className="shrink-0 text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                    >
                      <X className="h-3 w-3" strokeWidth={1.5} />
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="text-[11px] text-[var(--ds-text-muted)]">
                No folders selected yet. You can add or edit roots later in Settings.
              </p>
            )}
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 px-5 pt-4 pb-5">
          <Button variant="ghost" size="sm" onClick={handleClose} disabled={submitting}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            size="sm"
            data-testid="create-project-submit"
            disabled={name.trim().length === 0 || submitting}
          >
            {submitting ? "Creating..." : "Create Project"}
          </Button>
        </div>
      </form>
    </Modal>
  );
}
