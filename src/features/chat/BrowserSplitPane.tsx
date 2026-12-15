import { listen } from "@tauri-apps/api/event";
import {
  ArrowLeft,
  ArrowRight,
  Eye,
  Globe,
  Hand,
  Lock,
  PanelRightClose,
  Power,
  RotateCw,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type { BrowserInputEvent_Deserialize, BrowserNavDirection } from "../../bindings/tauri";
import { formatError, isTauriRuntime } from "../../lib/ipc";
import {
  type BrowserActionPulseEvent,
  type BrowserScreencastFrameEvent,
  useAppSelector,
} from "../../stores/appStore";

const BROWSER_SPLIT_WIDTH_KEY = "seri.browserSplitWidthPx";
const DEFAULT_WIDTH_PX = 520;
const MIN_WIDTH_PX = 360;
const MAX_VIEWPORT_RATIO = 0.65;
const POINTER_MOVE_THROTTLE_MS = 33;
const ACTION_PULSE_DURATION_MS = 700;

function loadStoredWidth(): number {
  if (typeof window === "undefined") return DEFAULT_WIDTH_PX;
  try {
    const raw = window.localStorage.getItem(BROWSER_SPLIT_WIDTH_KEY);
    const parsed = raw ? Number.parseInt(raw, 10) : Number.NaN;
    if (Number.isFinite(parsed) && parsed >= MIN_WIDTH_PX) {
      return Math.min(parsed, Math.round(window.innerWidth * MAX_VIEWPORT_RATIO));
    }
  } catch {
    // Ignore storage unavailability.
  }
  return DEFAULT_WIDTH_PX;
}

function normalizeUserUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return "";
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed)) {
    return trimmed;
  }
  if (/^(localhost|127\.0\.0\.1|\[::1\])(?::\d+)?(\/|$)/i.test(trimmed)) {
    return `http://${trimmed}`;
  }
  return `https://${trimmed}`;
}

function computeModifiers(event: {
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
}): number {
  return (
    (event.altKey ? 1 : 0) |
    (event.ctrlKey ? 2 : 0) |
    (event.metaKey ? 4 : 0) |
    (event.shiftKey ? 8 : 0)
  );
}

function mapMouseButton(button: number): string {
  if (button === 1) return "middle";
  if (button === 2) return "right";
  if (button === 3) return "back";
  if (button === 4) return "forward";
  return "left";
}

interface ActionPulseOverlay {
  id: number;
  xPct: number;
  yPct: number;
  kind: string;
  label: string | null;
}

