import { listen } from "@tauri-apps/api/event";
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Globe,
  Hand,
  Lock,
  PanelRightClose,
  Power,
  RotateCw,
  X,
} from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import type {
  BrowserHandoffAction,
  BrowserHandoffReason,
  BrowserInputEvent_Deserialize,
  BrowserNavDirection,
} from "../../bindings/tauri";
import { formatError, isTauriRuntime } from "../../lib/ipc";
import {
  type BrowserActionPulseEvent,
  type BrowserScreencastFrameEvent,
  useAppSelector,
} from "../../stores/appStore";
import { clampSplitPaneWidth } from "./splitPaneBounds";

const BROWSER_SPLIT_WIDTH_KEY = "seri.browserSplitWidthPx";
const DEFAULT_WIDTH_PX = 560;
const MIN_WIDTH_PX = 360;
const MAX_VIEWPORT_RATIO = 0.68;
const POINTER_MOVE_THROTTLE_MS = 16;
const RESIZE_DEBOUNCE_MS = 160;
const CURSOR_IDLE_HIDE_MS = 2600;
const RIPPLE_DURATION_MS = 560;
const ACTIVITY_BAR_DURATION_MS = 900;

function loadStoredWidth(): number {
  if (typeof window === "undefined") return DEFAULT_WIDTH_PX;
  try {
    const raw = window.localStorage.getItem(BROWSER_SPLIT_WIDTH_KEY);
    const parsed = raw ? Number.parseInt(raw, 10) : Number.NaN;
    if (Number.isFinite(parsed) && parsed >= MIN_WIDTH_PX) {
      return clampSplitPaneWidth(parsed, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
    }
  } catch {
    // Ignore storage unavailability.
  }
  return clampSplitPaneWidth(DEFAULT_WIDTH_PX, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
}

function computeTargetViewport(stageW: number, stageH: number): { width: number; height: number } {
  if (stageW < 200 || stageH < 200) {
    return { width: 1024, height: 800 };
  }
  const width =
    stageW >= 760 ? Math.min(1920, Math.round(stageW)) : Math.max(760, Math.round(stageW * 1.25));
  const aspectHeight = Math.round(width * (stageH / stageW));
  const height = Math.max(320, Math.min(1800, aspectHeight));
  return { width, height };
}

function fitViewportInStage(
  stageW: number,
  stageH: number,
  vpW: number,
  vpH: number,
): { width: number; height: number } | null {
  if (stageW <= 0 || stageH <= 0 || vpW <= 0 || vpH <= 0) {
    return null;
  }
  const scale = Math.min(stageW / vpW, stageH / vpH);
  return {
    width: Math.max(1, Math.round(vpW * scale)),
    height: Math.max(1, Math.round(vpH * scale)),
  };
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

function handoffReasonLabel(reason: BrowserHandoffReason): string {
  switch (reason) {
    case "login":
      return "Sign in";
    case "captcha":
      return "Verification";
    case "payment":
      return "Payment";
    case "confirmation":
      return "Confirm";
    default:
      return "Your turn";
  }
}

interface AgentCursorState {
  visible: boolean;
  xPct: number;
  yPct: number;
  pressing: boolean;
  badge: string | null;
}

interface ClickRippleState {
  id: number;
  xPct: number;
  yPct: number;
}

export function BrowserSplitPane({ sessionId }: { sessionId: string }) {
  const activeUrlFromStore = useAppSelector(
    (s) => s.activeBrowserUrlBySession[sessionId] ?? "about:blank",
  );
  const sidebarOpen = useAppSelector((s) => s.sidebarOpen);
  const closeBrowserSplit = useAppSelector((s) => s.closeBrowserSplit);
  const closeSessionBrowser = useAppSelector((s) => s.closeSessionBrowser);
  const startBrowserScreencast = useAppSelector((s) => s.startBrowserScreencast);
  const stopBrowserScreencast = useAppSelector((s) => s.stopBrowserScreencast);
  const browserNavigateUrl = useAppSelector((s) => s.browserNavigateUrl);
  const browserNavigateHistory = useAppSelector((s) => s.browserNavigateHistory);
  const browserDispatchInput = useAppSelector((s) => s.browserDispatchInput);
  const browserResizeViewport = useAppSelector((s) => s.browserResizeViewport);
  const pendingInterrupt = useAppSelector((s) => s.pendingInterruptBySession[sessionId] ?? null);
  const resolveInterrupt = useAppSelector((s) => s.resolveInterrupt);
  const activeHandoff = pendingInterrupt?.kind === "browser-handoff" ? pendingInterrupt : null;

  const [paneWidthPx, setPaneWidthPx] = useState<number>(loadStoredWidth);
  const [resizing, setResizing] = useState(false);
  const [interactive, setInteractive] = useState(false);
  const [handoffSubmitting, setHandoffSubmitting] = useState(false);
  const prevHandoffIdRef = useRef<string | null>(null);
  const [urlDraft, setUrlDraft] = useState(activeUrlFromStore);
  const [urlFocused, setUrlFocused] = useState(false);
  const [canGoBack, setCanGoBack] = useState(false);
  const [canGoForward, setCanGoForward] = useState(false);
  const [navigating, setNavigating] = useState(false);
  const [agentBusy, setAgentBusy] = useState(false);
  const [hasFrame, setHasFrame] = useState(false);
  const [viewportSize, setViewportSize] = useState<{ width: number; height: number }>({
    width: 1024,
    height: 800,
  });
  const [stageSize, setStageSize] = useState<{ width: number; height: number } | null>(null);
  const [streamError, setStreamError] = useState<string | null>(null);
  const [cursor, setCursor] = useState<AgentCursorState>({
    visible: false,
    xPct: 50,
    yPct: 50,
    pressing: false,
    badge: null,
  });
  const [ripple, setRipple] = useState<ClickRippleState | null>(null);

  const sectionRef = useRef<HTMLElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const stageRef = useRef<HTMLDivElement>(null);
  const latestWidthRef = useRef(paneWidthPx);
  latestWidthRef.current = paneWidthPx;
  const viewportSizeRef = useRef(viewportSize);
  viewportSizeRef.current = viewportSize;
  const lastRequestedViewportRef = useRef<{ width: number; height: number } | null>(null);
  const resizingRef = useRef(false);
  resizingRef.current = resizing;
  const wasResizingRef = useRef(false);
  const hasFrameRef = useRef(false);
  const lastMoveSentRef = useRef(0);
  const wheelPendingRef = useRef<{ x: number; y: number; dx: number; dy: number } | null>(null);
  const wheelRafRef = useRef<number | null>(null);
  const cursorIdleTimerRef = useRef<number | null>(null);
  const cursorPressTimerRef = useRef<number | null>(null);
  const rippleTimerRef = useRef<number | null>(null);
  const activityTimerRef = useRef<number | null>(null);
  const rippleSeqRef = useRef(0);

  useEffect(() => {
    if (!urlFocused) {
      setUrlDraft(activeUrlFromStore);
    }
  }, [activeUrlFromStore, urlFocused]);

  const syncViewportToStage = useCallback(
    async (force = false) => {
      const rect = stageRef.current?.getBoundingClientRect();
      if (!rect || rect.width < 200 || rect.height < 200) return;
      const target = computeTargetViewport(rect.width, rect.height);
      const prev = lastRequestedViewportRef.current;
      if (
        !force &&
        prev &&
        Math.abs(prev.width - target.width) < 20 &&
        Math.abs(prev.height - target.height) < 20
      ) {
        return;
      }
      lastRequestedViewportRef.current = target;
      try {
        const updated = await browserResizeViewport(sessionId, target.width, target.height);
        if (updated.viewportWidth > 0 && updated.viewportHeight > 0) {
          viewportSizeRef.current = {
            width: updated.viewportWidth,
            height: updated.viewportHeight,
          };
          setViewportSize({
            width: updated.viewportWidth,
            height: updated.viewportHeight,
          });
        }
      } catch {
        // Best-effort resize while session is settling.
      }
    },
    [browserResizeViewport, sessionId],
  );

  // Re-clamp pane width whenever window resizes or sidebar opens/closes so ChatView never squishes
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

  // Resize drag handle (zero layout thrash via CSS variable, responsive CDP reflow on release)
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
      sectionRef.current?.style.setProperty("--browser-split-width", `${next}px`);
    };
    const handlePointerUp = () => {
      const finalWidth = latestWidthRef.current;
      setPaneWidthPx(finalWidth);
      setResizing(false);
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

  // Clear temporary CSS drag width after React commits paneWidthPx and force CDP reflow.
  useEffect(() => {
    if (resizing) {
      wasResizingRef.current = true;
      return;
    }
    sectionRef.current?.style.removeProperty("--browser-split-width");
    const rect = stageRef.current?.getBoundingClientRect();
    if (rect && rect.width > 0 && rect.height > 0) {
      const nextW = Math.round(rect.width);
      const nextH = Math.round(rect.height);
      setStageSize((prev) =>
        prev && prev.width === nextW && prev.height === nextH
          ? prev
          : { width: nextW, height: nextH },
      );
    }
    if (wasResizingRef.current) {
      wasResizingRef.current = false;
      const raf = window.requestAnimationFrame(() => {
        void syncViewportToStage(true);
      });
      return () => window.cancelAnimationFrame(raf);
    }
  }, [resizing, syncViewportToStage]);

  // Dynamic responsive reflow when window resizes, pane resizes, or sidebar toggles
  useEffect(() => {
    const stage = stageRef.current;
    if (!stage || typeof ResizeObserver === "undefined") return;
    let timer: number | null = null;
    const syncStageRect = () => {
      const rect = stage.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) {
        const nextW = Math.round(rect.width);
        const nextH = Math.round(rect.height);
        setStageSize((prev) =>
          prev && prev.width === nextW && prev.height === nextH
            ? prev
            : { width: nextW, height: nextH },
        );
      }
    };
    syncStageRect();
    const observer = new ResizeObserver(() => {
      syncStageRect();
      if (resizingRef.current) return;
      if (timer !== null) window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        timer = null;
        void syncViewportToStage(false);
      }, RESIZE_DEBOUNCE_MS);
    });
    observer.observe(stage);
    return () => {
      if (timer !== null) window.clearTimeout(timer);
      observer.disconnect();
    };
  }, [syncViewportToStage]);

  // Live CDP screencast lifecycle + direct 60fps canvas drawing (zero React renders per frame)
  useEffect(() => {
    let disposed = false;
    hasFrameRef.current = false;
    lastRequestedViewportRef.current = null;
    setHasFrame(false);
    setStreamError(null);

    const decoding = { active: false };
    let pendingFrame: BrowserScreencastFrameEvent | null = null;
    let lastBase64 = "";

    const renderFrame = (frame: BrowserScreencastFrameEvent) => {
      if (disposed || !frame.dataBase64) return;
      if (frame.dataBase64 === lastBase64 && hasFrameRef.current) {
        return;
      }
      lastBase64 = frame.dataBase64;
      decoding.active = true;
      const targetW = Math.max(320, Math.round(frame.deviceWidth || 1024));
      const targetH = Math.max(240, Math.round(frame.deviceHeight || 800));

      const img = new Image();
      const finishDecode = () => {
        decoding.active = false;
        if (disposed) return;
        const next = pendingFrame;
        pendingFrame = null;
        if (next) {
          renderFrame(next);
        }
      };

      const paint = () => {
        if (!disposed) {
          const canvas = canvasRef.current;
          if (canvas) {
            const drawW = img.naturalWidth > 0 ? img.naturalWidth : targetW;
            const drawH = img.naturalHeight > 0 ? img.naturalHeight : targetH;
            if (canvas.width !== drawW || canvas.height !== drawH) {
              canvas.width = drawW;
              canvas.height = drawH;
            }
            const ctx = canvas.getContext("2d");
            if (ctx) {
              ctx.imageSmoothingEnabled = true;
              ctx.imageSmoothingQuality = "high";
              ctx.drawImage(img, 0, 0, drawW, drawH);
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
        }
        finishDecode();
      };

      img.onerror = finishDecode;
      img.src = `data:${frame.mime || "image/jpeg"};base64,${frame.dataBase64}`;
      if (typeof img.decode === "function") {
        void img.decode().then(paint, () => {
          if (img.complete && img.naturalWidth > 0) {
            paint();
          } else {
            finishDecode();
          }
        });
      } else {
        img.onload = paint;
      }
    };

    const drawNext = (frame: BrowserScreencastFrameEvent) => {
      if (!frame.dataBase64) return;
      if (decoding.active) {
        pendingFrame = frame;
        return;
      }
      renderFrame(frame);
    };

    const unlisteners: Array<() => void> = [];

    const triggerActivityShimmer = () => {
      setAgentBusy(true);
      if (activityTimerRef.current !== null) {
        window.clearTimeout(activityTimerRef.current);
      }
      activityTimerRef.current = window.setTimeout(() => {
        activityTimerRef.current = null;
        setAgentBusy(false);
      }, ACTIVITY_BAR_DURATION_MS);
    };

    const setup = async () => {
      if (isTauriRuntime()) {
        try {
          const unlistenFrame = await listen<BrowserScreencastFrameEvent>(
            "browser-screencast-frame",
            (event) => {
              if (disposed || event.payload.sessionId !== sessionId) return;
              drawNext(event.payload);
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
              const { x, y, kind } = event.payload;
              triggerActivityShimmer();

              if (typeof x === "number" && typeof y === "number") {
                const { width, height } = viewportSizeRef.current;
                const xPct = Math.max(2, Math.min(98, (x / Math.max(1, width)) * 100));
                const yPct = Math.max(2, Math.min(98, (y / Math.max(1, height)) * 100));
                const isClick = kind === "click";
                const badge = kind === "click" ? "Click" : kind === "type" ? "Type" : null;

                setCursor({
                  visible: true,
                  xPct,
                  yPct,
                  pressing: isClick,
                  badge,
                });

                if (isClick) {
                  if (cursorPressTimerRef.current !== null) {
                    window.clearTimeout(cursorPressTimerRef.current);
                  }
                  cursorPressTimerRef.current = window.setTimeout(() => {
                    cursorPressTimerRef.current = null;
                    setCursor((prev) => ({ ...prev, pressing: false }));
                  }, 180);

                  rippleSeqRef.current += 1;
                  setRipple({ id: rippleSeqRef.current, xPct, yPct });
                  if (rippleTimerRef.current !== null) {
                    window.clearTimeout(rippleTimerRef.current);
                  }
                  rippleTimerRef.current = window.setTimeout(() => {
                    rippleTimerRef.current = null;
                    setRipple(null);
                  }, RIPPLE_DURATION_MS);
                }

                if (cursorIdleTimerRef.current !== null) {
                  window.clearTimeout(cursorIdleTimerRef.current);
                }
                cursorIdleTimerRef.current = window.setTimeout(() => {
                  cursorIdleTimerRef.current = null;
                  setCursor((prev) => ({ ...prev, visible: false, badge: null }));
                }, CURSOR_IDLE_HIDE_MS);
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
        const target =
          stageRect && stageRect.width >= 200 && stageRect.height >= 200
            ? computeTargetViewport(stageRect.width, stageRect.height)
            : { width: 1280, height: 800 };
        lastRequestedViewportRef.current = target;

        const viewport = await startBrowserScreencast(sessionId, target.width, target.height);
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
        const postRect = stageRef.current?.getBoundingClientRect();
        if (postRect && postRect.width >= 200 && postRect.height >= 200) {
          const postTarget = computeTargetViewport(postRect.width, postRect.height);
          if (
            Math.abs(postTarget.width - target.width) >= 20 ||
            Math.abs(postTarget.height - target.height) >= 20
          ) {
            void syncViewportToStage(true);
          }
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
      if (wheelRafRef.current !== null) {
        window.cancelAnimationFrame(wheelRafRef.current);
        wheelRafRef.current = null;
      }
      if (cursorIdleTimerRef.current !== null) {
        window.clearTimeout(cursorIdleTimerRef.current);
        cursorIdleTimerRef.current = null;
      }
      if (cursorPressTimerRef.current !== null) {
        window.clearTimeout(cursorPressTimerRef.current);
        cursorPressTimerRef.current = null;
      }
      if (rippleTimerRef.current !== null) {
        window.clearTimeout(rippleTimerRef.current);
        rippleTimerRef.current = null;
      }
      if (activityTimerRef.current !== null) {
        window.clearTimeout(activityTimerRef.current);
        activityTimerRef.current = null;
      }
      for (const unlisten of unlisteners) {
        unlisten();
      }
      void stopBrowserScreencast(sessionId).catch(() => {});
    };
  }, [sessionId, startBrowserScreencast, stopBrowserScreencast, syncViewportToStage]);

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
      sendInput({
        kind: "mouseMove",
        x: coords.x,
        y: coords.y,
        buttons: event.buttons,
      });
    },
    [interactive, sendInput, toViewportCoords],
  );

  const handleCanvasPointerDown = useCallback(
    (event: React.PointerEvent<HTMLCanvasElement>) => {
      if (!interactive) return;
      event.preventDefault();
      event.currentTarget.setPointerCapture?.(event.pointerId);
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
      if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
        event.currentTarget.releasePointerCapture?.(event.pointerId);
      }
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

  // Coalesce wheel deltas per animation frame for fluid, responsive scrolling
  const handleCanvasWheel = useCallback(
    (event: React.WheelEvent<HTMLCanvasElement>) => {
      if (!interactive) return;
      const coords = toViewportCoords(event.clientX, event.clientY);
      if (!coords) return;
      const prev = wheelPendingRef.current;
      wheelPendingRef.current = {
        x: coords.x,
        y: coords.y,
        dx: (prev?.dx ?? 0) + event.deltaX,
        dy: (prev?.dy ?? 0) + event.deltaY,
      };
      if (wheelRafRef.current === null) {
        wheelRafRef.current = window.requestAnimationFrame(() => {
          wheelRafRef.current = null;
          const pending = wheelPendingRef.current;
          wheelPendingRef.current = null;
          if (!pending) return;
          sendInput({
            kind: "wheel",
            x: pending.x,
            y: pending.y,
            deltaX: pending.dx,
            deltaY: pending.dy,
          });
        });
      }
    },
    [interactive, sendInput, toViewportCoords],
  );

  const handleStageKeyDown = useCallback(
    (event: React.KeyboardEvent<HTMLDivElement>) => {
      if (!interactive) return;
      if (event.nativeEvent.isComposing || event.key === "Dead" || event.key === "Process") {
        return;
      }
      if (event.key === "Escape" && (event.metaKey || event.ctrlKey)) {
        setInteractive(false);
        return;
      }
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "v") {
        // Non-editable <div> stages often skip DOM paste in WebView2; read clipboard directly when available.
        if (typeof navigator !== "undefined" && navigator.clipboard?.readText) {
          event.preventDefault();
          event.stopPropagation();
          void navigator.clipboard
            .readText()
            .then((text) => {
              if (text) {
                sendInput({ kind: "insertText", text });
              }
            })
            .catch(() => {
              // Fall back cleanly if clipboard permission is unavailable.
            });
        }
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
      if (event.nativeEvent.isComposing || event.key === "Dead" || event.key === "Process") {
        return;
      }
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

  const handleStageCompositionEnd = useCallback(
    (event: React.CompositionEvent<HTMLDivElement>) => {
      if (!interactive || !event.data) return;
      sendInput({ kind: "insertText", text: event.data });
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

  const enterControlMode = useCallback(() => {
    setInteractive(true);
    setCursor((prev) => ({ ...prev, visible: false, badge: null }));
    window.requestAnimationFrame(() => stageRef.current?.focus());
  }, []);

  const exitControlMode = useCallback(() => {
    setInteractive(false);
  }, []);

  useEffect(() => {
    const nextId = activeHandoff?.interruptId ?? null;
    const prevId = prevHandoffIdRef.current;
    prevHandoffIdRef.current = nextId;
    if (nextId && nextId !== prevId) {
      setHandoffSubmitting(false);
      setInteractive(true);
      setCursor((prev) => ({ ...prev, visible: false, badge: null }));
      window.requestAnimationFrame(() => stageRef.current?.focus());
    } else if (!nextId && prevId) {
      setHandoffSubmitting(false);
      setInteractive(false);
    }
  }, [activeHandoff?.interruptId]);

  const handleHandoffDecision = useCallback(
    async (action: BrowserHandoffAction) => {
      if (!activeHandoff || handoffSubmitting) return;
      setHandoffSubmitting(true);
      try {
        await resolveInterrupt(sessionId, activeHandoff.interruptId, {
          kind: "browser-handoff-decision",
          action,
          note: null,
        });
      } finally {
        setHandoffSubmitting(false);
      }
    },
    [activeHandoff, handoffSubmitting, resolveInterrupt, sessionId],
  );

  const isSecure = urlDraft.startsWith("https://");
  const fittedCanvasBox = stageSize
    ? fitViewportInStage(stageSize.width, stageSize.height, viewportSize.width, viewportSize.height)
    : null;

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
            ? "bg-[var(--ds-border-strong)]/60"
            : "bg-transparent hover:bg-[var(--ds-border-strong)]/35"
        }`}
      />

      {/* Slim minimal monochrome top toolbar */}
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
          title="Close browser tab/session"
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

      {/* Viewport stage with smooth hover monochrome Control pill + animated agent cursor */}
      <div
        ref={stageRef}
        role="application"
        aria-label="Live browser viewport"
        tabIndex={interactive ? 0 : -1}
        data-testid="browser-viewport-stage"
        onKeyDown={handleStageKeyDown}
        onKeyUp={handleStageKeyUp}
        onCompositionEnd={handleStageCompositionEnd}
        onPaste={handleStagePaste}
        className="group relative flex min-h-0 flex-1 items-center justify-center overflow-hidden bg-[var(--ds-bg-canvas)] outline-none"
      >
        {/* Subtle 2px top monochrome activity hairline while agent navigates/acts */}
        <div
          aria-hidden="true"
          className={`pointer-events-none absolute top-0 right-0 left-0 z-20 h-[2px] overflow-hidden transition-opacity duration-300 ${
            navigating || agentBusy ? "opacity-100" : "opacity-0"
          }`}
        >
          <div className="h-full w-full animate-pulse bg-[var(--ds-text-primary)]/45" />
        </div>

        <div
          style={
            fittedCanvasBox
              ? { width: `${fittedCanvasBox.width}px`, height: `${fittedCanvasBox.height}px` }
              : { aspectRatio: `${viewportSize.width} / ${viewportSize.height}` }
          }
          className={`relative max-h-full max-w-full overflow-hidden bg-black/95 transition-[box-shadow] duration-200 ${
            interactive ? "ring-1 ring-inset ring-[var(--ds-text-primary)]/35" : ""
          }`}
        >
          <canvas
            ref={canvasRef}
            data-testid="browser-screencast-canvas"
            onPointerMove={handleCanvasPointerMove}
            onPointerDown={handleCanvasPointerDown}
            onPointerUp={handleCanvasPointerUp}
            onWheel={handleCanvasWheel}
            onContextMenu={(e) => {
              if (interactive) e.preventDefault();
            }}
            className={`block h-full w-full select-none ${
              interactive ? "cursor-auto" : "cursor-default"
            }`}
          />

          {/* Subtle waiting placeholder before first frame arrives */}
          {!hasFrame && (
            <div
              data-testid="browser-screencast-loading"
              className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-2 bg-[var(--ds-bg-elevated)]/95 text-[var(--ds-text-muted)]"
            >
              <span className="h-2 w-2 animate-pulse rounded-full bg-[var(--ds-text-secondary)]" />
              <span className="font-mono text-[11px]">Connecting live view…</span>
            </div>
          )}

          {/* Soft monochrome click ripple */}
          {!interactive && ripple && (
            <div
              key={ripple.id}
              data-testid="browser-action-ripple"
              style={{ left: `${ripple.xPct}%`, top: `${ripple.yPct}%` }}
              className="pointer-events-none absolute -translate-x-1/2 -translate-y-1/2"
            >
              <span className="block h-7 w-7 animate-ping rounded-full border border-white/70 bg-white/15" />
            </div>
          )}

          {/* Smooth gliding monochrome Agent Cursor */}
          {!interactive && (
            <div
              data-testid="browser-agent-cursor"
              style={{
                left: `${cursor.xPct}%`,
                top: `${cursor.yPct}%`,
              }}
              className={`pointer-events-none absolute z-10 transition-[left,top,opacity,transform] duration-[240ms] ease-[cubic-bezier(0.22,1,0.36,1)] ${
                cursor.visible ? "opacity-100" : "opacity-0"
              } ${cursor.pressing ? "scale-[0.86]" : "scale-100"}`}
            >
              <svg
                width="18"
                height="20"
                viewBox="0 0 18 20"
                fill="none"
                aria-hidden="true"
                className="drop-shadow-[0_2px_6px_rgba(0,0,0,0.55)]"
              >
                <path
                  d="M2.2 1.8L15.4 10.6L9.4 11.8L6.5 17.5L2.2 1.8Z"
                  fill="#ffffff"
                  stroke="#09090b"
                  strokeWidth="1.5"
                  strokeLinejoin="round"
                />
              </svg>
              {cursor.badge && (
                <span className="mt-0.5 ml-3 inline-block rounded-full border border-white/15 bg-black/85 px-2 py-0.5 font-mono text-[9.5px] font-medium tracking-tight text-white shadow-sm">
                  {cursor.badge}
                </span>
              )}
            </div>
          )}
        </div>

        {/* Floating monochrome Handoff bar (when agent pauses for user) or hover Control pill */}
        {activeHandoff ? (
          <div
            data-testid="browser-handoff-bar"
            className="pointer-events-none absolute inset-x-3 bottom-3.5 z-30 flex justify-center"
          >
            <div className="pointer-events-auto flex w-full max-w-[520px] flex-wrap items-center justify-between gap-2.5 rounded-[12px] border border-[var(--ds-border-strong)] bg-[var(--ds-bg-elevated)]/96 px-3.5 py-2.5 shadow-[0_12px_32px_rgba(0,0,0,0.45)] backdrop-blur-md">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[var(--ds-text-primary)] px-2 py-0.5 text-[10px] font-medium tracking-tight text-[var(--ds-bg-canvas)]">
                    <Hand className="h-2.5 w-2.5" strokeWidth={1.8} />
                    {handoffReasonLabel(activeHandoff.reason)}
                  </span>
                  <span className="truncate text-[12px] font-medium text-[var(--ds-text-primary)]">
                    {activeHandoff.title}
                  </span>
                </div>
                <p className="mt-1 line-clamp-2 text-[11px] leading-snug text-[var(--ds-text-secondary)]">
                  {activeHandoff.instructions}
                </p>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                <button
                  type="button"
                  data-testid="browser-handoff-cancel-btn"
                  disabled={handoffSubmitting}
                  onClick={() => void handleHandoffDecision("cancel")}
                  className="ds-focus-ring inline-flex h-7 cursor-pointer items-center rounded-full px-2.5 text-[11px] font-medium text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-bg-hover)] hover:text-[var(--ds-text-primary)] disabled:opacity-45"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  data-testid="browser-handoff-continue-btn"
                  disabled={handoffSubmitting}
                  onClick={() => void handleHandoffDecision("continue")}
                  className="ds-focus-ring inline-flex h-7 cursor-pointer items-center gap-1 rounded-full bg-[var(--ds-text-primary)] px-3 text-[11px] font-medium text-[var(--ds-bg-canvas)] transition-opacity hover:opacity-90 disabled:opacity-45"
                >
                  <Check className="h-3 w-3" strokeWidth={2.2} />
                  <span>Done, continue</span>
                </button>
              </div>
            </div>
          </div>
        ) : !interactive ? (
          <div className="pointer-events-none absolute inset-x-0 bottom-4 z-20 flex justify-center">
            <button
              type="button"
              data-testid="browser-interactive-toggle"
              aria-pressed={false}
              onClick={enterControlMode}
              className="ds-focus-ring pointer-events-auto inline-flex translate-y-1 cursor-pointer items-center gap-1.5 rounded-full border border-[var(--ds-border-strong)]/40 bg-[var(--ds-text-primary)] px-3.5 py-1.5 text-[11.5px] font-medium text-[var(--ds-bg-canvas)] opacity-0 shadow-[0_6px_20px_rgba(0,0,0,0.35)] transition-all duration-200 ease-out group-hover:translate-y-0 group-hover:opacity-100 hover:scale-[1.02] focus-visible:translate-y-0 focus-visible:opacity-100 active:scale-[0.98]"
            >
              <Hand className="h-3.5 w-3.5" strokeWidth={1.75} />
              <span>Control</span>
            </button>
          </div>
        ) : (
          <div className="pointer-events-none absolute inset-x-0 bottom-3.5 z-20 flex justify-center">
            <div className="pointer-events-auto inline-flex items-center gap-1.5 rounded-full border border-[var(--ds-border-strong)] bg-[var(--ds-bg-elevated)]/95 py-1 pr-1.5 pl-3 text-[11px] font-medium text-[var(--ds-text-primary)] opacity-75 shadow-[0_6px_20px_rgba(0,0,0,0.3)] transition-opacity duration-150 hover:opacity-100">
              <Hand className="h-3 w-3 text-[var(--ds-text-secondary)]" strokeWidth={1.75} />
              <span>Control</span>
              <button
                type="button"
                data-testid="browser-interactive-toggle"
                aria-pressed={true}
                aria-label="Exit control mode"
                onClick={exitControlMode}
                className="ds-focus-ring ml-0.5 inline-flex h-5 cursor-pointer items-center gap-1 rounded-full bg-[var(--ds-bg-hover)] px-2 text-[10.5px] text-[var(--ds-text-secondary)] transition-colors hover:bg-[var(--ds-text-primary)] hover:text-[var(--ds-bg-canvas)]"
              >
                <span>Exit</span>
                <X className="h-2.5 w-2.5" strokeWidth={2} />
              </button>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
