import { act, render, screen } from "@testing-library/react";
import { createElement } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  __getActiveRelativeClockCountForTests,
  __resetExactLocalFormatterForTests,
  ElapsedClock,
  formatElapsedDuration,
  formatExactLocalTime,
  formatRelativeAgo,
  formatRelativeCompact,
  RelativeTime,
} from "./relativeTime";

function RelativeTimeHost({ ts, onRender }: { ts: number; onRender: () => void }) {
  onRender();
  return createElement(
    "div",
    null,
    createElement(RelativeTime, {
      timestampMs: ts,
      variant: "ago",
      "data-testid": "rel-ago",
      className: "text-xs",
    }),
    createElement(RelativeTime, {
      timestampMs: ts,
      variant: "compact",
      "data-testid": "rel-compact",
    }),
  );
}

function ElapsedClockHost({
  start,
  active,
  onRender,
}: {
  start: number;
  active: boolean;
  onRender: () => void;
}) {
  onRender();
  return createElement(ElapsedClock, {
    startedAtMs: start,
    active,
    "data-testid": "elapsed-clock",
    className: "font-mono",
  });
}

describe("relativeTime formatters", () => {
  const now = 1_760_000_000_000;

  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    __resetExactLocalFormatterForTests();
  });

  it("formats compact sidebar ages accurately", () => {
    expect(formatRelativeCompact(now - 10_000, now)).toBe("now");
    expect(formatRelativeCompact(now + 5_000, now)).toBe("now");
    expect(formatRelativeCompact(now - 13 * 60_000, now)).toBe("13m");
    expect(formatRelativeCompact(now - 4 * 3_600_000, now)).toBe("4h");
    expect(formatRelativeCompact(now - 2 * 86_400_000, now)).toBe("2d");
    expect(formatRelativeCompact(now - 14 * 86_400_000, now)).toBe("2w");
    expect(formatRelativeCompact(now - 65 * 86_400_000, now)).toBe("2mo");
    expect(formatRelativeCompact(now - 400 * 86_400_000, now)).toBe("1y");
  });

  it("formats descriptive message ages accurately", () => {
    expect(formatRelativeAgo(now - 20_000, now)).toBe("just now");
    expect(formatRelativeAgo(now - 13 * 60_000, now)).toBe("13m ago");
    expect(formatRelativeAgo(now - 3 * 3_600_000, now)).toBe("3h ago");
    expect(formatRelativeAgo(now - 5 * 86_400_000, now)).toBe("5d ago");
  });

  it("formats exact local timestamp and caches a single Intl.DateTimeFormat instance", () => {
    __resetExactLocalFormatterForTests();
    const OriginalDateTimeFormat = Intl.DateTimeFormat;
    let constructorCalls = 0;

    function CountingDateTimeFormat(
      locales?: Intl.LocalesArgument,
      options?: Intl.DateTimeFormatOptions,
    ) {
      constructorCalls += 1;
      return new OriginalDateTimeFormat(locales, options);
    }

    vi.spyOn(Intl, "DateTimeFormat").mockImplementation(
      CountingDateTimeFormat as unknown as typeof Intl.DateTimeFormat,
    );

    expect(formatExactLocalTime(now).length).toBeGreaterThan(4);
    expect(formatExactLocalTime(now - 60_000).length).toBeGreaterThan(4);
    expect(formatExactLocalTime(now - 120_000).length).toBeGreaterThan(4);
    expect(formatExactLocalTime(0)).toBe("");
    expect(constructorCalls).toBe(1);
  });

  it("formats elapsed durations across seconds, minutes, and hours", () => {
    expect(formatElapsedDuration(0)).toBe("0s");
    expect(formatElapsedDuration(-500)).toBe("0s");
    expect(formatElapsedDuration(4_500)).toBe("4s");
    expect(formatElapsedDuration(60_000)).toBe("1m");
    expect(formatElapsedDuration(125_000)).toBe("2m 5s");
    expect(formatElapsedDuration(3_600_000)).toBe("1h");
    expect(formatElapsedDuration(3_780_000)).toBe("1h 3m");
  });

  it("ticks RelativeTime leaf without re-rendering parent and cleans up shared clock", () => {
    vi.useFakeTimers();
    const base = Date.now();
    let parentRenders = 0;

    const { unmount } = render(
      createElement(RelativeTimeHost, {
        ts: base - 60_000,
        onRender: () => {
          parentRenders += 1;
        },
      }),
    );
    expect(parentRenders).toBe(1);
    expect(screen.getByTestId("rel-ago")).toHaveTextContent("1m ago");
    expect(screen.getByTestId("rel-ago")).toHaveAttribute(
      "title",
      formatExactLocalTime(base - 60_000),
    );
    expect(screen.getByTestId("rel-compact")).toHaveTextContent("1m");
    expect(__getActiveRelativeClockCountForTests()).toBe(1);

    act(() => {
      vi.advanceTimersByTime(60_000);
    });

    expect(parentRenders).toBe(1);
    expect(screen.getByTestId("rel-ago")).toHaveTextContent("2m ago");
    expect(screen.getByTestId("rel-compact")).toHaveTextContent("2m");

    unmount();
    expect(__getActiveRelativeClockCountForTests()).toBe(0);
  });

  it("ticks ElapsedClock leaf while active, freezes when inactive, and never re-renders parent", () => {
    vi.useFakeTimers();
    const start = Date.now();
    let parentRenders = 0;
    const onRender = () => {
      parentRenders += 1;
    };

    const { rerender, unmount } = render(
      createElement(ElapsedClockHost, { start, active: true, onRender }),
    );
    expect(parentRenders).toBe(1);
    expect(screen.getByTestId("elapsed-clock")).toHaveTextContent("0s");
    expect(__getActiveRelativeClockCountForTests()).toBe(1);

    act(() => {
      vi.advanceTimersByTime(3_000);
    });

    expect(parentRenders).toBe(1);
    expect(screen.getByTestId("elapsed-clock")).toHaveTextContent("3s");

    rerender(createElement(ElapsedClockHost, { start, active: false, onRender }));
    expect(__getActiveRelativeClockCountForTests()).toBe(0);

    act(() => {
      vi.advanceTimersByTime(5_000);
    });

    expect(screen.getByTestId("elapsed-clock")).toHaveTextContent("3s");
    unmount();
  });
});
