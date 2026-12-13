import { describe, expect, it } from "vitest";
import { computePopoverLayout } from "./ModelSwitcher";

describe("computePopoverLayout", () => {
  it("returns null for unmeasured zero-size rects", () => {
    expect(
      computePopoverLayout({ left: 0, top: 0, bottom: 0, width: 0, height: 0 }, 1200, 800),
    ).toBeNull();
  });

  it("opens downward when composer is centered with room below", () => {
    const layout = computePopoverLayout(
      { left: 160, top: 340, bottom: 368, width: 160, height: 28 },
      1024,
      700,
    );
    expect(layout).not.toBeNull();
    expect(layout?.placement).toBe("down");
    expect(layout?.top).toBe(376);
    expect(layout?.maxHeight).toBe(312);
    expect((layout?.top ?? 0) + (layout?.maxHeight ?? 0)).toBeLessThanOrEqual(700 - 12);
    expect(layout?.flyoutSide).toBe("right");
  });

  it("opens upward and clamps below the titlebar when composer is docked at the bottom", () => {
    const layout = computePopoverLayout(
      { left: 160, top: 340, bottom: 368, width: 160, height: 28 },
      1024,
      400,
    );
    expect(layout).not.toBeNull();
    expect(layout?.placement).toBe("up");
    expect(layout?.maxHeight).toBe(284);
    expect((layout?.bottom ?? 0) + (layout?.maxHeight ?? 0)).toBeLessThanOrEqual(400 - 48);
  });

  it("flips the options flyout to the left on narrow viewports", () => {
    const layout = computePopoverLayout(
      { left: 260, top: 520, bottom: 548, width: 160, height: 28 },
      640,
      720,
    );
    expect(layout).not.toBeNull();
    expect(layout?.flyoutSide).toBe("left");
  });
});
