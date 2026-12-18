import type { IndicatorsResponse } from "@/lib/types";
import { fmtDecimal, fmtPrice, fmtSigned } from "@/lib/format";
import { Badge } from "@/components/ui/badge";
import { EmptyState, ErrorState, Skeleton } from "@/components/ui/states";
import { cn } from "@/lib/utils";

function rsiLabel(v: number | null): { text: string; variant: "up" | "down" | "outline" } {
  if (v == null) return { text: "—", variant: "outline" };
  if (v >= 70) return { text: "Quá mua", variant: "down" };
  if (v <= 30) return { text: "Quá bán", variant: "up" };
  if (v >= 55) return { text: "Tích cực", variant: "up" };
  if (v <= 45) return { text: "Yếu", variant: "down" };
  return { text: "Trung tính", variant: "outline" };
}

function Cell({
  label,
  value,
  hint,
  tone,
  badge,
}: {
  label: string;
  value: string;
  hint?: string;
  tone?: "up" | "down" | "plain";
  badge?: { text: string; variant: "up" | "down" | "outline" };
}) {
  return (
    <div className="rounded-lg border border-border/70 bg-background/30 px-2.5 py-2">
      <div className="flex items-center justify-between gap-1">
        <p className="text-[10.5px] uppercase tracking-wide text-muted-foreground">{label}</p>
        {badge ? (
          <Badge variant={badge.variant} className="normal-case">
            {badge.text}
          </Badge>
        ) : null}
      </div>
      <p className={cn("num mt-0.5 text-[13px] font-semibold", tone === "up" && "text-up", tone === "down" && "text-down", (!tone || tone === "plain") && "text-foreground")}>{value}</p>
      {hint ? <p className="mt-0.5 text-[10px] leading-snug text-muted-foreground/80">{hint}</p> : null}
    </div>
  );
}

