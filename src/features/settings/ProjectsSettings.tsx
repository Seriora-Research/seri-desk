import {
  Archive,
  ArchiveRestore,
  Check,
  Folder,
  FolderPlus,
  Globe,
  Pencil,
  Trash2,
  X,
} from "lucide-react";
import { useState } from "react";
import type { Project } from "../../bindings/tauri";
import { Badge, Button, Input } from "../../components/ui";
import { dedupeRoots, GENERAL_PROJECT_ID } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";

interface ProjectRowProps {
  project: Project;
}

function ProjectRow({ project }: ProjectRowProps) {
  const updateProject = useAppSelector((s) => s.updateProject);
  const deleteProject = useAppSelector((s) => s.deleteProject);
  const pickFolders = useAppSelector((s) => s.pickFolders);

  const [editingName, setEditingName] = useState(false);
  const [nameDraft, setNameDraft] = useState(project.name);
  const [rootDraft, setRootDraft] = useState("");
  const [confirmingDelete, setConfirmingDelete] = useState(false);
  const [busy, setBusy] = useState(false);

  const isGeneral = project.id === GENERAL_PROJECT_ID || project.kind === "general";

  const handleSaveName = async () => {
    const trimmed = nameDraft.trim();
    if (trimmed.length === 0 || trimmed === project.name) {
      setEditingName(false);
      setNameDraft(project.name);
      return;
    }
    setBusy(true);
    const updated = await updateProject(project.id, { name: trimmed });
    setBusy(false);
    if (updated) {
      setEditingName(false);
    }
  };

  const handleAddPickedRoots = async () => {
    const picked = await pickFolders();
    if (picked.length === 0) {
      return;
    }
    setBusy(true);
    await updateProject(project.id, { roots: dedupeRoots([...project.roots, ...picked]) });
    setBusy(false);
  };

  const handleAddManualRoot = async () => {
    const trimmed = rootDraft.trim();
    if (trimmed.length === 0) {
      return;
    }
    setBusy(true);
    const updated = await updateProject(project.id, {
      roots: dedupeRoots([...project.roots, trimmed]),
    });
    setBusy(false);
    if (updated) {
      setRootDraft("");
    }
  };

  const handleRemoveRoot = async (target: string) => {
    setBusy(true);
    await updateProject(project.id, {
      roots: project.roots.filter((root) => root !== target),
    });
    setBusy(false);
  };

  const handleToggleArchive = async () => {
    setBusy(true);
    await updateProject(project.id, { archived: !project.archived });
    setBusy(false);
  };

  const handleConfirmDelete = async () => {
    setBusy(true);
    const deleted = await deleteProject(project.id);
    setBusy(false);
    if (deleted) {
      setConfirmingDelete(false);
    }
  };

  return (
    <article
      data-testid={`project-settings-row-${project.id}`}
      className="flex flex-col gap-3 py-3.5 first:pt-1 last:pb-1"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {isGeneral ? (
            <Globe className="h-4 w-4 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
          ) : (
            <Folder className="h-4 w-4 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
          )}

          {editingName ? (
            <div className="flex min-w-0 flex-1 items-center gap-1.5">
              <Input
                value={nameDraft}
                onChange={(event) => setNameDraft(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    void handleSaveName();
                  } else if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    setEditingName(false);
                    setNameDraft(project.name);
                  }
                }}
                aria-label={`Rename ${project.name}`}
                className="h-7 max-w-xs"
                autoFocus
              />
              <Button
                variant="primary"
                size="sm"
                aria-label="Save project name"
                onClick={() => void handleSaveName()}
                disabled={busy || nameDraft.trim().length === 0}
              >
                <Check className="h-3 w-3" strokeWidth={1.75} />
                <span>Save</span>
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  setEditingName(false);
                  setNameDraft(project.name);
                }}
              >
                Cancel
              </Button>
            </div>
          ) : (
            <div className="flex min-w-0 items-center gap-2">
              <span className="truncate text-[13px] font-semibold text-[var(--ds-text-primary)]">
                {project.name}
              </span>
              <Badge variant={isGeneral ? "subtle" : "default"}>
                {isGeneral ? "Default" : "Workspace"}
              </Badge>
              {project.archived && <Badge variant="muted">Archived</Badge>}
            </div>
          )}
        </div>

        {!editingName && (
          <div className="flex items-center gap-1.5">
            <Button
              variant="ghost"
              size="sm"
              aria-label={`Rename ${project.name}`}
              onClick={() => {
                setNameDraft(project.name);
                setEditingName(true);
              }}
              disabled={busy}
            >
              <Pencil className="h-3 w-3" strokeWidth={1.5} />
              <span>Rename</span>
            </Button>

            <Button
              variant="secondary"
              size="sm"
              aria-label={`${project.archived ? "Unarchive" : "Archive"} ${project.name}`}
              title={isGeneral ? "General cannot be archived" : undefined}
              disabled={isGeneral || busy}
              onClick={() => void handleToggleArchive()}
            >
              {project.archived ? (
                <>
                  <ArchiveRestore className="h-3 w-3" strokeWidth={1.5} />
                  <span>Unarchive</span>
                </>
              ) : (
                <>
                  <Archive className="h-3 w-3" strokeWidth={1.5} />
                  <span>Archive</span>
                </>
              )}
            </Button>

            {confirmingDelete ? (
              <div className="flex items-center gap-1">
                <Button
                  variant="danger"
                  size="sm"
                  aria-label={`Confirm delete ${project.name}`}
                  disabled={busy}
                  onClick={() => void handleConfirmDelete()}
                >
                  Confirm
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={busy}
                  onClick={() => setConfirmingDelete(false)}
                >
                  Cancel
                </Button>
              </div>
            ) : (
              <Button
                variant="danger"
                size="sm"
                aria-label={`Delete ${project.name}`}
                title={isGeneral ? "General cannot be deleted" : undefined}
                disabled={isGeneral || busy}
                onClick={() => setConfirmingDelete(true)}
              >
                <Trash2 className="h-3 w-3" strokeWidth={1.5} />
                <span>Delete</span>
              </Button>
            )}
          </div>
        )}
      </div>

      {isGeneral ? (
        <p className="text-xs text-[var(--ds-text-muted)]">
          Always available for general conversations. Folder roots, archiving, and deletion are
          disabled on General.
        </p>
      ) : (
        <div className="ml-1 flex flex-col gap-2 border-l border-[var(--ds-border-color)] pl-3">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
              Mounted folder roots
            </span>
            <Button
              variant="ghost"
              size="sm"
              disabled={busy}
              onClick={() => void handleAddPickedRoots()}
            >
              <FolderPlus className="h-3 w-3" strokeWidth={1.5} />
              <span>Add Folder</span>
            </Button>
          </div>

          {project.roots.length > 0 ? (
            <ul className="flex flex-wrap gap-1.5">
              {project.roots.map((root) => (
                <li
                  key={root}
                  className="flex max-w-full items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-recessed)] px-2 py-1 font-mono text-[11px] text-[var(--ds-text-secondary)]"
                >
                  <span className="truncate">{root}</span>
                  <button
                    type="button"
                    aria-label={`Remove root ${root}`}
                    disabled={busy}
                    onClick={() => void handleRemoveRoot(root)}
                    className="ds-focus-ring shrink-0 rounded-[4px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-primary)]"
                  >
                    <X className="h-3 w-3" strokeWidth={1.5} />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <p className="text-[11px] text-[var(--ds-text-muted)]">No folder roots attached.</p>
          )}

          <div className="flex items-center gap-2 pt-0.5">
            <Input
              value={rootDraft}
              onChange={(event) => setRootDraft(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  void handleAddManualRoot();
                }
              }}
              placeholder="Add folder path..."
              aria-label={`Add folder path to ${project.name}`}
              className="h-7 font-mono text-[11px]"
              disabled={busy}
            />
            <Button
              variant="secondary"
              size="sm"
              disabled={busy || rootDraft.trim().length === 0}
              onClick={() => void handleAddManualRoot()}
            >
              Add
            </Button>
          </div>
        </div>
      )}
    </article>
  );
}

