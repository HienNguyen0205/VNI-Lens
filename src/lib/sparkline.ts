import type { Trend } from "./format";

/** SVG polyline points for a price sparkline. Empty string when there is no data. */
export function sparklinePoints(closes: number[], width: number, height: number, padding = 2): string {
  const values = closes.filter((v) => Number.isFinite(v));
  if (values.length === 0) return "";
  if (values.length === 1) {
    const y = height / 2;
    return `0,${y.toFixed(1)} ${width},${y.toFixed(1)}`;
  }
  const min = Math.min(...values);
  const max = Math.max(...values);
  const span = max - min;
  const innerHeight = Math.max(0, height - padding * 2);
  return values
    .map((close, i) => {
      const x = (i / (values.length - 1)) * width;
      const ratio = span === 0 ? 0.5 : (close - min) / span;
      const y = padding + (1 - ratio) * innerHeight;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

/** Trend of the sparkline from first to last close. */
export function sparklineTrend(closes: number[]): Trend {
  const values = closes.filter((v) => Number.isFinite(v));
  if (values.length < 2) return "flat";
  const first = values[0];
  const last = values[values.length - 1];
  if (last > first) return "up";
  if (last < first) return "down";
  return "flat";
}
