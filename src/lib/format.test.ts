import { describe, expect, it } from "vitest";
import {
  fmtDate,
  fmtDateTime,
  fmtDecimal,
  fmtPct,
  fmtPrice,
  fmtSigned,
  fmtUsd,
  fmtVndCompact,
  fmtVolume,
  timeAgo,
  trendOf,
} from "./format";
import { sparklinePoints, sparklineTrend } from "./sparkline";

describe("fmtDecimal", () => {
  it("groups thousands with dots and uses comma decimals", () => {
    expect(fmtDecimal(93200, 0)).toBe("93.200");
    expect(fmtDecimal(1285.6, 2)).toBe("1.285,60");
    expect(fmtDecimal(0.5, 1)).toBe("0,5");
    expect(fmtDecimal(-1234.5, 1)).toBe("-1.234,5");
  });

  it("does not print negative zero and handles non-finite", () => {
    expect(fmtDecimal(-0.001, 2)).toBe("0,00");
    expect(fmtDecimal(NaN)).toBe("—");
    expect(fmtDecimal(Infinity)).toBe("—");
  });
});

describe("price / change formatting", () => {
  it("formats stock prices as integer VND and indices with 2 decimals", () => {
    expect(fmtPrice(93200)).toBe("93.200");
    expect(fmtPrice(1285.6, true)).toBe("1.285,60");
    expect(fmtPrice(null)).toBe("—");
  });

  it("adds signs to changes and percents", () => {
    expect(fmtSigned(1200, 0)).toBe("+1.200");
    expect(fmtSigned(-50, 0)).toBe("-50");
    expect(fmtSigned(0, 0)).toBe("0");
    expect(fmtPct(1.304)).toBe("+1,30%");
    expect(fmtPct(-0.5)).toBe("-0,50%");
    expect(fmtPct(null)).toBe("—");
  });

  it("classifies trends", () => {
    expect(trendOf(0.01)).toBe("up");
    expect(trendOf(-0.01)).toBe("down");
    expect(trendOf(0)).toBe("flat");
    expect(trendOf(null)).toBe("flat");
  });
});

describe("volume / value formatting", () => {
  it("formats volume in tỷ / tr / N", () => {
    expect(fmtVolume(1_234_000_000)).toBe("1,23 tỷ");
    expect(fmtVolume(12_345_678)).toBe("12,3 tr");
    expect(fmtVolume(12_345)).toBe("12,3 N");
    expect(fmtVolume(950)).toBe("950");
  });

  it("formats VND turnover compactly", () => {
    expect(fmtVndCompact(18_200_000_000_000)).toBe("18,2 nghìn tỷ");
    expect(fmtVndCompact(950_000_000_000)).toBe("950,0 tỷ");
    expect(fmtVndCompact(12_500_000)).toBe("12,5 tr");
    expect(fmtVndCompact(500)).toBe("500 đ");
  });

  it("formats USD costs", () => {
    expect(fmtUsd(2.5)).toBe("$2,50");
    expect(fmtUsd(0.0)).toBe("$0,00");
    expect(fmtUsd(0.0123)).toBe("$0,0123");
    expect(fmtUsd(null)).toBe("—");
  });
});

describe("dates in Asia/Ho_Chi_Minh", () => {
  it("formats date-time in VN time", () => {
    expect(fmtDateTime("2026-12-18T03:00:00Z")).toBe("18/12/2026 10:00:00");
  });

  it("keeps date-only strings as calendar dates", () => {
    expect(fmtDate("2026-12-18")).toBe("18/12/2026");
    expect(fmtDate("2026-12-17T18:30:00Z")).toBe("18/12/2026");
  });

  it("formats relative times in Vietnamese", () => {
    const now = Date.parse("2026-12-18T03:00:00Z");
    expect(timeAgo("2026-12-18T02:59:30Z", now)).toBe("vừa xong");
    expect(timeAgo("2026-12-18T02:45:00Z", now)).toBe("15 phút trước");
    expect(timeAgo("2026-12-17T21:00:00Z", now)).toBe("6 giờ trước");
    expect(timeAgo("2026-12-10T03:00:00Z", now)).toBe("8 ngày trước");
    expect(timeAgo("2026-01-01T03:00:00Z", now)).toBe("01/01/2026");
    expect(timeAgo("not a date", now)).toBe("—");
  });
});

describe("sparkline", () => {
  it("returns empty for no data and a flat line for a single point", () => {
    expect(sparklinePoints([], 100, 30)).toBe("");
    expect(sparklinePoints([10], 100, 30)).toBe("0,15.0 100,15.0");
  });

  it("scales into the box keeping the last point at the right edge and highs at the top", () => {
    const pts = sparklinePoints([10, 20, 15], 100, 20, 2).split(" ");
    expect(pts).toHaveLength(3);
    expect(pts[0]).toBe("0.0,18.0"); // min -> bottom (padding 2)
    expect(pts[1]).toBe("50.0,2.0"); // max -> top
    expect(pts[2]).toBe("100.0,10.0"); // midpoint
  });

  it("handles a constant series without dividing by zero", () => {
    const pts = sparklinePoints([5, 5, 5], 40, 10, 1).split(" ");
    expect(pts.every((p) => p.endsWith(",5.0"))).toBe(true);
  });

  it("derives trend from first to last close", () => {
    expect(sparklineTrend([10, 12, 11])).toBe("up");
    expect(sparklineTrend([10, 8, 9])).toBe("down");
    expect(sparklineTrend([10, 11, 10])).toBe("flat");
    expect(sparklineTrend([10])).toBe("flat");
    expect(sparklineTrend([])).toBe("flat");
  });
});
