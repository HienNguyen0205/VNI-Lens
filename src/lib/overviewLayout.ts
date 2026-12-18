// Default overview widget grid + persisted layout (<-> settings key "layout_overview").

export interface StoredLayoutItem {
  i: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface OverviewLayoutItem extends StoredLayoutItem {
  minW: number;
  minH: number;
}

/** 12-column grid. Kept small and fixed so saved layouts stay valid across releases. */
export const OVERVIEW_WIDGETS: readonly OverviewLayoutItem[] = [
  { i: "indices", x: 0, y: 0, w: 12, h: 3, minW: 6, minH: 3 },
  { i: "breadth", x: 0, y: 3, w: 4, h: 4, minW: 3, minH: 3 },
  { i: "foreign", x: 4, y: 3, w: 8, h: 5, minW: 4, minH: 4 },
  { i: "liquidity", x: 0, y: 7, w: 4, h: 3, minW: 3, minH: 2 },
  { i: "sectors", x: 4, y: 8, w: 8, h: 6, minW: 4, minH: 4 },
  { i: "gainers", x: 0, y: 10, w: 4, h: 4, minW: 3, minH: 3 },
  { i: "losers", x: 0, y: 14, w: 4, h: 4, minW: 3, minH: 3 },
  // Appended later: saved layouts without "insight" get this default slot.
  { i: "insight", x: 4, y: 14, w: 8, h: 6, minW: 4, minH: 4 },
];

const KNOWN = new Set(OVERVIEW_WIDGETS.map((w) => w.i));

function isUsableNumber(v: unknown, min: number): v is number {
  return typeof v === "number" && Number.isFinite(v) && v >= min;
}

/** Parse the saved JSON; drops malformed entries, unknown widgets and duplicates. */
export function parseOverviewLayout(raw: string | null | undefined): StoredLayoutItem[] {
  if (!raw) return [];
  let data: unknown;
  try {
    data = JSON.parse(raw);
  } catch {
    return [];
  }
  if (!Array.isArray(data)) return [];
  const out: StoredLayoutItem[] = [];
  const seen = new Set<string>();
  for (const entry of data) {
    if (!entry || typeof entry !== "object") continue;
    const e = entry as Record<string, unknown>;
    if (typeof e.i !== "string" || !KNOWN.has(e.i) || seen.has(e.i)) continue;
    if (!isUsableNumber(e.x, 0) || !isUsableNumber(e.y, 0) || !isUsableNumber(e.w, 1) || !isUsableNumber(e.h, 1)) continue;
    seen.add(e.i);
    out.push({ i: e.i, x: Math.floor(e.x), y: Math.floor(e.y), w: Math.floor(e.w), h: Math.floor(e.h) });
  }
  return out;
}

/** Saved positions for known widgets; every widget missing from the saved data gets its default slot. */
export function mergeOverviewLayout(saved: readonly StoredLayoutItem[]): OverviewLayoutItem[] {
  const byId = new Map(saved.map((s) => [s.i, s]));
  return OVERVIEW_WIDGETS.map((def) => {
    const s = byId.get(def.i);
    return s ? { ...def, x: s.x, y: s.y, w: s.w, h: s.h } : { ...def };
  });
}

export function serializeOverviewLayout(layout: readonly StoredLayoutItem[]): string {
  const compact = layout
    .filter((l) => KNOWN.has(l.i))
    .map(({ i, x, y, w, h }) => ({
      i,
      x: Math.round(x),
      y: Math.round(y),
      w: Math.max(1, Math.round(w)),
      h: Math.max(1, Math.round(h)),
    }));
  return JSON.stringify(compact);
}