export function IndicatorsTab({
  data,
  loading,
  error,
  onRetry,
}: {
  data: IndicatorsResponse | undefined;
  loading: boolean;
  error: unknown;
  onRetry: () => void;
}) {
  if (loading && !data) {
    return (
      <div className="grid gap-2 sm:grid-cols-3 lg:grid-cols-4">
        {Array.from({ length: 8 }).map((_, i) => (
          <Skeleton key={i} className="h-16 rounded-lg" />
        ))}
      </div>
    );
  }
  if (error && !data) return <ErrorState compact error={error} onRetry={onRetry} />;
  const bundle = data?.bundle;
  if (!bundle || bundle.barsCount === 0) {
    return <EmptyState title="Chưa đủ dữ liệu tính chỉ báo" description="Cần thêm nến lịch sử để tính SMA, RSI, MACD, Bollinger, ATR và VWAP." className="py-8" />;
  }
  const l = bundle.latest;
  const price = l.price;
  const rsi = rsiLabel(l.rsi14);
  const above = (ma: number | null | undefined) => {
    if (price == null || ma == null) return undefined;
    return price >= ma ? ("up" as const) : ("down" as const);
  };
  const maHint = (ma: number | null | undefined) => {
    if (price == null || ma == null) return undefined;
    const diff = ((price - ma) / ma) * 100;
    return `${diff >= 0 ? "Giá trên" : "Giá dưới"} MA ${fmtSigned(diff, 2)}%`;
  };
  const macdTone = l.macdHistogram == null ? undefined : l.macdHistogram >= 0 ? ("up" as const) : ("down" as const);
  const profile = bundle.volumeProfile;
  const maxVol = Math.max(1, ...profile.levels.map((lv) => lv.volume));

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[11px] text-muted-foreground">
          Tính trên <span className="num font-medium text-foreground">{bundle.barsCount}</span> phiên · {data?.interval ?? "1D"}
        </span>
        <span className="text-[10.5px] text-muted-foreground/70">Chỉ báo kỹ thuật chỉ mang tính tham khảo</span>
      </div>

      <div className="grid gap-2 sm:grid-cols-3 lg:grid-cols-4">
        <Cell label="Giá đóng cửa" value={fmtPrice(price, false)} />
        <Cell label="RSI (14)" value={l.rsi14 == null ? "—" : fmtDecimal(l.rsi14, 1)} badge={rsi} hint="≥70 quá mua · ≤30 quá bán" />
        <Cell
          label="MACD (12,26,9)"
          value={l.macd == null ? "—" : fmtDecimal(l.macd, 0)}
          tone={macdTone}
          hint={l.macdHistogram == null ? undefined : `Histogram ${fmtSigned(l.macdHistogram, 0)} · Signal ${l.macdSignal == null ? "—" : fmtDecimal(l.macdSignal, 0)}`}
        />
        <Cell label="ATR (14)" value={l.atr14 == null ? "—" : fmtPrice(l.atr14)} hint="Biên độ dao động trung bình" />
        <Cell label="SMA 20" value={fmtPrice(l.sma20)} tone={above(l.sma20)} hint={maHint(l.sma20)} />
        <Cell label="SMA 50" value={fmtPrice(l.sma50)} tone={above(l.sma50)} hint={maHint(l.sma50)} />
        <Cell label="EMA 20" value={fmtPrice(l.ema20)} tone={above(l.ema20)} hint={maHint(l.ema20)} />
        <Cell label="VWAP (phiên)" value={fmtPrice(l.vwap)} tone={above(l.vwap)} hint={maHint(l.vwap)} />
        <Cell label="Bollinger trên" value={fmtPrice(l.bbUpper)} />
        <Cell label="Bollinger giữa" value={fmtPrice(l.bbMiddle)} />
        <Cell label="Bollinger dưới" value={fmtPrice(l.bbLower)} />
        <Cell
          label="Vùng giá trị (70% KL)"
          value={profile.valueAreaLow == null || profile.valueAreaHigh == null ? "—" : `${fmtPrice(profile.valueAreaLow)} – ${fmtPrice(profile.valueAreaHigh)}`}
          hint={profile.poc == null ? undefined : `POC ${fmtPrice(profile.poc)}`}
        />
      </div>

      {profile.levels.length > 0 ? (
        <section>
          <h4 className="mb-2 flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
            <span>Hồ sơ khối lượng (Volume Profile)</span>
            <span className="font-normal normal-case tracking-normal text-muted-foreground/70">POC = mức giá có khối lượng lớn nhất</span>
          </h4>
          <div className="space-y-[3px] rounded-lg border border-border/70 bg-background/30 p-2">
            {[...profile.levels].reverse().map((level, idx) => {
              const mid = (level.priceLow + level.priceHigh) / 2;
              const isPoc = profile.poc != null && Math.abs(mid - profile.poc) <= (level.priceHigh - level.priceLow) / 2;
              const inVa = profile.valueAreaLow != null && profile.valueAreaHigh != null && mid >= profile.valueAreaLow && mid <= profile.valueAreaHigh;
              return (
                <div key={idx} className="flex items-center gap-2 text-[10px]">
                  <span className={cn("num w-16 shrink-0 text-right", isPoc ? "font-semibold text-warn" : "text-muted-foreground")}>{fmtPrice(mid)}</span>
                  <div className="relative h-2.5 flex-1 overflow-hidden rounded-sm bg-muted/40">
                    <div
                      className={cn("h-full rounded-sm", isPoc ? "bg-warn/80" : inVa ? "bg-primary/55" : "bg-primary/25")}
                      style={{ width: `${Math.max(1, (level.volume / maxVol) * 100)}%` }}
                    />
                  </div>
                  {isPoc ? <span className="w-8 shrink-0 text-[9px] font-semibold uppercase text-warn">POC</span> : <span className="w-8 shrink-0" />}
                </div>
              );
            })}
          </div>
        </section>
      ) : null}
    </div>
  );
}
