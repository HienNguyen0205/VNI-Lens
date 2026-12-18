import type { MarketBreadth } from "@/lib/types";
import { fmtDecimal } from "@/lib/format";
import { cn } from "@/lib/utils";

export function BreadthWidget({ breadth }: { breadth: MarketBreadth }) {
  const total = Math.max(0, breadth.advance + breadth.decline + breadth.unchanged);
  const pct = (n: number) => (total > 0 ? `${(n / total) * 100}%` : "0%");
  const ratio = breadth.advance + breadth.decline > 0 ? breadth.advance / (breadth.advance + breadth.decline) : null;

  return (
    <div className="flex h-full flex-col justify-between gap-2">
      <div>
        <div className="flex h-2.5 w-full overflow-hidden rounded-full bg-muted">
          {total > 0 ? (
            <>
              <div className="bg-up" style={{ width: pct(breadth.advance) }} title={`Tăng ${breadth.advance}`} />
              <div className="bg-flat/60" style={{ width: pct(breadth.unchanged) }} title={`Đứng ${breadth.unchanged}`} />
              <div className="bg-down" style={{ width: pct(breadth.decline) }} title={`Giảm ${breadth.decline}`} />
            </>
          ) : null}
        </div>
        <div className="mt-2 grid grid-cols-3 gap-2 text-center">
          <div>
            <p className="num text-base font-semibold leading-tight text-up">{breadth.advance}</p>
            <p className="text-[10px] uppercase tracking-wide text-muted-foreground">Tăng</p>
          </div>
          <div>
            <p className="num text-base font-semibold leading-tight text-flat">{breadth.unchanged}</p>
            <p className="text-[10px] uppercase tracking-wide text-muted-foreground">Đứng</p>
          </div>
          <div>
            <p className="num text-base font-semibold leading-tight text-down">{breadth.decline}</p>
            <p className="text-[10px] uppercase tracking-wide text-muted-foreground">Giảm</p>
          </div>
        </div>
      </div>
      <dl className="grid grid-cols-3 gap-2 border-t border-border/60 pt-2 text-[10.5px]">
        <div>
          <dt className="text-muted-foreground">Tổng mã</dt>
          <dd className="num font-medium text-foreground/90">{breadth.total}</dd>
        </div>
        <div>
          <dt className="text-muted-foreground">Trần / Sàn</dt>
          <dd className="num font-medium">
            <span className="text-up">{breadth.ceiling}</span>
            <span className="text-muted-foreground"> / </span>
            <span className="text-down">{breadth.floor}</span>
          </dd>
        </div>
        <div>
          <dt className="text-muted-foreground">Tỷ lệ tăng</dt>
          <dd className={cn("num font-medium", ratio == null ? "text-muted-foreground" : ratio >= 0.5 ? "text-up" : "text-down")}>
            {ratio == null ? "—" : `${fmtDecimal(ratio * 100, 1)}%`}
          </dd>
        </div>
      </dl>
    </div>
  );
}
