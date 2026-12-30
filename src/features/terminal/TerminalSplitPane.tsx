import "@xterm/xterm/css/xterm.css";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { Unicode11Addon } from "@xterm/addon-unicode11";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { type ILinkProvider, type ITheme, Terminal as XTerm } from "@xterm/xterm";
import {
  Check,
  ChevronDown,
  ChevronUp,
  Eye,
  EyeOff,
  GitBranch,
  Hand,
  Lock,
  PanelRightClose,
  Plus,
  Search,
  Terminal as TerminalIcon,
  X,
} from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  ShellProfile_Serialize,
  TerminalHandoffAction,
  TerminalMeta_Serialize,
} from "../../bindings/tauri";
import { parseInlineFileReference } from "../../lib/fileLinks";
import { useTheme } from "../../lib/theme";
import { useAppSelector } from "../../stores/appStore";
import { clampSplitPaneWidth } from "../chat/splitPaneBounds";
import { TerminalStreamSession } from "./terminalStreamRegistry";

const TERMINAL_SPLIT_WIDTH_KEY = "seri.terminalSplitWidthPx";
const DEFAULT_WIDTH_PX = 560;
const MIN_WIDTH_PX = 360;
const MAX_VIEWPORT_RATIO = 0.68;
const RESIZE_DEBOUNCE_MS = 50;

const DARK_XTERM_THEME: ITheme = {
  background: "#060605",
  foreground: "#f4f1ea",
  cursor: "#f4f1ea",
  cursorAccent: "#060605",
  selectionBackground: "rgba(228, 96, 48, 0.26)",
  selectionInactiveBackground: "rgba(244, 241, 234, 0.12)",
  black: "#151512",
  red: "#f27e70",
  green: "#5bc08c",
  yellow: "#e2b468",
  blue: "#58a6f0",
  magenta: "#a78bfa",
  cyan: "#45bfa8",
  white: "#e2ddd2",
  brightBlack: "#6a665d",
  brightRed: "#fca5a5",
  brightGreen: "#86efac",
  brightYellow: "#fcd34d",
  brightBlue: "#93c5fd",
  brightMagenta: "#d8b4fe",
  brightCyan: "#67e8f9",
  brightWhite: "#faf8f3",
};

const LIGHT_XTERM_THEME: ITheme = {
  background: "#f4f1ea",
  foreground: "#181715",
  cursor: "#181715",
  cursorAccent: "#f4f1ea",
  selectionBackground: "rgba(200, 67, 24, 0.18)",
  selectionInactiveBackground: "rgba(24, 23, 21, 0.08)",
  black: "#181715",
  red: "#b63232",
  green: "#1d784a",
  yellow: "#9a5d10",
  blue: "#2563ab",
  magenta: "#6b46c1",
  cyan: "#14786c",
  white: "#e4dfd4",
  brightBlack: "#827d72",
  brightRed: "#c92a2f",
  brightGreen: "#238754",
  brightYellow: "#c87414",
  brightBlue: "#1682c4",
  brightMagenta: "#7820bc",
  brightCyan: "#0d9488",
  brightWhite: "#faf8f3",
};