export function BrowserSplitPane({ sessionId }: { sessionId: string }) {
  const activeUrlFromStore = useAppSelector(
    (s) => s.activeBrowserUrlBySession[sessionId] ?? "about:blank",
  );
  const closeBrowserSplit = useAppSelector((s) => s.closeBrowserSplit);
  const closeSessionBrowser = useAppSelector((s) => s.closeSessionBrowser);
  const startBrowserScreencast = useAppSelector((s) => s.startBrowserScreencast);
  const stopBrowserScreencast = useAppSelector((s) => s.stopBrowserScreencast);
  const browserNavigateUrl = useAppSelector((s) => s.browserNavigateUrl);
  const browserNavigateHistory = useAppSelector((s) => s.browserNavigateHistory);
  const browserDispatchInput = useAppSelector((s) => s.browserDispatchInput);

  const [paneWidthPx, setPaneWidthPx] = useState<number>(loadStoredWidth);
  const [resizing, setResizing] = useState(false);
  const [interactive, setInteractive] = useState(false);
  const [urlDraft, setUrlDraft] = useState(activeUrlFromStore);
  const [urlFocused, setUrlFocused] = useState(false);
  const [canGoBack, setCanGoBack] = useState(false);
  const [canGoForward, setCanGoForward] = useState(false);
  const [navigating, setNavigating] = useState(false);
  const [hasFrame, setHasFrame] = useState(false);
  const [viewportSize, setViewportSize] = useState<{ width: number; height: number }>({
    width: 1280,
    height: 800,
  });
  const [streamError, setStreamError] = useState<string | null>(null);
  const [pulse, setPulse] = useState<ActionPulseOverlay | null>(null);

  const sectionRef = useRef<HTMLElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const latestWidthRef = useRef(paneWidthPx);
  latestWidthRef.current = paneWidthPx;
  const viewportSizeRef = useRef(viewportSize);
  viewportSizeRef.current = viewportSize;
  const hasFrameRef = useRef(false);
  const lastMoveSentRef = useRef(0);
  const pulseTimerRef = useRef<number | null>(null);
  const pulseSeqRef = useRef(0);

  useEffect(() => {
    if (!urlFocused) {
      setUrlDraft(activeUrlFromStore);
    }
  }, [activeUrlFromStore, urlFocused]);

  // Resize drag handle (zero layout thrash via CSS variable)
  useEffect(() => {
    if (!resizing) return;
    const handlePointerMove = (event: PointerEvent) => {
      const maxPx = Math.max(MIN_WIDTH_PX, Math.round(window.innerWidth * MAX_VIEWPORT_RATIO));
      const next = Math.min(maxPx, Math.max(MIN_WIDTH_PX, window.innerWidth - event.clientX));
      latestWidthRef.current = next;
      sectionRef.current?.style.setProperty("--browser-split-width", `${next}px`);
    };
    const handlePointerUp = () => {
      setResizing(false);
      const finalWidth = latestWidthRef.current;
      setPaneWidthPx(finalWidth);
      sectionRef.current?.style.removeProperty("--browser-split-width");
      try {
        window.localStorage.setItem(BROWSER_SPLIT_WIDTH_KEY, String(finalWidth));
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

  // Live CDP screencast lifecycle + direct canvas drawing (zero React renders per frame)
  useEffect(() => {
    let disposed = false;
    hasFrameRef.current = false;
    setHasFrame(false);
    setStreamError(null);

    const frameImg = new Image();
    let pendingFrame: BrowserScreencastFrameEvent | null = null;
    let decoding = false;

    const drawNext = (frame: BrowserScreencastFrameEvent) => {
      decoding = true;
      const targetW = Math.max(320, Math.round(frame.deviceWidth || 1280));
      const targetH = Math.max(240, Math.round(frame.deviceHeight || 800));

      frameImg.onload = () => {
        decoding = false;
        if (disposed) return;
        const canvas = canvasRef.current;
        if (canvas) {
          if (canvas.width !== targetW || canvas.height !== targetH) {
            canvas.width = targetW;
            canvas.height = targetH;
          }
          const ctx = canvas.getContext("2d");
          if (ctx) {
            ctx.drawImage(frameImg, 0, 0, targetW, targetH);
          }
        }
        if (
          viewportSizeRef.current.width !== targetW ||
          viewportSizeRef.current.height !== targetH
        ) {
          viewportSizeRef.current = { width: targetW, height: targetH };
          setViewportSize({ width: targetW, height: targetH });
        }
        if (!hasFrameRef.current) {
          hasFrameRef.current = true;
          setHasFrame(true);
        }
        if (pendingFrame) {
          const latest = pendingFrame;
          pendingFrame = null;
          drawNext(latest);
        }
      };

      frameImg.onerror = () => {
        decoding = false;
        if (pendingFrame && !disposed) {
          const latest = pendingFrame;
          pendingFrame = null;
          drawNext(latest);
        }
      };

      frameImg.src = `data:${frame.mime || "image/jpeg"};base64,${frame.dataBase64}`;
    };

    const unlisteners: Array<() => void> = [];

    const setup = async () => {
      if (isTauriRuntime()) {
        try {
          const unlistenFrame = await listen<BrowserScreencastFrameEvent>(
            "browser-screencast-frame",
            (event) => {
              if (disposed || event.payload.sessionId !== sessionId) return;
              if (decoding) {
                pendingFrame = event.payload;
              } else {
                drawNext(event.payload);
              }
            },
          );
          if (disposed) {
            unlistenFrame();
            return;
          }
          unlisteners.push(unlistenFrame);

          const unlistenAction = await listen<BrowserActionPulseEvent>(
            "browser-action-event",
            (event) => {
              if (disposed || event.payload.sessionId !== sessionId) return;
              const { x, y, kind, label } = event.payload;
              if (typeof x === "number" && typeof y === "number") {
                const { width, height } = viewportSizeRef.current;
                const xPct = Math.max(0, Math.min(100, (x / Math.max(1, width)) * 100));
                const yPct = Math.max(0, Math.min(100, (y / Math.max(1, height)) * 100));
                pulseSeqRef.current += 1;
                setPulse({ id: pulseSeqRef.current, xPct, yPct, kind, label });
                if (pulseTimerRef.current !== null) {
                  window.clearTimeout(pulseTimerRef.current);
                }
                pulseTimerRef.current = window.setTimeout(() => {
                  pulseTimerRef.current = null;
                  setPulse(null);
                }, ACTION_PULSE_DURATION_MS);
              }
            },
          );
          if (disposed) {
            unlistenAction();
            return;
          }
          unlisteners.push(unlistenAction);
        } catch {
          // Ignore listener registration errors in non-Tauri environments.
        }
      }

      try {
        const stageRect = stageRef.current?.getBoundingClientRect();
        let reqW = 1080;
        let reqH = 800;
        if (stageRect && stageRect.width >= 200 && stageRect.height >= 200) {
          reqW = Math.max(960, Math.min(1280, Math.round(stageRect.width * 1.75)));
          reqH = Math.max(
            640,
            Math.min(1680, Math.round(reqW * (stageRect.height / stageRect.width))),
          );
        } else {
          reqW = 1280;
          reqH = 800;
        }
        const viewport = await startBrowserScreencast(sessionId, reqW, reqH);
        if (disposed) return;
        setCanGoBack(viewport.canGoBack);
        setCanGoForward(viewport.canGoForward);
        if (viewport.viewportWidth > 0 && viewport.viewportHeight > 0) {
          viewportSizeRef.current = {
            width: viewport.viewportWidth,
            height: viewport.viewportHeight,
          };
          setViewportSize({
            width: viewport.viewportWidth,
            height: viewport.viewportHeight,
          });
        }
        if (viewport.url) {
          setUrlDraft(viewport.url);
        }
      } catch (err) {
        if (!disposed) {
          setStreamError(formatError(err));
        }
      }
    };

    void setup();

    return () => {
      disposed = true;
      frameImg.onload = null;
      frameImg.onerror = null;
      if (pulseTimerRef.current !== null) {
        window.clearTimeout(pulseTimerRef.current);
        pulseTimerRef.current = null;
      }
      for (const unlisten of unlisteners) {
        unlisten();
      }
      void stopBrowserScreencast(sessionId).catch(() => {});
    };
  }, [sessionId, startBrowserScreencast, stopBrowserScreencast]);

  const toViewportCoords = useCallback((clientX: number, clientY: number) => {
    const canvas = canvasRef.current;
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const { width, height } = viewportSizeRef.current;
    const x = Math.max(0, Math.min(width, ((clientX - rect.left) / rect.width) * width));
    const y = Math.max(0, Math.min(height, ((clientY - rect.top) / rect.height) * height));
    return { x, y };
  }, []);

  const sendInput = useCallback(
    (event: BrowserInputEvent_Deserialize) => {
      void browserDispatchInput(sessionId, event).catch(() => {});
    },
    [browserDispatchInput, sessionId],
  );

  const handleNavigateSubmit = useCallback(
    async (event: React.FormEvent) => {
      event.preventDefault();
      const target = normalizeUserUrl(urlDraft);
      if (!target) return;
      setNavigating(true);
      setStreamError(null);
      try {
        const viewport = await browserNavigateUrl(sessionId, target);
        setUrlDraft(viewport.url || target);
        setCanGoBack(viewport.canGoBack);
        setCanGoForward(viewport.canGoForward);
        setUrlFocused(false);
      } catch (err) {
        setStreamError(formatError(err));
      } finally {
        setNavigating(false);
      }
    },
    [browserNavigateUrl, sessionId, urlDraft],
  );

  const handleHistoryNav = useCallback(
    async (direction: BrowserNavDirection) => {
      setNavigating(true);
      setStreamError(null);
      try {
        const viewport = await browserNavigateHistory(sessionId, direction);
        if (viewport.url) {
          setUrlDraft(viewport.url);
        }
        setCanGoBack(viewport.canGoBack);
        setCanGoForward(viewport.canGoForward);
      } catch (err) {
        setStreamError(formatError(err));
      } finally {
        setNavigating(false);
      }
    },
    [browserNavigateHistory, sessionId],
  );

  const handleCanvasPointerMove = useCallback(
    (event: React.PointerEvent<HTMLCanvasElement>) => {
      if (!interactive) return;
      const now = performance.now();
      if (now - lastMoveSentRef.current < POINTER_MOVE_THROTTLE_MS) return;
      lastMoveSentRef.current = now;
      const coords = toViewportCoords(event.clientX, event.clientY);
      if (!coords) return;
      sendInput({ kind: "mouseMove", x: coords.x, y: coords.y });
    },
    [interactive, sendInput, toViewportCoords],
  );

  const handleCanvasPointerDown = useCallback(
    (event: React.PointerEvent<HTMLCanvasElement>) => {
      if (!interactive) return;
      event.preventDefault();
      stageRef.current?.focus();
      const coords = toViewportCoords(event.clientX, event.clientY);
      if (!coords) return;
      sendInput({
        kind: "mouseDown",
        x: coords.x,
        y: coords.y,
        button: mapMouseButton(event.button),
        clickCount: Math.max(1, Math.min(3, event.detail || 1)),
      });
    },
    [interactive, sendInput, toViewportCoords],
  );

  const handleCanvasPointerUp = useCallback(
    (event: React.PointerEvent<HTMLCanvasElement>) => {
      if (!interactive) return;
      event.preventDefault();
      const coords = toViewportCoords(event.clientX, event.clientY);
      if (!coords) return;
      sendInput({
        kind: "mouseUp",
        x: coords.x,
        y: coords.y,
        button: mapMouseButton(event.button),
        clickCount: Math.max(1, Math.min(3, event.detail || 1)),
      });
    },
    [interactive, sendInput, toViewportCoords],
  );

  const handleCanvasWheel = useCallback(
    (event: React.WheelEvent<HTMLCanvasElement>) => {
      if (!interactive) return;
      const coords = toViewportCoords(event.clientX, event.clientY);
      if (!coords) return;
      sendInput({
        kind: "wheel",
        x: coords.x,
        y: coords.y,
        deltaX: event.deltaX,
        deltaY: event.deltaY,
      });
    },
    [interactive, sendInput, toViewportCoords],
  );

  const handleStageKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLDivElement>) => {
      if (!interactive) return;
      if (event.key === "Escape" && (event.metaKey || event.ctrlKey)) {
        setInteractive(false);
        return;
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "v") {
        // Allow native onPaste event to forward clipboard text via Input.insertText.
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      const isPrintable =
        event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey;
      sendInput({
        kind: "keyDown",
        key: event.key,
        code: event.code,
        text: isPrintable ? event.key : null,
        modifiers: computeModifiers(event),
      });
    },
    [interactive, sendInput],
  );

  const handleStageKeyUp = useCallback(
    (event: React.KeyboardEvent<HTMLDivElement>) => {
      if (!interactive) return;
      event.preventDefault();
      event.stopPropagation();
      sendInput({
        kind: "keyUp",
        key: event.key,
        code: event.code,
        modifiers: computeModifiers(event),
      });
    },
    [interactive, sendInput],
  );

  const handleStagePaste = useCallback(
    (event: React.ClipboardEvent<HTMLDivElement>) => {
      if (!interactive) return;
      const text = event.clipboardData?.getData("text");
      if (!text) return;
      event.preventDefault();
      event.stopPropagation();
      sendInput({ kind: "insertText", text });
    },
    [interactive, sendInput],
  );

  const isSecure = urlDraft.startsWith("https://");

  return (
    <section
      ref={sectionRef}
      data-testid="browser-split-pane"
      aria-label="Live browser view"
      style={{ width: `var(--browser-split-width, ${paneWidthPx}px)` }}
      className="relative flex min-h-0 shrink-0 flex-col border-l border-[var(--ds-border-subtle)] bg-[var(--ds-bg-canvas)]"
    >
      {/* Left resize drag handle */}
      <hr
        aria-orientation="vertical"
        aria-label="Resize browser pane"
        data-testid="browser-split-resize-handle"
        onPointerDown={(e) => {
          e.preventDefault();
          setResizing(true);
        }}
        className={`absolute top-0 bottom-0 -left-1 z-20 m-0 h-full w-2 cursor-col-resize border-0 transition-colors ${
          resizing
            ? "bg-[var(--ds-accent)]/35"
            : "bg-transparent hover:bg-[var(--ds-border-strong)]/40"
        }`}
      />

      {/* Slim top toolbar */}
      <div className="flex shrink-0 items-center gap-1 border-b border-[var(--ds-border-subtle)] px-2.5 py-1.5">
        <div className="flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            data-testid="browser-nav-back"
            aria-label="Back"
            title="Back"
            disabled={!canGoBack || navigating}
            onClick={() => void handleHistoryNav("back")}
            className="ds-focus-ring inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:cursor-default disabled:opacity-35"
          >
            <ArrowLeft className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
          <button
            type="button"
            data-testid="browser-nav-forward"
            aria-label="Forward"
            title="Forward"
            disabled={!canGoForward || navigating}
            onClick={() => void handleHistoryNav("forward")}
            className="ds-focus-ring inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:cursor-default disabled:opacity-35"
          >
            <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.6} />
          </button>
          <button
            type="button"
            data-testid="browser-nav-reload"
            aria-label="Reload page"
            title="Reload"
            disabled={navigating}
            onClick={() => void handleHistoryNav("reload")}
            className="ds-focus-ring inline-flex h-6 w-6 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:cursor-default disabled:opacity-35"
          >
            <RotateCw
              className={`h-3 w-3 ${navigating ? "animate-spin" : ""}`}
              strokeWidth={1.65}
            />
          </button>
        </div>

        {/* Editable URL bar */}
        <form onSubmit={(e) => void handleNavigateSubmit(e)} className="min-w-0 flex-1">
          <div className="ds-border flex items-center gap-1.5 rounded-[6px] bg-[var(--ds-bg-elevated)] px-2 py-0.5 focus-within:border-[var(--ds-border-strong)]">
            {isSecure ? (
              <Lock
                className="h-3 w-3 shrink-0 text-[var(--ds-status-green-mid)]"
                strokeWidth={1.7}
              />
            ) : (
              <Globe className="h-3 w-3 shrink-0 text-[var(--ds-text-muted)]" strokeWidth={1.6} />
            )}
            <input
              type="text"
              data-testid="browser-url-input"
              aria-label="Browser URL"
              value={urlDraft}
              onFocus={(e) => {
                setUrlFocused(true);
                e.currentTarget.select();
              }}
              onBlur={() => setUrlFocused(false)}
              onChange={(e) => setUrlDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  setUrlDraft(activeUrlFromStore);
                  setUrlFocused(false);
                  e.currentTarget.blur();
                }
              }}
              placeholder="Enter URL..."
              className="w-full min-w-0 bg-transparent font-mono text-[11px] text-[var(--ds-text-primary)] outline-none placeholder:text-[var(--ds-text-muted)]"
            />
          </div>
        </form>

        {/* Observe / Take Over toggle */}
        <button
          type="button"
          data-testid="browser-interactive-toggle"
          aria-pressed={interactive}
          title={
            interactive
              ? "Interactive control active (click to return to Live observe mode)"
              : "Take over browser to click, scroll, or type directly"
          }
          onClick={() => {
            setInteractive((prev) => {
              const next = !prev;
              if (next) {
                window.requestAnimationFrame(() => stageRef.current?.focus());
              }
              return next;
            });
          }}
          className={`ds-focus-ring inline-flex h-6 shrink-0 cursor-pointer items-center gap-1 rounded-[5px] px-2 text-[11px] font-medium transition-colors ${
            interactive
              ? "bg-[var(--ds-accent)]/15 text-[var(--ds-accent)] ring-1 ring-[var(--ds-accent)]/40"
              : "bg-[var(--ds-bg-elevated)] text-[var(--ds-text-secondary)] hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
          }`}
        >
          {interactive ? (
            <>
              <Hand className="h-3 w-3" strokeWidth={1.7} />
              <span>Control</span>
            </>
          ) : (
            <>
              <Eye className="h-3 w-3" strokeWidth={1.7} />
              <span>Live</span>
            </>
          )}
        </button>

        {/* Hide pane (keep browser alive) */}
        <button
          type="button"
          data-testid="browser-split-hide-btn"
          aria-label="Hide browser pane"
          title="Hide split view (keeps browser session running)"
          onClick={closeBrowserSplit}
          className="ds-focus-ring inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)]"
        >
          <PanelRightClose className="h-3.5 w-3.5" strokeWidth={1.6} />
        </button>

        {/* Terminate browser session */}
        <button
          type="button"
          data-testid="browser-split-close-browser-btn"
          aria-label="Stop browser session"
          title="Close browser and remove ephemeral profile"
          onClick={() => void closeSessionBrowser(sessionId)}
          className="ds-focus-ring inline-flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-[5px] text-[var(--ds-text-muted)] transition-colors hover:bg-[var(--ds-danger-bg)] hover:text-[var(--ds-danger-text)]"
        >
          <Power className="h-3.5 w-3.5" strokeWidth={1.6} />
        </button>
      </div>

      {/* Inline error notice if navigation or stream fails */}
      {streamError && (
        <div
          role="alert"
          data-testid="browser-split-error"
          className="flex shrink-0 items-center justify-between gap-2 border-b border-[var(--ds-border-subtle)] bg-[var(--ds-danger-bg)] px-3 py-1.5 text-[11px] text-[var(--ds-danger-text)]"
        >
          <span className="truncate">{streamError}</span>
          <button
            type="button"
            onClick={() => setStreamError(null)}
            className="shrink-0 cursor-pointer text-[10px] underline opacity-80 hover:opacity-100"
          >
            Dismiss
          </button>
        </div>
      )}

      {/* Viewport stage */}
      <div
        ref={stageRef}
        role="application"
        aria-label="Live browser viewport"
        tabIndex={interactive ? 0 : -1}
        data-testid="browser-viewport-stage"
        onKeyDown={handleStageKeyDown}
        onKeyUp={handleStageKeyUp}
        onPaste={handleStagePaste}
        className="relative flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-[var(--ds-bg-canvas)] outline-none"
      >
        <div
          style={{ aspectRatio: `${viewportSize.width} / ${viewportSize.height}` }}
          className={`relative max-h-full max-w-full overflow-hidden bg-black/90 transition-shadow ${
            interactive ? "ring-2 ring-inset ring-[var(--ds-accent)]/75" : ""
          }`}
        >
          <canvas
            ref={canvasRef}
            width={viewportSize.width}
            height={viewportSize.height}
            data-testid="browser-screencast-canvas"
            onPointerMove={handleCanvasPointerMove}
            onPointerDown={handleCanvasPointerDown}
            onPointerUp={handleCanvasPointerUp}
            onWheel={handleCanvasWheel}
            onContextMenu={(e) => {
              if (interactive) e.preventDefault();
            }}
            className={`block h-full w-full select-none ${
              interactive ? "cursor-default" : "cursor-default"
            }`}
          />

          {/* Subtle waiting placeholder before first frame arrives */}
          {!hasFrame && (
            <div
              data-testid="browser-screencast-loading"
              className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-2 bg-[var(--ds-bg-elevated)]/95 text-[var(--ds-text-muted)]"
            >
              <span className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-status-green-mid)]" />
              <span className="font-mono text-[11px]">Connecting live view…</span>
            </div>
          )}

          {/* Subtle agent click/type action pulse overlay */}
          {pulse && (
            <div
              key={pulse.id}
              data-testid="browser-action-pulse"
              style={{ left: `${pulse.xPct}%`, top: `${pulse.yPct}%` }}
              className="pointer-events-none absolute -translate-x-1/2 -translate-y-1/2"
            >
              <span className="block h-7 w-7 animate-ping rounded-full bg-[var(--ds-accent)]/35" />
              <span className="absolute top-1/2 left-1/2 block h-2.5 w-2.5 -translate-x-1/2 -translate-y-1/2 rounded-full border border-white/80 bg-[var(--ds-accent)] shadow-sm" />
              {pulse.label && (
                <span className="absolute top-5 left-1/2 -translate-x-1/2 rounded bg-black/80 px-1.5 py-0.5 font-mono text-[9.5px] whitespace-nowrap text-white">
                  {pulse.kind} {pulse.label}
                </span>
              )}
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
