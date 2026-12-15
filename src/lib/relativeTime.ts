import { createElement, memo, useCallback, useMemo, useRef, useSyncExternalStore } from "react";

const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;
const WEEK_MS = 7 * DAY_MS;
const MONTH_MS = 30 * DAY_MS;
const YEAR_MS = 365 * DAY_MS;

interface SharedClockBucket {
  nowMs: number;
  timerId: number | null;
  listeners: Set<() => void>;
}

const sharedClocks = new Map<number, SharedClockBucket>();

function getOrCreateClock(intervalMs: number): SharedClockBucket {
  let bucket = sharedClocks.get(intervalMs);
  if (!bucket) {
    bucket = {
      nowMs: Date.now(),
      timerId: null,
      listeners: new Set(),
    };
    sharedClocks.set(intervalMs, bucket);
  }
  return bucket;
}

function subscribeClock(intervalMs: number, listener: () => void): () => void {
  const bucket = getOrCreateClock(intervalMs);
  if (bucket.listeners.size === 0) {
    bucket.nowMs = Date.now();
  }
  bucket.listeners.add(listener);

  if (bucket.timerId === null && typeof window !== "undefined") {
    bucket.timerId = window.setInterval(() => {
      bucket.nowMs = Date.now();
      for (const cb of bucket.listeners) {
        cb();
      }
    }, intervalMs);
  }

  return () => {
    bucket.listeners.delete(listener);
    if (bucket.listeners.size === 0) {
      if (bucket.timerId !== null && typeof window !== "undefined") {
        window.clearInterval(bucket.timerId);
      }
      bucket.timerId = null;
      sharedClocks.delete(intervalMs);
    }
  };
}

function getClockSnapshot(intervalMs: number): number {
  const bucket = sharedClocks.get(intervalMs);
  return bucket ? bucket.nowMs : Date.now();
}

export function __getActiveRelativeClockCountForTests(): number {
  return sharedClocks.size;
}

function clampElapsedMs(timestampMs: number, nowMs: number): number {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) {
    return 0;
  }
  return Math.max(0, nowMs - timestampMs);
}

/** Compact local relative age for sidebar lists and search results: "now", "12m", "3h", "2d". */
export function formatRelativeCompact(timestampMs: number, nowMs = Date.now()): string {
  const diff = clampElapsedMs(timestampMs, nowMs);
  if (diff < MINUTE_MS) return "now";
  if (diff < HOUR_MS) return `${Math.floor(diff / MINUTE_MS)}m`;
  if (diff < DAY_MS) return `${Math.floor(diff / HOUR_MS)}h`;
  if (diff < WEEK_MS) return `${Math.floor(diff / DAY_MS)}d`;
  if (diff < MONTH_MS) return `${Math.floor(diff / WEEK_MS)}w`;
  if (diff < YEAR_MS) return `${Math.floor(diff / MONTH_MS)}mo`;
  return `${Math.floor(diff / YEAR_MS)}y`;
}

/** Descriptive local relative age for chat messages: "just now", "13m ago", "2h ago", "3d ago". */
export function formatRelativeAgo(timestampMs: number, nowMs = Date.now()): string {
  const diff = clampElapsedMs(timestampMs, nowMs);
  if (diff < MINUTE_MS) return "just now";
  if (diff < HOUR_MS) return `${Math.floor(diff / MINUTE_MS)}m ago`;
  if (diff < DAY_MS) return `${Math.floor(diff / HOUR_MS)}h ago`;
  if (diff < WEEK_MS) return `${Math.floor(diff / DAY_MS)}d ago`;
  if (diff < MONTH_MS) return `${Math.floor(diff / WEEK_MS)}w ago`;
  if (diff < YEAR_MS) return `${Math.floor(diff / MONTH_MS)}mo ago`;
  return `${Math.floor(diff / YEAR_MS)}y ago`;
}

let cachedExactLocalFormatter: Intl.DateTimeFormat | null | undefined;

function getExactLocalFormatter(): Intl.DateTimeFormat | null {
  if (cachedExactLocalFormatter !== undefined) {
    return cachedExactLocalFormatter;
  }
  try {
    cachedExactLocalFormatter = new Intl.DateTimeFormat(undefined, {
      dateStyle: "medium",
      timeStyle: "short",
    });
  } catch {
    cachedExactLocalFormatter = null;
  }
  return cachedExactLocalFormatter;
}

export function __resetExactLocalFormatterForTests(): void {
  cachedExactLocalFormatter = undefined;
}