function loadStoredWidth(): number {
  if (typeof window === "undefined") return DEFAULT_WIDTH_PX;
  try {
    const raw = window.localStorage.getItem(TERMINAL_SPLIT_WIDTH_KEY);
    const parsed = raw ? Number.parseInt(raw, 10) : Number.NaN;
    if (Number.isFinite(parsed) && parsed >= MIN_WIDTH_PX) {
      return clampSplitPaneWidth(parsed, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
    }
  } catch {
    // Ignore storage unavailability.
  }
  return clampSplitPaneWidth(DEFAULT_WIDTH_PX, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
}

function cwdBasename(cwd: string): string {
  const cleaned = cwd.replace(/\\/g, "/").replace(/\/+$/, "");
  if (!cleaned) return cwd;
  const parts = cleaned.split("/").filter(Boolean);
  return parts[parts.length - 1] ?? cleaned;
}

function isTerminalWritable(meta: TerminalMeta_Serialize | null): boolean {
  if (!meta) return false;
  return meta.lease.kind === "user-owned" || meta.lease.kind === "paused-for-input";
}

function terminalStatusDotClass(meta: TerminalMeta_Serialize): string {
  if (meta.lease.kind === "paused-for-input" || meta.activity.kind === "awaiting-input") {
    return "bg-[var(--ds-status-orange)]";
  }
  switch (meta.activity.kind) {
    case "running":
    case "alt-screen-tui":
    case "starting":
      return "animate-pulse bg-[var(--ds-status-green-mid)]";
    case "prompt-ready":
      return "bg-[var(--ds-text-secondary)]";
    case "exited":
      return meta.activity.exitCode === 0
        ? "bg-[var(--ds-text-muted)]"
        : "bg-[var(--ds-status-red)]";
    case "stopped":
      return "bg-[var(--ds-text-muted)]";
  }
}

function createWorkspaceFileLinkProvider(
  term: XTerm,
  onOpenFile: (path: string, startLine?: number, endLine?: number) => void,
): ILinkProvider {
  const TOKEN_RE = /[A-Za-z0-9_./\\-]+:\d+(?:-\d+)?(?::\d+)?/g;
  return {
    provideLinks(bufferLineNumber, callback) {
      const line = term.buffer.active.getLine(bufferLineNumber - 1);
      if (!line) {
        callback(undefined);
        return;
      }
      const text = line.translateToString(true);
      const links: Array<{
        range: { start: { x: number; y: number }; end: { x: number; y: number } };
        text: string;
        activate: () => void;
      }> = [];
      TOKEN_RE.lastIndex = 0;
      let match = TOKEN_RE.exec(text);
      while (match !== null) {
        const raw = match[0];
        const parsed = parseInlineFileReference(raw);
        if (parsed) {
          const startX = match.index + 1;
          const endX = match.index + raw.length;
          links.push({
            range: {
              start: { x: startX, y: bufferLineNumber },
              end: { x: endX, y: bufferLineNumber },
            },
            text: raw,
            activate: () => {
              onOpenFile(parsed.path, parsed.startLine, parsed.endLine);
            },
          });
        }
        match = TOKEN_RE.exec(text);
      }
      callback(links.length > 0 ? links : undefined);
    },
  };
}

export function TerminalSplitPane() {
  const { resolved: resolvedTheme } = useTheme();
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const activeSessionId = useAppSelector((s) => s.activeSessionId);
  const sessionsByProject = useAppSelector((s) => s.sessionsByProject);
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const terminals = useAppSelector((s) => s.terminals);
  const terminalShells = useAppSelector((s) => s.terminalShells);
  const terminalShellsLoading = useAppSelector((s) => s.terminalShellsLoading);
  const activeTerminalId = useAppSelector((s) => s.activeTerminalId);
  const terminalScopeFilter = useAppSelector((s) => s.terminalScopeFilter);
  const pendingInterrupt = useAppSelector((s) =>
    s.activeSessionId ? (s.pendingInterruptBySession[s.activeSessionId] ?? null) : null,
  );

  const loadTerminals = useAppSelector((s) => s.loadTerminals);
  const loadTerminalShells = useAppSelector((s) => s.loadTerminalShells);
  const closeTerminalSplit = useAppSelector((s) => s.closeTerminalSplit);
  const selectTerminalTab = useAppSelector((s) => s.selectTerminalTab);
  const setTerminalScopeFilter = useAppSelector((s) => s.setTerminalScopeFilter);
  const createUserTerminal = useAppSelector((s) => s.createUserTerminal);
  const attachTerminalStream = useAppSelector((s) => s.attachTerminalStream);
  const detachTerminalStream = useAppSelector((s) => s.detachTerminalStream);
  const writeUserTerminal = useAppSelector((s) => s.writeUserTerminal);
  const resizeTerminal = useAppSelector((s) => s.resizeTerminal);
  const ackTerminalStream = useAppSelector((s) => s.ackTerminalStream);
  const takeTerminalControl = useAppSelector((s) => s.takeTerminalControl);
  const handBackTerminal = useAppSelector((s) => s.handBackTerminal);
  const setTerminalShare = useAppSelector((s) => s.setTerminalShare);
  const closeTerminal = useAppSelector((s) => s.closeTerminal);
  const openCodeFile = useAppSelector((s) => s.openCodeFile);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);

  const [paneWidthPx, setPaneWidthPx] = useState<number>(loadStoredWidth);
  const [resizing, setResizing] = useState(false);
  const [shellPickerOpen, setShellPickerOpen] = useState(false);
  const [searchOpen, setSearchOpen] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchFound, setSearchFound] = useState<boolean | null>(null);
  const [readOnlyNotice, setReadOnlyNotice] = useState(false);
  const [handoffBusy, setHandoffBusy] = useState(false);
  const [spawningShell, setSpawningShell] = useState(false);
  const [streamError, setStreamError] = useState<string | null>(null);

  const sectionRef = useRef<HTMLElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const shellPickerRef = useRef<HTMLDivElement>(null);
  const latestWidthRef = useRef(paneWidthPx);
  latestWidthRef.current = paneWidthPx;
  const resolvedThemeRef = useRef(resolvedTheme);
  resolvedThemeRef.current = resolvedTheme;

  const xtermRef = useRef<XTerm | null>(null);
  const fitAddonRef = useRef<FitAddon | null>(null);
  const searchAddonRef = useRef<SearchAddon | null>(null);
  const streamSessionRef = useRef<TerminalStreamSession | null>(null);
  const activeMetaRef = useRef<TerminalMeta_Serialize | null>(null);
  const didInitialAutoSpawnRef = useRef(false);
  const readOnlyNoticeTimerRef = useRef<number | null>(null);

  // Child sessions spawned under the active session (e.g. swarm/subagent workers).
  const childSessionIds = useMemo(() => {
    const set = new Set<string>();
    if (!activeSessionId) return set;
    const list = sessionsByProject[activeProjectId] ?? [];
    for (const s of list) {
      if (s.parentSessionId === activeSessionId) {
        set.add(s.id);
      }
    }
    return set;
  }, [activeProjectId, activeSessionId, sessionsByProject]);

  const projectTerminals = useMemo(
    () => terminals.filter((t) => t.projectId === activeProjectId),
    [activeProjectId, terminals],
  );

  const sessionTerminals = useMemo(() => {
    if (!activeSessionId) return projectTerminals;
    return projectTerminals.filter(
      (t) =>
        t.sessionId === activeSessionId ||
        (t.sessionId !== null && childSessionIds.has(t.sessionId)) ||
        t.sessionId === null,
    );
  }, [activeSessionId, childSessionIds, projectTerminals]);

  const hasOtherProjectTerminals = projectTerminals.length > sessionTerminals.length;

  const visibleTerminals = useMemo(() => {
    if (terminalScopeFilter === "project" && hasOtherProjectTerminals) {
      return projectTerminals;
    }
    return sessionTerminals;
  }, [hasOtherProjectTerminals, projectTerminals, sessionTerminals, terminalScopeFilter]);

  const activeTerminal = useMemo(() => {
    if (activeTerminalId) {
      const exact = visibleTerminals.find((t) => t.id === activeTerminalId);
      if (exact) return exact;
      const inAll = terminals.find((t) => t.id === activeTerminalId);
      if (inAll) return inAll;
    }
    return visibleTerminals[0] ?? null;
  }, [activeTerminalId, terminals, visibleTerminals]);

  activeMetaRef.current = activeTerminal;

  const activeHandoff = useMemo(() => {
    if (
      pendingInterrupt?.kind === "terminal-handoff" &&
      activeTerminal &&
      pendingInterrupt.terminalId === activeTerminal.id
    ) {
      return pendingInterrupt;
    }
    return null;
  }, [activeTerminal, pendingInterrupt]);

  // Keep activeTerminalId aligned if a tab vanished.
  useEffect(() => {
    if (activeTerminal && activeTerminal.id !== activeTerminalId) {
      selectTerminalTab(activeTerminal.id);
    }
  }, [activeTerminal, activeTerminalId, selectTerminalTab]);

  // Initial mount: refresh metadata + spawn a default OS shell once if zero terminals exist.
  useEffect(() => {
    let cancelled = false;
    void loadTerminals(activeProjectId).then((loaded) => {
      if (cancelled || didInitialAutoSpawnRef.current) return;
      didInitialAutoSpawnRef.current = true;
      const relevant = loaded.filter(
        (t) =>
          t.projectId === activeProjectId &&
          (!activeSessionId || t.sessionId === activeSessionId || t.sessionId === null),
      );
      if (relevant.length === 0) {
        setSpawningShell(true);
        void createUserTerminal().finally(() => {
          if (!cancelled) setSpawningShell(false);
        });
      }
    });
    return () => {
      cancelled = true;
    };
  }, [activeProjectId, activeSessionId, createUserTerminal, loadTerminals]);

  // Close shell picker popover on outside click / Escape.
  useEffect(() => {
    if (!shellPickerOpen) return;
    const handlePointerDown = (event: MouseEvent) => {
      if (
        shellPickerRef.current &&
        event.target instanceof Node &&
        !shellPickerRef.current.contains(event.target)
      ) {
        setShellPickerOpen(false);
      }
    };
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        setShellPickerOpen(false);
      }
    };
    window.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("keydown", handleKeyDown);
    return () => {
      window.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("keydown", handleKeyDown);
    };
  }, [shellPickerOpen]);

  // Re-clamp split width on window resize or sidebar toggle.
  useEffect(() => {
    void sidebarOpen;
    const reclamp = () => {
      const containerW = sectionRef.current?.parentElement?.clientWidth ?? window.innerWidth;
      setPaneWidthPx((prev) =>
        clampSplitPaneWidth(prev, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO, containerW),
      );
    };
    const raf = window.requestAnimationFrame(reclamp);
    window.addEventListener("resize", reclamp);
    return () => {
      window.cancelAnimationFrame(raf);
      window.removeEventListener("resize", reclamp);
    };
  }, [sidebarOpen]);

  // Smooth drag resize handle.
  useEffect(() => {
    if (!resizing) return;
    const handlePointerMove = (event: PointerEvent) => {
      const containerW = sectionRef.current?.parentElement?.clientWidth ?? window.innerWidth;
      const next = clampSplitPaneWidth(
        window.innerWidth - event.clientX,
        MIN_WIDTH_PX,
        MAX_VIEWPORT_RATIO,
        containerW,
      );
      latestWidthRef.current = next;
      sectionRef.current?.style.setProperty("--terminal-split-width", `${next}px`);
    };
    const handlePointerUp = () => {
      const finalWidth = latestWidthRef.current;
      setPaneWidthPx(finalWidth);
      setResizing(false);
      try {
        window.localStorage.setItem(TERMINAL_SPLIT_WIDTH_KEY, String(finalWidth));
      } catch {
        // Ignore storage errors.
      }
    };
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);
    return () => {
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
    };
  }, [resizing]);

  useEffect(() => {
    if (!resizing) {
      sectionRef.current?.style.removeProperty("--terminal-split-width");
    }
  }, [resizing]);

  // Cleanup timers on unmount.
  useEffect(() => {
    return () => {
      if (readOnlyNoticeTimerRef.current !== null) {
        window.clearTimeout(readOnlyNoticeTimerRef.current);
      }
    };
  }, []);

  const flashReadOnlyNotice = useCallback(() => {
    setReadOnlyNotice(true);
    if (readOnlyNoticeTimerRef.current !== null) {
      window.clearTimeout(readOnlyNoticeTimerRef.current);
    }
    readOnlyNoticeTimerRef.current = window.setTimeout(() => {
      readOnlyNoticeTimerRef.current = null;
      setReadOnlyNotice(false);
    }, 2400);
  }, []);

  // Mount single @xterm/xterm instance for the lifetime of TerminalSplitPane.
  useEffect(() => {
    const container = stageRef.current;
    if (!container) return;

    const term = new XTerm({
      allowProposedApi: true,
      cursorBlink: true,
      cursorStyle: "bar",
      fontFamily:
        '"JetBrains Mono", "Cascadia Code", ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace',
      fontSize: 12.5,
      lineHeight: 1.38,
      scrollback: 5000,
      theme: resolvedThemeRef.current === "dark" ? DARK_XTERM_THEME : LIGHT_XTERM_THEME,
      convertEol: false,
    });

    const fitAddon = new FitAddon();
    const searchAddon = new SearchAddon();
    const unicodeAddon = new Unicode11Addon();
    const webLinksAddon = new WebLinksAddon();
    term.loadAddon(fitAddon);
    term.loadAddon(searchAddon);
    term.loadAddon(unicodeAddon);
    term.loadAddon(webLinksAddon);
    term.unicode.activeVersion = "11";

    // Suppress automatic DSR / DA1 terminal query replies on snapshot replay.
    term.parser.registerCsiHandler({ final: "n" }, () => true);
    term.parser.registerCsiHandler({ final: "c" }, () => true);

    term.open(container);

    // Attempt WebGL renderer with automatic graceful fallback to DOM canvas.
    let webglAddon: WebglAddon | null = null;
    try {
      const candidate = new WebglAddon();
      candidate.onContextLoss(() => {
        candidate.dispose();
        webglAddon = null;
      });
      term.loadAddon(candidate);
      webglAddon = candidate;
    } catch {
      webglAddon = null;
    }

    const linkDisposable = term.registerLinkProvider(
      createWorkspaceFileLinkProvider(term, (path, startLine, endLine) => {
        openCodeFile(path, startLine, endLine);
      }),
    );

    term.attachCustomKeyEventHandler((event) => {
      if (event.type !== "keydown") return true;
      const mod = event.ctrlKey || event.metaKey;
      // Allow global app shortcuts to toggle terminal or open new tab.
      if (event.ctrlKey && !event.altKey && event.key === "`") {
        return false;
      }
      if (event.metaKey && !event.ctrlKey && !event.altKey && event.key.toLowerCase() === "j") {
        return false;
      }
      // Inline search toggle (Ctrl+F / Cmd+F).
      if (mod && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "f") {
        event.preventDefault();
        setSearchOpen(true);
        window.requestAnimationFrame(() => searchInputRef.current?.focus());
        return false;
      }
      // Windows / Linux smart Ctrl+C (copy selection if present, else pass SIGINT).
      if (
        event.ctrlKey &&
        !event.metaKey &&
        !event.altKey &&
        !event.shiftKey &&
        event.key.toLowerCase() === "c" &&
        term.hasSelection()
      ) {
        const selection = term.getSelection();
        if (selection) {
          void navigator.clipboard?.writeText(selection).catch(() => {});
          term.clearSelection();
          return false;
        }
      }
      // Ctrl+V / Ctrl+Shift+V paste.
      if (
        event.ctrlKey &&
        !event.metaKey &&
        !event.altKey &&
        event.key.toLowerCase() === "v" &&
        typeof navigator !== "undefined" &&
        navigator.clipboard?.readText
      ) {
        event.preventDefault();
        void navigator.clipboard
          .readText()
          .then((clip) => {
            if (clip) term.paste(clip);
          })
          .catch(() => {});
        return false;
      }
      return true;
    });

    const dataDisposable = term.onData((data) => {
      const meta = activeMetaRef.current;
      if (!meta) return;
      if (!isTerminalWritable(meta)) {
        flashReadOnlyNotice();
        return;
      }
      void writeUserTerminal(meta.id, data, meta.lease.leaseEpoch).catch((err) => {
        setStreamError(err instanceof Error ? err.message : String(err));
      });
    });

    try {
      fitAddon.fit();
    } catch {
      // Container may not have layout metrics yet in jsdom.
    }

    xtermRef.current = term;
    fitAddonRef.current = fitAddon;
    searchAddonRef.current = searchAddon;

    const streamSession = new TerminalStreamSession({
      attach: attachTerminalStream,
      detach: detachTerminalStream,
      ack: ackTerminalStream,
    });
    streamSessionRef.current = streamSession;

    let resizeTimer: number | null = null;
    const triggerFitAndResize = () => {
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      resizeTimer = window.setTimeout(() => {
        resizeTimer = null;
        try {
          fitAddon.fit();
        } catch {
          return;
        }
        const meta = activeMetaRef.current;
        if (meta && term.cols >= 20 && term.rows >= 6) {
          void resizeTerminal(meta.id, term.cols, term.rows).catch(() => {});
        }
      }, RESIZE_DEBOUNCE_MS);
    };

    const observer =
      typeof ResizeObserver !== "undefined" ? new ResizeObserver(triggerFitAndResize) : null;
    observer?.observe(container);

    return () => {
      if (resizeTimer !== null) window.clearTimeout(resizeTimer);
      observer?.disconnect();
      streamSession.dispose();
      streamSessionRef.current = null;
      dataDisposable.dispose();
      linkDisposable.dispose();
      webglAddon?.dispose();
      term.dispose();
      xtermRef.current = null;
      fitAddonRef.current = null;
      searchAddonRef.current = null;
    };
  }, [
    ackTerminalStream,
    attachTerminalStream,
    detachTerminalStream,
    flashReadOnlyNotice,
    openCodeFile,
    resizeTerminal,
    writeUserTerminal,
  ]);

  // Sync xterm theme cleanly on Dark <-> Light changes without losing buffer.
  useEffect(() => {
    const term = xtermRef.current;
    if (!term) return;
    term.options.theme = resolvedTheme === "dark" ? DARK_XTERM_THEME : LIGHT_XTERM_THEME;
  }, [resolvedTheme]);

  // Attach / switch active terminal stream with instant Snapshot replay.
  const activeId = activeTerminal?.id ?? null;
  useEffect(() => {
    const term = xtermRef.current;
    const fitAddon = fitAddonRef.current;
    const session = streamSessionRef.current;
    if (!term || !session) return;

    setStreamError(null);
    setReadOnlyNotice(false);

    if (!activeId) {
      void session.detach();
      term.reset();
      return;
    }

    let cancelled = false;
    try {
      fitAddon?.fit();
    } catch {
      // Ignore layout measurement error in headless environments.
    }
    const cols = Math.max(20, Math.min(250, term.cols || 100));
    const rows = Math.max(6, Math.min(100, term.rows || 32));

    term.reset();
    void session
      .attach(activeId, cols, rows, {
        onSnapshot: (ansi) => {
          if (cancelled) return;
          term.reset();
          if (ansi.length > 0) {
            term.write(ansi);
          }
          term.scrollToBottom();
        },
        onData: (chunk) => {
          if (cancelled) return;
          term.write(chunk);
        },
        onClosed: (exitCode) => {
          if (cancelled) return;
          const label =
            exitCode === null ? "Process exited" : `Process exited with code ${exitCode}`;
          term.write(`\r\n\x1b[2m[${label}]\x1b[0m\r\n`);
        },
      })
      .then(() => {
        if (!cancelled) {
          term.focus();
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setStreamError(err instanceof Error ? err.message : String(err));
        }
      });

    return () => {
      cancelled = true;
    };
  }, [activeId]);

  const handleOpenShellPicker = () => {
    const next = !shellPickerOpen;
    setShellPickerOpen(next);
    if (next && terminalShells.length === 0) {
      void loadTerminalShells(false);
    }
  };

  const handleSpawnShell = async (shellProfile?: ShellProfile_Serialize) => {
    setShellPickerOpen(false);
    setSpawningShell(true);
    try {
      await createUserTerminal({
        shellId: shellProfile?.id ?? null,
        label: shellProfile?.label ?? null,
      });
    } finally {
      setSpawningShell(false);
    }
  };

  const handleSearch = (direction: "next" | "prev", queryOverride?: string) => {
    const q = queryOverride ?? searchQuery;
    const addon = searchAddonRef.current;
    if (!addon || !q) {
      setSearchFound(null);
      return;
    }
    const found = direction === "next" ? addon.findNext(q) : addon.findPrevious(q);
    setSearchFound(found);
  };

  const handleResolveHandoff = async (action: TerminalHandoffAction) => {
    if (!activeHandoff || !activeSessionId || handoffBusy) return;
    setHandoffBusy(true);
    try {
      await resolveInterrupt(activeSessionId, activeHandoff.interruptId, {
        kind: "terminal-handoff-decision",
        action,
        note: null,
      });
    } finally {
      setHandoffBusy(false);
    }
  };

  const writable = isTerminalWritable(activeTerminal);
  const isUserOwned = activeTerminal?.lease.kind === "user-owned";
  const isSharedWithAgent =
    activeTerminal?.lease.kind === "user-owned" && activeTerminal.lease.allowAgentObserve;
  const isSecretBlind =
    activeTerminal?.lease.kind === "paused-for-input" && activeTerminal.lease.secretBlind;

  return (
    <section
      ref={sectionRef}
      data-testid="terminal-split-pane"
      aria-label="Integrated terminal split view"
      style={{ width: `var(--terminal-split-width, ${paneWidthPx}px)` }}
      className="relative flex min-h-0 shrink-0 flex-col border-l border-[var(--ds-border-subtle)] bg-[var(--ds-bg-canvas)]"
    >
      {/* Left drag resize handle */}
      <hr
        aria-orientation="vertical"
        aria-label="Resize terminal pane"
        data-testid="terminal-split-resize-handle"
        onPointerDown={(e) => {
          e.preventDefault();
          setResizing(true);
        }}
        className={`absolute top-0 bottom-0 -left-1 z-20 m-0 h-full w-2 cursor-col-resize border-0 transition-colors ${
          resizing
            ? "bg-[var(--ds-border-strong)]/60"
            : "bg-transparent hover:bg-[var(--ds-border-strong)]/35"
        }`}
      />

      {/* Slim 34px monochrome tab bar */}
      <div className="flex h-[34px] shrink-0 items-center justify-between gap-1 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-bg-canvas)] px-2">
        <div
          role="tablist"
          aria-label="Open terminals"
          className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto [scrollbar-width:none]"
        >
          {visibleTerminals.map((tab) => {
            const isActive = activeTerminal?.id === tab.id;
            return (
              <div
                key={tab.id}
                className={`group flex max-w-[180px] shrink-0 items-center gap-1 rounded-[6px] px-2 py-0.5 text-[11.5px] transition-colors ${
                  isActive
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={isActive}
                  data-testid={`terminal-tab-${tab.id}`}
                  title={`${tab.label} · ${tab.shellLabel} · ${tab.currentCwd}`}
                  onClick={() => selectTerminalTab(tab.id)}
                  className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 truncate text-left outline-none"
                >
                  <span
                    aria-hidden="true"
                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${terminalStatusDotClass(tab)}`}
                  />
                  {tab.worktreeBranch && (
                    <GitBranch
                      className="h-3 w-3 shrink-0 text-[var(--ds-accent)]"
                      strokeWidth={1.65}
                    />
                  )}
                  <span className="truncate font-medium">{tab.label}</span>
                </button>
                <button
                  type="button"
                  aria-label={`Close ${tab.label}`}
                  data-testid={`terminal-tab-close-${tab.id}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    void closeTerminal(tab.id);
                  }}
                  className={`inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-opacity hover:bg-[var(--ds-bg-active)] hover:text-[var(--ds-text-primary)] ${
                    isActive ? "opacity-75 hover:opacity-100" : "opacity-0 group-hover:opacity-100"
                  }`}
                >
                  <X className="h-2.5 w-2.5" strokeWidth={1.8} />
                </button>
              </div>
            );
          })}
        </div>

        {/* Right tab bar controls */}
        <div className="flex shrink-0 items-center gap-0.5">
          {hasOtherProjectTerminals && (
            <button
              type="button"
              data-testid="terminal-scope-toggle"
              title="Toggle between session terminals and all project terminals"
              onClick={() =>
                setTerminalScopeFilter(terminalScopeFilter === "session" ? "project" : "session")
              }
              className="ds-focus-ring mr-0.5 rounded-[5px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 text-[10px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:text-[var(--ds-text-primary)]"
            >
              {terminalScopeFilter === "session"
                ? `Session (${sessionTerminals.length})`
                : `Project (${projectTerminals.length})`}
            </button>
          )}

          {/* Quick new default shell tab + OS shell profile dropdown */}
          <div ref={shellPickerRef} className="relative flex items-center">
            <button
              type="button"
              data-testid="terminal-new-tab-btn"
              aria-label="New terminal tab"
              title="New terminal tab (default OS shell)"
              disabled={spawningShell}
              onClick={() => void handleSpawnShell()}
              className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-l-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-45"
            >
              <Plus className="h-3.5 w-3.5" strokeWidth={1.7} />
            </button>
            <button
              type="button"
              data-testid="terminal-shell-picker-btn"
              aria-label="Choose shell profile"
              aria-expanded={shellPickerOpen}
              aria-haspopup="menu"
              title="Launch specific OS shell"
              onClick={handleOpenShellPicker}
              className="ds-focus-ring inline-flex h-6 w-4 items-center justify-center rounded-r-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            >
              <ChevronDown className="h-3 w-3" strokeWidth={1.7} />
            </button>

            {shellPickerOpen && (
              <div
                role="menu"
                data-testid="terminal-shell-picker-menu"
                className="ds-menu ds-animate-popover absolute top-7 right-0 z-40 w-56 rounded-[10px] bg-[var(--ds-bg-elevated)] p-1"
              >
                <div className="px-2 py-1 text-[10px] font-medium tracking-wide text-[var(--ds-text-muted)] uppercase">
                  Detected OS Shells
                </div>
                {terminalShellsLoading && terminalShells.length === 0 ? (
                  <div className="px-2 py-2 text-[11.5px] text-[var(--ds-text-muted)]">
                    Detecting shells…
                  </div>
                ) : terminalShells.length === 0 ? (
                  <div className="px-2 py-2 text-[11.5px] text-[var(--ds-text-muted)]">
                    No shells detected
                  </div>
                ) : (
                  terminalShells.map((shell) => (
                    <button
                      key={shell.id}
                      type="button"
                      role="menuitem"
                      data-testid={`terminal-shell-option-${shell.id}`}
                      onClick={() => void handleSpawnShell(shell)}
                      className="flex w-full items-center justify-between gap-2 rounded-[6px] px-2 py-1.5 text-left text-[12px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      <span className="flex min-w-0 items-center gap-1.5 truncate">
                        <TerminalIcon className="h-3 w-3 shrink-0 opacity-70" strokeWidth={1.6} />
                        <span className="truncate">{shell.label}</span>
                      </span>
                      {shell.isOsDefault && (
                        <span className="shrink-0 rounded-[4px] bg-[var(--ds-bg-recessed)] px-1.5 py-0.5 font-mono text-[9.5px] text-[var(--ds-text-muted)]">
                          default
                        </span>
                      )}
                    </button>
                  ))
                )}
              </div>
            )}
          </div>

          <button
            type="button"
            data-testid="terminal-search-toggle-btn"
            aria-label="Search terminal output"
            title="Find in terminal (Ctrl+F)"
            onClick={() => {
              setSearchOpen((prev) => {
                const next = !prev;
                if (next) {
                  window.requestAnimationFrame(() => searchInputRef.current?.focus());
                } else {
                  setSearchFound(null);
                }
                return next;
              });
            }}
            className={`ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[5px] transition-colors ${
              searchOpen
                ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
            }`}
          >
            <Search className="h-3 w-3" strokeWidth={1.7} />
          </button>

          <button
            type="button"
            data-testid="terminal-split-hide-btn"
            aria-label="Hide terminal pane"
            title="Hide terminal split (keeps running shells alive)"
            onClick={closeTerminalSplit}
            className="ds-focus-ring inline-flex h-6 w-6 items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <PanelRightClose className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
        </div>
      </div>

      {/* Slim contextual status & ownership bar */}
      {activeTerminal && (
        <div
          data-testid="terminal-status-bar"
          className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-bg-elevated)]/60 px-2.5 py-1 text-[11px]"
        >
          <div className="flex min-w-0 items-center gap-2">
            <span className="truncate font-mono text-[10.5px] text-[var(--ds-text-muted)]">
              {activeTerminal.shellLabel}
            </span>
            <span className="text-[var(--ds-border-strong)]">·</span>
            <span
              data-testid="terminal-active-cwd"
              title={activeTerminal.currentCwd}
              className="truncate font-mono text-[10.5px] text-[var(--ds-text-secondary)]"
            >
              {cwdBasename(activeTerminal.currentCwd)}
            </span>
          </div>

          <div className="flex shrink-0 items-center gap-1.5">
            {activeTerminal.lease.kind === "paused-for-input" ? (
              <>
                <span
                  data-testid="terminal-ownership-badge"
                  className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-warning-bg)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-warning-text)]"
                >
                  {isSecretBlind ? (
                    <Lock className="h-2.5 w-2.5" strokeWidth={1.8} />
                  ) : (
                    <Hand className="h-2.5 w-2.5" strokeWidth={1.8} />
                  )}
                  <span>
                    {isSecretBlind ? "Secret input (hidden from agent)" : "Waiting for input"}
                  </span>
                </span>
                {activeHandoff && (
                  <>
                    <button
                      type="button"
                      data-testid="terminal-handoff-continue-btn"
                      disabled={handoffBusy}
                      onClick={() => void handleResolveHandoff("continue")}
                      className="inline-flex items-center gap-1 rounded-[5px] bg-[var(--ds-bg-inverted)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
                    >
                      <Check className="h-2.5 w-2.5" strokeWidth={2} />
                      <span>Done, continue</span>
                    </button>
                    <button
                      type="button"
                      data-testid="terminal-handoff-cancel-btn"
                      disabled={handoffBusy}
                      onClick={() => void handleResolveHandoff("cancel")}
                      className="rounded-[5px] px-1.5 py-0.5 text-[10.5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                    >
                      Cancel
                    </button>
                  </>
                )}
              </>
            ) : isUserOwned ? (
              <>
                <span
                  data-testid="terminal-ownership-badge"
                  className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)]"
                >
                  You controlling
                </span>
                <button
                  type="button"
                  data-testid="terminal-share-toggle-btn"
                  aria-pressed={isSharedWithAgent}
                  title={
                    isSharedWithAgent
                      ? "Agent can observe output in this tab (click to make private)"
                      : "Private manual terminal (click to let agent observe output)"
                  }
                  onClick={() => void setTerminalShare(activeTerminal.id, !isSharedWithAgent)}
                  className={`inline-flex items-center gap-1 rounded-[5px] px-1.5 py-0.5 text-[10.5px] transition-colors ${
                    isSharedWithAgent
                      ? "bg-[var(--ds-accent-soft)] text-[var(--ds-accent)]"
                      : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  }`}
                >
                  {isSharedWithAgent ? (
                    <Eye className="h-3 w-3" strokeWidth={1.65} />
                  ) : (
                    <EyeOff className="h-3 w-3" strokeWidth={1.65} />
                  )}
                  <span>{isSharedWithAgent ? "Shared" : "Private"}</span>
                </button>
                {activeTerminal.sessionId && (
                  <button
                    type="button"
                    data-testid="terminal-hand-back-btn"
                    onClick={() =>
                      void handBackTerminal(activeTerminal.id, activeTerminal.sessionId as string)
                    }
                    className="rounded-[5px] px-1.5 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                  >
                    Hand back
                  </button>
                )}
              </>
            ) : (
              <>
                <span
                  data-testid="terminal-ownership-badge"
                  className="inline-flex items-center gap-1 rounded-full bg-[var(--ds-bg-recessed)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-primary)]"
                >
                  <span className="h-1.5 w-1.5 rounded-full bg-[var(--ds-status-green-mid)]" />
                  <span>Agent controlling</span>
                </span>
                <button
                  type="button"
                  data-testid="terminal-take-control-btn"
                  onClick={() => void takeTerminalControl(activeTerminal.id)}
                  className="inline-flex items-center gap-1 rounded-[5px] bg-[var(--ds-bg-inverted)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)]"
                >
                  <Hand className="h-2.5 w-2.5" strokeWidth={1.8} />
                  <span>Take Control</span>
                </button>
              </>
            )}
          </div>
        </div>
      )}

      {/* Inline search bar */}
      {searchOpen && (
        <div
          data-testid="terminal-search-bar"
          className="flex shrink-0 items-center gap-1.5 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-bg-elevated)] px-2.5 py-1.5"
        >
          <Search className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
          <input
            ref={searchInputRef}
            type="text"
            data-testid="terminal-search-input"
            aria-label="Search terminal output"
            placeholder="Find in terminal…"
            value={searchQuery}
            onChange={(e) => {
              const val = e.target.value;
              setSearchQuery(val);
              handleSearch("next", val);
            }}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                handleSearch(e.shiftKey ? "prev" : "next");
              } else if (e.key === "Escape") {
                e.preventDefault();
                setSearchOpen(false);
                setSearchFound(null);
                xtermRef.current?.focus();
              }
            }}
            className="min-w-0 flex-1 bg-transparent font-mono text-[11.5px] text-[var(--ds-text-primary)] outline-none placeholder:text-[var(--ds-text-muted)]"
          />
          {searchQuery && (
            <span
              data-testid="terminal-search-status"
              className={`shrink-0 font-mono text-[10px] ${
                searchFound === false
                  ? "text-[var(--ds-danger-text)]"
                  : "text-[var(--ds-text-muted)]"
              }`}
            >
              {searchFound === false ? "No match" : searchFound === true ? "Match" : ""}
            </span>
          )}
          <button
            type="button"
            aria-label="Previous match"
            onClick={() => handleSearch("prev")}
            className="inline-flex h-5 w-5 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <ChevronUp className="h-3 w-3" strokeWidth={1.7} />
          </button>
          <button
            type="button"
            aria-label="Next match"
            onClick={() => handleSearch("next")}
            className="inline-flex h-5 w-5 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <ChevronDown className="h-3 w-3" strokeWidth={1.7} />
          </button>
          <button
            type="button"
            aria-label="Close search"
            onClick={() => {
              setSearchOpen(false);
              setSearchFound(null);
              xtermRef.current?.focus();
            }}
            className="inline-flex h-5 w-5 items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <X className="h-3 w-3" strokeWidth={1.7} />
          </button>
        </div>
      )}

      {streamError && (
        <div
          role="alert"
          data-testid="terminal-stream-error"
          className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-danger-bg)] px-3 py-1.5 text-[11px] text-[var(--ds-danger-text)]"
        >
          <span className="truncate">{streamError}</span>
          <button
            type="button"
            onClick={() => setStreamError(null)}
            className="shrink-0 text-[10px] underline opacity-80 hover:opacity-100"
          >
            Dismiss
          </button>
        </div>
      )}

      {readOnlyNotice && !writable && (
        <div
          data-testid="terminal-readonly-notice"
          className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-bg-elevated)] px-3 py-1 text-[11px] text-[var(--ds-text-secondary)]"
        >
          <span>Agent is currently controlling this terminal. Click Take Control to type.</span>
          {activeTerminal && (
            <button
              type="button"
              onClick={() => {
                setReadOnlyNotice(false);
                void takeTerminalControl(activeTerminal.id);
              }}
              className="shrink-0 rounded-[4px] bg-[var(--ds-bg-inverted)] px-2 py-0.5 text-[10.5px] font-medium text-[var(--ds-text-inverted)]"
            >
              Take Control
            </button>
          )}
        </div>
      )}

      {/* Main xterm viewport container */}
      <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden bg-[var(--ds-bg-canvas)]">
        <div
          ref={stageRef}
          data-testid="terminal-xterm-stage"
          data-terminal-id={activeTerminal?.id ?? ""}
          className={`h-full w-full p-2 ${activeTerminal ? "block" : "hidden"}`}
        />

        {!activeTerminal && (
          <div
            data-testid="terminal-empty-state"
            className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center"
          >
            <TerminalIcon className="h-6 w-6 text-[var(--ds-text-muted)]" strokeWidth={1.5} />
            <div className="flex flex-col gap-1">
              <p className="text-[13px] font-medium text-[var(--ds-text-primary)]">
                No active terminals
              </p>
              <p className="text-[11.5px] text-[var(--ds-text-muted)]">
                Open a native shell tab in your project workspace.
              </p>
            </div>
            <button
              type="button"
              data-testid="terminal-empty-new-btn"
              disabled={spawningShell}
              onClick={() => void handleSpawnShell()}
              className="inline-flex items-center gap-1.5 rounded-[7px] bg-[var(--ds-bg-inverted)] px-3 py-1.5 text-[12px] font-medium text-[var(--ds-text-inverted)] transition-colors hover:bg-[var(--ds-bg-inverted-hover)] disabled:opacity-45"
            >
              <Plus className="h-3.5 w-3.5" strokeWidth={1.8} />
              <span>{spawningShell ? "Starting shell…" : "New Terminal"}</span>
            </button>
          </div>
        )}
      </div>
    </section>
  );
}
