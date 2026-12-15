import { ChevronDown, ChevronUp } from "lucide-react";
import { memo, type RefObject, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { CheckpointRecord } from "../../bindings/tauri";
import { parseSessionMailBlocks, parseSessionMailReply } from "./sessionMail";
import type { TranscriptRenderItem } from "./transcriptItems";

export const MAX_VISIBLE_RAIL_TICKS = 26;

export interface ChatTurnRailEntry {
  index: number;
  seq: number;
  prompt: string;
  replyPreview: string;
  createdAtMs: number;
  hasCheckpoint: boolean;
  isMajor: boolean;
}

export interface RailWindowRange {
  start: number;
  end: number;
  hasAbove: boolean;
  hasBelow: boolean;
}

const PREVIEW_MAX_INPUT_CHARS = 1_200;

type UserTranscriptItem = Extract<TranscriptRenderItem, { kind: "user" }>;
type AssistantTranscriptItem = Extract<TranscriptRenderItem, { kind: "assistant-turn" }>;

const userPromptPreviewCache = new WeakMap<UserTranscriptItem, string>();
const assistantReplyPreviewCache = new WeakMap<AssistantTranscriptItem, string>();
const assistantHasDiffCache = new WeakMap<AssistantTranscriptItem, boolean>();

function stripMarkdownPreview(raw: string): string {
  const truncated = raw.length > PREVIEW_MAX_INPUT_CHARS;
  const bounded = truncated ? raw.slice(0, PREVIEW_MAX_INPUT_CHARS) : raw;
  const withoutClosedFences = bounded.replace(/```[\s\S]*?```/g, " [code] ");
  const withoutFences = truncated
    ? withoutClosedFences.replace(/```[\s\S]*$/g, " [code] ")
    : withoutClosedFences;
  return withoutFences
    .replace(/`([^`]+)`/g, "$1")
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/^\s{0,3}#{1,6}\s+/gm, "")
    .replace(/^\s*[-*+]\s+/gm, "")
    .replace(/[*_~]+/g, "")
    .replace(/\s+/g, " ")
    .trim();
}

function extractUserPromptPreview(item: UserTranscriptItem): string {
  const cached = userPromptPreviewCache.get(item);
  if (cached !== undefined) {
    return cached;
  }

  let result: string;
  const rawText = item.message.parts
    .filter((p): p is Extract<typeof p, { type: "text" }> => p.type === "text")
    .map((p) => p.text)
    .join("\n")
    .trim();

  if (rawText.length === 0) {
    const imageCount = item.message.parts.filter((p) => p.type === "artifactImage").length;
    if (imageCount === 1) {
      result = "Attached image";
    } else if (imageCount > 1) {
      result = `${imageCount} attached images`;
    } else {
      result = "Message";
    }
  } else {
    const parsedMail = parseSessionMailBlocks(rawText);
    const first = parsedMail?.mailBlocks[0];
    if (first) {
      result = first.body.replace(/\s+/g, " ").trim() || `Mail from ${first.from}`;
    } else {
      result = rawText.replace(/\s+/g, " ").trim();
    }
  }

  userPromptPreviewCache.set(item, result);
  return result;
}

function extractAssistantReplyPreview(item: AssistantTranscriptItem): string {
  const cached = assistantReplyPreviewCache.get(item);
  if (cached !== undefined) {
    return cached;
  }

  let result = "";
  const reply = parseSessionMailReply(item.mergedText);
  const source = reply ? reply.body : item.mergedText;
  const cleaned = stripMarkdownPreview(source);
  if (cleaned.length > 0) {
    result = cleaned;
  } else if (item.mergedToolActivities.length > 0) {
    const count = item.mergedToolActivities.length;
    result = count === 1 ? "Ran 1 tool action" : `Ran ${count} tool actions`;
  } else if (item.mergedImages.length > 0) {
    result =
      item.mergedImages.length === 1
        ? "Generated 1 image"
        : `Generated ${item.mergedImages.length} images`;
  }

  assistantReplyPreviewCache.set(item, result);
  return result;
}

function assistantHasDiffActivity(item: AssistantTranscriptItem): boolean {
  const cached = assistantHasDiffCache.get(item);
  if (cached !== undefined) {
    return cached;
  }
  const hasDiff = item.mergedToolActivities.some((tool) => tool.diff !== null);
  assistantHasDiffCache.set(item, hasDiff);
  return hasDiff;
}

function hasTimestampInRange(
  sortedTimestamps: readonly number[],
  startInclusive: number,
  endExclusive: number,
): boolean {
  let lo = 0;
  let hi = sortedTimestamps.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if ((sortedTimestamps[mid] ?? 0) < startInclusive) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  const candidate = sortedTimestamps[lo];
  return candidate !== undefined && candidate < endExclusive;
}

export function buildChatTurnRailEntries(
  transcriptItems: readonly TranscriptRenderItem[],
  checkpoints: readonly CheckpointRecord[] = [],
): ChatTurnRailEntry[] {
  const userIndices: number[] = [];
  for (let i = 0; i < transcriptItems.length; i += 1) {
    if (transcriptItems[i]?.kind === "user") {
      userIndices.push(i);
    }
  }
  if (userIndices.length === 0) {
    return [];
  }

  const checkpointSeqs = new Set<number>();
  const sortedCheckpointTimestamps: number[] = [];
  for (let c = 0; c < checkpoints.length; c += 1) {
    const cp = checkpoints[c];
    if (!cp) continue;
    checkpointSeqs.add(cp.seq);
    sortedCheckpointTimestamps.push(cp.createdAtMs);
  }
  if (sortedCheckpointTimestamps.length > 1) {
    sortedCheckpointTimestamps.sort((a, b) => a - b);
  }

  const entries: ChatTurnRailEntry[] = new Array<ChatTurnRailEntry>(userIndices.length);

  for (let u = 0; u < userIndices.length; u += 1) {
    const itemIdx = userIndices[u] ?? 0;
    const current = transcriptItems[itemIdx] as UserTranscriptItem;
    const next = transcriptItems[itemIdx + 1];
    const assistant = next && next.kind === "assistant-turn" ? next : null;
    const nextUserIdx = u + 1 < userIndices.length ? userIndices[u + 1] : undefined;
    const nextUser =
      nextUserIdx !== undefined ? (transcriptItems[nextUserIdx] as UserTranscriptItem) : null;

    const hasDiffActivity = assistant !== null && assistantHasDiffActivity(assistant);
    const turnStartMs = current.message.createdAtMs;
    const turnEndMs = nextUser ? nextUser.message.createdAtMs : Number.POSITIVE_INFINITY;
    const hasStoredCheckpoint =
      checkpointSeqs.has(current.firstSeq) ||
      (assistant !== null && checkpointSeqs.has(assistant.firstSeq)) ||
      (turnStartMs > 0 &&
        sortedCheckpointTimestamps.length > 0 &&
        hasTimestampInRange(sortedCheckpointTimestamps, turnStartMs, turnEndMs));

    const hasCheckpoint = hasDiffActivity || hasStoredCheckpoint;
    const isMajor = hasCheckpoint || (assistant?.mergedToolActivities.length ?? 0) >= 3;

    entries[u] = {
      index: u + 1,
      seq: current.firstSeq,
      prompt: extractUserPromptPreview(current),
      replyPreview: assistant ? extractAssistantReplyPreview(assistant) : "",
      createdAtMs: turnStartMs,
      hasCheckpoint,
      isMajor,
    };
  }

  return entries;
}

export function computeRailWindow(
  total: number,
  focusIndex: number,
  maxVisible: number = MAX_VISIBLE_RAIL_TICKS,
): RailWindowRange {
  if (total <= maxVisible) {
    return { start: 0, end: total, hasAbove: false, hasBelow: false };
  }
  const clampedFocus = Math.max(0, Math.min(total - 1, focusIndex));
  const half = Math.floor(maxVisible / 2);
  let start = Math.max(0, clampedFocus - half);
  let end = start + maxVisible;
  if (end > total) {
    end = total;
    start = Math.max(0, end - maxVisible);
  }
  return {
    start,
    end,
    hasAbove: start > 0,
    hasBelow: end < total,
  };
}

function formatClockTime(timestampMs: number): string {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) {
    return "";
  }
  return new Date(timestampMs).toLocaleTimeString([], {
    hour: "numeric",
    minute: "2-digit",
  });
}

export interface ChatTurnRailProps {
  entries: readonly ChatTurnRailEntry[];
  scrollContainerRef: RefObject<HTMLDivElement | null>;
  onJumpToTurn: (seq: number) => void;
}

interface CachedTurnNode {
  node: HTMLElement;
  seq: number;
}

function collectTurnNodes(container: HTMLElement): CachedTurnNode[] {
  const rawNodes = container.querySelectorAll<HTMLElement>("[data-turn-seq]");
  const cached: CachedTurnNode[] = [];
  for (const node of rawNodes) {
    const rawSeq = node.dataset.turnSeq;
    if (!rawSeq) continue;
    const parsedSeq = Number(rawSeq);
    if (Number.isFinite(parsedSeq)) {
      cached.push({ node, seq: parsedSeq });
    }
  }
  return cached;
}

export const ChatTurnRail = memo(function ChatTurnRail({
  entries,
  scrollContainerRef,
  onJumpToTurn,
}: ChatTurnRailProps) {
  const lastEntrySeq = entries[entries.length - 1]?.seq ?? null;
  const [activeSeq, setActiveSeq] = useState<number | null>(lastEntrySeq);
  const [hoveredSeq, setHoveredSeq] = useState<number | null>(null);
  const [hoveredOffsetY, setHoveredOffsetY] = useState<number>(0);
  const [manualWindowStart, setManualWindowStart] = useState<number | null>(null);

  const railRef = useRef<HTMLDivElement>(null);
  const scrollRafRef = useRef<number | null>(null);
  const entriesRef = useRef<readonly ChatTurnRailEntry[]>(entries);
  entriesRef.current = entries;
  const turnNodesRef = useRef<CachedTurnNode[]>([]);

  const entriesSeqKey = useMemo(() => {
    if (entries.length === 0) return "";
    let key = `${entries.length}`;
    for (let i = 0; i < entries.length; i += 1) {
      key += `,${entries[i]?.seq}`;
    }
    return key;
  }, [entries]);

  useEffect(() => {
    void entriesSeqKey;
    const currentEntries = entriesRef.current;
    setManualWindowStart(null);
    setHoveredSeq(null);
    setActiveSeq((prev) => {
      if (prev !== null && currentEntries.some((entry) => entry.seq === prev)) {
        return prev;
      }
      return currentEntries[currentEntries.length - 1]?.seq ?? null;
    });
  }, [entriesSeqKey]);

  useEffect(() => {
    void entriesSeqKey;
    const container = scrollContainerRef.current;
    if (!container || entriesRef.current.length < 2) {
      turnNodesRef.current = [];
      return;
    }

    turnNodesRef.current = collectTurnNodes(container);

    const computeActiveTurn = () => {
      scrollRafRef.current = null;
      const el = scrollContainerRef.current;
      if (!el) return;
      const currentEntries = entriesRef.current;

      const distanceFromBottom = el.scrollHeight - el.scrollTop - el.clientHeight;
      if (distanceFromBottom < 40) {
        const tail = currentEntries[currentEntries.length - 1];
        if (tail) {
          setActiveSeq((prev) => (prev === tail.seq ? prev : tail.seq));
        }
        return;
      }

      const containerTop = el.getBoundingClientRect().top;
      const anchorY = containerTop + 140;
      let cached = turnNodesRef.current;
      if (cached.length === 0 || !cached[0]?.node.isConnected) {
        cached = collectTurnNodes(el);
        turnNodesRef.current = cached;
      }

      let bestSeq: number | null = currentEntries[0]?.seq ?? null;
      if (cached.length > 0) {
        let lo = 0;
        let hi = cached.length - 1;
        let found = -1;
        while (lo <= hi) {
          const mid = (lo + hi) >>> 1;
          const item = cached[mid];
          if (!item) break;
          if (item.node.getBoundingClientRect().top <= anchorY) {
            found = mid;
            lo = mid + 1;
          } else {
            hi = mid - 1;
          }
        }
        if (found >= 0) {
          bestSeq = cached[found]?.seq ?? bestSeq;
        }
      }

      if (bestSeq !== null) {
        setActiveSeq((prev) => (prev === bestSeq ? prev : bestSeq));
      }
    };

    const onScroll = () => {
      if (scrollRafRef.current !== null) return;
      scrollRafRef.current = window.requestAnimationFrame(computeActiveTurn);
    };

    container.addEventListener("scroll", onScroll, { passive: true });
    computeActiveTurn();
    return () => {
      container.removeEventListener("scroll", onScroll);
      if (scrollRafRef.current !== null) {
        window.cancelAnimationFrame(scrollRafRef.current);
        scrollRafRef.current = null;
      }
    };
  }, [entriesSeqKey, scrollContainerRef]);

  const activeIndex = useMemo(() => {
    if (activeSeq === null) return Math.max(0, entries.length - 1);
    const idx = entries.findIndex((entry) => entry.seq === activeSeq);
    return idx >= 0 ? idx : Math.max(0, entries.length - 1);
  }, [activeSeq, entries]);

  const windowRange = useMemo<RailWindowRange>(() => {
    if (entries.length <= MAX_VISIBLE_RAIL_TICKS) {
      return { start: 0, end: entries.length, hasAbove: false, hasBelow: false };
    }
    if (manualWindowStart !== null) {
      const maxStart = Math.max(0, entries.length - MAX_VISIBLE_RAIL_TICKS);
      const start = Math.max(0, Math.min(maxStart, manualWindowStart));
      const end = Math.min(entries.length, start + MAX_VISIBLE_RAIL_TICKS);
      return {
        start,
        end,
        hasAbove: start > 0,
        hasBelow: end < entries.length,
      };
    }
    return computeRailWindow(entries.length, activeIndex, MAX_VISIBLE_RAIL_TICKS);
  }, [activeIndex, entries.length, manualWindowStart]);

  const visibleEntries = useMemo(
    () => entries.slice(windowRange.start, windowRange.end),
    [entries, windowRange.end, windowRange.start],
  );

  const hoveredEntry = useMemo(
    () => (hoveredSeq !== null ? (entries.find((e) => e.seq === hoveredSeq) ?? null) : null),
    [entries, hoveredSeq],
  );

  const shiftWindow = useCallback(
    (delta: number) => {
      if (entries.length <= MAX_VISIBLE_RAIL_TICKS) return;
      const maxStart = Math.max(0, entries.length - MAX_VISIBLE_RAIL_TICKS);
      setManualWindowStart((prev) => {
        const base = prev ?? windowRange.start;
        return Math.max(0, Math.min(maxStart, base + delta));
      });
    },
    [entries.length, windowRange.start],
  );

  const handleWheel = useCallback(
    (event: React.WheelEvent<HTMLDivElement>) => {
      if (entries.length <= MAX_VISIBLE_RAIL_TICKS) return;
      event.preventDefault();
      shiftWindow(event.deltaY > 0 ? 3 : -3);
    },
    [entries.length, shiftWindow],
  );

  const handleTickEnter = useCallback((seq: number, target: HTMLButtonElement) => {
    setHoveredSeq(seq);
    const railEl = railRef.current;
    if (!railEl) return;
    const railRect = railEl.getBoundingClientRect();
    const tickRect = target.getBoundingClientRect();
    const centerY = tickRect.top - railRect.top + tickRect.height / 2;
    const clampedY = Math.max(48, Math.min(Math.max(48, railRect.height - 48), centerY));
    setHoveredOffsetY(clampedY);
  }, []);

  const handleTickClick = useCallback(
    (seq: number) => {
      setActiveSeq(seq);
      onJumpToTurn(seq);
    },
    [onJumpToTurn],
  );

  if (entries.length < 2) {
    return null;
  }

  const hoveredTime = hoveredEntry ? formatClockTime(hoveredEntry.createdAtMs) : "";

  return (
    <nav
      ref={railRef}
      data-testid="chat-turn-rail"
      aria-label="Conversation checkpoints"
      onWheel={handleWheel}
      onMouseLeave={() => setHoveredSeq(null)}
      className="absolute top-1/2 left-2.5 z-20 hidden -translate-y-1/2 select-none flex-col items-center lg:flex"
    >
      {windowRange.hasAbove && (
        <button
          type="button"
          data-testid="chat-turn-rail-up"
          aria-label="Show earlier turns"
          onClick={() => shiftWindow(-6)}
          className="ds-focus-ring mb-1 flex h-4 w-5 items-center justify-center rounded text-[var(--ds-text-muted)] opacity-60 transition-opacity hover:text-[var(--ds-text-primary)] hover:opacity-100"
        >
          <ChevronUp className="h-3 w-3" strokeWidth={1.75} />
        </button>
      )}

      <div className="flex flex-col items-center gap-[3px] py-1">
        {visibleEntries.map((entry, localIdx) => {
          const isActive = entry.seq === activeSeq;
          const isHovered = entry.seq === hoveredSeq;
          const isTopEdge = windowRange.hasAbove && localIdx === 0;
          const isBottomEdge = windowRange.hasBelow && localIdx === visibleEntries.length - 1;
          const edgeFade = !isActive && !isHovered && (isTopEdge || isBottomEdge);

          return (
            <button
              key={entry.seq}
              type="button"
              data-testid={`chat-turn-tick-${entry.index}`}
              data-active={isActive ? "true" : "false"}
              data-checkpoint={entry.hasCheckpoint ? "true" : "false"}
              aria-label={`Jump to turn ${entry.index} of ${entries.length}: ${entry.prompt}`}
              aria-current={isActive ? "step" : undefined}
              onMouseEnter={(e) => handleTickEnter(entry.seq, e.currentTarget)}
              onFocus={(e) => handleTickEnter(entry.seq, e.currentTarget)}
              onBlur={() => setHoveredSeq((prev) => (prev === entry.seq ? null : prev))}
              onClick={() => handleTickClick(entry.seq)}
              className={`ds-focus-ring group flex w-5 cursor-pointer items-center justify-center rounded transition-opacity ${
                entry.isMajor ? "h-3.5" : "h-2.5"
              } ${edgeFade ? "opacity-35" : "opacity-100"}`}
            >
              <span
                aria-hidden="true"
                className={`block rounded-full transition-all duration-150 ${
                  entry.isMajor
                    ? isActive || isHovered
                      ? "h-3 w-[3px] bg-[var(--ds-text-primary)]"
                      : "h-2.5 w-[2.5px] bg-[var(--ds-text-muted)]/50 group-hover:h-3 group-hover:bg-[var(--ds-text-secondary)]"
                    : isActive
                      ? "h-[6px] w-[6px] bg-[var(--ds-text-primary)]"
                      : isHovered
                        ? "h-[7px] w-[7px] bg-[var(--ds-text-primary)]/90"
                        : "h-[5px] w-[5px] bg-[var(--ds-text-muted)]/45 group-hover:h-[6px] group-hover:w-[6px] group-hover:bg-[var(--ds-text-secondary)]"
                }`}
              />
            </button>
          );
        })}
      </div>

      {windowRange.hasBelow && (
        <button
          type="button"
          data-testid="chat-turn-rail-down"
          aria-label="Show later turns"
          onClick={() => shiftWindow(6)}
          className="ds-focus-ring mt-1 flex h-4 w-5 items-center justify-center rounded text-[var(--ds-text-muted)] opacity-60 transition-opacity hover:text-[var(--ds-text-primary)] hover:opacity-100"
        >
          <ChevronDown className="h-3 w-3" strokeWidth={1.75} />
        </button>
      )}

      {hoveredEntry && (
        <div
          role="tooltip"
          data-testid="chat-turn-rail-popover"
          style={{ top: `${hoveredOffsetY}px` }}
          className="ds-border pointer-events-none absolute left-full z-30 ml-2.5 w-[276px] -translate-y-1/2 rounded-[12px] bg-[var(--ds-bg-elevated)] px-3.5 py-2.5 text-left shadow-[0_8px_28px_rgba(0,0,0,0.28)]"
        >
          <p
            data-testid="chat-turn-rail-popover-prompt"
            className="line-clamp-2 text-[13px] leading-[1.35] font-semibold tracking-[-0.01em] text-[var(--ds-text-primary)]"
          >
            {hoveredEntry.prompt}
          </p>

          {hoveredEntry.replyPreview && (
            <p
              data-testid="chat-turn-rail-popover-reply"
              className="mt-1 line-clamp-3 text-[12px] leading-[1.45] text-[var(--ds-text-secondary)]"
            >
              {hoveredEntry.replyPreview}
            </p>
          )}

          <div className="mt-2.5 flex items-center justify-between gap-2 text-[11px] tabular-nums text-[var(--ds-text-muted)]">
            <span className="inline-flex items-center gap-1.5">
              <span data-testid="chat-turn-rail-popover-count">
                {hoveredEntry.index} of {entries.length}
              </span>
              {hoveredEntry.hasCheckpoint && (
                <span className="inline-flex items-center gap-1 text-[10.5px] text-[var(--ds-text-secondary)]">
                  <span aria-hidden="true" className="h-1 w-1 rounded-full bg-[var(--ds-accent)]" />
                  <span>Checkpoint</span>
                </span>
              )}
            </span>
            {hoveredTime && <span data-testid="chat-turn-rail-popover-time">{hoveredTime}</span>}
          </div>
        </div>
      )}
    </nav>
  );
});
