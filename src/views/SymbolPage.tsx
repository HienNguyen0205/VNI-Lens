import { useEffect, useMemo, useState, type FormEvent } from "react";
import { CandlestickChart, Check, Plus, RefreshCw, Search, Trash2 } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import type { Quote } from "@/lib/types";
import { fmtDateTime, fmtPct, fmtPrice, fmtSigned, fmtTime, fmtVolume, fmtVndCompact, trendOf, trendTextClass } from "@/lib/format";
import { useApp, useSidecarReady } from "@/store/app";
import { useDebounced } from "@/hooks/useDebounced";
import { useIndicators, useOhlcv, useQuotes, useSymbolSearch } from "@/hooks/queries";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { EmptyState, ErrorState, LoadingBlock, MetaBadges, Skeleton, Spinner } from "@/components/ui/states";
import { PriceChart, type OverlayToggles, type SubToggles } from "@/components/symbol/PriceChart";
import { OrderBookPanel } from "@/components/symbol/OrderBookPanel";
import { AiPanel } from "@/components/symbol/AiPanel";
import { InsightCard } from "@/components/insight/InsightCard";
import { IndicatorsTab } from "@/components/symbol/IndicatorsTab";
import { FundamentalsTab } from "@/components/symbol/FundamentalsTab";
import { NewsTab } from "@/components/symbol/NewsTab";
import { cn } from "@/lib/utils";

const OVERLAYS: { key: keyof OverlayToggles; label: string; color: string }[] = [
  { key: "sma20", label: "SMA 20", color: "#f59e0b" },
  { key: "sma50", label: "SMA 50", color: "#60a5fa" },
  { key: "ema20", label: "EMA 20", color: "#c084fc" },
  { key: "bollinger", label: "Bollinger", color: "#94a3b8" },
  { key: "vwap", label: "VWAP", color: "#2dd4bf" },
];

const SUBS: { key: keyof SubToggles; label: string }[] = [
  { key: "rsi", label: "RSI 14" },
  { key: "macd", label: "MACD" },
];

function ToggleChip({
  active,
  onClick,
  label,
  color,
}: {
  active: boolean;
  onClick: () => void;
  label: string;
  color?: string;
}) {
  return (
    <button
      type="button"
      aria-pressed={active}
      onClick={onClick}
      className={cn(
        "inline-flex h-6 items-center gap-1.5 rounded-md border px-2 text-[10.5px] font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
        active
          ? "border-border-strong bg-accent text-foreground"
          : "border-border/70 bg-transparent text-muted-foreground/70 hover:text-foreground",
      )}
    >
      {color ? (
        <span
          className="size-1.5 rounded-full"
          style={{ backgroundColor: color, opacity: active ? 1 : 0.35 }}
          aria-hidden="true"
        />
      ) : null}
      {label}
    </button>
  );
}

