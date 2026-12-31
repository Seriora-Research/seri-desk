import {
  Check,
  ChevronRight,
  Copy,
  Download,
  ExternalLink,
  FileCode2,
  Image as ImageIcon,
  PanelRightClose,
  RotateCw,
  WrapText,
  X,
} from "lucide-react";
import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { WorkspaceFilePreview } from "../../bindings/tauri";
import {
  extractFileName,
  fileAccentDotClass,
  formatFileSize,
  formatLineRangeSuffix,
  inferLanguageFromPath,
  isImageFilePath,
} from "../../lib/fileLinks";
import { formatError } from "../../lib/ipc";
import { useAppSelector } from "../../stores/appStore";
import { type CodeToken, tokenizeLine } from "./MarkdownContent";
import { clampSplitPaneWidth } from "./splitPaneBounds";

const CODE_SPLIT_WIDTH_KEY = "seri.codeSplitWidthPx";
const DEFAULT_WIDTH_PX = 600;
const MIN_WIDTH_PX = 360;
const MAX_VIEWPORT_RATIO = 0.68;

const TOKEN_COLORS: Record<CodeToken["kind"], string> = {
  plain: "text-[var(--ds-text-primary)]",
  comment: "text-[var(--ds-text-muted)] italic",
  string: "text-[var(--ds-success-text)]",
  keyword: "text-[var(--ds-status-blue)]",
  number: "text-[var(--ds-warning-text)]",
};

