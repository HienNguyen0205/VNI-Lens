import { useMemo } from "react";
import type { SectorPerf } from "@/lib/types";
import { squarify } from "@/lib/treemap";
import { fmtPct, fmtVndCompact, trendOf, trendTextClass } from "@/lib/format";
import { EmptyState } from "@/components/ui/states";
import { cn } from "@/lib/utils";

/** |changePct| that reaches full colour saturation. */
const SATURATION_PCT = 4;

export function SectorTreemap({ sectors }: { sectors: SectorPerf[] }) {
  const { rects, bySlug } = useMemo(() => {
    const items = sectors
      .map((s) => ({ key: s.slug, value: s.marketCap > 0 ? s.marketCap : s.value }))
      .filter((i) => i.value > 0);
    return { rects: squarify(items, 100, 100), bySlug: new Map(sectors.map((s) => [s.slug, s])) };
  }, [sectors]);

  if (sectors.length === 0 || rects.length === 0) {
    return (
      <EmptyState
        title="Chưa có dữ liệu ngành"
        description="Nguồn dữ liệu hiện tại không trả về hiệu suất ngành."
        className="py-8"
      />
    );
  }

  return (
    <div
      className="relative h-full min-h-[200px] w-full overflow-hidden rounded-lg"
      role="img"
      aria-label="Bản đồ nhiệt ngành theo vốn hoá, màu xanh tăng và đỏ giảm"
    >
      {rects.map((r) => {
        const s = bySlug.get(r.key);
        if (!s) return null;
        const trend = trendOf(s.changePct);
        const intensity = Math.min(1, Math.abs(s.changePct) / SATURATION_PCT);
        const mix = Math.round(14 + intensity * 52);
        const colorVar = trend === "up" ? "var(--up)" : trend === "down" ? "var(--down)" : "var(--flat)";
        const showName = r.w >= 9 && r.h >= 15;
        const showStats = r.w >= 13 && r.h >= 22;
        const tooltip = `${s.name}: ${fmtPct(s.changePct)} · Vốn hoá ${fmtVndCompact(s.marketCap)} · ${s.advance} tăng / ${s.decline} giảm / ${s.unchanged} đứng`;
        return (
          <div
            key={r.key}
            className="absolute p-[1.5px]"
            style={{ left: `${r.x}%`, top: `${r.y}%`, width: `${r.w}%`, height: `${r.h}%` }}
          >
            <div
              title={tooltip}
              className="flex h-full w-full flex-col overflow-hidden rounded-md border px-1.5 py-1"
              style={{
                backgroundColor: `color-mix(in oklab, ${colorVar} ${mix}%, var(--card))`,
                borderColor: `color-mix(in oklab, ${colorVar} 38%, transparent)`,
              }}
            >
              {showName ? (
                <p className="truncate text-[11px] font-semibold leading-tight text-foreground" title={s.name}>
                  {s.name}
                </p>
              ) : null}
              <div className={cn("flex flex-col", showName ? "mt-auto" : "my-auto items-center")}>
                <p
                  className={cn(
                    "num font-semibold leading-tight",
                    r.h >= 12 ? "text-[13px]" : "text-[10.5px]",
                    trendTextClass(trend),
                  )}
                >
                  {fmtPct(s.changePct)}
                </p>
                {showStats ? (
                  <p className="num truncate text-[10px] leading-tight text-muted-foreground">
                    {fmtVndCompact(s.marketCap)} · {s.constituents} mã
                  </p>
                ) : null}
              </div>
            </div>
          </div>
        );
      })}
    </div>
  );
}
