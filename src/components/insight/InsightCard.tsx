import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Lightbulb, RefreshCw, Sparkles } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import type { Insight, InsightResponse, LocalStatus } from "@/lib/types";
import { fmtDateTime, fmtDecimal } from "@/lib/format";
import { useInsight, useLocalStatusQuery } from "@/hooks/queries";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { ErrorState, Skeleton } from "@/components/ui/states";
import { cn } from "@/lib/utils";

function stanceVariant(stance: string): "up" | "down" | "outline" {
  if (stance === "Tích cực") return "up";
  if (stance === "Thận trọng") return "down";
  return "outline";
}

function sourceText(insight: Insight): string {
  if (insight.source === "template") return "Mẫu Rust";
  return `Model local · ${insight.source.replace(/^local:/, "")}`;
}

/** Why the quality-profile rewrite button is unavailable, or null when it can run. */
export function rewriteBlockReason(local: LocalStatus | undefined): string | null {
  if (!local) return "Đang kiểm tra model local…";
  if (!local.enabled) return "Model local đang tắt — bật trong Cài đặt để viết lại.";
  if (local.ollamaAvailable === false) return local.fallbackReason ?? "Không kết nối được Ollama.";
  const quality = local.profiles.find((p) => p.name === "quality");
  if (!quality) return "Thiếu hồ sơ chất lượng trong config/models.toml.";
  if (!quality.benchmarkAt) return "Chưa kiểm tra tốc độ hồ sơ chất lượng — bấm \"Kiểm tra lại\" trong Cài đặt.";
  if (!quality.benchmarkOk) return quality.detail ?? `Hồ sơ ${quality.label} chưa đạt ngưỡng tốc độ.`;
  return null;
}

function InsightView({ insight, compact }: { insight: Insight; compact: boolean }) {
  const score = Math.max(0, Math.min(100, Number.isFinite(insight.score) ? insight.score : 0));
  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap items-center gap-2">
        <Badge variant={stanceVariant(insight.stance)}>{insight.stance}</Badge>
        <span className="num text-xs font-semibold text-foreground">{fmtDecimal(score, 0)}/100</span>
        <div
          className="h-1.5 w-24 overflow-hidden rounded-full bg-muted"
          role="meter"
          aria-label="Điểm nhận định"
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={score}
        >
          <div className="h-full rounded-full bg-primary" style={{ width: `${score}%` }} />
        </div>
        <Badge variant={insight.source === "template" ? "outline" : "default"} className="normal-case">
          {insight.source === "template" ? null : <Sparkles className="size-2.5" aria-hidden="true" />}
          {sourceText(insight)}
        </Badge>
        {insight.stale ? (
          <Badge variant="warn" className="normal-case">
            Dữ liệu cũ
          </Badge>
        ) : null}
        {insight.demo ? (
          <Badge variant="demo" className="normal-case">
            Demo
          </Badge>
        ) : null}
      </div>

      <p className="text-[12.5px] leading-relaxed text-foreground/90">{insight.summary}</p>

      {insight.bullets.length > 0 ? (
        <ul className="list-disc space-y-1 pl-4 text-[11.5px] leading-snug text-muted-foreground marker:text-primary/70">
          {insight.bullets.map((b, i) => (
            <li key={i}>{b}</li>
          ))}
        </ul>
      ) : null}

      {!compact && insight.metrics.length > 0 ? (
        <dl className="flex flex-wrap gap-1.5">
          {insight.metrics.map((m) => (
            <div key={m.label} className="rounded-md border border-border bg-background/40 px-2 py-1">
              <dt className="text-[9.5px] uppercase tracking-wider text-muted-foreground">{m.label}</dt>
              <dd className="num text-[11.5px] font-medium text-foreground/90">{m.value}</dd>
            </div>
          ))}
        </dl>
      ) : null}

      {!compact && insight.missing.length > 0 ? (
        <p className="text-[10.5px] text-warn">Thiếu dữ liệu: {insight.missing.join("; ")}.</p>
      ) : null}

      <p className="text-[10px] leading-snug text-muted-foreground/75">
        {insight.sourceLabel} · dữ liệu lúc {fmtDateTime(insight.asOf)} · tạo lúc {fmtDateTime(insight.generatedAt)}.{" "}
        {insight.disclaimer}
      </p>
    </div>
  );
}

/**
 * Deterministic insight from Rust templates, with an explicit button to rewrite
 * only the wording with the local quality-profile model. Facts stay from Rust.
 */
export function InsightBody({
  symbol,
  compact = false,
  className,
}: {
  symbol: string | null;
  compact?: boolean;
  className?: string;
}) {
  const queryClient = useQueryClient();
  const query = useInsight(symbol);
  const localQuery = useLocalStatusQuery();
  const [manual, setManual] = useState<InsightResponse | null>(null);
  const [rewriting, setRewriting] = useState(false);

  useEffect(() => {
    setManual(null);
  }, [symbol]);

  const data = manual ?? query.data;
  const blockReason = rewriteBlockReason(localQuery.data);

  const rewrite = async () => {
    setRewriting(true);
    try {
      const res = await api.local.insight(symbol, true);
      setManual(res);
      if (res.fallbackReason) toast.warning(res.fallbackReason);
      else toast.success("Đã viết lại nhận định bằng model local (hồ sơ chất lượng)");
      void queryClient.invalidateQueries({ queryKey: ["local-status"] });
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setRewriting(false);
    }
  };

  if (!data) {
    if (query.isError) {
      return <ErrorState error={query.error} onRetry={() => void query.refetch()} />;
    }
    return (
      <div className={cn("space-y-2", className)} aria-label="Đang tải nhận định">
        <Skeleton className="h-4 w-1/3" />
        <Skeleton className="h-3 w-full" />
        <Skeleton className="h-3 w-5/6" />
        <Skeleton className="h-3 w-2/3" />
      </div>
    );
  }

  return (
    <div className={cn("space-y-2.5", className)}>
      {data.fallbackReason ? (
        <p
          role="status"
          className="rounded-lg border border-warn/30 bg-warn-soft px-3 py-1.5 text-[11px] leading-snug text-warn"
        >
          {data.fallbackReason}
        </p>
      ) : null}
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0 flex-1">
          <InsightView insight={data.insight} compact={compact} />
        </div>
        <div className="flex shrink-0 flex-col items-end gap-1">
          <Button
            variant="outline"
            size="sm"
            onClick={() => void rewrite()}
            disabled={rewriting || blockReason !== null}
            title={blockReason ?? "Viết lại diễn đạt bằng model local (hồ sơ chất lượng); số liệu giữ nguyên từ mẫu."}
          >
            <RefreshCw className={cn("size-3.5", rewriting && "animate-spin")} />
            {rewriting ? "Đang viết lại…" : "Viết lại bằng model local"}
          </Button>
          {blockReason ? <span className="max-w-[260px] text-right text-[10px] leading-snug text-muted-foreground">{blockReason}</span> : null}
        </div>
      </div>
    </div>
  );
}

export function InsightCard({ symbol }: { symbol: string }) {
  return (
    <Card>
      <CardHeader>
        <CardTitle>
          <Lightbulb className="size-4 text-primary" /> Nhận định · <span className="num">{symbol}</span>
        </CardTitle>
        <span className="text-[10.5px] text-muted-foreground">Tham khảo kỹ thuật, không phải khuyến nghị đầu tư</span>
      </CardHeader>
      <CardContent>
        <InsightBody symbol={symbol} />
      </CardContent>
    </Card>
  );
}
