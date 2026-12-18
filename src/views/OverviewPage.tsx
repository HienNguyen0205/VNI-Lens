import { useCallback, useRef, useState, type ReactNode } from "react";
import GridLayout, { useContainerWidth, verticalCompactor, type Layout } from "react-grid-layout";
import { toast } from "sonner";
import {
  Activity,
  ArrowDownRight,
  ArrowUpRight,
  BarChart3,
  Droplets,
  GripVertical,
  LayoutGrid,
  Lightbulb,
  RefreshCw,
} from "lucide-react";
import { api, errorMessage } from "@/lib/api";
import type { Liquidity, Quote } from "@/lib/types";
import { fmtDateTime, fmtPct, fmtPrice, fmtSigned, fmtVolume, fmtVndCompact, trendOf, trendTextClass } from "@/lib/format";
import {
  mergeOverviewLayout,
  parseOverviewLayout,
  serializeOverviewLayout,
  type OverviewLayoutItem,
} from "@/lib/overviewLayout";
import { useApp, useSidecarReady } from "@/store/app";
import { useOverview } from "@/hooks/queries";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { EmptyState, ErrorState, LoadingBlock, MetaBadges, Skeleton, Spinner } from "@/components/ui/states";
import { SectorTreemap } from "@/components/overview/SectorTreemap";
import { ForeignFlowWidget } from "@/components/overview/ForeignFlowWidget";
import { BreadthWidget } from "@/components/overview/BreadthWidget";
import { InsightBody } from "@/components/insight/InsightCard";
import { cn } from "@/lib/utils";

function WidgetHeader({ icon, title, right }: { icon: ReactNode; title: string; right?: ReactNode }) {
  return (
    <CardHeader className="widget-drag-handle shrink-0 cursor-grab select-none pb-2 active:cursor-grabbing">
      <CardTitle className="min-w-0">
        <GripVertical className="size-3.5 shrink-0 text-muted-foreground/50" aria-hidden="true" />
        <span className="text-primary [&_svg]:size-4">{icon}</span>
        <span className="truncate">{title}</span>
      </CardTitle>
      {right}
    </CardHeader>
  );
}

function WidgetSkeleton() {
  return (
    <div className="space-y-2.5" aria-label="Đang tải dữ liệu">
      <Skeleton className="h-4 w-1/3" />
      <Skeleton className="h-14 w-full" />
      <Skeleton className="h-3 w-2/3" />
    </div>
  );
}

function IndexCard({ quote, onOpen }: { quote: Quote; onOpen: () => void }) {
  const trend = trendOf(quote.changePct);
  return (
    <button
      type="button"
      onClick={onOpen}
      className="flex min-w-0 flex-col justify-center rounded-lg border border-border bg-background/40 px-3 py-1.5 text-left transition-colors outline-none hover:border-border-strong hover:bg-accent/50 focus-visible:ring-2 focus-visible:ring-ring"
    >
      <div className="flex items-center justify-between gap-2">
        <span className="truncate text-[11px] font-semibold text-muted-foreground">{quote.name || quote.symbol}</span>
        <span
          className={cn(
            "num shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold leading-none",
            trend === "up" && "bg-up-soft text-up",
            trend === "down" && "bg-down-soft text-down",
            trend === "flat" && "bg-muted text-flat",
          )}
        >
          {fmtPct(quote.changePct)}
        </span>
      </div>
      <div className="mt-0.5 flex items-baseline gap-2">
        <span className={cn("num text-[17px] font-semibold leading-tight tracking-tight", trendTextClass(trend))}>
          {fmtPrice(quote.price, true)}
        </span>
        <span className={cn("num text-[10.5px]", trendTextClass(trend))}>{fmtSigned(quote.change, 2)}</span>
      </div>
    </button>
  );
}

function IndicesWidget({ indices, onOpenSymbol }: { indices: Quote[] | undefined; onOpenSymbol: (s: string) => void }) {
  if (!indices) return <WidgetSkeleton />;
  if (indices.length === 0) {
    return <EmptyState title="Không có dữ liệu chỉ số" description="Nguồn dữ liệu hiện tại không trả về chỉ số." className="py-4" />;
  }
  return (
    <div className="grid h-full grid-cols-2 gap-2 sm:grid-cols-4">
      {indices.map((q) => (
        <IndexCard key={q.symbol} quote={q} onOpen={() => onOpenSymbol(q.symbol)} />
      ))}
    </div>
  );
}

function LiquidityWidget({ liquidity }: { liquidity: Liquidity | undefined }) {
  if (!liquidity) return <WidgetSkeleton />;
  return (
    <div className="grid h-full grid-cols-2 gap-2">
      <div className="flex flex-col justify-center rounded-lg border border-border bg-background/40 px-3 py-2">
        <p className="text-[10px] uppercase tracking-wider text-muted-foreground">Giá trị khớp</p>
        <p className="num mt-1 text-[17px] font-semibold leading-tight text-foreground">{fmtVndCompact(liquidity.totalValue)}</p>
      </div>
      <div className="flex flex-col justify-center rounded-lg border border-border bg-background/40 px-3 py-2">
        <p className="text-[10px] uppercase tracking-wider text-muted-foreground">Khối lượng</p>
        <p className="num mt-1 text-[17px] font-semibold leading-tight text-foreground">{fmtVolume(liquidity.totalVolume)}</p>
      </div>
    </div>
  );
}