/** Exact local date and time string for hover tooltips. */
export function formatExactLocalTime(timestampMs: number): string {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) {
    return "";
  }
  const formatter = getExactLocalFormatter();
  if (formatter) {
    try {
      return formatter.format(timestampMs);
    } catch {
      // Fall through to Date#toLocaleString below.
    }
  }
  return new Date(timestampMs).toLocaleString();
}

/** Format an elapsed millisecond duration for live stopwatch clocks: "0s", "42s", "2m 5s", "1h 3m". */
export function formatElapsedDuration(elapsedMs: number): string {
  if (!Number.isFinite(elapsedMs) || elapsedMs <= 0) {
    return "0s";
  }
  const totalSeconds = Math.floor(elapsedMs / 1_000);
  if (totalSeconds < 60) {
    return `${totalSeconds}s`;
  }
  const hours = Math.floor(totalSeconds / 3_600);
  const minutes = Math.floor((totalSeconds % 3_600) / 60);
  const seconds = totalSeconds % 60;
  if (hours > 0) {
    return minutes > 0 ? `${hours}h ${minutes}m` : `${hours}h`;
  }
  return seconds > 0 ? `${minutes}m ${seconds}s` : `${minutes}m`;
}

/** Shared local clock subscription so N mounted bubbles reuse a single timer. */
export function useRelativeTimeNow(intervalMs = 30_000): number {
  const subscribe = useCallback(
    (onStoreChange: () => void) => subscribeClock(intervalMs, onStoreChange),
    [intervalMs],
  );
  const getSnapshot = useCallback(() => getClockSnapshot(intervalMs), [intervalMs]);
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

const NOOP_UNSUBSCRIBE = () => {};

export interface RelativeTimeProps {
  timestampMs: number;
  variant?: "ago" | "compact";
  intervalMs?: number;
  className?: string;
  "data-testid"?: string;
}

/** Leaf relative-time element that subscribes to the shared clock and only re-renders when its label changes. */
export const RelativeTime = memo(function RelativeTime({
  timestampMs,
  variant = "ago",
  intervalMs = 30_000,
  className,
  "data-testid": testId,
}: RelativeTimeProps) {
  const isValid = Number.isFinite(timestampMs) && timestampMs > 0;
  const subscribe = useCallback(
    (onStoreChange: () => void) =>
      isValid ? subscribeClock(intervalMs, onStoreChange) : NOOP_UNSUBSCRIBE,
    [intervalMs, isValid],
  );
  const getSnapshot = useCallback(() => {
    if (!isValid) {
      return "";
    }
    const nowMs = getClockSnapshot(intervalMs);
    return variant === "compact"
      ? formatRelativeCompact(timestampMs, nowMs)
      : formatRelativeAgo(timestampMs, nowMs);
  }, [intervalMs, isValid, timestampMs, variant]);

  const label = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
  const exactTitle = useMemo(
    () => (isValid ? formatExactLocalTime(timestampMs) : ""),
    [isValid, timestampMs],
  );

  if (!isValid) {
    return null;
  }

  return createElement(
    "time",
    {
      className,
      title: exactTitle || undefined,
      "data-testid": testId,
    },
    label,
  );
});

export interface ElapsedClockProps {
  startedAtMs: number;
  active: boolean;
  intervalMs?: number;
  className?: string;
  format?: (elapsedMs: number) => string;
  "data-testid"?: string;
}

/** Leaf elapsed-duration clock that ticks via the shared timer without re-rendering parent cards. */
export const ElapsedClock = memo(function ElapsedClock({
  startedAtMs,
  active,
  intervalMs = 1_000,
  className,
  format = formatElapsedDuration,
  "data-testid": testId,
}: ElapsedClockProps) {
  const frozenNowRef = useRef<number>(Date.now());

  const subscribe = useCallback(
    (onStoreChange: () => void) =>
      active ? subscribeClock(intervalMs, onStoreChange) : NOOP_UNSUBSCRIBE,
    [active, intervalMs],
  );
  const getSnapshot = useCallback(() => {
    const now = active ? getClockSnapshot(intervalMs) : frozenNowRef.current;
    if (active) {
      frozenNowRef.current = now;
    }
    return format(clampElapsedMs(startedAtMs, now));
  }, [active, format, intervalMs, startedAtMs]);

  const label = useSyncExternalStore(subscribe, getSnapshot, getSnapshot);

  return createElement(
    "span",
    {
      className,
      "data-testid": testId,
    },
    label,
  );
});
