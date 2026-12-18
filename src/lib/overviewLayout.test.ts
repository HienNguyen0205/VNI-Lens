import { describe, expect, it } from "vitest";
import { mergeOverviewLayout, parseOverviewLayout, OVERVIEW_WIDGETS, serializeOverviewLayout } from "./overviewLayout";

describe("overview layout", () => {
  it("includes the market insight widget", () => {
    expect(OVERVIEW_WIDGETS.some((w) => w.i === "insight")).toBe(true);
  });

  it("appends the insight widget for layouts saved before it existed", () => {
    const saved = serializeOverviewLayout(OVERVIEW_WIDGETS.filter((w) => w.i !== "insight"));
    const merged = mergeOverviewLayout(parseOverviewLayout(saved));
    const byId = new Map(merged.map((w) => [w.i, w]));
    expect(byId.get("indices")?.x).toBe(0);
    expect(byId.get("insight")).toBeDefined();
    expect(byId.get("insight")?.w).toBe(8);
    expect(byId.get("insight")?.y).toBe(14);
  });

  it("keeps saved positions for the insight widget", () => {
    const saved = serializeOverviewLayout([
      { i: "indices", x: 0, y: 0, w: 12, h: 3 },
      { i: "insight", x: 0, y: 20, w: 6, h: 5 },
    ]);
    const merged = mergeOverviewLayout(parseOverviewLayout(saved));
    const insight = merged.find((w) => w.i === "insight");
    expect(insight).toMatchObject({ x: 0, y: 20, w: 6, h: 5 });
  });
});
