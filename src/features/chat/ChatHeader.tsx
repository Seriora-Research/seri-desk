import {
  Check,
  Download,
  GitFork,
  History,
  Minimize2,
  PanelLeftOpen,
  Settings,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "../../components/ui";
import { useAppSelector } from "../../stores/appStore";
import { effectiveContextWindow, formatTokenCount } from "./chatModels";

export interface ChatHeaderProps {
  checkpointsOpen?: boolean;
  onToggleCheckpoints?: () => void;
}

export function ChatHeader({ checkpointsOpen = false, onToggleCheckpoints }: ChatHeaderProps) {
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const projects = useAppSelector((s) => s.projects);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const transcriptsBySession = useAppSelector((s) => s.transcriptsBySession);
  const streamingBySession = useAppSelector((s) => s.streamingBySession);
  const compactingBySession = useAppSelector((s) => s.compactingBySession);
  const checkpointsBySession = useAppSelector((s) => s.checkpointsBySession);
  const selectedModel = useAppSelector((s) => s.selectedModel);
  const selectedContextWindow = useAppSelector((s) => s.selectedContextWindow);

  const toggleSidebar = useAppSelector((s) => s.toggleSidebar);
  const openSettings = useAppSelector((s) => s.openSettings);
  const renameSession = useAppSelector((s) => s.renameSession);
  const compactActiveSession = useAppSelector((s) => s.compactActiveSession);
  const forkFromMessage = useAppSelector((s) => s.forkFromMessage);
  const exportMarkdown = useAppSelector((s) => s.exportMarkdown);

  const activeProject = projects.find((project) => project.id === activeProjectId) ?? projects[0];
  const sessions = sessionsByProject[activeProjectId] ?? [];
  const activeSession = sessions.find((session) => session.id === activeSessionId) ?? null;
  const transcript = activeSession ? transcriptsBySession[activeSession.id] : undefined;
  const isStreaming = activeSession
    ? Boolean(streamingBySession[activeSession.id]?.turnActive)
    : false;
  const isCompacting = activeSession ? Boolean(compactingBySession[activeSession.id]) : false;

  const [editingTitle, setEditingTitle] = useState(false);
  const [titleDraft, setTitleDraft] = useState("");
  const [exportStatus, setExportStatus] = useState<string | null>(null);
  const [compactStatus, setCompactStatus] = useState<string | null>(null);
  const titleInputRef = useRef<HTMLInputElement>(null);
  const lastSessionIdRef = useRef<string | null>(activeSessionId);

  useEffect(() => {
    if (lastSessionIdRef.current !== activeSessionId) {
      lastSessionIdRef.current = activeSessionId;
      setEditingTitle(false);
      setExportStatus(null);
      setCompactStatus(null);
    }
  }, [activeSessionId]);

  useEffect(() => {
    if (editingTitle) {
      titleInputRef.current?.focus();
      titleInputRef.current?.select();
    }
  }, [editingTitle]);

  const startTitleEdit = () => {
    if (!activeSession) return;
    setTitleDraft(activeSession.title);
    setEditingTitle(true);
  };

  const commitTitleEdit = async () => {
    if (!activeSession) {
      setEditingTitle(false);
      return;
    }
    const trimmed = titleDraft.trim();
    setEditingTitle(false);
    if (trimmed.length > 0 && trimmed !== activeSession.title) {
      await renameSession(activeSession.id, trimmed);
    }
  };

  const handleCompact = async () => {
    const outcome = await compactActiveSession();
    if (!outcome) return;
    setCompactStatus(
      outcome.compacted
        ? `${formatTokenCount(outcome.tokensBefore)} → ${formatTokenCount(outcome.tokensAfter)}`
        : "Already compact",
    );
    window.setTimeout(() => setCompactStatus(null), 2500);
  };

  const handleForkLatest = async () => {
    if (!activeSession) return;
    const messages = transcript?.messages ?? [];
    const lastSeq = messages[messages.length - 1]?.seq ?? 0;
    await forkFromMessage(activeSession.id, lastSeq, null);
  };

  const handleExportMarkdown = async () => {
    if (!activeSession) return;
    const md = await exportMarkdown(activeSession.id);
    if (md === null) return;

    let copied = false;
    if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(md);
        copied = true;
      } catch {
        copied = false;
      }
    }

    if (typeof URL !== "undefined" && typeof URL.createObjectURL === "function") {
      try {
        const blob = new Blob([md], { type: "text/markdown;charset=utf-8" });
        const url = URL.createObjectURL(blob);
        const slug =
          activeSession.title
            .toLowerCase()
            .replace(/[^a-z0-9]+/g, "-")
            .replace(/^-|-$/g, "") || "session";
        const anchor = document.createElement("a");
        anchor.href = url;
        anchor.download = `${slug}.md`;
        document.body.appendChild(anchor);
        anchor.click();
        anchor.remove();
        URL.revokeObjectURL(url);
      } catch {
        // Fallback already handled by clipboard copy.
      }
    }

    setExportStatus(copied ? "Copied & exported" : "Exported");
    window.setTimeout(() => setExportStatus(null), 2000);
  };

  const estimatedTokens = transcript?.estimatedWindowTokens ?? 0;
  const contextWindow = effectiveContextWindow(selectedModel, selectedContextWindow) ?? 128_000;
  const usageRatio = contextWindow > 0 ? Math.min(1, estimatedTokens / contextWindow) : 0;
  const usagePercent = Math.round(usageRatio * 100);
  const messageCount = transcript?.messages.length ?? 0;
  const checkpointCount = activeSession ? (checkpointsBySession[activeSession.id]?.length ?? 0) : 0;

  return (
    <header className="flex h-11 shrink-0 items-center justify-between gap-3 border-b border-[var(--border-hairline)] px-4">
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

        <span
          data-testid={activeSession ? "workspace-project-name" : undefined}
          className="shrink-0 truncate text-xs font-medium text-[var(--text-secondary)]"
        >
          {activeProject?.name ?? "General"}
        </span>

        {activeSession && (
          <>
            <span className="shrink-0 text-xs text-[var(--text-muted)]">/</span>
            {editingTitle ? (
              <input
                ref={titleInputRef}
                type="text"
                value={titleDraft}
                data-testid="session-title-input"
                aria-label="Session title"
                onChange={(event) => setTitleDraft(event.target.value)}
                onBlur={() => void commitTitleEdit()}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    void commitTitleEdit();
                  } else if (event.key === "Escape") {
                    setEditingTitle(false);
                  }
                }}
                className="h-6 w-52 max-w-full rounded border border-[#3f3f4a] bg-[var(--bg-elevated)] px-2 text-xs text-[var(--text-primary)] focus:outline-none"
              />
            ) : (
              <button
                type="button"
                data-testid="active-session-title"
                title="Click to rename session"
                onClick={startTitleEdit}
                className="flex min-w-0 items-center gap-1.5 rounded px-1 py-0.5 text-left text-xs font-semibold tracking-[-0.014em] text-[var(--text-primary)] transition-colors hover:bg-[var(--bg-elevated)]"
              >
                {activeSession.parentSessionId && (
                  <GitFork
                    className="h-3 w-3 shrink-0 text-[var(--text-muted)]"
                    strokeWidth={1.5}
                    aria-label="Forked session"
                  />
                )}
                <span className="truncate">{activeSession.title}</span>
              </button>
            )}
          </>
        )}
      </div>

      {activeSession ? (
        <div className="flex shrink-0 items-center gap-1.5">
          <div
            data-testid="context-usage-bar"
            title={`Estimated context window: ${estimatedTokens.toLocaleString()} / ${contextWindow.toLocaleString()} tokens (${usagePercent}%)`}
            className="hidden items-center gap-2 pr-1 sm:flex"
          >
            <span className="font-mono text-[10px] text-[var(--text-muted)]">
              {formatTokenCount(estimatedTokens)} / {formatTokenCount(contextWindow)}
            </span>
            <div className="h-1 w-14 overflow-hidden rounded-full bg-[var(--border-hairline)]">
              <div
                className={`h-full transition-all ${
                  usagePercent >= 80 ? "bg-[#f59e0b]" : "bg-[var(--text-secondary)]"
                }`}
                style={{ width: `${usagePercent}%` }}
              />
            </div>
          </div>

          {compactStatus && (
            <span
              data-testid="compact-status"
              className="font-mono text-[10px] text-[var(--text-secondary)]"
            >
              {compactStatus}
            </span>
          )}

          {onToggleCheckpoints && (
            <Button
              variant={checkpointsOpen ? "secondary" : "ghost"}
              size="sm"
              data-testid="header-checkpoints-btn"
              title="Inspect checkpoints and undo file changes"
              onClick={onToggleCheckpoints}
              className="h-7 px-2 text-[11px]"
            >
              <History className="h-3 w-3" strokeWidth={1.5} />
              <span>Checkpoints</span>
              {checkpointCount > 0 && (
                <span className="font-mono text-[10px] text-[var(--text-muted)]">
                  {checkpointCount}
                </span>
              )}
            </Button>
          )}

          <Button
            variant="ghost"
            size="sm"
            data-testid="compact-btn"
            disabled={isStreaming || isCompacting || messageCount === 0}
            title="Compact older messages into a recap"
            onClick={() => void handleCompact()}
            className="h-7 px-2 text-[11px]"
          >
            <Minimize2 className="h-3 w-3" strokeWidth={1.5} />
            <span>{isCompacting ? "Compacting..." : "Compact"}</span>
          </Button>

          <Button
            variant="ghost"
            size="sm"
            data-testid="header-fork-btn"
            disabled={isStreaming || messageCount === 0}
            title="Fork this session"
            onClick={() => void handleForkLatest()}
            className="h-7 px-2 text-[11px]"
          >
            <GitFork className="h-3 w-3" strokeWidth={1.5} />
            <span>Fork</span>
          </Button>

          <Button
            variant="ghost"
            size="sm"
            data-testid="export-md-btn"
            disabled={messageCount === 0}
            title="Export conversation as Markdown"
            onClick={() => void handleExportMarkdown()}
            className="h-7 px-2 text-[11px]"
          >
            {exportStatus ? (
              <>
                <Check className="h-3 w-3 text-[#86efac]" strokeWidth={1.75} />
                <span data-testid="export-md-status">{exportStatus}</span>
              </>
            ) : (
              <>
                <Download className="h-3 w-3" strokeWidth={1.5} />
                <span>Export</span>
              </>
            )}
          </Button>
        </div>
      ) : (
        <Button
          variant="ghost"
          size="sm"
          onClick={() => openSettings("projects")}
          className="text-[var(--text-secondary)]"
        >
          <Settings className="h-3.5 w-3.5" strokeWidth={1.5} />
          <span>Manage in Settings</span>
        </Button>
      )}
    </header>
  );
}