function loadStoredWidth(): number {
  if (typeof window === "undefined") return DEFAULT_WIDTH_PX;
  try {
    const raw = window.localStorage.getItem(CODE_SPLIT_WIDTH_KEY);
    const parsed = raw ? Number.parseInt(raw, 10) : Number.NaN;
    if (Number.isFinite(parsed) && parsed >= MIN_WIDTH_PX) {
      return clampSplitPaneWidth(parsed, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
    }
  } catch {
    // Ignore storage unavailability.
  }
  return clampSplitPaneWidth(DEFAULT_WIDTH_PX, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
}

const CodeViewerRow = memo(function CodeViewerRow({
  lineNumber,
  text,
  language,
  highlighted,
  wrap,
  onSelectLine,
}: {
  lineNumber: number;
  text: string;
  language: string;
  highlighted: boolean;
  wrap: boolean;
  onSelectLine: (line: number) => void;
}) {
  const tokens = useMemo(() => tokenizeLine(text, language), [text, language]);
  return (
    <div
      data-code-line={lineNumber}
      data-highlighted={highlighted ? "true" : undefined}
      className={`group flex min-w-full border-l-2 transition-colors duration-150 ${
        highlighted
          ? "border-[var(--ds-accent)]/80 bg-[var(--ds-accent)]/12"
          : "border-transparent hover:bg-[var(--ds-bg-hover)]/45"
      }`}
    >
      <button
        type="button"
        tabIndex={-1}
        onClick={() => onSelectLine(lineNumber)}
        className={`w-12 shrink-0 cursor-pointer pr-3 pl-2 text-right font-mono text-[11px] leading-[1.6] tabular-nums select-none transition-colors ${
          highlighted
            ? "font-medium text-[var(--ds-text-primary)]"
            : "text-[var(--ds-text-muted)]/70 group-hover:text-[var(--ds-text-secondary)]"
        }`}
      >
        {lineNumber}
      </button>
      <div
        className={`min-w-0 flex-1 pr-4 font-mono text-[12.5px] leading-[1.6] ${
          wrap ? "whitespace-pre-wrap break-words" : "whitespace-pre"
        }`}
      >
        {tokens.length === 0
          ? "\u00A0"
          : tokens.map((token) =>
              token.kind === "plain" ? (
                token.text
              ) : (
                <span key={token.offset} className={TOKEN_COLORS[token.kind]}>
                  {token.text}
                </span>
              ),
            )}
      </div>
    </div>
  );
});

export function CodeSplitPane() {
  const openCodeFiles = useAppSelector((s) => s.openCodeFiles);
  const activeCodeFilePath = useAppSelector((s) => s.activeCodeFilePath);
  const codeFileReloadNonce = useAppSelector((s) => s.codeFileReloadNonce);
  const activeProjectId = useAppSelector((s) => s.activeProjectId);
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const selectCodeFileTab = useAppSelector((s) => s.selectCodeFileTab);
  const closeCodeFileTab = useAppSelector((s) => s.closeCodeFileTab);
  const closeCodeSplit = useAppSelector((s) => s.closeCodeSplit);
  const readWorkspaceFilePreview = useAppSelector((s) => s.readWorkspaceFilePreview);
  const saveLocalFileAs = useAppSelector((s) => s.saveLocalFileAs);
  const openPathInOs = useAppSelector((s) => s.openPathInOs);

  const activeTab = useMemo(
    () =>
      activeCodeFilePath
        ? (openCodeFiles.find((t) => t.path === activeCodeFilePath) ?? null)
        : null,
    [openCodeFiles, activeCodeFilePath],
  );

  const [paneWidthPx, setPaneWidthPx] = useState<number>(loadStoredWidth);
  const [resizing, setResizing] = useState(false);
  const [wrapLines, setWrapLines] = useState(false);
  const [copiedCode, setCopiedCode] = useState(false);
  const [copiedPath, setCopiedPath] = useState(false);
  const [savingImage, setSavingImage] = useState(false);
  const [savedImage, setSavedImage] = useState(false);
  const [imageDims, setImageDims] = useState<{ w: number; h: number } | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [preview, setPreview] = useState<WorkspaceFilePreview | null>(null);
  const [selectedLine, setSelectedLine] = useState<number | null>(null);

  const sectionRef = useRef<HTMLElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const latestWidthRef = useRef(paneWidthPx);
  latestWidthRef.current = paneWidthPx;
  const cacheRef = useRef<Map<string, WorkspaceFilePreview>>(new Map());
  const copyTimerRef = useRef<number | null>(null);
  const pathCopyTimerRef = useRef<number | null>(null);
  const saveTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      if (pathCopyTimerRef.current !== null) window.clearTimeout(pathCopyTimerRef.current);
      if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current);
    };
  }, []);

  // Re-clamp split width on window resize or sidebar toggle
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

  // Smooth zero-layout-thrash drag handle via CSS custom property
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
      sectionRef.current?.style.setProperty("--code-split-width", `${next}px`);
    };
    const handlePointerUp = () => {
      const finalWidth = latestWidthRef.current;
      setPaneWidthPx(finalWidth);
      setResizing(false);
      try {
        window.localStorage.setItem(CODE_SPLIT_WIDTH_KEY, String(finalWidth));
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
      sectionRef.current?.style.removeProperty("--code-split-width");
    }
  }, [resizing]);

  const fetchPreview = useCallback(
    async (targetPath: string, forceReload: boolean) => {
      if (!forceReload) {
        const cached = cacheRef.current.get(targetPath);
        if (cached) {
          setPreview(cached);
          setError(null);
          setLoading(false);
          return;
        }
      }
      setLoading(true);
      setError(null);
      try {
        const loaded = await readWorkspaceFilePreview(activeProjectId, targetPath);
        cacheRef.current.set(targetPath, loaded);
        setPreview(loaded);
      } catch (err) {
        setPreview(null);
        setError(formatError(err));
      } finally {
        setLoading(false);
      }
    },
    [activeProjectId, readWorkspaceFilePreview],
  );

  // Load active tab content (refreshing cleanly when re-clicked via reload nonce)
  useEffect(() => {
    if (!activeTab) {
      setPreview(null);
      setError(null);
      return;
    }
    setSelectedLine(null);
    setImageDims(null);
    setSavedImage(false);
    void fetchPreview(activeTab.path, codeFileReloadNonce > 0);
  }, [activeTab?.path, codeFileReloadNonce, fetchPreview, activeTab]);

  // Smoothly scroll to the target startLine once content is rendered
  const targetStartLine = activeTab?.startLine;
  const targetEndLine = activeTab?.endLine ?? targetStartLine;
  useEffect(() => {
    void codeFileReloadNonce;
    if (!preview || !targetStartLine || targetStartLine <= 0) return;
    const container = scrollRef.current;
    if (!container) return;
    const raf = window.requestAnimationFrame(() => {
      const row = container.querySelector<HTMLElement>(`[data-code-line="${targetStartLine}"]`);
      row?.scrollIntoView({ block: "center", behavior: "smooth" });
    });
    return () => window.cancelAnimationFrame(raf);
  }, [preview, targetStartLine, codeFileReloadNonce]);

  const lines = useMemo(() => {
    if (!preview || preview.isBinary || !preview.content) return [];
    return preview.content.split("\n");
  }, [preview]);

  const breadcrumbs = useMemo(() => {
    const rawParts = !preview
      ? activeTab
        ? activeTab.path.replace(/\\/g, "/").split("/").filter(Boolean)
        : []
      : (() => {
          const relParts = preview.relativePath.replace(/\\/g, "/").split("/").filter(Boolean);
          return preview.rootName ? [preview.rootName, ...relParts] : relParts;
        })();
    return rawParts.map((label, idx) => ({
      label,
      key: rawParts.slice(0, idx + 1).join("/"),
      isLast: idx === rawParts.length - 1,
      showChevron: idx > 0,
    }));
  }, [preview, activeTab]);

  const handleCopyCode = async () => {
    if (!preview?.content) return;
    try {
      await navigator.clipboard?.writeText(preview.content);
      setCopiedCode(true);
      if (copyTimerRef.current !== null) window.clearTimeout(copyTimerRef.current);
      copyTimerRef.current = window.setTimeout(() => {
        copyTimerRef.current = null;
        setCopiedCode(false);
      }, 1500);
    } catch {
      setCopiedCode(false);
    }
  };

  const handleCopyPath = async () => {
    const text = preview?.relativePath || activeTab?.path;
    if (!text) return;
    try {
      await navigator.clipboard?.writeText(text);
      setCopiedPath(true);
      if (pathCopyTimerRef.current !== null) window.clearTimeout(pathCopyTimerRef.current);
      pathCopyTimerRef.current = window.setTimeout(() => {
        pathCopyTimerRef.current = null;
        setCopiedPath(false);
      }, 1400);
    } catch {
      setCopiedPath(false);
    }
  };

  const handleSelectLine = useCallback((line: number) => {
    setSelectedLine((prev) => (prev === line ? null : line));
  }, []);

  const handleSaveFile = async () => {
    if (!activeTab || savingImage) return;
    setSavingImage(true);
    try {
      const dest = await saveLocalFileAs(
        activeProjectId,
        preview?.path ?? activeTab.path,
        preview?.fileName ?? extractFileName(activeTab.path),
      );
      if (dest) {
        setSavedImage(true);
        if (saveTimerRef.current !== null) window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = window.setTimeout(() => {
          saveTimerRef.current = null;
          setSavedImage(false);
        }, 2000);
      }
    } catch (err) {
      setError(formatError(err));
    } finally {
      setSavingImage(false);
    }
  };

  if (!activeTab) {
    return null;
  }

  const activeHighlightStart = selectedLine ?? targetStartLine;
  const activeHighlightEnd = selectedLine ?? targetEndLine ?? targetStartLine;
  const resolvedLanguage = preview?.language ?? inferLanguageFromPath(activeTab.path);
  const isImagePreview = Boolean(preview?.imageDataUrl);

  return (
    <section
      ref={sectionRef}
      data-testid="code-split-pane"
      aria-label="Code viewer split view"
      style={{ width: `var(--code-split-width, ${paneWidthPx}px)` }}
      className="relative flex min-h-0 shrink-0 flex-col border-l border-[var(--ds-border-subtle)] bg-[var(--ds-bg-canvas)]"
    >
      {/* Left drag resize handle */}
      <hr
        aria-orientation="vertical"
        aria-label="Resize code pane"
        data-testid="code-split-resize-handle"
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

      {/* Slim monochrome tab strip */}
      <div className="flex shrink-0 items-center justify-between gap-1 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-bg-canvas)] px-2 py-1.5">
        <div
          role="tablist"
          aria-label="Open files"
          className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto [scrollbar-width:none]"
        >
          {openCodeFiles.map((tab) => {
            const isActive = tab.path === activeTab.path;
            const fileName = extractFileName(tab.path);
            const lang = inferLanguageFromPath(tab.path);
            const lineSuffix = formatLineRangeSuffix(tab.startLine, tab.endLine);
            return (
              <div
                key={tab.path}
                className={`group flex max-w-[200px] shrink-0 items-center gap-1.5 rounded-[7px] px-2 py-1 text-[11.5px] transition-colors ${
                  isActive
                    ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                    : "text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
                }`}
              >
                <button
                  type="button"
                  role="tab"
                  aria-selected={isActive}
                  data-testid={`code-tab-${fileName}`}
                  onClick={() => selectCodeFileTab(tab.path)}
                  title={tab.path}
                  className="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 truncate text-left outline-none"
                >
                  {isImageFilePath(tab.path) ? (
                    <ImageIcon
                      className="h-3.5 w-3.5 shrink-0 text-[var(--ds-accent)]"
                      strokeWidth={1.65}
                    />
                  ) : (
                    <FileCode2
                      className={`h-3.5 w-3.5 shrink-0 ${fileAccentDotClass(lang)}`}
                      strokeWidth={1.65}
                    />
                  )}
                  <span className="truncate font-medium">{fileName}</span>
                  {lineSuffix && (
                    <span className="shrink-0 font-mono text-[10px] text-[var(--ds-text-muted)]">
                      {lineSuffix}
                    </span>
                  )}
                </button>
                <button
                  type="button"
                  aria-label={`Close ${fileName}`}
                  data-testid={`code-tab-close-${fileName}`}
                  onClick={(e) => {
                    e.stopPropagation();
                    cacheRef.current.delete(tab.path);
                    closeCodeFileTab(tab.path);
                  }}
                  className={`inline-flex h-4 w-4 shrink-0 cursor-pointer items-center justify-center rounded-[4px] text-[var(--ds-text-muted)] transition-opacity hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] ${
                    isActive ? "opacity-75 hover:opacity-100" : "opacity-0 group-hover:opacity-100"
                  }`}
                >
                  <X className="h-2.5 w-2.5" strokeWidth={1.8} />
                </button>
              </div>
            );
          })}
        </div>

        <button
          type="button"
          data-testid="code-split-close-btn"
          aria-label="Close code split view"
          title="Close code view"
          onClick={closeCodeSplit}
          className="ds-focus-ring inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <PanelRightClose className="h-3.5 w-3.5" strokeWidth={1.6} />
        </button>
      </div>

      {/* Subtle breadcrumb & actions row */}
      <div className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-bg-recessed)]/55 px-3 py-1">
        <button
          type="button"
          onClick={() => void handleCopyPath()}
          title={copiedPath ? "Copied path" : "Click to copy relative path"}
          className="flex min-w-0 flex-1 cursor-pointer items-center gap-0.5 overflow-hidden text-left font-mono text-[11px] text-[var(--ds-text-muted)] transition-colors hover:text-[var(--ds-text-secondary)]"
        >
          {breadcrumbs.map((crumb) => (
            <span
              key={crumb.key}
              className={`inline-flex min-w-0 items-center gap-0.5 ${crumb.isLast ? "shrink-0 font-medium text-[var(--ds-text-primary)]" : "truncate"}`}
            >
              {crumb.showChevron && (
                <ChevronRight className="h-3 w-3 shrink-0 opacity-45" strokeWidth={1.6} />
              )}
              <span className="truncate">{crumb.label}</span>
            </span>
          ))}
          {copiedPath && (
            <span className="ml-2 shrink-0 text-[10px] text-[var(--ds-success-text)]">Copied</span>
          )}
        </button>

        <div className="flex shrink-0 items-center gap-0.5">
          {isImagePreview ? (
            <button
              type="button"
              data-testid="code-split-download-btn"
              aria-label="Save image"
              title={savedImage ? "Saved" : "Save a copy"}
              disabled={savingImage}
              onClick={() => void handleSaveFile()}
              className="ds-focus-ring inline-flex h-6 cursor-pointer items-center gap-1 rounded-[5px] bg-[var(--ds-bg-hover)]/80 px-2 text-[11px] font-medium text-[var(--ds-text-primary)] transition-colors hover:bg-[var(--ds-bg-hover)] disabled:opacity-40"
            >
              {savedImage ? (
                <>
                  <Check className="h-3 w-3 text-[var(--ds-success-text)]" strokeWidth={1.8} />
                  <span>Saved</span>
                </>
              ) : (
                <>
                  <Download className="h-3 w-3" strokeWidth={1.65} />
                  <span>Save</span>
                </>
              )}
            </button>
          ) : (
            <button
              type="button"
              aria-label="Toggle word wrap"
              aria-pressed={wrapLines}
              title={wrapLines ? "Disable word wrap" : "Wrap lines"}
              onClick={() => setWrapLines((w) => !w)}
              className={`ds-focus-ring inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] transition-colors ${
                wrapLines
                  ? "bg-[var(--ds-bg-hover)] text-[var(--ds-text-primary)]"
                  : "text-[var(--ds-text-muted)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
              }`}
            >
              <WrapText className="h-3.5 w-3.5" strokeWidth={1.6} />
            </button>
          )}
          <button
            type="button"
            aria-label="Reload file"
            title="Reload from disk"
            disabled={loading}
            onClick={() => void fetchPreview(activeTab.path, true)}
            className="ds-focus-ring inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-40"
          >
            <RotateCw className={`h-3 w-3 ${loading ? "animate-spin" : ""}`} strokeWidth={1.65} />
          </button>
          {!isImagePreview && (
            <button
              type="button"
              aria-label="Copy file content"
              title={copiedCode ? "Copied" : "Copy file"}
              disabled={!preview?.content}
              onClick={() => void handleCopyCode()}
              className="ds-focus-ring inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-35"
            >
              {copiedCode ? (
                <Check className="h-3.5 w-3.5 text-[var(--ds-success-text)]" strokeWidth={1.8} />
              ) : (
                <Copy className="h-3 w-3" strokeWidth={1.6} />
              )}
            </button>
          )}
          <button
            type="button"
            aria-label={isImagePreview ? "Open image in system viewer" : "Open in external editor"}
            title={isImagePreview ? "Open in default viewer" : "Open in default editor"}
            onClick={() => void openPathInOs(preview?.path ?? activeTab.path)}
            className="ds-focus-ring inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          >
            <ExternalLink className="h-3 w-3" strokeWidth={1.6} />
          </button>
        </div>
      </div>

      {/* Main code surface */}
      <div
        ref={scrollRef}
        data-testid="code-split-content"
        className="min-h-0 flex-1 overflow-auto bg-[var(--ds-bg-recessed)]/35 py-2.5"
      >
        {loading && !preview ? (
          <div className="flex h-full items-center justify-center gap-2 text-[12px] text-[var(--ds-text-muted)]">
            <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[var(--ds-text-secondary)]" />
            <span className="font-mono">Loading file…</span>
          </div>
        ) : error ? (
          <div
            role="alert"
            data-testid="code-split-error"
            className="m-4 rounded-[10px] bg-[var(--ds-danger-bg)]/60 px-3.5 py-2.5 text-[12px] text-[var(--ds-danger-text)]"
          >
            {error}
          </div>
        ) : preview?.imageDataUrl ? (
          <div
            data-testid="code-split-image-preview"
            className="flex h-full min-h-[240px] flex-col items-center justify-center gap-3 p-5"
          >
            <div className="flex min-h-0 flex-1 items-center justify-center">
              <img
                src={preview.imageDataUrl}
                alt={preview.fileName}
                onLoad={(e) => {
                  const img = e.currentTarget;
                  if (img.naturalWidth > 0 && img.naturalHeight > 0) {
                    setImageDims({ w: img.naturalWidth, h: img.naturalHeight });
                  }
                }}
                className="ds-border max-h-[calc(100vh-190px)] max-w-full rounded-[12px] bg-[var(--ds-bg-elevated)] object-contain shadow-[0_4px_20px_rgba(0,0,0,0.18)]"
              />
            </div>
            <div className="inline-flex shrink-0 items-center gap-2 rounded-full border border-[var(--ds-border-subtle)] bg-[var(--ds-bg-elevated)] px-3 py-1 text-[11px] text-[var(--ds-text-muted)]">
              <span>
                {(preview.imageMime ?? "image/png").replace(/^image\//i, "").toUpperCase()}
              </span>
              {imageDims && (
                <>
                  <span aria-hidden="true">·</span>
                  <span className="tabular-nums">
                    {imageDims.w} × {imageDims.h}
                  </span>
                </>
              )}
              <span aria-hidden="true">·</span>
              <span className="tabular-nums">{formatFileSize(preview.sizeBytes)}</span>
            </div>
          </div>
        ) : preview?.isBinary ? (
          <div className="flex h-full flex-col items-center justify-center gap-2 px-6 text-center text-[12px] text-[var(--ds-text-muted)]">
            <FileCode2 className="h-6 w-6 opacity-50" strokeWidth={1.5} />
            <span>Binary file ({preview.sizeBytes.toLocaleString()} bytes)</span>
          </div>
        ) : lines.length === 0 ? (
          <div className="px-4 py-3 font-mono text-[12px] text-[var(--ds-text-muted)]">
            Empty file
          </div>
        ) : (
          <div className="min-w-max">
            {lines.map((lineText, idx) => {
              const lineNumber = idx + 1;
              const isHighlighted =
                activeHighlightStart !== undefined &&
                activeHighlightEnd !== undefined &&
                lineNumber >= activeHighlightStart &&
                lineNumber <= activeHighlightEnd;
              return (
                <CodeViewerRow
                  key={lineNumber}
                  lineNumber={lineNumber}
                  text={lineText}
                  language={resolvedLanguage}
                  highlighted={isHighlighted}
                  wrap={wrapLines}
                  onSelectLine={handleSelectLine}
                />
              );
            })}
            {preview?.truncated && (
              <div className="mt-2 border-t border-[var(--ds-border-subtle)] px-4 py-2 font-mono text-[11px] text-[var(--ds-text-muted)]">
                Preview capped at 1 MB ({preview.lineCount.toLocaleString()} lines shown)
              </div>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
