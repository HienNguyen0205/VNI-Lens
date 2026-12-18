import { describe, expect, it } from "vitest";
import { squarify, type TreemapItem } from "./treemap";
import { mergeOverviewLayout, parseOverviewLayout, serializeOverviewLayout, OVERVIEW_WIDGETS } from "./overviewLayout";

const eps = 1e-6;

function overlap(a: { x: number; y: number; w: number; h: number }, b: { x: number; y: number; w: number; h: number }) {
  const ow = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
  const oh = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
  return Math.max(0, ow) * Math.max(0, oh);
}

describe("squarify", () => {
  it("fills the container with area proportional to value, sorted descending, without overlap", () => {
    const items: TreemapItem[] = [
      { key: "a", value: 6 },
      { key: "b", value: 6 },
      { key: "c", value: 4 },
      { key: "d", value: 3 },
      { key: "e", value: 2 },
      { key: "f", value: 2 },
      { key: "g", value: 1 },
    ];
    const rects = squarify(items, 300, 200, 10, 20);
    const total = 24;
    expect(rects.map((r) => r.key)).toEqual(["a", "b", "c", "d", "e", "f", "g"]);
    let areaSum = 0;
    for (const r of rects) {
      const expected = (r.value / total) * 300 * 200;
      expect(r.w * r.h).toBeCloseTo(expected, 6);
      expect(r.x).toBeGreaterThanOrEqual(10 - eps);
      expect(r.y).toBeGreaterThanOrEqual(20 - eps);
      expect(r.x + r.w).toBeLessThanOrEqual(10 + 300 + eps);
      expect(r.y + r.h).toBeLessThanOrEqual(20 + 200 + eps);
      areaSum += r.w * r.h;
    }
    expect(areaSum).toBeCloseTo(300 * 200, 5);
    for (let i = 0; i < rects.length; i++) {
      for (let j = i + 1; j < rects.length; j++) {
        expect(overlap(rects[i], rects[j])).toBeLessThan(1e-6);
      }
    }
  });

  it("returns a single full rectangle for one item", () => {
    const [r] = squarify([{ key: "only", value: 5 }], 100, 50, 0, 0);
    expect(r).toMatchObject({ key: "only", x: 0, y: 0 });
    expect(r.w).toBeCloseTo(100, 6);
    expect(r.h).toBeCloseTo(50, 6);
  });

  it("handles empty, invalid and degenerate inputs", () => {
    expect(squarify([], 100, 100)).toEqual([]);
    expect(squarify([{ key: "a", value: 0 }, { key: "b", value: -1 }, { key: "c", value: NaN }], 100, 100)).toEqual([]);
    expect(squarify([{ key: "a", value: 1 }], 0, 100)).toEqual([]);
    expect(squarify([{ key: "a", value: 1 }], 100, 0)).toEqual([]);
  });

  it("survives many uneven items without overlap", () => {
    const items = Array.from({ length: 40 }, (_, i) => ({ key: `k${i}`, value: (i + 1) * (i % 5 === 0 ? 7 : 1) }));
    const rects = squarify(items, 800, 420);
    expect(rects).toHaveLength(40);
    const area = rects.reduce((s, r) => s + r.w * r.h, 0);
    expect(area).toBeCloseTo(800 * 420, 3);
    for (let i = 0; i < rects.length; i++) {
      expect(rects[i].w).toBeGreaterThanOrEqual(0);
      expect(rects[i].h).toBeGreaterThanOrEqual(0);
      for (let j = i + 1; j < rects.length; j++) {
        expect(overlap(rects[i], rects[j])).toBeLessThan(1e-4);
      }
    }
  });
});

describe("overview layout persistence", () => {
  it("returns defaults when nothing is saved or JSON is invalid", () => {
    expect(mergeOverviewLayout(parseOverviewLayout(""))).toEqual(OVERVIEW_WIDGETS);
    expect(mergeOverviewLayout(parseOverviewLayout("{not json"))).toEqual(OVERVIEW_WIDGETS);
    expect(parseOverviewLayout(JSON.stringify({ foo: 1 }))).toEqual([]);
  });

  it("keeps saved positions for known widgets and fills missing/unknown ones", () => {
    const saved = serializeOverviewLayout([
      { i: "breadth", x: 8, y: 0, w: 4, h: 5 },
      { i: "gone-widget", x: 0, y: 0, w: 2, h: 2 },
      { i: "foreign", x: "bad" as unknown as number, y: 0, w: 8, h: 4 },
    ]);
    const parsed = parseOverviewLayout(saved);
    expect(parsed).toEqual([{ i: "breadth", x: 8, y: 0, w: 4, h: 5 }]);
    const merged = mergeOverviewLayout(parsed);
    expect(merged).toHaveLength(OVERVIEW_WIDGETS.length);
    const breadth = merged.find((w) => w.i === "breadth")!;
    expect(breadth).toMatchObject({ x: 8, y: 0, w: 4, h: 5 });
    const foreign = merged.find((w) => w.i === "foreign")!;
    expect(foreign).toMatchObject(OVERVIEW_WIDGETS.find((w) => w.i === "foreign")!);
    expect(new Set(merged.map((w) => w.i)).size).toBe(merged.length);
  });

  it("round-trips a serialized layout", () => {
    const parsed = parseOverviewLayout(serializeOverviewLayout(OVERVIEW_WIDGETS));
    expect(mergeOverviewLayout(parsed)).toEqual(OVERVIEW_WIDGETS);
  });
});
