import { Folder, Globe, MessageSquarePlus, PanelLeftOpen, Settings } from "lucide-react";
import { Badge, Button } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";

export function WorkspacePlaceholder() {
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const appInfo = useAppSelector((s) => s.appInfo);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const loading = useAppSelector((s) => s.loading);

  const toggleSidebar = useAppSelector((s) => s.toggleSidebar);
  const openSettings = useAppSelector((s) => s.openSettings);
  const createSession = useAppSelector((s) => s.createSession);

  const activeProject = projects.find((project) => project.id === activeProjectId) ?? projects[0];
  const sessions = sessionsByProject[activeProjectId] ?? [];
  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;

  return (
    <main className="flex min-w-0 flex-1 flex-col bg-[var(--bg-primary)]">
      <header className="flex h-11 shrink-0 items-center justify-between border-b border-[var(--border-hairline)] px-4">
        <div className="flex min-w-0 items-center gap-2">
          {!sidebarOpen && (
            <Button
              variant="ghost"
              size="icon"
              data-testid="reopen-sidebar-btn"
              aria-label="Open sidebar"
              title="Open sidebar (Ctrl+B)"
              onClick={toggleSidebar}
            >
              <PanelLeftOpen className="h-4 w-4" strokeWidth={1.5} />
            </Button>
          )}
          <span className="truncate text-xs font-medium text-[var(--text-primary)]">
            {activeProject?.name ?? "General"}
          </span>
          {activeSession && (
            <>
              <span className="text-xs text-[var(--text-muted)]">/</span>
              <span className="truncate text-xs text-[var(--text-secondary)]">
                {activeSession.title}
              </span>
            </>
          )}
        </div>

        <Button
          variant="ghost"
          size="sm"
          onClick={() => openSettings("projects")}
          className="text-[var(--text-secondary)]"
        >
          <Settings className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Manage in Settings</span>
        </Button>
      </header>

      <div className="flex flex-1 items-center justify-center overflow-y-auto p-8">
        <div className="flex w-full max-w-xl flex-col gap-6">
          <div className="flex flex-col gap-3">
            <div className="flex items-center gap-2.5">
              <div className="flex h-8 w-8 items-center justify-center rounded-lg border border-[var(--border-hairline)] bg-[var(--bg-surface)] text-[var(--text-secondary)]">
                {activeProject?.kind === "workspace" ? (
                  <Folder className="h-4 w-4" strokeWidth={1.5} />
                ) : (
                  <Globe className="h-4 w-4" strokeWidth={1.5} />
                )}
              </div>
              <div className="flex min-w-0 items-center gap-2">
                <h1
                  data-testid="workspace-project-name"
                  className="truncate text-lg font-medium tracking-tight text-[var(--text-primary)]"
                >
                  {activeProject?.name ?? "General"}
                </h1>
                <Badge variant="default">
                  {activeProject?.kind === "workspace" ? "Workspace" : "General"}
                </Badge>
              </div>
            </div>

            {activeProject?.kind === "workspace" ? (
              <div className="flex flex-wrap items-center gap-1.5">
                {activeProject.roots.length > 0 ? (
                  activeProject.roots.map((root) => (
                    <span
                      key={root}
                      className="max-w-full truncate rounded-md border border-[var(--border-hairline)] bg-[var(--bg-surface)] px-2 py-1 font-mono text-[11px] text-[var(--text-secondary)]"
                    >
                      {root}
                    </span>
                  ))
                ) : (
                  <span className="text-xs text-[var(--text-muted)]">
                    No folders mounted to this workspace.
                  </span>
                )}
                <button
                  type="button"
                  onClick={() => openSettings("projects")}
                  className="px-1.5 py-1 text-xs text-[var(--text-secondary)] underline-offset-4 transition-colors hover:text-[var(--text-primary)] hover:underline"
                >
                  Manage in Settings
                </button>
              </div>
            ) : (
              <p className="text-xs leading-relaxed text-[var(--text-secondary)]">
                Default local workspace for general conversations without mounted folder roots.
              </p>
            )}
          </div>

          <section className="rounded-xl border border-[var(--border-hairline)] bg-[var(--bg-surface)] p-5">
            {loading ? (
              <p className="text-xs text-[var(--text-muted)]">Loading workspace...</p>
            ) : activeSession ? (
              <div className="flex flex-col gap-3">
                <div className="flex items-center justify-between gap-3">
                  <h2
                    data-testid="active-session-title"
                    className="truncate text-sm font-medium text-[var(--text-primary)]"
                  >
                    {activeSession.title}
                  </h2>
                  <Badge variant="subtle">Ready</Badge>
                </div>
                <p className="text-xs leading-relaxed text-[var(--text-secondary)]">
                  Session persisted locally in SQLite. The streaming chat composer and agent turn
                  timeline land in Phase 3.
                </p>
              </div>
            ) : (
              <div className="flex flex-col items-start gap-3">
                <div>
                  <h2 className="text-sm font-medium text-[var(--text-primary)]">
                    No active session
                  </h2>
                  <p className="mt-1 text-xs leading-relaxed text-[var(--text-secondary)]">
                    Create a session in{" "}
                    <span className="text-[var(--text-primary)]">
                      {activeProject?.name ?? "General"}
                    </span>{" "}
                    to prepare a workspace thread.
                  </p>
                </div>
                <Button variant="primary" size="md" onClick={() => void createSession()}>
                  <MessageSquarePlus className="h-3.5 w-3.5" strokeWidth={1.5} />
                  <span>Start a new session</span>
                </Button>
              </div>
            )}
          </section>

          <footer className="flex items-center justify-between border-t border-[var(--border-hairline)] pt-4 font-mono text-[11px] text-[var(--text-muted)]">
            <span>Phase 1 foundation · SQLite WAL + FTS5</span>
            <span>
              {appInfo ? `${appInfo.name} v${appInfo.version} · ${appInfo.platform}` : "Seri"}
            </span>
          </footer>
        </div>
      </div>
    </main>
  );
}
