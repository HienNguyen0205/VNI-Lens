import type { ForeignFlow, SymbolFlow } from "@/lib/types";
import { fmtDate, fmtVndCompact, trendOf, trendTextClass } from "@/lib/format";
import { cn } from "@/lib/utils";

export function signedVnd(value: number): string {
  if (!Number.isFinite(value)) return "—";
  const sign = value > 0 ? "+" : value < 0 ? "-" : "";
  return `${sign}${fmtVndCompact(Math.abs(value))}`;
}

function NetBars({ points }: { points: ForeignFlow["points"] }) {
  if (points.length === 0) {
    return <p className="text-[11px] text-muted-foreground">Không có dữ liệu khối ngoại ròng theo phiên.</p>;
  }
  const W = 100;
  const H = 36;
  const maxAbs = Math.max(...points.map((p) => Math.abs(p.netValue)), 1);
  const step = W / points.length;
  const barW = Math.max(step * 0.56, 0.8);
  const mid = H / 2;
  return (
    <svg
      viewBox={`0 0 ${W} ${H}`}
      preserveAspectRatio="none"
      className="h-14 w-full"
      role="img"
      aria-label="Dòng tiền khối ngoại ròng theo phiên"
    >
      <line x1="0" x2={W} y1={mid} y2={mid} stroke="var(--border)" strokeWidth="0.4" />
      {points.map((p, i) => {
        const h = (Math.abs(p.netValue) / maxAbs) * (mid - 1.5);
        const x = i * step + (step - barW) / 2;
        const y = p.netValue >= 0 ? mid - h : mid;
        return (
          <rect
            key={`${p.time}-${i}`}
            x={x}
            y={y}
            width={barW}
            height={Math.max(h, 0.3)}
            rx={0.5}
            fill={p.netValue >= 0 ? "var(--up)" : "var(--down)"}
            opacity={0.85}
          >
            <title>
              {fmtDate(p.time)}: {signedVnd(p.netValue)} (mua {fmtVndCompact(p.buyValue)}, bán {fmtVndCompact(p.sellValue)})
            </title>
          </rect>
        );
      })}
    </svg>
  );
}

function FlowList({
  title,
  items,
  tone,
  onOpenSymbol,
}: {
  title: string;
  items: SymbolFlow[];
  tone: "up" | "down";
  onOpenSymbol: (symbol: string) => void;
}) {
  return (
    <div className="min-w-0">
      <p className={cn("mb-1 text-[10px] font-semibold uppercase tracking-wider", tone === "up" ? "text-up" : "text-down")}>
        {title}
      </p>
      {items.length === 0 ? (
        <p className="text-[11px] text-muted-foreground">—</p>
      ) : (
        <ul className="space-y-0.5">
          {items.slice(0, 4).map((it) => (
            <li key={it.symbol}>
              <button
                type="button"
                onClick={() => onOpenSymbol(it.symbol)}
                title={it.name ?? it.symbol}
                className="flex w-full items-center justify-between gap-2 rounded px-1 py-0.5 text-left text-[11px] outline-none transition-colors hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
              >
                <span className="num font-semibold text-foreground/90">{it.symbol}</span>
                <span className={cn("num text-[10.5px]", tone === "up" ? "text-up" : "text-down")}>
                  {signedVnd(it.netValue)}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export function ForeignFlowWidget({
  foreign,
  onOpenSymbol,
}: {
  foreign: ForeignFlow;
  onOpenSymbol: (symbol: string) => void;
}) {
  const trend = trendOf(foreign.totalNetValue);
  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-baseline gap-x-4 gap-y-0.5">
        <div>
          <p className="text-[10px] uppercase tracking-wider text-muted-foreground">Ròng phiên</p>
          <p className={cn("num text-lg font-semibold leading-tight", trendTextClass(trend))}>
            {signedVnd(foreign.totalNetValue)}
          </p>
        </div>
        <p className="text-[11px] text-muted-foreground">
          Mua <span className="num text-up">{fmtVndCompact(foreign.buyValue)}</span> · Bán{" "}
          <span className="num text-down">{fmtVndCompact(foreign.sellValue)}</span>
        </p>
      </div>
      <NetBars points={foreign.points} />
      <div className="grid grid-cols-2 gap-3 border-t border-border/60 pt-2">
        <FlowList title="Mua ròng mạnh" items={foreign.topBuy} tone="up" onOpenSymbol={onOpenSymbol} />
        <FlowList title="Bán ròng mạnh" items={foreign.topSell} tone="down" onOpenSymbol={onOpenSymbol} />
      </div>
    </div>
  );
}