function MoversWidget({
  quotes,
  onOpenSymbol,
}: {
  quotes: Quote[] | undefined;
  onOpenSymbol: (s: string) => void;
}) {
  if (!quotes) return <WidgetSkeleton />;
  if (quotes.length === 0) {
    return <EmptyState title="Không có dữ liệu" description="Chưa có mã nào để xếp hạng." className="py-4" />;
  }
  return (
    <ul className="-mx-1 space-y-0.5">
      {quotes.map((q) => {
        const trend = trendOf(q.changePct);
        return (
          <li key={q.symbol}>
            <button
              type="button"
              onClick={() => onOpenSymbol(q.symbol)}
              title={q.name ?? q.symbol}
              className="flex w-full items-center gap-2 rounded-md px-1.5 py-1 text-left outline-none transition-colors hover:bg-accent/50 focus-visible:ring-2 focus-visible:ring-ring"
            >
              <span className="num w-11 shrink-0 text-[12px] font-semibold text-foreground">{q.symbol}</span>
              <span className="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">{q.name ?? ""}</span>
              <span className="num shrink-0 text-[11.5px] text-foreground/90">{fmtPrice(q.price, false)}</span>
              <span
                className={cn(
                  "num w-[60px] shrink-0 rounded px-1 py-0.5 text-right text-[11px] font-medium",
                  trend === "up" && "bg-up-soft text-up",
                  trend === "down" && "bg-down-soft text-down",
                  trend === "flat" && "bg-muted text-flat",
                )}
              >
                {fmtPct(q.changePct)}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

function SectorLegend() {
  return (
    <span className="hidden items-center gap-1.5 text-[10px] text-muted-foreground sm:inline-flex" title="Diện tích ô theo vốn hoá ngành; màu theo % thay đổi">
      <span className="size-2 rounded-sm bg-down" /> Giảm
      <span className="ml-1 size-2 rounded-sm bg-flat" /> Đứng
      <span className="ml-1 size-2 rounded-sm bg-up" /> Tăng
    </span>
  );
}

export function OverviewPage() {
  const ready = useSidecarReady();
  const sidecar = useApp((s) => s.sidecar);
  const openSymbol = useApp((s) => s.openSymbol);
  const savedLayout = useApp((s) => s.settings.layout_overview);
  const setSettingLocal = useApp((s) => s.setSettingLocal);
  const query = useOverview();
  const env = query.data;

  const [layout, setLayout] = useState<OverviewLayoutItem[]>(() =>
    mergeOverviewLayout(parseOverviewLayout(savedLayout)),
  );
  const savedRef = useRef(serializeOverviewLayout(layout));
  const { width, containerRef, mounted } = useContainerWidth({ initialWidth: 1200 });

  const handleLayoutChange = useCallback(
    (next: Layout) => {
      const json = serializeOverviewLayout(next);
      setLayout(mergeOverviewLayout(parseOverviewLayout(json)));
      if (json === savedRef.current) return;
      savedRef.current = json;
      void api.settings
        .set("layout_overview", json)
        .then(() => setSettingLocal("layout_overview", json))
        .catch((err) => {
          savedRef.current = "";
          toast.error(`Không lưu được bố cục: ${errorMessage(err)}`);
        });
    },
    [setSettingLocal],
  );

  const ov = env?.data;

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Controls strip */}
      <div className="shrink-0 border-b border-border/70 bg-surface/40 px-5 py-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
            {env ? (
              <>
                <MetaBadges meta={env.meta} />
                <span>
                  Cập nhật {fmtDateTime(env.meta.fetchedAt)} · nguồn {env.meta.source}
                </span>
                {query.isFetching ? <Spinner className="size-3" /> : null}
                {env.meta.note ? (
                  <Badge variant="warn" className="max-w-[420px] truncate">
                    {env.meta.note}
                  </Badge>
                ) : null}
              </>
            ) : ready ? (
              <span className="inline-flex items-center gap-1.5">
                <Spinner className="size-3" /> Đang tải tổng quan…
              </span>
            ) : (
              <span>Đang chờ sidecar dữ liệu…</span>
            )}
          </div>
          <div className="flex items-center gap-2">
            <span className="hidden items-center gap-1 text-[10.5px] text-muted-foreground lg:inline-flex">
              <GripVertical className="size-3" /> Kéo tiêu đề thẻ để sắp xếp, kéo góc dưới để đổi kích thước
            </span>
            <Button variant="outline" size="sm" onClick={() => void query.refetch()} disabled={!ready || query.isFetching}>
              <RefreshCw className={cn("size-3.5", query.isFetching && "animate-spin")} /> Làm mới
            </Button>
          </div>
        </div>
      </div>

      {/* Body */}
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <div ref={containerRef} className="mx-auto w-full max-w-[1600px]">
          {!ready ? (
            sidecar.state === "failed" ? (
              <EmptyState
                title="Sidecar dữ liệu gặp lỗi"
                description={sidecar.error ?? "Không thể tải tổng quan thị trường."}
                className="py-20"
                action={
                  <Button size="sm" variant="outline" onClick={() => void api.sidecarRestart()}>
                    Khởi động lại sidecar
                  </Button>
                }
              />
            ) : (
              <LoadingBlock label="Đang chờ sidecar dữ liệu…" className="py-20" />
            )
          ) : query.isError && !env ? (
            <ErrorState error={query.error} onRetry={() => void query.refetch()} className="py-20" />
          ) : (
            <>
              {query.isError && env ? (
                <p
                  role="status"
                  className="mb-3 rounded-lg border border-down/25 bg-down-soft/50 px-3 py-1.5 text-[11px] text-down"
                >
                  Không làm mới được tổng quan: {errorMessage(query.error)}. Đang hiển thị dữ liệu gần nhất.
                </p>
              ) : null}
              {mounted ? (
                <GridLayout
                  width={width}
                  layout={layout}
                  gridConfig={{ cols: 12, rowHeight: 44, margin: [12, 12], containerPadding: [0, 0] }}
                  dragConfig={{
                    enabled: true,
                    handle: ".widget-drag-handle",
                    cancel: "button, a, input, textarea, select",
                    enableUserSelectHack: false,
                  }}
                  resizeConfig={{ enabled: true, handles: ["se"], enableUserSelectHack: false }}
                  compactor={verticalCompactor}
                  onLayoutChange={handleLayoutChange}
                  className="overview-grid"
                >
                  <Card key="indices" className="flex flex-col">
                    <WidgetHeader icon={<Activity />} title="Chỉ số thị trường" />
                    <CardContent className="min-h-0 flex-1 overflow-hidden">
                      <IndicesWidget indices={ov?.indices} onOpenSymbol={openSymbol} />
                    </CardContent>
                  </Card>

                  <Card key="breadth" className="flex flex-col">
                    <WidgetHeader icon={<BarChart3 />} title="Độ rộng thị trường" />
                    <CardContent className="min-h-0 flex-1 overflow-hidden">
                      {ov ? <BreadthWidget breadth={ov.breadth} /> : <WidgetSkeleton />}
                    </CardContent>
                  </Card>

                  <Card key="foreign" className="flex flex-col">
                    <WidgetHeader icon={<ArrowUpRight />} title="Khối ngoại" />
                    <CardContent className="min-h-0 flex-1 overflow-hidden">
                      {ov ? <ForeignFlowWidget foreign={ov.foreign} onOpenSymbol={openSymbol} /> : <WidgetSkeleton />}
                    </CardContent>
                  </Card>

                  <Card key="liquidity" className="flex flex-col">
                    <WidgetHeader icon={<Droplets />} title="Thanh khoản" />
                    <CardContent className="min-h-0 flex-1 overflow-hidden">
                      <LiquidityWidget liquidity={ov?.liquidity} />
                    </CardContent>
                  </Card>

                  <Card key="sectors" className="flex flex-col">
                    <WidgetHeader icon={<LayoutGrid />} title="Bản đồ nhiệt ngành" right={<SectorLegend />} />
                    <CardContent className="min-h-0 flex-1 overflow-hidden">
                      {ov ? <SectorTreemap sectors={ov.sectors} /> : <WidgetSkeleton />}
                    </CardContent>
                  </Card>

                  <Card key="gainers" className="flex flex-col">
                    <WidgetHeader
                      icon={<ArrowUpRight />}
                      title="Tăng mạnh nhất"
                      right={<span className="text-[10px] text-up">Top 5</span>}
                    />
                    <CardContent className="min-h-0 flex-1 overflow-y-auto">
                      <MoversWidget quotes={ov?.topGainers} onOpenSymbol={openSymbol} />
                    </CardContent>
                  </Card>

                  <Card key="losers" className="flex flex-col">
                    <WidgetHeader
                      icon={<ArrowDownRight />}
                      title="Giảm mạnh nhất"
                      right={<span className="text-[10px] text-down">Top 5</span>}
                    />
                    <CardContent className="min-h-0 flex-1 overflow-y-auto">
                      <MoversWidget quotes={ov?.topLosers} onOpenSymbol={openSymbol} />
                    </CardContent>
                  </Card>

                  <Card key="insight" className="flex flex-col">
                    <WidgetHeader icon={<Lightbulb />} title="Nhận định thị trường" />
                    <CardContent className="min-h-0 flex-1 overflow-y-auto">
                      {ready ? <InsightBody symbol={null} compact /> : <WidgetSkeleton />}
                    </CardContent>
                  </Card>
                </GridLayout>
              ) : (
                <LoadingBlock label="Đang dựng bố cục tổng quan…" />
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
