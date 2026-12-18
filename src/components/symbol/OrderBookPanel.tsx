import { useOrderBook } from "@/hooks/queries";
import { api, errorMessage } from "@/lib/api";
import type { OrderBook } from "@/lib/types";
import { fmtPrice, fmtVolume } from "@/lib/format";
import { useApp, useSidecarReady } from "@/store/app";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { EmptyState, ErrorState, Skeleton, Spinner } from "@/components/ui/states";
import { cn } from "@/lib/utils";

function BookView({ book }: { book: OrderBook }) {
  const maxBid = Math.max(1, ...book.bids.map((l) => l.volume));
  const maxAsk = Math.max(1, ...book.asks.map((l) => l.volume));
  const total = book.totalBidVolume + book.totalAskVolume;
  const bidPct = total > 0 ? (book.totalBidVolume / total) * 100 : 50;

  return (
    <>
      <div className="grid grid-cols-2 gap-2">
        <div>
          <div className="mb-1 flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider">
            <span className="text-up">Mua</span>
            <span className="text-muted-foreground">KL</span>
          </div>
          <div className="space-y-0.5">
            {book.bids.map((level, i) => (
              <div key={i} className="relative flex items-center justify-between overflow-hidden rounded px-1.5 py-[3px] text-[11px]">
                <span className="absolute inset-y-0 left-0 bg-up-soft" style={{ width: `${(level.volume / maxBid) * 100}%` }} />
                <span className="num relative font-medium text-up">{fmtPrice(level.price)}</span>
                <span className="num relative text-foreground/80">{fmtVolume(level.volume)}</span>
              </div>
            ))}
          </div>
        </div>
        <div>
          <div className="mb-1 flex items-center justify-between text-[10px] font-semibold uppercase tracking-wider">
            <span className="text-down">Bán</span>
            <span className="text-muted-foreground">KL</span>
          </div>
          <div className="space-y-0.5">
            {book.asks.map((level, i) => (
              <div key={i} className="relative flex items-center justify-between overflow-hidden rounded px-1.5 py-[3px] text-[11px]">
                <span className="absolute inset-y-0 right-0 bg-down-soft" style={{ width: `${(level.volume / maxAsk) * 100}%` }} />
                <span className="num relative font-medium text-down">{fmtPrice(level.price)}</span>
                <span className="num relative text-foreground/80">{fmtVolume(level.volume)}</span>
              </div>
            ))}
          </div>
        </div>
      </div>
      <div className="border-t border-border/70 pt-2">
        <div className="flex h-1.5 overflow-hidden rounded-full bg-muted">
          <div className="bg-up/80" style={{ width: `${bidPct}%` }} />
          <div className="bg-down/80" style={{ width: `${100 - bidPct}%` }} />
        </div>
        <div className="mt-1.5 flex items-center justify-between text-[10.5px]">
          <span className="num text-up">Mua {fmtVolume(book.totalBidVolume)}</span>
          <span className={cn("text-muted-foreground", bidPct > 60 && "text-up", bidPct < 40 && "text-down")}>
            {bidPct >= 50 ? "Bên mua ưu thế" : "Bên bán ưu thế"} · {bidPct.toFixed(0)}%
          </span>
          <span className="num text-down">Bán {fmtVolume(book.totalAskVolume)}</span>
        </div>
      </div>
    </>
  );
}

export function OrderBookPanel({ symbol }: { symbol: string }) {
  const ready = useSidecarReady();
  const sidecar = useApp((s) => s.sidecar);
  const query = useOrderBook(symbol);
  // placeholderData can briefly hold the previously viewed symbol's book.
  const rawBook = query.data?.data;
  const book = rawBook && rawBook.symbol.toUpperCase() === symbol ? rawBook : undefined;

  return (
    <Card>
      <CardHeader>
        <CardTitle>Sổ lệnh</CardTitle>
        <span className="text-[10.5px] text-muted-foreground">Tự động làm mới</span>
      </CardHeader>
      <CardContent className="space-y-2.5">
        {!ready ? (
          sidecar.state === "failed" ? (
            <div className="flex flex-col items-center gap-2 py-4 text-center">
              <p className="text-xs text-down">{sidecar.error ?? "Sidecar dữ liệu không khả dụng."}</p>
              <Button size="sm" variant="outline" onClick={() => void api.sidecarRestart()}>
                Khởi động lại sidecar
              </Button>
            </div>
          ) : (
            <div className="flex items-center justify-center gap-2 py-8 text-xs text-muted-foreground">
              <Spinner className="size-3.5" /> Đang chờ sidecar dữ liệu…
            </div>
          )
        ) : query.isError && !book ? (
          <ErrorState compact error={query.error} onRetry={() => void query.refetch()} />
        ) : query.isPending && !book ? (
          <div className="space-y-1.5">
            {Array.from({ length: 5 }).map((_, i) => (
              <Skeleton key={i} className="h-4" />
            ))}
          </div>
        ) : !book || (book.bids.length === 0 && book.asks.length === 0) ? (
          <EmptyState title="Chưa có sổ lệnh" description="Nguồn dữ liệu hiện tại không trả về sổ lệnh cho mã này." className="py-6" />
        ) : (
          <>
            {query.isError ? (
              <p className="text-[10.5px] text-down">Không làm mới được sổ lệnh: {errorMessage(query.error)}. Đang hiển thị dữ liệu gần nhất.</p>
            ) : null}
            <BookView book={book} />
          </>
        )}
      </CardContent>
    </Card>
  );
}