function SymbolPicker({ symbol, onPick }: { symbol: string; onPick: (sym: string) => void }) {
  const [input, setInput] = useState(symbol);
  const [focused, setFocused] = useState(false);
  const debounced = useDebounced(input, 180);
  const q = input.trim().toUpperCase();
  const searchQuery = useSymbolSearch(debounced, focused && q.length > 0 && q !== symbol);
  const suggestions = useMemo(
    () => (searchQuery.data?.data ?? []).filter((r) => r.symbol.toUpperCase() !== symbol).slice(0, 7),
    [searchQuery.data, symbol],
  );

  useEffect(() => {
    setInput(symbol);
    setFocused(false);
  }, [symbol]);

  const submit = (e: FormEvent) => {
    e.preventDefault();
    const sym = q;
    if (!/^[A-Z0-9]{1,16}$/.test(sym)) {
      toast.error("Mã không hợp lệ. Chỉ dùng chữ và số, tối đa 16 ký tự.");
      return;
    }
    setFocused(false);
    if (sym !== symbol) onPick(sym);
  };

  return (
    <form onSubmit={submit} className="relative">
      <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
      <input
        value={input}
        onChange={(e) => setInput(e.target.value.toUpperCase())}
        onFocus={() => setFocused(true)}
        onBlur={() => window.setTimeout(() => setFocused(false), 150)}
        spellCheck={false}
        aria-label="Chuyển mã cổ phiếu"
        placeholder="Mã CK…"
        className="num h-8 w-32 rounded-lg border border-border bg-card pl-8 pr-2.5 text-[13px] font-semibold text-foreground outline-none placeholder:font-sans placeholder:font-normal placeholder:text-muted-foreground/60 focus:border-primary/60 focus:ring-2 focus:ring-ring"
      />
      {focused && q.length > 0 && q !== symbol ? (
        <div className="absolute left-0 top-[calc(100%+4px)] z-30 w-72 overflow-hidden rounded-xl border border-border-strong bg-card shadow-xl">
          {suggestions.length > 0 ? (
            suggestions.map((s) => (
              <button
                key={s.symbol}
                type="button"
                onMouseDown={(e) => {
                  e.preventDefault();
                  setFocused(false);
                  onPick(s.symbol);
                }}
                className="flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs transition-colors hover:bg-accent"
              >
                <span className="num w-16 font-semibold text-foreground">{s.symbol}</span>
                <span className="min-w-0 flex-1 truncate text-muted-foreground">{s.name}</span>
                <span className="text-[10.5px] text-muted-foreground/70">{s.exchange ?? ""}</span>
              </button>
            ))
          ) : (
            <div className="flex items-center gap-2 px-3 py-2.5 text-xs text-muted-foreground">
              {searchQuery.isFetching ? <Spinner className="size-3.5" /> : null}
              Nhấn Enter để mở mã <span className="num font-semibold text-foreground">{q}</span>
            </div>
          )}
        </div>
      ) : null}
    </form>
  );
}

function SessionStatsCard({ quote }: { quote: Quote | undefined }) {
  const isIndex = quote?.isIndex ?? false;
  const rows: [string, string, string?][] = [
    ["Mở cửa", fmtPrice(quote?.open, isIndex)],
    ["Cao nhất", fmtPrice(quote?.high, isIndex), "text-up"],
    ["Thấp nhất", fmtPrice(quote?.low, isIndex), "text-down"],
    ["Tham chiếu", fmtPrice(quote?.referencePrice, isIndex)],
    ["Giá trần", fmtPrice(quote?.ceiling, isIndex), "text-up"],
    ["Giá sàn", fmtPrice(quote?.floor, isIndex), "text-down"],
    ["Khối lượng", fmtVolume(quote?.volume)],
    ["Giá trị khớp", fmtVndCompact(quote?.value)],
  ];
  return (
    <Card>
      <CardHeader>
        <CardTitle>Thông tin phiên</CardTitle>
        {quote ? <span className="num text-[10.5px] text-muted-foreground">{fmtTime(quote.updatedAt)}</span> : null}
      </CardHeader>
      <CardContent>
        <dl className="grid grid-cols-2 gap-x-4 gap-y-2">
          {rows.map(([label, value, tone]) => (
            <div key={label} className="flex items-center justify-between gap-2 border-b border-border/50 pb-1.5 last:border-0">
              <dt className="text-[11px] text-muted-foreground">{label}</dt>
              <dd className={cn("num text-xs font-medium", tone ?? "text-foreground/90")}>{value}</dd>
            </div>
          ))}
        </dl>
        {quote ? (
          <p className="mt-2.5 text-[10px] leading-snug text-muted-foreground/70">
            Cập nhật lúc {fmtDateTime(quote.updatedAt)}
            {quote.exchange ? ` · ${quote.exchange}` : ""}
          </p>
        ) : null}
      </CardContent>
    </Card>
  );
}

