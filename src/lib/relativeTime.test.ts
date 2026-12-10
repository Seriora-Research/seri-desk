import { describe, expect, it } from "vitest";
import { formatExactLocalTime, formatRelativeAgo, formatRelativeCompact } from "./relativeTime";

describe("relativeTime formatters", () => {
  const now = 1_760_000_000_000;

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

  it("formats exact local timestamp for hover tooltips", () => {
    expect(formatExactLocalTime(now).length).toBeGreaterThan(4);
    expect(formatExactLocalTime(0)).toBe("");
  });
});
