import { describe, expect, it } from "vitest";
import { sparklinePoints, sparklineTrend } from "./sparkline";

describe("sparklinePoints", () => {
  it("returns empty string without finite data", () => {
    expect(sparklinePoints([], 100, 30)).toBe("");
    expect(sparklinePoints([Number.NaN], 100, 30)).toBe("");
  });

  it("centers a flat series instead of collapsing to the bottom", () => {
    expect(sparklinePoints([10, 10, 10], 100, 30)).toBe("0.0,15.0 50.0,15.0 100.0,15.0");
  });

  it("maps min to bottom padding and max to top padding", () => {
    expect(sparklinePoints([1, 2, 3], 100, 20, 2)).toBe("0.0,18.0 50.0,10.0 100.0,2.0");
  });

  it("draws a horizontal line for a single point", () => {
    expect(sparklinePoints([5], 80, 30)).toBe("0,15.0 80,15.0");
  });
});

describe("sparklineTrend", () => {
  it("detects direction from first to last close", () => {
    expect(sparklineTrend([1, 3, 2])).toBe("up");
    expect(sparklineTrend([3, 1, 2])).toBe("down");
    expect(sparklineTrend([2, 2])).toBe("flat");
    expect(sparklineTrend([5])).toBe("flat");
  });
});
