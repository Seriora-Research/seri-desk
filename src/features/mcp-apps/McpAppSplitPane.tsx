import { useEffect, useRef, useState } from "react";
import type { McpAppViewSummary_Serialize } from "../../bindings/tauri";
import { useAppSelector } from "../../stores/appStore";
import { clampSplitPaneWidth } from "../chat/splitPaneBounds";
import { McpAppHostFrame } from "./McpAppHostFrame";
import { useMcpAppBridge } from "./useMcpAppBridge";

const MCP_APP_SPLIT_WIDTH_KEY = "seri.mcpAppSplitWidthPx";
const DEFAULT_WIDTH_PX = 560;
const MIN_WIDTH_PX = 360;
const MAX_VIEWPORT_RATIO = 0.68;

function loadStoredWidth(): number {
  if (typeof window === "undefined") return DEFAULT_WIDTH_PX;
  try {
    const raw = window.localStorage.getItem(MCP_APP_SPLIT_WIDTH_KEY);
    const parsed = raw ? Number.parseInt(raw, 10) : Number.NaN;
    if (Number.isFinite(parsed) && parsed >= MIN_WIDTH_PX) {
      return clampSplitPaneWidth(parsed, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
    }
  } catch {
    // Ignore storage unavailability.
  }
  return clampSplitPaneWidth(DEFAULT_WIDTH_PX, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
}

function McpAppSplitPaneBody({ view }: { view: McpAppViewSummary_Serialize }) {
  const bridge = useMcpAppBridge(view);
  return <McpAppHostFrame view={view} displayMode="panel" {...bridge} />;
}

export function McpAppSplitPane() {
  const activeMcpAppView = useAppSelector((s) => s.activeMcpAppView);
  const [paneWidthPx, setPaneWidthPx] = useState<number>(loadStoredWidth);
  const [resizing, setResizing] = useState(false);
  const sectionRef = useRef<HTMLElement>(null);

  useEffect(() => {
    if (!resizing) return;

    const handleMove = (event: PointerEvent) => {
      const desired = window.innerWidth - event.clientX;
      const clamped = clampSplitPaneWidth(desired, MIN_WIDTH_PX, MAX_VIEWPORT_RATIO);
      setPaneWidthPx(clamped);
    };

    const handleUp = () => {
      setResizing(false);
      try {
        window.localStorage.setItem(MCP_APP_SPLIT_WIDTH_KEY, String(paneWidthPx));
      } catch {
        // Ignore storage write errors.
      }
    };

    window.addEventListener("pointermove", handleMove);
    window.addEventListener("pointerup", handleUp);
    window.addEventListener("pointercancel", handleUp);
    return () => {
      window.removeEventListener("pointermove", handleMove);
      window.removeEventListener("pointerup", handleUp);
      window.removeEventListener("pointercancel", handleUp);
    };
  }, [paneWidthPx, resizing]);

  if (!activeMcpAppView) {
    return null;
  }

  return (
    <section
      ref={sectionRef}
      data-testid="mcp-app-split-pane"
      aria-label={`MCP App split view: ${activeMcpAppView.title}`}
      style={{ width: `${paneWidthPx}px` }}
      className="relative flex min-h-0 shrink-0 flex-col border-l border-[var(--ds-border-subtle)] bg-[var(--ds-bg-canvas)]"
    >
      <hr
        aria-orientation="vertical"
        aria-label="Resize MCP App pane"
        data-testid="mcp-app-split-resize-handle"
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
      {resizing && <div className="fixed inset-0 z-10 cursor-col-resize" />}
      <div className="flex min-h-0 flex-1 flex-col">
        <McpAppSplitPaneBody view={activeMcpAppView} />
      </div>
    </section>
  );
}
