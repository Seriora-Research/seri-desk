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
import { useMemo, useState } from "react";
import type { Project } from "../../bindings/tauri";
import { Badge, Button, InfoTooltip, InlineConfirm, Input } from "../../components/ui";
import { dedupeRoots, GENERAL_PROJECT_ID } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { catalogModelKey } from "../arena/arenaModels";
import { SearchableModelPicker } from "../arena/SearchableModelPicker";
import { getAvailableCatalogModels, getVisibleCatalogModels } from "../chat/chatModels";

interface ProjectRowProps {
  project: Project;
}

function ProjectRow({ project }: ProjectRowProps) {
  const updateProject = useAppSelector((s) => s.updateProject);
  const bindProjectLocalRoots = useAppSelector((s) => s.bindProjectLocalRoots);
  const deleteProject = useAppSelector((s) => s.deleteProject);
  const pickFolders = useAppSelector((s) => s.pickFolders);
  const catalogModels = useAppSelector((s) => s.catalogModels);
  const modelVisibility = useAppSelector((s) => s.modelVisibility);
  const providerStatuses = useAppSelector((s) => s.providerStatuses);
  const subscriptionsOverview = useAppSelector((s) => s.subscriptionsOverview);
  const credentialAccounts = useAppSelector((s) => s.credentialAccounts);
  const localDiscoveries = useAppSelector((s) => s.localDiscoveries);

  const [editingName, setEditingName] = useState(false);
  const [nameDraft, setNameDraft] = useState(project.name);
  const [manualPathOpen, setManualPathOpen] = useState(false);
  const [rootDraft, setRootDraft] = useState("");
  const [busy, setBusy] = useState(false);

  const isGeneral = project.id === GENERAL_PROJECT_ID || project.kind === "general";

  const availableModels = useMemo(() => {
    const avail = getAvailableCatalogModels(
      catalogModels,
      providerStatuses,
      subscriptionsOverview,
      credentialAccounts,
      localDiscoveries,
    );
    const visible = getVisibleCatalogModels(avail, modelVisibility);
    return visible.length > 0 ? visible : avail;
  }, [
    catalogModels,
    credentialAccounts,
    localDiscoveries,
    modelVisibility,
    providerStatuses,
    subscriptionsOverview,
  ]);

  const defaultRouteValue = useMemo(() => {
    const def = project.defaultRoute;
    if (!def) return "";
    const matched = availableModels.find(
      (m) =>
        m.providerId === def.providerId &&
        m.modelId === def.modelId &&
        m.credentialKind === def.credentialKind &&
        (m.credentialId ?? null) === (def.credentialId ?? null),
    );
    return matched ? catalogModelKey(matched) : "";
  }, [availableModels, project.defaultRoute]);

  const handleDefaultRouteChange = async (nextKey: string) => {
    setBusy(true);
    try {
      if (!nextKey) {
        await updateProject(project.id, { defaultRoute: null });
        return;
      }
      const chosen = availableModels.find((m) => catalogModelKey(m) === nextKey);
      if (!chosen) return;
      await updateProject(project.id, {
        defaultRoute: {
          providerId: chosen.providerId,
          modelId: chosen.modelId,
          credentialKind: chosen.credentialKind,
          credentialId: chosen.credentialId ?? null,
          reasoningEffort: null,
        },
      });
    } finally {
      setBusy(false);
    }
  };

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
    try {
      await bindProjectLocalRoots(project.id, dedupeRoots([...project.roots, ...picked]));
    } finally {
      setBusy(false);
    }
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
    try {
      await deleteProject(project.id);
    } finally {
      setBusy(false);
    }
  };

  return (
    <article
      data-testid={`project-settings-row-${project.id}`}
      className="flex flex-col gap-3 rounded-[12px] bg-[var(--ds-bg-surface)] p-4"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-[180px] flex-1 items-center gap-2">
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
              {isGeneral && (
                <InfoTooltip
                  label="General workspace"
                  text="Always available for general conversations. Folder roots, archiving, and deletion are disabled."
                />
              )}
              {project.archived && <Badge variant="muted">Archived</Badge>}
            </div>
          )}
        </div>

        {!editingName && (
          <div className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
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

            <InlineConfirm
              warning="Deletes project and its chats."
              confirmLabel="Confirm"
              confirmAriaLabel={`Confirm delete ${project.name}`}
              confirmTestId={`confirm-delete-project-${project.id}`}
              disabled={isGeneral}
              busy={busy}
              onConfirm={handleConfirmDelete}
            >
              {({ arm, disabled }) => (
                <Button
                  variant="danger"
                  size="sm"
                  aria-label={`Delete ${project.name}`}
                  title={isGeneral ? "General cannot be deleted" : undefined}
                  disabled={disabled}
                  onClick={arm}
                >
                  <Trash2 className="h-3 w-3" strokeWidth={1.5} />
                  <span>Delete</span>
                </Button>
              )}
            </InlineConfirm>
          </div>
        )}
      </div>

      <div className="flex flex-col gap-1.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
            Default model &amp; account
          </span>
          <span className="text-[10.5px] text-[var(--ds-text-muted)]">
            Inherited by new conversations &amp; sub-threads
          </span>
        </div>
        <SearchableModelPicker
          models={availableModels}
          value={defaultRouteValue}
          onChange={(nextKey) => void handleDefaultRouteChange(nextKey)}
          allowAutoOption={{
            label: "App default",
            subtitle: "Use the active global model selection",
          }}
          ariaLabel={`Default model and account for ${project.name}`}
          testId={`project-default-route-picker-${project.id}`}
          triggerClassName="bg-[var(--ds-bg-recessed)] border-0 hover:bg-[var(--ds-bg-hover)]"
        />
      </div>

      {!isGeneral && (
        <div className="flex flex-col gap-2 pt-1">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] font-medium text-[var(--ds-text-secondary)]">
              Local folder on this computer
            </span>
            <Button
              variant="secondary"
              size="sm"
              data-testid={`project-choose-folder-${project.id}`}
              disabled={busy}
              onClick={() => void handleAddPickedRoots()}
            >
              <FolderPlus className="h-3 w-3" strokeWidth={1.5} />
              <span>{project.roots.length > 0 ? "Add folder" : "Choose folder"}</span>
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
            <p className="text-[11.5px] text-[var(--ds-text-muted)]">
              Chat only on this computer. Choose a folder to let Seri read and edit files here.
            </p>
          )}

          {manualPathOpen ? (
            <div className="flex items-center gap-2 pt-0.5">
              <Input
                value={rootDraft}
                onChange={(event) => setRootDraft(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    void handleAddManualRoot();
                  } else if (event.key === "Escape") {
                    setManualPathOpen(false);
                  }
                }}
                placeholder="Paste folder path..."
                aria-label={`Add folder path to ${project.name}`}
                className="h-7 font-mono text-[11px]"
                disabled={busy}
                autoFocus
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
          ) : (
            <button
              type="button"
              onClick={() => setManualPathOpen(true)}
              className="w-fit text-[10.5px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-secondary)]"
            >
              Or enter path manually
            </button>
          )}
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
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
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

      <div className="flex flex-col gap-3">
        {projects.map((project) => (
          <ProjectRow key={project.id} project={project} />
        ))}
      </div>
    </div>
  );
}