export function ProjectsSettings() {
  const projects = useAppSelector((s) => s.projects);
  const includeArchived = useAppSelector((s) => s.includeArchived);
  const setIncludeArchived = useAppSelector((s) => s.setIncludeArchived);
  const setNewProjectModalOpen = useAppSelector((s) => s.setNewProjectModalOpen);
  const closeSettings = useAppSelector((s) => s.closeSettings);

  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h3 className="text-[13px] font-semibold tracking-[-0.015em] text-[var(--ds-text-primary)]">
            Local Projects
          </h3>
          <p className="mt-0.5 text-xs text-[var(--ds-text-secondary)]">
            Manage workspace folder roots, rename projects, or archive unused workspaces.
          </p>
        </div>

        <div className="flex items-center gap-3">
          <label className="flex cursor-pointer items-center gap-2 text-xs text-[var(--ds-text-secondary)]">
            <input
              type="checkbox"
              checked={includeArchived}
              onChange={(event) => void setIncludeArchived(event.target.checked)}
              data-testid="show-archived-toggle"
              className="h-3.5 w-3.5 rounded-[4px] accent-[var(--ds-accent)]"
            />
            <span>Show archived</span>
          </label>

          <Button
            variant="primary"
            size="sm"
            onClick={() => {
              closeSettings();
              setNewProjectModalOpen(true);
            }}
          >
            New Project
          </Button>
        </div>
      </div>

      <div className="divide-y divide-[var(--ds-border-color)] border-t border-[var(--ds-border-color)] pt-2">
        {projects.map((project) => (
          <ProjectRow key={project.id} project={project} />
        ))}
      </div>
    </div>
  );
}
