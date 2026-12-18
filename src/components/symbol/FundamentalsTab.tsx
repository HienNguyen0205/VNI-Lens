import { useFinancials } from "@/hooks/queries";
import { fmtDecimal, fmtNumberOrDash, fmtSigned, fmtVndCompact } from "@/lib/format";
import { EmptyState, ErrorState, MetaBadges, Skeleton } from "@/components/ui/states";
import { cn } from "@/lib/utils";

function pct(value: number | null | undefined, signed = false): string {
  if (value == null || !Number.isFinite(value)) return "—";
  return `${signed ? fmtSigned(value, 2) : fmtDecimal(value, 2)}%`;
}

function Metric({ label, value, tone }: { label: string; value: string; tone?: "up" | "down" | "plain" }) {
  return (
    <div className="rounded-lg border border-border/70 bg-background/30 px-2.5 py-2">
      <p className="text-[10.5px] uppercase tracking-wide text-muted-foreground">{label}</p>
      <p className={cn("num mt-0.5 text-[13px] font-semibold", tone === "up" && "text-up", tone === "down" && "text-down", !tone && "text-foreground")}>{value}</p>
    </div>
  );
}

function growthTone(v: number | null | undefined): "up" | "down" | undefined {
  if (v == null || !Number.isFinite(v)) return undefined;
  return v > 0 ? "up" : v < 0 ? "down" : undefined;
}

export function FundamentalsTab({ symbol }: { symbol: string }) {
  const query = useFinancials(symbol);
  if (query.isPending) {
    return (
      <div className="grid gap-2 sm:grid-cols-3">
        {Array.from({ length: 9 }).map((_, i) => (
          <Skeleton key={i} className="h-14 rounded-lg" />
        ))}
      </div>
    );
  }
  if (query.isError) return <ErrorState compact error={query.error} onRetry={() => void query.refetch()} />;
  const env = query.data;
  if (!env) return <EmptyState title="Chưa có dữ liệu cơ bản" className="py-8" />;
  const f = env.data;
  const m = f.metrics;
  const hasAny = Object.values(m).some((v) => v != null);
  if (!hasAny && f.history.length === 0) {
    return <EmptyState title="Chưa có dữ liệu cơ bản" description="Nguồn dữ liệu hiện tại không trả về chỉ số tài chính cho mã này." className="py-8" />;
  }
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-[11px] text-muted-foreground">
          Kỳ gần nhất: <span className="num font-medium text-foreground">{f.period ?? "—"}</span>
        </p>
        <MetaBadges meta={env.meta} />
      </div>

      <section>
        <h4 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">Định giá</h4>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-5">
          <Metric label="P/E" value={fmtNumberOrDash(m.pe)} />
          <Metric label="P/B" value={fmtNumberOrDash(m.pb)} />
          <Metric label="P/S" value={fmtNumberOrDash(m.ps)} />
          <Metric label="EPS (đ)" value={m.eps == null ? "—" : fmtDecimal(m.eps, 0)} />
          <Metric label="Vốn hoá" value={fmtVndCompact(m.marketCap)} />
          <Metric label="P/E ngành" value={fmtNumberOrDash(m.industryPe)} />
          <Metric label="P/B ngành" value={fmtNumberOrDash(m.industryPb)} />
        </div>
      </section>

      <section>
        <h4 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">Sinh lời &amp; sức khỏe</h4>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-5">
          <Metric label="ROE" value={pct(m.roe)} />
          <Metric label="ROA" value={pct(m.roa)} />
          <Metric label="Biên gộp" value={pct(m.grossMargin)} />
          <Metric label="Biên ròng" value={pct(m.netMargin)} />
          <Metric label="Nợ / VCSH" value={fmtNumberOrDash(m.debtToEquity)} />
          <Metric label="Tỷ suất cổ tức" value={pct(m.dividendYield)} />
        </div>
      </section>

      <section>
        <h4 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">Tăng trưởng</h4>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-5">
          <Metric label="Tăng trưởng DT" value={pct(m.revenueGrowth, true)} tone={growthTone(m.revenueGrowth)} />
          <Metric label="Tăng trưởng LN" value={pct(m.profitGrowth, true)} tone={growthTone(m.profitGrowth)} />
        </div>
      </section>

      {f.history.length > 0 ? (
        <section>
          <h4 className="mb-2 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">Lịch sử theo kỳ</h4>
          <div className="overflow-x-auto rounded-lg border border-border">
            <table className="w-full border-collapse text-left text-[11.5px]">
              <thead className="bg-muted/50 text-[10px] uppercase tracking-wider text-muted-foreground">
                <tr>
                  <th className="px-2.5 py-1.5 font-semibold">Kỳ</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">P/E</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">P/B</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">ROE</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">EPS</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">Doanh thu</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">LNST</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">TT DT</th>
                  <th className="px-2.5 py-1.5 text-right font-semibold">TT LN</th>
                </tr>
              </thead>
              <tbody>
                {f.history.map((p) => (
                  <tr key={p.period} className="border-t border-border/60">
                    <td className="num px-2.5 py-1.5 font-medium text-foreground">{p.period}</td>
                    <td className="num px-2.5 py-1.5 text-right text-foreground/85">{fmtNumberOrDash(p.pe)}</td>
                    <td className="num px-2.5 py-1.5 text-right text-foreground/85">{fmtNumberOrDash(p.pb)}</td>
                    <td className="num px-2.5 py-1.5 text-right text-foreground/85">{pct(p.roe)}</td>
                    <td className="num px-2.5 py-1.5 text-right text-foreground/85">{fmtNumberOrDash(p.eps, 0)}</td>
                    <td className="num px-2.5 py-1.5 text-right text-foreground/85">{fmtVndCompact(p.revenue)}</td>
                    <td className="num px-2.5 py-1.5 text-right text-foreground/85">{fmtVndCompact(p.netProfit)}</td>
                    <td className={cn("num px-2.5 py-1.5 text-right", growthTone(p.revenueGrowth) === "up" && "text-up", growthTone(p.revenueGrowth) === "down" && "text-down")}>
                      {pct(p.revenueGrowth, true)}
                    </td>
                    <td className={cn("num px-2.5 py-1.5 text-right", growthTone(p.profitGrowth) === "up" && "text-up", growthTone(p.profitGrowth) === "down" && "text-down")}>
                      {pct(p.profitGrowth, true)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      ) : null}
      <p className="text-[10.5px] leading-snug text-muted-foreground/70">
        Chỉ số cơ bản mang tính tham khảo theo dữ liệu nguồn{env.meta.demo ? " mô phỏng (demo)" : ""}. Giá trị quá khứ không đảm bảo cho tương lai.
      </p>
    </div>
  );
}
