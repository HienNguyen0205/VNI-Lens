// Vietnamese number/date formatting helpers. Pure functions, unit-tested.

export function fmtDecimal(value: number, digits = 2): string {
  if (!Number.isFinite(value)) return "—";
  const fixed = Math.abs(value).toFixed(digits);
  const [intPart, frac] = fixed.split(".");
  const grouped = intPart.replace(/\B(?=(\d{3})+(?!\d))/g, ".");
  const sign = value < 0 && Number(fixed) !== 0 ? "-" : "";
  return frac ? `${sign}${grouped},${frac}` : `${sign}${grouped}`;
}

/** Stock prices are VND (integer ticks); index values keep 2 decimals. */
export function fmtPrice(value: number | null | undefined, isIndex = false): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return fmtDecimal(value, isIndex ? 2 : 0);
}

export function fmtSigned(value: number | null | undefined, digits = 2): string {
  if (value == null || !Number.isFinite(value)) return "—";
  const sign = value > 0 ? "+" : "";
  return `${sign}${fmtDecimal(value, digits)}`;
}

export function fmtPct(value: number | null | undefined, digits = 2): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return `${fmtSigned(value, digits)}%`;
}

export function fmtVolume(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "—";
  const abs = Math.abs(value);
  if (abs >= 1e9) return `${fmtDecimal(value / 1e9, 2)} tỷ`;
  if (abs >= 1e6) return `${fmtDecimal(value / 1e6, 1)} tr`;
  if (abs >= 1e3) return `${fmtDecimal(value / 1e3, 1)} N`;
  return fmtDecimal(value, 0);
}

/** VND turnover / market cap: "18,2 nghìn tỷ", "950 tỷ", "12,5 tr". */
export function fmtVndCompact(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "—";
  const abs = Math.abs(value);
  if (abs >= 1e12) return `${fmtDecimal(value / 1e12, 1)} nghìn tỷ`;
  if (abs >= 1e9) return `${fmtDecimal(value / 1e9, 1)} tỷ`;
  if (abs >= 1e6) return `${fmtDecimal(value / 1e6, 1)} tr`;
  return `${fmtDecimal(value, 0)} đ`;
}

export function fmtUsd(value: number | null | undefined): string {
  if (value == null || !Number.isFinite(value)) return "—";
  if (Math.abs(value) >= 1) return `$${fmtDecimal(value, 2)}`;
  if (value === 0) return "$0,00";
  return `$${fmtDecimal(value, 4)}`;
}

// Assemble dd/mm/yyyy hh:mm:ss ourselves: Intl field order for vi-VN differs across JS engines.
const vnParts = new Intl.DateTimeFormat("en-GB", {
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
  hourCycle: "h23",
  timeZone: "Asia/Ho_Chi_Minh",
});

function toDate(value: string | number | Date): Date | null {
  const d = value instanceof Date ? value : new Date(value);
  return Number.isNaN(d.getTime()) ? null : d;
}

function vnFields(d: Date): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of vnParts.formatToParts(d)) out[part.type] = part.value;
  return out;
}

export function fmtDateTime(value: string | number | Date | null | undefined): string {
  if (value == null) return "—";
  const d = toDate(value);
  if (!d) return "—";
  const p = vnFields(d);
  return `${p.day}/${p.month}/${p.year} ${p.hour}:${p.minute}:${p.second}`;
}

export function fmtTime(value: string | number | Date | null | undefined): string {
  if (value == null) return "—";
  const d = toDate(value);
  if (!d) return "—";
  const p = vnFields(d);
  return `${p.hour}:${p.minute}:${p.second}`;
}

export function fmtDate(value: string | number | Date | null | undefined): string {
  if (value == null) return "—";
  // Date-only strings (YYYY-MM-DD) are calendar dates in VN; avoid UTC shifting them back a day.
  if (typeof value === "string" && /^\d{4}-\d{2}-\d{2}$/.test(value)) {
    const [y, m, d] = value.split("-");
    return `${d}/${m}/${y}`;
  }
  const d = toDate(value);
  if (!d) return "—";
  const p = vnFields(d);
  return `${p.day}/${p.month}/${p.year}`;
}

export function timeAgo(value: string | number | Date, now: number = Date.now()): string {
  const d = toDate(value);
  if (!d) return "—";
  const diffSec = Math.max(0, Math.floor((now - d.getTime()) / 1000));
  if (diffSec < 60) return "vừa xong";
  const min = Math.floor(diffSec / 60);
  if (min < 60) return `${min} phút trước`;
  const hours = Math.floor(min / 60);
  if (hours < 24) return `${hours} giờ trước`;
  const days = Math.floor(hours / 24);
  if (days < 30) return `${days} ngày trước`;
  return fmtDate(d);
}

export type Trend = "up" | "down" | "flat";

export function trendOf(value: number | null | undefined): Trend {
  if (value == null || !Number.isFinite(value) || value === 0) return "flat";
  return value > 0 ? "up" : "down";
}

export function trendTextClass(trend: Trend): string {
  return trend === "up" ? "text-up" : trend === "down" ? "text-down" : "text-flat";
}

export function fmtNumberOrDash(value: number | null | undefined, digits = 2): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return fmtDecimal(value, digits);
}
