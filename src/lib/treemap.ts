// Squarified treemap layout (Bruls, Huizing, van Wijk). Pure, unit-tested.

export interface TreemapItem {
  key: string;
  value: number;
}

export interface TreemapRect {
  key: string;
  value: number;
  x: number;
  y: number;
  w: number;
  h: number;
}

function worst(row: number[], side: number): number {
  const sum = row.reduce((a, b) => a + b, 0);
  if (sum <= 0 || side <= 0) return Infinity;
  const max = Math.max(...row);
  const min = Math.min(...row);
  const side2 = side * side;
  return Math.max((side2 * max) / (sum * sum), (sum * sum) / (side2 * min));
}

/**
 * Lay out items as rectangles filling `width × height` at `(originX, originY)`.
 * Items with non-positive/non-finite values are dropped; larger values come first.
 */
export function squarify(
  items: TreemapItem[],
  width: number,
  height: number,
  originX = 0,
  originY = 0,
): TreemapRect[] {
  if (!(width > 0) || !(height > 0)) return [];
  const valid = items
    .filter((it) => Number.isFinite(it.value) && it.value > 0)
    .sort((a, b) => b.value - a.value);
  const total = valid.reduce((sum, it) => sum + it.value, 0);
  if (total <= 0) return [];

  const scale = (width * height) / total;
  const areas = valid.map((it) => it.value * scale);

  const out: TreemapRect[] = [];
  let x = originX;
  let y = originY;
  let w = width;
  let h = height;
  let i = 0;

  const placeRow = (start: number, end: number) => {
    const rowAreas = areas.slice(start, end);
    const rowSum = rowAreas.reduce((a, b) => a + b, 0);
    if (w >= h) {
      const stripW = h > 0 ? rowSum / h : 0;
      let cy = y;
      for (let k = start; k < end; k++) {
        const rh = stripW > 0 ? areas[k] / stripW : 0;
        out.push({ key: valid[k].key, value: valid[k].value, x, y: cy, w: stripW, h: rh });
        cy += rh;
      }
      x += stripW;
      w -= stripW;
    } else {
      const stripH = w > 0 ? rowSum / w : 0;
      let cx = x;
      for (let k = start; k < end; k++) {
        const rw = stripH > 0 ? areas[k] / stripH : 0;
        out.push({ key: valid[k].key, value: valid[k].value, x: cx, y, w: rw, h: stripH });
        cx += rw;
      }
      y += stripH;
      h -= stripH;
    }
  };

  let rowStart = 0;
  let row: number[] = [];
  while (i < areas.length) {
    const side = Math.min(w, h);
    const current = row.length === 0 ? Infinity : worst(row, side);
    const withNext = worst([...row, areas[i]], side);
    if (row.length === 0 || withNext <= current) {
      row.push(areas[i]);
      i++;
    } else {
      placeRow(rowStart, i);
      rowStart = i;
      row = [];
    }
  }
  if (row.length > 0) placeRow(rowStart, i);
  return out;
}
