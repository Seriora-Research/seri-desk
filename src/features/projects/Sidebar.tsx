import {
  Check,
  ChevronDown,
  Folder,
  Globe,
  MessageSquare,
  PanelLeftClose,
  Plus,
  Search,
  Settings,
  Trash2,
  X,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { Project } from "../../bindings/tauri";
import { Badge, Button } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";

function formatRootSummary(project: Project | undefined): string {
  if (!project || project.kind === "general") {
    return "No folder roots";
  }
  if (project.roots.length === 0) {
    return "0 folders";
  }
  if (project.roots.length === 1) {
    const first = project.roots[0] ?? "";
    const parts = first.split(/[\\/]/).filter(Boolean);
    return parts[parts.length - 1] ?? first;
  }
  return `${project.roots.length} folders`;
}

export function Sidebar() {
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const runtime = useAppSelector((s) => s.runtime);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const searchQuery = useAppSelector((s) => s.searchQuery);
  const searchAllProjects = useAppSelector((s) => s.searchAllProjects);
  const searchHits = useAppSelector((s) => s.searchHits);
  const isSearching = useAppSelector((s) => s.isSearching);
  const pendingReviewCount = useAppSelector((s) => s.pendingReviews.length);

  const selectProject = useAppSelector((s) => s.selectProject);
  const selectSession = useAppSelector((s) => s.selectSession);
  const createSession = useAppSelector((s) => s.createSession);
  const deleteSession = useAppSelector((s) => s.deleteSession);
  const setSearchQuery = useAppSelector((s) => s.setSearchQuery);
  const setSearchAllProjects = useAppSelector((s) => s.setSearchAllProjects);
  const toggleSidebar = useAppSelector((s) => s.toggleSidebar);
  const openSettings = useAppSelector((s) => s.openSettings);
  const setNewProjectModalOpen = useAppSelector((s) => s.setNewProjectModalOpen);
  const toggleCommandPalette = useAppSelector((s) => s.toggleCommandPalette);

  const [menuOpen, setMenuOpen] = useState(false);
  const [draftQuery, setDraftQuery] = useState(searchQuery);
  const menuContainerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setDraftQuery(searchQuery);
  }, [searchQuery]);

  useEffect(() => {
    if (draftQuery === searchQuery) {
      return;
    }
    const timer = window.setTimeout(() => {
      void setSearchQuery(draftQuery);
    }, 150);
    return () => {
      window.clearTimeout(timer);
    };
  }, [draftQuery, searchQuery, setSearchQuery]);

  useEffect(() => {
    if (!menuOpen) {
      return;
    }
    const handlePointerDown = (event: MouseEvent) => {
      if (
        menuContainerRef.current &&
        event.target instanceof Node &&
        !menuContainerRef.current.contains(event.target)
      ) {
        setMenuOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setMenuOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [menuOpen]);

  if (!sidebarOpen) {
    return null;
  }

  const activeProject = projects.find((project) => project.id === activeProjectId) ?? projects[0];
  const sessions = sessionsByProject[activeProjectId] ?? [];
  const hasSearch = draftQuery.trim().length > 0;
  const projectNamesById = new Map(projects.map((project) => [project.id, project.name]));

  return (
    <aside
      aria-label="Workspace sidebar"
      className="flex h-full w-[260px] shrink-0 flex-col border-r border-[var(--border-hairline)] bg-[var(--bg-surface)]"
    >
      <div className="flex h-11 items-center justify-between border-b border-[var(--border-hairline)] px-3">
        <span className="text-sm font-medium tracking-tight text-[var(--text-primary)]">Seri</span>
        <div className="flex items-center gap-1">
          <button
            type="button"
            data-testid="command-palette-trigger"
            aria-label="Open command palette"
            title="Command Palette (Ctrl+K)"
            onClick={toggleCommandPalette}
            className="inline-flex h-6 items-center gap-1 rounded border border-[var(--border-hairline)] bg-[var(--bg-primary)] px-1.5 font-mono text-[10px] text-[var(--text-muted)] transition-colors hover:border-[#32323a] hover:text-[var(--text-primary)]"
          >
            <span>Ctrl+K</span>
          </button>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Collapse sidebar"
            title="Collapse sidebar (Ctrl+B)"
            onClick={toggleSidebar}
          >
            <PanelLeftClose className="h-4 w-4" strokeWidth={1.5} />
          </Button>
        </div>
      </div>

      <div className="flex flex-col gap-2.5 border-b border-[var(--border-hairline)] p-3">
        <div ref={menuContainerRef} className="relative flex items-center gap-1.5">
          <button
            type="button"
            data-testid="project-selector"
            aria-expanded={menuOpen}
            aria-haspopup="menu"
            onClick={() => setMenuOpen((prev) => !prev)}
            className="flex h-8 min-w-0 flex-1 items-center justify-between gap-2 rounded-md border border-[var(--border-hairline)] bg-[var(--bg-elevated)] px-2.5 text-left text-xs text-[var(--text-primary)] transition-colors hover:border-[#32323a] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[var(--text-secondary)]"
          >
            <span className="flex min-w-0 items-center gap-2">
              {activeProject?.kind === "workspace" ? (
                <Folder
                  className="h-3.5 w-3.5 shrink-0 text-[var(--text-secondary)]"
                  strokeWidth={1.5}
                />
              ) : (
                <Globe
                  className="h-3.5 w-3.5 shrink-0 text-[var(--text-secondary)]"
                  strokeWidth={1.5}
                />
              )}
              <span className="truncate font-medium">{activeProject?.name ?? "General"}</span>
            </span>
            <ChevronDown
              className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
              strokeWidth={1.5}
            />
          </button>

          <Button
            variant="secondary"
            size="icon"
            data-testid="new-project-btn"
            aria-label="New project"
            title="New project"
            onClick={() => {
              setMenuOpen(false);
              setNewProjectModalOpen(true);
            }}
            className="h-8 w-8"
          >
            <Plus className="h-3.5 w-3.5" strokeWidth={1.5} />
          </Button>

          {menuOpen && (
            <div
              role="menu"
              className="absolute top-9 right-0 left-0 z-30 overflow-hidden rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-elevated)] p-1 shadow-xl"
            >
              <div className="max-h-56 overflow-y-auto">
                {projects.map((project) => {
                  const selected = project.id === activeProjectId;
                  return (
                    <button
                      key={project.id}
                      type="button"
                      role="menuitem"
                      onClick={() => {
                        setMenuOpen(false);
                        void selectProject(project.id);
                      }}
                      className={`flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs transition-colors ${
                        selected
                          ? "bg-[#222229] text-[var(--text-primary)]"
                          : "text-[var(--text-secondary)] hover:bg-[#1c1c22] hover:text-[var(--text-primary)]"
                      }`}
                    >
                      <span className="flex min-w-0 items-center gap-2">
                        {project.kind === "workspace" ? (
                          <Folder className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                        ) : (
                          <Globe className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                        )}
                        <span className="truncate">{project.name}</span>
                      </span>
                      <span className="flex shrink-0 items-center gap-1.5">
                        {project.kind === "workspace" && (
                          <span className="font-mono text-[10px] text-[var(--text-muted)]">
                            {project.roots.length}
                          </span>
                        )}
                        {selected && <Check className="h-3 w-3" strokeWidth={1.5} />}
                      </span>
                    </button>
                  );
                })}
              </div>

              <div className="my-1 border-t border-[var(--border-hairline)]" />

              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setMenuOpen(false);
                  setNewProjectModalOpen(true);
                }}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-xs text-[var(--text-secondary)] transition-colors hover:bg-[#1c1c22] hover:text-[var(--text-primary)]"
              >
                <Plus className="h-3.5 w-3.5" strokeWidth={1.5} />
                <span>New Project</span>
              </button>
            </div>
          )}
        </div>

        <div className="relative">
          <Search
            className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--text-muted)]"
            strokeWidth={1.5}
          />
          <input
            type="text"
            value={draftQuery}
            onChange={(event) => setDraftQuery(event.target.value)}
            placeholder="Search messages..."
            aria-label="Search messages"
            data-testid="search-input"
            className="h-8 w-full rounded-md border border-[var(--border-hairline)] bg-[var(--bg-primary)] pr-7 pl-8 text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] transition-colors focus:border-[#3f3f4a] focus:outline-none focus:ring-1 focus:ring-[#3f3f4a]"
          />
          {draftQuery.length > 0 && (
            <button
              type="button"
              aria-label="Clear search"
              onClick={() => {
                setDraftQuery("");
                void setSearchQuery("");
              }}
              className="absolute top-1/2 right-2 -translate-y-1/2 text-[var(--text-muted)] hover:text-[var(--text-primary)]"
            >
              <X className="h-3.5 w-3.5" strokeWidth={1.5} />
            </button>
          )}
        </div>

        <Button
          variant="primary"
          size="md"
          data-testid="new-session-btn"
          onClick={() => void createSession()}
          className="w-full justify-center"
        >
          <Plus className="h-3.5 w-3.5" strokeWidth={1.75} />
          <span>New Chat</span>
        </Button>
      </div>

      <div className="flex-1 overflow-y-auto px-2 py-2">
        {hasSearch ? (
          <div className="flex flex-col gap-2">
            <div className="flex items-center justify-between px-1.5">
              <span className="text-[11px] font-medium text-[var(--text-muted)]">
                {isSearching ? "Searching..." : `${searchHits.length} results`}
              </span>
              <button
                type="button"
                onClick={() => void setSearchAllProjects(!searchAllProjects)}
                className="text-[11px] text-[var(--text-secondary)] transition-colors hover:text-[var(--text-primary)]"
              >
                {searchAllProjects ? "All projects" : "This project"}
              </button>
            </div>

            {!isSearching && searchHits.length === 0 ? (
              <p className="px-2 py-6 text-center text-xs text-[var(--text-muted)]">
                No matching messages.
              </p>
            ) : (
              <ul className="flex flex-col gap-1" data-testid="search-results">
                {searchHits.map((hit) => (
                  <li key={`${hit.sessionId}-${hit.seq}`}>
                    <button
                      type="button"
                      onClick={() => void selectSession(hit.sessionId, hit.projectId)}
                      className="flex w-full flex-col gap-1 rounded-md border border-transparent px-2 py-1.5 text-left transition-colors hover:border-[var(--border-hairline)] hover:bg-[var(--bg-elevated)]"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="truncate text-xs font-medium text-[var(--text-primary)]">
                          {hit.sessionTitle}
                        </span>
                        {searchAllProjects && (
                          <span className="shrink-0 font-mono text-[10px] text-[var(--text-muted)]">
                            {projectNamesById.get(hit.projectId) ?? hit.projectId}
                          </span>
                        )}
                      </div>
                      <span className="line-clamp-2 text-[11px] leading-snug text-[var(--text-secondary)]">
                        {hit.snippet}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : (
          <div className="flex flex-col gap-1">
            <div className="px-2 py-1 text-[11px] font-medium text-[var(--text-muted)]">
              Sessions
            </div>
            {sessions.length === 0 ? (
              <p
                data-testid="session-list"
                className="px-2 py-6 text-center text-xs text-[var(--text-muted)]"
              >
                No sessions yet.
              </p>
            ) : (
              <ul className="flex flex-col gap-0.5" data-testid="session-list">
                {sessions.map((session) => {
                  const isActive = session.id === activeSessionId;
                  return (
                    <li key={session.id} className="group relative flex items-center">
                      <button
                        type="button"
                        onClick={() => void selectSession(session.id)}
                        className={`flex min-w-0 flex-1 items-center gap-2 rounded-md py-1.5 pr-7 pl-2 text-left text-xs transition-colors ${
                          isActive
                            ? "bg-[var(--bg-elevated)] text-[var(--text-primary)]"
                            : "text-[var(--text-secondary)] hover:bg-[#141418] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        <MessageSquare
                          className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]"
                          strokeWidth={1.5}
                        />
                        <span className="truncate">{session.title}</span>
                      </button>
                      <button
                        type="button"
                        aria-label={`Delete ${session.title}`}
                        onClick={(event) => {
                          event.stopPropagation();
                          void deleteSession(session.id);
                        }}
                        className="absolute right-1.5 rounded p-1 text-[var(--text-muted)] opacity-0 transition-opacity hover:bg-[#222229] hover:text-[#f87171] focus:opacity-100 group-hover:opacity-100"
                      >
                        <Trash2 className="h-3 w-3" strokeWidth={1.5} />
                      </button>
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        )}
      </div>

      <div className="flex items-center justify-between gap-2 border-t border-[var(--border-hairline)] px-3 py-2.5">
        <div className="flex min-w-0 items-center gap-1.5">
          <span
            className="truncate font-mono text-[11px] text-[var(--text-muted)]"
            title={activeProject?.roots.join("\n") || "General workspace"}
          >
            {formatRootSummary(activeProject)}
          </span>
          {runtime === "preview" && <Badge variant="muted">Preview</Badge>}
        </div>

        <Button
          variant="ghost"
          size="sm"
          data-testid="settings-btn"
          title="Settings (Ctrl+,)"
          onClick={() => openSettings(pendingReviewCount > 0 ? "review" : "projects")}
          className="px-2"
        >
          <Settings className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Settings</span>
          {pendingReviewCount > 0 && (
            <span
              data-testid="settings-pending-badge"
              title={`${pendingReviewCount} pending review proposals`}
              className="inline-flex min-w-[16px] items-center justify-center rounded-full border border-[#2c3a5e] bg-[#162038] px-1 font-mono text-[10px] leading-4 font-medium text-[#93c5fd]"
            >
              {pendingReviewCount}
            </span>
          )}
        </Button>
      </div>
    </aside>
  );
}