export function SymbolPage() {
  const symbol = useApp((s) => s.symbol) ?? "VCB";
  const watchlist = useApp((s) => s.watchlist);
  const setWatchlist = useApp((s) => s.setWatchlist);
  const openSymbol = useApp((s) => s.openSymbol);
  const theme = useApp((s) => s.theme);
  const sidecar = useApp((s) => s.sidecar);
  const ready = useSidecarReady();

  const [interval, setInterval] = useState<"1D" | "1W">("1D");
  const [overlays, setOverlays] = useState<OverlayToggles>({
    sma20: true,
    sma50: true,
    ema20: false,
    bollinger: false,
    vwap: false,
  });
  const [sub, setSub] = useState<SubToggles>({ rsi: true, macd: true });
  const [watchBusy, setWatchBusy] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);

  useEffect(() => {
    setConfirmRemove(false);
  }, [symbol]);

  const watchItem = watchlist.find((w) => w.symbol === symbol);
  const inWatchlist = !!watchItem;

  const quotesQuery = useQuotes([symbol], { priority: "high" });
  // Guard against placeholderData from the previously viewed symbol.
  const quote = quotesQuery.data?.data.find((q) => q.symbol.toUpperCase() === symbol);
  const quotesMeta = quotesQuery.data?.meta;

  const ohlcvQuery = useOhlcv(symbol, interval, 200);
  const ohlcvEnv =
    ohlcvQuery.data &&
    ohlcvQuery.data.data.symbol.toUpperCase() === symbol &&
    ohlcvQuery.data.data.interval === interval
      ? ohlcvQuery.data
      : undefined;
  const bars = ohlcvEnv?.data.bars ?? [];

  const indicatorsQuery = useIndicators(symbol, interval, 200);
  const indicators =
    indicatorsQuery.data &&
    indicatorsQuery.data.symbol.toUpperCase() === symbol &&
    indicatorsQuery.data.interval === interval
      ? indicatorsQuery.data
      : undefined;

  const exchange = quote?.exchange ?? watchItem?.exchange ?? null;
  const name = quote?.name ?? watchItem?.name ?? null;
  const trend = trendOf(quote?.changePct);

  const addToWatchlist = async () => {
    setWatchBusy(true);
    try {
      const items = await api.watchlist.add(symbol, quote?.name ?? null, exchange);
      setWatchlist(items);
      toast.success(`Đã thêm ${symbol} vào danh mục`);
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setWatchBusy(false);
    }
  };

  const removeFromWatchlist = async () => {
    setConfirmRemove(false);
    setWatchBusy(true);
    try {
      const items = await api.watchlist.remove(symbol);
      setWatchlist(items);
      toast.success(`Đã xoá ${symbol} khỏi danh mục`);
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setWatchBusy(false);
    }
  };

  const onWatchlistClick = () => {
    if (watchBusy) return;
    if (!inWatchlist) {
      void addToWatchlist();
      return;
    }
    if (!confirmRemove) {
      setConfirmRemove(true);
      window.setTimeout(() => setConfirmRemove((cur) => (cur ? false : cur)), 2600);
      return;
    }
    void removeFromWatchlist();
  };

  const refreshAll = () => {
    void quotesQuery.refetch();
    void ohlcvQuery.refetch();
    void indicatorsQuery.refetch();
  };

  const chartFetching = ready && (ohlcvQuery.isFetching || indicatorsQuery.isFetching);

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Symbol header */}
      <div className="shrink-0 border-b border-border/70 bg-surface/40 px-5 py-3">
        <div className="flex flex-wrap items-center gap-2">
          <SymbolPicker symbol={symbol} onPick={openSymbol} />
          <span className="max-w-[340px] truncate text-[13px] font-semibold text-foreground" title={name ?? undefined}>
            {name ?? "—"}
          </span>
          {exchange ? (
            <Badge variant="outline" className="normal-case">
              {exchange}
            </Badge>
          ) : null}
          {quote?.isIndex ? (
            <Badge variant="outline" className="normal-case">
              Chỉ số
            </Badge>
          ) : null}
          <div className="ml-auto flex items-center gap-2">
            <Button
              variant={inWatchlist && confirmRemove ? "destructive" : "outline"}
              size="sm"
              onClick={onWatchlistClick}
              disabled={watchBusy}
              title={inWatchlist ? (confirmRemove ? "Bấm lần nữa để xoá khỏi danh mục" : "Xoá khỏi danh mục theo dõi") : "Thêm vào danh mục theo dõi"}
            >
              {inWatchlist ? (
                confirmRemove ? (
                  <>
                    <Trash2 className="size-3.5" /> Xác nhận xoá
                  </>
                ) : (
                  <>
                    <Check className="size-3.5" /> Đang theo dõi
                  </>
                )
              ) : (
                <>
                  <Plus className="size-3.5" /> Thêm vào danh mục
                </>
              )}
            </Button>
            <Button variant="outline" size="sm" onClick={refreshAll} disabled={!ready || chartFetching}>
              <RefreshCw className={cn("size-3.5", chartFetching && "animate-spin")} /> Làm mới
            </Button>
          </div>
        </div>

        <div className="mt-2.5 flex flex-wrap items-end gap-x-4 gap-y-1.5">
          <div className="flex items-baseline gap-2.5">
            <span className={cn("num text-[26px] font-semibold leading-none tracking-tight", trendTextClass(trend))}>
              {quote ? fmtPrice(quote.price, quote.isIndex) : "—"}
            </span>
            {quote ? (
              <>
                <span className={cn("num text-[13px] font-medium", trendTextClass(trend))}>{fmtSigned(quote.change, quote.isIndex ? 2 : 0)}</span>
                <span
                  className={cn(
                    "num rounded-md px-1.5 py-0.5 text-xs font-semibold",
                    trend === "up" && "bg-up-soft text-up",
                    trend === "down" && "bg-down-soft text-down",
                    trend === "flat" && "bg-muted text-flat",
                  )}
                >
                  {fmtPct(quote.changePct)}
                </span>
              </>
            ) : null}
          </div>
          <span className="flex items-center gap-2 text-[11px] text-muted-foreground">
            <MetaBadges meta={quotesMeta} />
            {quotesMeta ? (
              <>
                Cập nhật {fmtTime(quotesMeta.fetchedAt)}
                {quotesQuery.isFetching ? <Spinner className="size-3" /> : null}
              </>
            ) : quotesQuery.isError ? (
              <span className="text-down">Không tải được báo giá: {errorMessage(quotesQuery.error)}</span>
            ) : ready ? (
              <span className="inline-flex items-center gap-1.5">
                <Spinner className="size-3" /> Đang tải báo giá…
              </span>
            ) : (
              "Đang chờ sidecar dữ liệu…"
            )}
          </span>
        </div>
      </div>

      {/* Body */}
      <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">
        <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_320px]">
          <div className="min-w-0 space-y-4">
            {/* Chart */}
            <Card>
              <CardHeader className="flex-col items-stretch gap-2.5 sm:flex-row sm:items-start sm:justify-between">
                <div className="min-w-0">
                  <CardTitle>
                    <CandlestickChart className="size-4 text-primary" /> Biểu đồ giá
                    <span className="num text-[11px] font-normal text-muted-foreground">· {symbol}</span>
                  </CardTitle>
                  <p className="mt-1 text-[11px] text-muted-foreground">
                    Nến {interval === "1D" ? "ngày" : "tuần"}, khối lượng và chỉ báo kỹ thuật.
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-1.5 rounded-lg border border-border bg-muted/50 p-0.5" role="group" aria-label="Khung thời gian">
                  {(["1D", "1W"] as const).map((tf) => (
                    <button
                      key={tf}
                      type="button"
                      aria-pressed={interval === tf}
                      onClick={() => setInterval(tf)}
                      className={cn(
                        "num h-6 rounded-md px-2.5 text-[11px] font-semibold transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
                        interval === tf ? "bg-card text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground",
                      )}
                    >
                      {tf === "1D" ? "Ngày" : "Tuần"}
                    </button>
                  ))}
                </div>
              </CardHeader>
              <CardContent className="space-y-2.5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Đường chỉ báo trên biểu đồ">
                    {OVERLAYS.map((o) => (
                      <ToggleChip
                        key={o.key}
                        label={o.label}
                        color={o.color}
                        active={overlays[o.key]}
                        onClick={() => setOverlays((prev) => ({ ...prev, [o.key]: !prev[o.key] }))}
                      />
                    ))}
                  </div>
                  <div className="flex items-center gap-1.5" role="group" aria-label="Bảng chỉ báo phụ">
                    {SUBS.map((s) => (
                      <ToggleChip
                        key={s.key}
                        label={s.label}
                        active={sub[s.key]}
                        onClick={() => setSub((prev) => ({ ...prev, [s.key]: !prev[s.key] }))}
                      />
                    ))}
                  </div>
                </div>

                {!ready ? (
                  sidecar.state === "failed" ? (
                    <EmptyState
                      title="Sidecar dữ liệu gặp lỗi"
                      description={sidecar.error ?? "Không thể tải dữ liệu biểu đồ."}
                      className="py-20"
                      action={
                        <Button size="sm" variant="outline" onClick={() => void api.sidecarRestart()}>
                          Khởi động lại sidecar
                        </Button>
                      }
                    />
                  ) : (
                    <LoadingBlock label="Đang chờ sidecar dữ liệu…" className="h-[560px]" />
                  )
                ) : ohlcvQuery.isError && !ohlcvEnv ? (
                  <ErrorState error={ohlcvQuery.error} onRetry={() => void ohlcvQuery.refetch()} />
                ) : !ohlcvEnv ? (
                  <div className="h-[560px] space-y-3 p-4" aria-label="Đang tải biểu đồ">
                    <div className="flex items-center gap-2 text-xs text-muted-foreground">
                      <Spinner className="size-3.5" /> Đang tải dữ liệu nến…
                    </div>
                    <Skeleton className="h-[440px] rounded-lg" />
                    <Skeleton className="h-16 rounded-lg" />
                  </div>
                ) : bars.length === 0 ? (
                  <EmptyState
                    title="Không có dữ liệu nến"
                    description="Nguồn dữ liệu hiện tại không trả về lịch sử giá cho mã và khung thời gian này."
                    className="py-20"
                  />
                ) : (
                  <PriceChart bars={bars} indicators={indicators ?? null} overlays={overlays} sub={sub} theme={theme} height={560} />
                )}

                <div className="flex flex-wrap items-center justify-between gap-2 text-[10.5px] text-muted-foreground">
                  <span className="flex items-center gap-2">
                    <MetaBadges meta={ohlcvEnv?.meta ?? indicators?.meta} />
                    {ohlcvEnv ? (
                      <>
                        {bars.length} phiên · cập nhật {fmtTime(ohlcvEnv.meta.fetchedAt)}
                        {chartFetching ? <Spinner className="size-3" /> : null}
                      </>
                    ) : null}
                  </span>
                  {indicatorsQuery.isError ? (
                    <span className="text-down">
                      {indicators ? "Không làm mới được chỉ báo: " : "Không tính được chỉ báo: "}
                      {errorMessage(indicatorsQuery.error)}
                    </span>
                  ) : indicatorsQuery.isFetching && ohlcvEnv ? (
                    <span className="inline-flex items-center gap-1.5">
                      <Spinner className="size-3" /> Đang tính chỉ báo…
                    </span>
                  ) : null}
                </div>
                {ohlcvQuery.isError && ohlcvEnv ? (
                  <p className="rounded-lg border border-down/25 bg-down-soft/50 px-3 py-1.5 text-[11px] text-down">
                    Không làm mới được dữ liệu nến: {errorMessage(ohlcvQuery.error)}. Đang hiển thị dữ liệu gần nhất.
                  </p>
                ) : null}
              </CardContent>
            </Card>

            {/* Tabs: indicators / fundamentals / news */}
            <Card>
              <CardContent className="pt-3.5">
                <Tabs defaultValue="indicators">
                  <TabsList>
                    <TabsTrigger value="indicators">Chỉ báo</TabsTrigger>
                    <TabsTrigger value="fundamentals">Cơ bản</TabsTrigger>
                    <TabsTrigger value="news">Tin tức &amp; sự kiện</TabsTrigger>
                  </TabsList>
                  <TabsContent value="indicators" className="mt-3.5">
                    <IndicatorsTab
                      data={indicators}
                      loading={indicatorsQuery.isPending || indicatorsQuery.isFetching}
                      error={indicatorsQuery.error}
                      onRetry={() => void indicatorsQuery.refetch()}
                    />
                  </TabsContent>
                  <TabsContent value="fundamentals" className="mt-3.5">
                    <FundamentalsTab symbol={symbol} />
                  </TabsContent>
                  <TabsContent value="news" className="mt-3.5">
                    <NewsTab symbol={symbol} />
                  </TabsContent>
                </Tabs>
              </CardContent>
            </Card>
          </div>

          {/* Right column */}
          <div className="min-w-0 space-y-4">
            <OrderBookPanel symbol={symbol} />
            <SessionStatsCard quote={quote} />
          </div>
        </div>

        {/* Local template insight + optional local-model rewrite */}
        <div className="mt-4">
          <InsightCard key={symbol} symbol={symbol} />
        </div>

        {/* AI analyst */}
        <div className="mt-4">
          <AiPanel key={symbol} symbol={symbol} />
        </div>
      </div>
    </div>
  );
}
