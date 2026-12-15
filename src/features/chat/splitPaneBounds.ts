export const MIN_CHAT_COLUMN_WIDTH_PX = 380;

function readSidebarWidthPx(): number {
  if (typeof document === "undefined") return 0;
  const sidebarEl = document.querySelector<HTMLElement>(
    '[data-testid="workspace-sidebar"], [data-testid="sidebar-icon-rail"]',
  );
  if (!sidebarEl) return 0;
  const width = sidebarEl.getBoundingClientRect().width;
  return Number.isFinite(width) && width > 0 ? width : 0;
}

export function computeMaxSplitPaneWidth(
  minPaneWidthPx: number,
  maxViewportRatio: number,
  containerWidthOverride?: number,
  sidebarWidthOverride?: number,
): number {
  const viewportWidth =
    containerWidthOverride ?? (typeof window !== "undefined" ? window.innerWidth : 1280);
  const sidebarWidth = sidebarWidthOverride ?? readSidebarWidthPx();
  const maxByRatio = Math.round(viewportWidth * maxViewportRatio);
  const maxPreservingChat = Math.round(viewportWidth - sidebarWidth - MIN_CHAT_COLUMN_WIDTH_PX);
  return Math.max(minPaneWidthPx, Math.min(maxByRatio, maxPreservingChat));
}

export function clampSplitPaneWidth(
  desiredPx: number,
  minPaneWidthPx: number,
  maxViewportRatio: number,
  containerWidthOverride?: number,
  sidebarWidthOverride?: number,
): number {
  const maxPx = computeMaxSplitPaneWidth(
    minPaneWidthPx,
    maxViewportRatio,
    containerWidthOverride,
    sidebarWidthOverride,
  );
  return Math.min(maxPx, Math.max(minPaneWidthPx, Math.round(desiredPx)));
}
