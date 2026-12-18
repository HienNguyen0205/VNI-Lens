import { useMemo, useRef, useState, type DragEvent, type FormEvent } from "react";
import { ListPlus, Plus, RefreshCw, Search, X } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import type { Quote, WatchlistItem } from "@/lib/types";
import { fmtDateTime, fmtVndCompact } from "@/lib/format";
import { useApp, useSidecarReady } from "@/store/app";
import { useDebounced } from "@/hooks/useDebounced";
import { useQuotes, useSparklines, useSymbolSearch } from "@/hooks/queries";
import { Button } from "@/components/ui/button";
import { MetaBadges, EmptyState, ErrorState, LoadingBlock, Spinner } from "@/components/ui/states";
import { WatchlistRow } from "@/components/watchlist/WatchlistRow";
import { cn } from "@/lib/utils";

export function WatchlistPage() {
  const watchlist = useApp((s) => s.watchlist);
  const setWatchlist = useApp((s) => s.setWatchlist);
  const openSymbol = useApp((s) => s.openSymbol);
  const sidecar = useApp((s) => s.sidecar);
  const ready = useSidecarReady();

  const symbols = useMemo(() => watchlist.map((w) => w.symbol), [watchlist]);
  const quotesQuery = useQuotes(symbols);
  const sparklines = useSparklines(symbols);

  const quoteMap = useMemo(() => {
    const map = new Map<string, Quote>();
    for (const q of quotesQuery.data?.data ?? []) map.set(q.symbol.toUpperCase(), q);
    return map;
  }, [quotesQuery.data]);

  const stats = useMemo(() => {
    let up = 0;
    let down = 0;
    let flat = 0;
    let value = 0;
    let hasValue = false;
    for (const item of watchlist) {
      const q = quoteMap.get(item.symbol);
      if (!q) continue;
      if (q.changePct > 0) up += 1;
      else if (q.changePct < 0) down += 1;
      else flat += 1;
      if (q.value != null) {
        value += q.value;
        hasValue = true;
      }
    }
    return { up, down, flat, value: hasValue ? value : null };
  }, [watchlist, quoteMap]);

  // ---- add symbol
  const [input, setInput] = useState("");
  const [focused, setFocused] = useState(false);
  const [adding, setAdding] = useState(false);
  const debounced = useDebounced(input, 180);
  const searchQuery = useSymbolSearch(debounced, focused && input.trim().length > 0);
  const suggestions = useMemo(() => {
    const q = input.trim().toUpperCase();
    if (!q) return [];
    return (searchQuery.data?.data ?? []).filter((r) => !symbols.includes(r.symbol.toUpperCase())).slice(0, 7);
  }, [searchQuery.data, input, symbols]);

  const addSymbol = async (rawSymbol: string, name?: string | null, exchange?: string | null) => {
    const sym = rawSymbol.trim().toUpperCase();
    if (!sym || !/^[A-Z0-9]{1,16}$/.test(sym)) {
      toast.error("Mã không hợp lệ. Chỉ dùng chữ và số, tối đa 16 ký tự.");
      return;
    }
    if (symbols.includes(sym)) {
      toast.info(`${sym} đã có trong danh mục`);
      return;
    }
    setAdding(true);
    try {
      // Validate with the provider first so the realtime quote batch cannot be poisoned.
      const res = await api.quotes([sym]);
      const q = res.data[0];
      const items = await api.watchlist.add(sym, name ?? q?.name ?? null, exchange ?? q?.exchange ?? null);
      setWatchlist(items);
      setInput("");
      setFocused(false);
      toast.success(`Đã thêm ${sym} vào danh mục`);
    } catch (err) {
      toast.error(errorMessage(err));
    } finally {
      setAdding(false);
    }
  };

  const onSubmit = (e: FormEvent) => {
    e.preventDefault();
    if (!adding) void addSymbol(input);
  };

  // ---- drag reorder
  const dragSymbol = useRef<string | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [dragOver, setDragOver] = useState<string | null>(null);

  const reorder = async (from: string, to: string) => {
    if (from === to) return;
    const next = [...watchlist];
    const fromIdx = next.findIndex((w) => w.symbol === from);
    const toIdx = next.findIndex((w) => w.symbol === to);
    if (fromIdx < 0 || toIdx < 0) return;
    const [moved] = next.splice(fromIdx, 1);
    next.splice(toIdx, 0, moved);
    const optimistic: WatchlistItem[] = next.map((w, i) => ({ ...w, sortOrder: i }));
    setWatchlist(optimistic);
    try {
      const saved = await api.watchlist.reorder(optimistic.map((w) => w.symbol));
      setWatchlist(saved);
    } catch (err) {
      setWatchlist(watchlist);
      toast.error(errorMessage(err));
    }
  };

  const onDragStart = (e: DragEvent<HTMLTableRowElement>, sym: string) => {
    dragSymbol.current = sym;
    setDragging(sym);
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", sym);
  };
  const onDragOver = (e: DragEvent<HTMLTableRowElement>, sym: string) => {
    if (!dragSymbol.current) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = "move";
    if (dragOver !== sym) setDragOver(sym);
  };
  const onDrop = (e: DragEvent<HTMLTableRowElement>, sym: string) => {
    e.preventDefault();
    const from = dragSymbol.current;
    dragSymbol.current = null;
    setDragging(null);
    setDragOver(null);
    if (from) void reorder(from, sym);
  };
  const onDragEnd = () => {
    dragSymbol.current = null;
    setDragging(null);
    setDragOver(null);
  };

  // ---- remove with two-click confirmation
  const [confirmRemove, setConfirmRemove] = useState<string | null>(null);
  const removeSymbol = async (sym: string) => {
    setConfirmRemove(null);
    try {
      const items = await api.watchlist.remove(sym);
      setWatchlist(items);
      toast.success(`Đã xoá ${sym} khỏi danh mục`);
    } catch (err) {
      toast.error(errorMessage(err));
    }
  };

  const manualRefresh = () => {
    void quotesQuery.refetch();
    void sparklines.refetch();
  };

  const meta = quotesQuery.data?.meta;
  const firstLoad = quotesQuery.isPending && quotesQuery.fetchStatus !== "idle";
  const showSkeleton = watchlist.length > 0 && firstLoad && !quotesQuery.data;

  return (
    <div className="flex h-full min-h-0 flex-col">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center justify-between gap-3 px-5 pt-4">
        <div className="flex flex-wrap items-center gap-2">
          <StatChip label="Tăng" value={stats.up} tone="up" />
          <StatChip label="Giảm" value={stats.down} tone="down" />
          <StatChip label="Đứng giá" value={stats.flat} tone="flat" />
          {stats.value != null ? <StatChip label="Giá trị khớp" value={fmtVndCompact(stats.value)} tone="plain" /> : null}
        </div>

        <div className="flex items-center gap-2">
          {meta ? (
            <span className="hidden items-center gap-2 text-[11px] text-muted-foreground md:flex">
              <MetaBadges meta={meta} />
              Cập nhật {fmtDateTime(meta.fetchedAt)}
              {quotesQuery.isFetching ? <Spinner className="size-3" /> : null}
            </span>
          ) : null}
          <Button variant="outline" size="sm" onClick={manualRefresh} disabled={!ready || quotesQuery.isFetching}>
            <RefreshCw className={cn("size-3.5", quotesQuery.isFetching && "animate-spin")} /> Làm mới
          </Button>
        </div>
      </div>

      {/* Add symbol */}
      <div className="px-5 pb-3 pt-3">
        <form onSubmit={onSubmit} className="relative flex max-w-xl items-center gap-2">
          <div className="relative flex-1">
            <Search className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <input
              value={input}
              onChange={(e) => setInput(e.target.value.toUpperCase())}
              onFocus={() => setFocused(true)}
              onBlur={() => window.setTimeout(() => setFocused(false), 150)}
              placeholder="Thêm mã vào danh mục: VCB, FPT, HPG…"
              className="num h-9 w-full rounded-lg border border-border bg-card pl-8 pr-8 text-[13px] text-foreground outline-none placeholder:font-sans placeholder:text-muted-foreground/70 focus:border-primary/60 focus:ring-2 focus:ring-ring"
              aria-label="Thêm mã vào danh mục"
              disabled={!ready}
            />
            {input ? (
              <button
                type="button"
                onClick={() => setInput("")}
                className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-muted-foreground hover:text-foreground"
                aria-label="Xoá ô nhập"
              >
                <X className="size-3.5" />
              </button>
            ) : null}
            {focused && input.trim().length > 0 ? (
              <div className="absolute left-0 right-0 top-[calc(100%+4px)] z-30 overflow-hidden rounded-xl border border-border-strong bg-card shadow-xl">
                {searchQuery.isFetching && suggestions.length === 0 ? (
                  <div className="flex items-center gap-2 px-3 py-2.5 text-xs text-muted-foreground">
                    <Spinner className="size-3.5" /> Đang tìm mã…
                  </div>
                ) : suggestions.length > 0 ? (
                  suggestions.map((s) => (
                    <button
                      key={s.symbol}
                      type="button"
                      onMouseDown={(e) => {
                        e.preventDefault();
                        void addSymbol(s.symbol, s.name, s.exchange);
                      }}
                      className="flex w-full items-center gap-2.5 px-3 py-2 text-left text-xs transition-colors hover:bg-accent"
                    >
                      <span className="num w-16 font-semibold text-foreground">{s.symbol}</span>
                      <span className="min-w-0 flex-1 truncate text-muted-foreground">{s.name}</span>
                      <span className="text-[10.5px] text-muted-foreground/70">{s.exchange ?? ""}</span>
                    </button>
                  ))
                ) : (
                  <div className="px-3 py-2.5 text-xs text-muted-foreground">
                    Không có gợi ý. Nhấn Enter để thêm mã <span className="num font-semibold text-foreground">{input.trim()}</span>.
                  </div>
                )}
              </div>
            ) : null}
          </div>
          <Button type="submit" size="sm" disabled={!ready || adding || input.trim().length === 0}>
            {adding ? <Spinner className="size-3.5" /> : <Plus className="size-3.5" />} Thêm mã
          </Button>
        </form>
      </div>

      {/* Table */}
      <div className="min-h-0 flex-1 overflow-auto px-5 pb-5">
        <div className="panel overflow-hidden">
          {sidecar.state !== "ready" && watchlist.length === 0 ? (
            <EmptyState
              title="Đang chờ sidecar dữ liệu"
              description={sidecar.error ?? (sidecar.state === "failed" ? "Sidecar không khởi động được." : "Sidecar đang khởi động. Danh mục sẽ hiển thị ngay khi sẵn sàng.")}
              icon={sidecar.state === "failed" ? undefined : <Spinner className="size-5" />}
              action={sidecar.state === "failed" ? <Button size="sm" variant="outline" onClick={() => void api.sidecarRestart()}>Khởi động lại sidecar</Button> : undefined}
            />
          ) : watchlist.length === 0 ? (
            <EmptyState
              icon={<ListPlus className="size-5" />}
              title="Danh mục theo dõi trống"
              description="Thêm mã cổ phiếu ở ô phía trên (ví dụ VCB, FPT, HPG…) để theo dõi giá realtime, biến động và sparkline."
            />
          ) : quotesQuery.isError && !quotesQuery.data ? (
            <ErrorState error={quotesQuery.error} onRetry={() => void quotesQuery.refetch()} />
          ) : showSkeleton ? (
            <LoadingBlock label="Đang tải bảng giá…" />
          ) : (
            <table className="w-full border-collapse text-left">
              <thead className="sticky top-0 z-10 bg-card-2/95 backdrop-blur">
                <tr className="border-b border-border text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground">
                  <th className="w-7" />
                  <th className="py-2 pr-3 font-semibold">Mã</th>
                  <th className="px-2 py-2 text-right font-semibold">Giá</th>
                  <th className="px-2 py-2 text-right font-semibold">Thay đổi</th>
                  <th className="px-2 py-2 text-right font-semibold">%</th>
                  <th className="px-2 py-2 text-right font-semibold">Khối lượng</th>
                  <th className="hidden px-2 py-2 text-right font-semibold xl:table-cell">Giá trị</th>
                  <th className="px-2 py-2 text-center font-semibold">30 phiên</th>
                  <th className="w-[92px] py-2 pr-3" />
                </tr>
              </thead>
              <tbody>
                {watchlist.map((item) => (
                  <WatchlistRow
                    key={item.symbol}
                    item={item}
                    quote={quoteMap.get(item.symbol)}
                    closes={sparklines.data?.[item.symbol]}
                    dragging={dragging === item.symbol}
                    dragOver={dragOver === item.symbol}
                    confirmingDelete={confirmRemove === item.symbol}
                    onOpen={() => openSymbol(item.symbol)}
                    onAskRemove={() => {
                      setConfirmRemove(item.symbol);
                      window.setTimeout(() => setConfirmRemove((cur) => (cur === item.symbol ? null : cur)), 2600);
                    }}
                    onRemove={() => void removeSymbol(item.symbol)}
                    onDragStart={(e) => onDragStart(e, item.symbol)}
                    onDragOver={(e) => onDragOver(e, item.symbol)}
                    onDrop={(e) => onDrop(e, item.symbol)}
                    onDragEnd={onDragEnd}
                  />
                ))}
              </tbody>
            </table>
          )}
          {quotesQuery.isError && quotesQuery.data ? (
            <div className="border-t border-border bg-down-soft/40 px-4 py-2 text-[11px] text-down">
              Không cập nhật được giá mới: {errorMessage(quotesQuery.error)}. Đang hiển thị dữ liệu gần nhất.
            </div>
          ) : null}
        </div>
        <p className="mt-2 px-1 text-[11px] text-muted-foreground/70">
          Kéo thả dòng để sắp xếp danh mục. Nhấp vào mã để mở chi tiết, biểu đồ kỹ thuật và phân tích AI. {quotesQuery.isError ? "" : ""}
        </p>
      </div>
    </div>
  );
}

function StatChip({ label, value, tone }: { label: string; value: number | string; tone: "up" | "down" | "flat" | "plain" }) {
  return (
    <div
      className={cn(
        "flex h-8 items-center gap-2 rounded-lg border border-border bg-card px-2.5 text-xs",
        tone === "up" && "border-up/20",
        tone === "down" && "border-down/20",
      )}
    >
      <span
        className={cn(
          "size-1.5 rounded-full",
          tone === "up" && "bg-up",
          tone === "down" && "bg-down",
          tone === "flat" && "bg-flat",
          tone === "plain" && "bg-primary",
        )}
      />
      <span className="text-muted-foreground">{label}</span>
      <span className={cn("num font-semibold", tone === "up" ? "text-up" : tone === "down" ? "text-down" : "text-foreground")}>{value}</span>
    </div>
  );
}
