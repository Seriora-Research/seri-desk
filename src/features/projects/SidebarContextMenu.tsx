import {
  Archive,
  ArchiveRestore,
  CheckCheck,
  ChevronRight,
  Columns2,
  Copy,
  GitFork,
  MessageSquareDot,
  Pencil,
  Pin,
  PinOff,
  Plus,
  Trash2,
} from "lucide-react";
import { memo, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { Project, SessionSummary } from "../../bindings/tauri";
import { GENERAL_PROJECT_ID } from "../../lib/ipc";

export type SidebarMenuState =
  | {
      kind: "session";
      session: SessionSummary;
      project: Project | null;
      isPinnedSplit: boolean;
      isWorking: boolean;
      hasUnread: boolean;
      anchor: { x: number; y: number };
    }
  | {
      kind: "project";
      project: Project;
      anchor: { x: number; y: number };
    };

export interface SidebarContextMenuProps {
  menu: SidebarMenuState | null;
  onClose: () => void;
  onStartRename: (session: SessionSummary) => void;
  onTogglePinSession: (session: SessionSummary) => void;
  onTogglePinProject: (project: Project) => void;
  onToggleReadSession: (session: SessionSummary, currentlyUnread: boolean) => void;
  onMarkProjectRead: (project: Project) => void;
  onCopyText: (label: string, value: string) => void;
  onForkSession: (session: SessionSummary) => void;
  onToggleSplitSession: (session: SessionSummary, currentlySplit: boolean) => void;
  onToggleArchiveSession: (session: SessionSummary) => void;
  onToggleArchiveProject: (project: Project) => void;
  onRequestDeleteSession: (session: SessionSummary, isWorking: boolean) => void;
  onNewProjectChat: (project: Project) => void;
}

const MENU_ITEM_CLS =
  "ds-focus-ring flex w-full items-center justify-between gap-2.5 rounded-[7px] px-2.5 py-1.5 text-left text-[12.5px] font-normal text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)]";

export const SidebarContextMenu = memo(function SidebarContextMenu({
  menu,
  onClose,
  onStartRename,
  onTogglePinSession,
  onTogglePinProject,
  onToggleReadSession,
  onMarkProjectRead,
  onCopyText,
  onForkSession,
  onToggleSplitSession,
  onToggleArchiveSession,
  onToggleArchiveProject,
  onRequestDeleteSession,
  onNewProjectChat,
}: SidebarContextMenuProps) {
  const menuRef = useRef<HTMLDivElement>(null);
  const copyTriggerRef = useRef<HTMLButtonElement>(null);
  const [coords, setCoords] = useState<{ top: number; left: number }>({ top: 0, left: 0 });
  const menuIdentity =
    menu === null
      ? null
      : menu.kind === "session"
        ? `s:${menu.session.id}:${menu.anchor.x}:${menu.anchor.y}`
        : `p:${menu.project.id}:${menu.anchor.x}:${menu.anchor.y}`;
  const [copyOpenForMenu, setCopyOpenForMenu] = useState<string | null>(null);
  const [submenuCoords, setSubmenuCoords] = useState<{ top: number; left: number }>({
    top: 0,
    left: 0,
  });
  const copyOpen = menuIdentity !== null && copyOpenForMenu === menuIdentity;
  const setCopyOpen = (next: boolean | ((prev: boolean) => boolean)) => {
    setCopyOpenForMenu((prev) => {
      const current = menuIdentity !== null && prev === menuIdentity;
      const resolved = typeof next === "function" ? next(current) : next;
      return resolved ? menuIdentity : null;
    });
  };

  useLayoutEffect(() => {
    if (!menu) return;
    const width = menuRef.current?.offsetWidth ?? 212;
    const height = menuRef.current?.offsetHeight ?? 280;
    const pad = 10;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;

    const left = Math.max(pad, Math.min(menu.anchor.x, vw - width - pad));
    const top = Math.max(pad, Math.min(menu.anchor.y, vh - height - pad));
    setCoords({ top, left });
  }, [menu]);

  useLayoutEffect(() => {
    if (!copyOpen || !copyTriggerRef.current) return;
    const triggerRect = copyTriggerRef.current.getBoundingClientRect();
    const subWidth = 186;
    const subHeight = 140;
    const pad = 10;
    const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
    const vh = typeof window !== "undefined" ? window.innerHeight : 800;

    let left = triggerRect.right + 6;
    if (left + subWidth + pad > vw) {
      left = Math.max(pad, triggerRect.left - subWidth - 6);
    }
    const top = Math.max(pad, Math.min(triggerRect.top - 4, vh - subHeight - pad));
    setSubmenuCoords({ top, left });
  }, [copyOpen]);

  useEffect(() => {
    if (!menu) return;
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node | null;
      if (menuRef.current && target && menuRef.current.contains(target)) {
        return;
      }
      onClose();
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        onClose();
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [menu, onClose]);

  if (!menu || typeof document === "undefined") {
    return null;
  }

  const runAndClose = (fn: () => void) => {
    fn();
    onClose();
  };

  if (menu.kind === "project") {
    const { project } = menu;
    const isWorkspace = project.kind === "workspace" && project.id !== GENERAL_PROJECT_ID;
    const primaryRoot = project.roots[0] ?? null;

    return createPortal(
      <div
        ref={menuRef}
        role="menu"
        data-testid={`project-context-menu-${project.id}`}
        style={{ top: coords.top, left: coords.left }}
        className="ds-menu ds-animate-popover fixed z-[90] min-w-[206px] rounded-[12px] bg-[var(--ds-bg-elevated)] p-1.5"
      >
        <button
          type="button"
          role="menuitem"
          data-testid="menu-project-new-chat"
          onMouseEnter={() => setCopyOpen(false)}
          onClick={() => runAndClose(() => onNewProjectChat(project))}
          className={MENU_ITEM_CLS}
        >
          <span className="flex items-center gap-2.5">
            <Plus className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.7} />
            <span>New Conversation</span>
          </span>
        </button>

        {isWorkspace && (
          <button
            type="button"
            role="menuitem"
            data-testid="menu-project-pin"
            onMouseEnter={() => setCopyOpen(false)}
            onClick={() => runAndClose(() => onTogglePinProject(project))}
            className={MENU_ITEM_CLS}
          >
            <span className="flex items-center gap-2.5">
              {project.pinned ? (
                <PinOff className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
              ) : (
                <Pin className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
              )}
              <span>{project.pinned ? "Unpin Project" : "Pin Project"}</span>
            </span>
          </button>
        )}

        <button
          type="button"
          role="menuitem"
          data-testid="menu-project-mark-read"
          onMouseEnter={() => setCopyOpen(false)}
          onClick={() => runAndClose(() => onMarkProjectRead(project))}
          className={MENU_ITEM_CLS}
        >
          <span className="flex items-center gap-2.5">
            <CheckCheck className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            <span>Mark Project as Read</span>
          </span>
        </button>

        <div className="my-1 h-px bg-[var(--ds-border-color)]" />

        <button
          ref={copyTriggerRef}
          type="button"
          role="menuitem"
          aria-haspopup="menu"
          aria-expanded={copyOpen}
          data-testid="menu-copy-trigger"
          onMouseEnter={() => setCopyOpen(true)}
          onClick={() => setCopyOpen((prev) => !prev)}
          className={`${MENU_ITEM_CLS} ${copyOpen ? "bg-[var(--ds-bg-hover)]" : ""}`}
        >
          <span className="flex items-center gap-2.5">
            <Copy className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            <span>Copy</span>
          </span>
          <ChevronRight className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
        </button>

        {isWorkspace && (
          <>
            <div className="my-1 h-px bg-[var(--ds-border-color)]" />
            <button
              type="button"
              role="menuitem"
              data-testid="menu-project-archive"
              onMouseEnter={() => setCopyOpen(false)}
              onClick={() => runAndClose(() => onToggleArchiveProject(project))}
              className={MENU_ITEM_CLS}
            >
              <span className="flex items-center gap-2.5">
                {project.archived ? (
                  <ArchiveRestore
                    className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                    strokeWidth={1.6}
                  />
                ) : (
                  <Archive className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
                )}
                <span>{project.archived ? "Unarchive Project" : "Archive Project"}</span>
              </span>
            </button>
          </>
        )}

        {copyOpen && (
          <div
            role="menu"
            data-testid="menu-copy-submenu"
            style={{ top: submenuCoords.top, left: submenuCoords.left }}
            className="ds-menu ds-animate-popover fixed z-[95] min-w-[178px] rounded-[11px] bg-[var(--ds-bg-elevated)] p-1.5"
          >
            <button
              type="button"
              role="menuitem"
              data-testid="menu-copy-project-name"
              onClick={() => runAndClose(() => onCopyText("Project name", project.name))}
              className={MENU_ITEM_CLS}
            >
              Project Name
            </button>
            <button
              type="button"
              role="menuitem"
              data-testid="menu-copy-project-id"
              onClick={() => runAndClose(() => onCopyText("Project ID", project.id))}
              className={MENU_ITEM_CLS}
            >
              Project ID
            </button>
            {primaryRoot && (
              <button
                type="button"
                role="menuitem"
                data-testid="menu-copy-folder-path"
                onClick={() => runAndClose(() => onCopyText("Folder path", primaryRoot))}
                className={MENU_ITEM_CLS}
              >
                Folder Path
              </button>
            )}
          </div>
        )}
      </div>,
      document.body,
    );
  }

  const { session, project, isPinnedSplit, isWorking, hasUnread } = menu;
  const isIntegrationChild = Boolean(session.integrationThread);
  const isWorkspaceProject = Boolean(
    project && project.kind === "workspace" && project.id !== GENERAL_PROJECT_ID,
  );
  const projectLabel =
    project?.name ?? (session.projectId === GENERAL_PROJECT_ID ? "General" : session.projectId);
  const primaryRoot = project?.roots[0] ?? null;

  return createPortal(
    <div
      ref={menuRef}
      role="menu"
      data-testid={`session-context-menu-${session.id}`}
      style={{ top: coords.top, left: coords.left }}
      className="ds-menu ds-animate-popover fixed z-[90] min-w-[212px] rounded-[12px] bg-[var(--ds-bg-elevated)] p-1.5"
    >
      <button
        type="button"
        role="menuitem"
        data-testid="menu-rename-session"
        onMouseEnter={() => setCopyOpen(false)}
        onClick={() => runAndClose(() => onStartRename(session))}
        className={MENU_ITEM_CLS}
      >
        <span className="flex items-center gap-2.5">
          <Pencil className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <span>Rename</span>
        </span>
      </button>

      {!isIntegrationChild && (
        <button
          type="button"
          role="menuitem"
          data-testid="menu-pin-session"
          onMouseEnter={() => setCopyOpen(false)}
          onClick={() => runAndClose(() => onTogglePinSession(session))}
          className={MENU_ITEM_CLS}
        >
          <span className="flex items-center gap-2.5">
            {session.pinned ? (
              <PinOff className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            ) : (
              <Pin className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            )}
            <span>{session.pinned ? "Unpin Conversation" : "Pin This Conversation"}</span>
          </span>
        </button>
      )}

      {isWorkspaceProject && project && (
        <button
          type="button"
          role="menuitem"
          data-testid="menu-pin-project"
          onMouseEnter={() => setCopyOpen(false)}
          onClick={() => runAndClose(() => onTogglePinProject(project))}
          className={MENU_ITEM_CLS}
        >
          <span className="flex items-center gap-2.5">
            {project.pinned ? (
              <PinOff className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            ) : (
              <Pin className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            )}
            <span>{project.pinned ? "Unpin Entire Project" : "Pin Entire Project"}</span>
          </span>
        </button>
      )}

      <button
        type="button"
        role="menuitem"
        data-testid="menu-toggle-read-session"
        onMouseEnter={() => setCopyOpen(false)}
        onClick={() => runAndClose(() => onToggleReadSession(session, hasUnread))}
        className={MENU_ITEM_CLS}
      >
        <span className="flex items-center gap-2.5">
          {hasUnread ? (
            <CheckCheck className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          ) : (
            <MessageSquareDot
              className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
              strokeWidth={1.6}
            />
          )}
          <span>{hasUnread ? "Mark as Read" : "Mark Unread"}</span>
        </span>
      </button>

      <div className="my-1 h-px bg-[var(--ds-border-color)]" />

      <button
        ref={copyTriggerRef}
        type="button"
        role="menuitem"
        aria-haspopup="menu"
        aria-expanded={copyOpen}
        data-testid="menu-copy-trigger"
        onMouseEnter={() => setCopyOpen(true)}
        onClick={() => setCopyOpen((prev) => !prev)}
        className={`${MENU_ITEM_CLS} ${copyOpen ? "bg-[var(--ds-bg-hover)]" : ""}`}
      >
        <span className="flex items-center gap-2.5">
          <Copy className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <span>Copy</span>
        </span>
        <ChevronRight className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
      </button>

      {!isIntegrationChild && (
        <button
          type="button"
          role="menuitem"
          data-testid="menu-fork-session"
          onMouseEnter={() => setCopyOpen(false)}
          onClick={() => runAndClose(() => onForkSession(session))}
          className={MENU_ITEM_CLS}
        >
          <span className="flex items-center gap-2.5">
            <GitFork className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            <span>Fork</span>
          </span>
        </button>
      )}

      <button
        type="button"
        role="menuitem"
        data-testid="menu-split-session"
        onMouseEnter={() => setCopyOpen(false)}
        onClick={() => runAndClose(() => onToggleSplitSession(session, isPinnedSplit))}
        className={MENU_ITEM_CLS}
      >
        <span className="flex items-center gap-2.5">
          <Columns2 className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <span>{isPinnedSplit ? "Close Split" : "Split"}</span>
        </span>
      </button>

      <div className="my-1 h-px bg-[var(--ds-border-color)]" />

      {!isIntegrationChild && (
        <button
          type="button"
          role="menuitem"
          data-testid="menu-archive-session"
          onMouseEnter={() => setCopyOpen(false)}
          onClick={() => runAndClose(() => onToggleArchiveSession(session))}
          className={MENU_ITEM_CLS}
        >
          <span className="flex items-center gap-2.5">
            {session.archived ? (
              <ArchiveRestore
                className="h-3.5 w-3.5 text-[var(--ds-text-muted)]"
                strokeWidth={1.6}
              />
            ) : (
              <Archive className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            )}
            <span>{session.archived ? "Unarchive" : "Archive"}</span>
          </span>
        </button>
      )}

      <button
        type="button"
        role="menuitem"
        data-testid="menu-delete-session"
        onMouseEnter={() => setCopyOpen(false)}
        onClick={() => runAndClose(() => onRequestDeleteSession(session, isWorking))}
        className="ds-focus-ring flex w-full items-center gap-2.5 rounded-[7px] px-2.5 py-1.5 text-left text-[12.5px] font-normal text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
      >
        <Trash2 className="h-3.5 w-3.5 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
        <span>{isIntegrationChild ? "Detach & Delete" : "Delete"}</span>
      </button>

      {copyOpen && (
        <div
          role="menu"
          data-testid="menu-copy-submenu"
          style={{ top: submenuCoords.top, left: submenuCoords.left }}
          className="ds-menu ds-animate-popover fixed z-[95] min-w-[186px] rounded-[11px] bg-[var(--ds-bg-elevated)] p-1.5"
        >
          <button
            type="button"
            role="menuitem"
            data-testid="menu-copy-conversation-name"
            onClick={() => runAndClose(() => onCopyText("Conversation name", session.title))}
            className={MENU_ITEM_CLS}
          >
            Conversation Name
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="menu-copy-conversation-id"
            onClick={() => runAndClose(() => onCopyText("Conversation ID", session.id))}
            className={MENU_ITEM_CLS}
          >
            Conversation ID
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="menu-copy-project-name"
            onClick={() => runAndClose(() => onCopyText("Project name", projectLabel))}
            className={MENU_ITEM_CLS}
          >
            Project Name
          </button>
          {primaryRoot && (
            <button
              type="button"
              role="menuitem"
              data-testid="menu-copy-folder-path"
              onClick={() => runAndClose(() => onCopyText("Folder path", primaryRoot))}
              className={MENU_ITEM_CLS}
            >
              Folder Path
            </button>
          )}
        </div>
      )}
    </div>,
    document.body,
  );
});
