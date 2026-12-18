import { useEffect, useRef, useState, type DragEvent } from "react";
import { GripVertical, Sparkles, Trash2 } from "lucide-react";
import type { Quote, WatchlistItem } from "@/lib/types";
import { fmtPct, fmtPrice, fmtSigned, fmtVolume, fmtVndCompact, trendOf, trendTextClass } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Sparkline } from "@/components/sparkline";

interface Props {
  item: WatchlistItem;
  quote: Quote | undefined;
  closes: number[] | undefined;
  dragging: boolean;
  dragOver: boolean;
  confirmingDelete: boolean;
  onOpen: () => void;
  onRemove: () => void;
  onAskRemove: () => void;
  onDragStart: (e: DragEvent<HTMLTableRowElement>) => void;
  onDragOver: (e: DragEvent<HTMLTableRowElement>) => void;
  onDrop: (e: DragEvent<HTMLTableRowElement>) => void;
  onDragEnd: () => void;
}

export function WatchlistRow({
  item,
  quote,
  closes,
  dragging,
  dragOver,
  confirmingDelete,
  onOpen,
  onRemove,
  onAskRemove,
  onDragStart,
  onDragOver,
  onDrop,
  onDragEnd,
}: Props) {
  const prevPrice = useRef<number | undefined>(quote?.price);
  const [flash, setFlash] = useState<"up" | "down" | null>(null);

  useEffect(() => {
    if (!quote) return;
    const before = prevPrice.current;
    if (before != null && quote.price !== before) {
      setFlash(quote.price > before ? "up" : "down");
      prevPrice.current = quote.price;
      const timer = window.setTimeout(() => setFlash(null), 900);
      return () => window.clearTimeout(timer);
    }
    prevPrice.current = quote.price;
  }, [quote?.price, quote]);

  const hasQuote = !!quote;
  const trend = trendOf(quote?.changePct);
  const isIndex = quote?.isIndex ?? false;

  return (
    <tr
      draggable
      onDragStart={onDragStart}
      onDragOver={onDragOver}
      onDrop={onDrop}
      onDragEnd={onDragEnd}
      onClick={onOpen}
      className={cn(
        "group cursor-pointer border-b border-border/60 transition-colors last:border-0 hover:bg-accent/40",
        dragging && "opacity-40",
        dragOver && "bg-accent/70",
      )}
      data-symbol={item.symbol}
    >
      <td className="w-7 pl-2 pr-0 text-muted-foreground/40 group-hover:text-muted-foreground" title="Kéo để sắp xếp lại danh mục">
        <GripVertical className="size-3.5 cursor-grab active:cursor-grabbing" />
      </td>
      <td className="py-2 pr-3">
        <div className="flex items-center gap-2">
          <span className="num text-[13px] font-semibold text-foreground">{item.symbol}</span>
          {isIndex ? <span className="rounded border border-border px-1 text-[9px] uppercase text-muted-foreground">Chỉ số</span> : null}
        </div>
        <div className="max-w-[230px] truncate text-[11px] text-muted-foreground" title={quote?.name ?? item.name ?? undefined}>
          {quote?.name ?? item.name ?? "—"}
        </div>
      </td>
      <td className="px-2 py-2 text-right">
        <span
          key={`${item.symbol}-${quote?.price ?? "none"}-${flash ?? ""}`}
          className={cn(
            "num inline-block rounded px-1.5 py-0.5 text-[13px] font-semibold text-foreground",
            flash === "up" && "flash-up text-up",
            flash === "down" && "flash-down text-down",
          )}
        >
          {hasQuote ? fmtPrice(quote?.price, isIndex) : "—"}
        </span>
      </td>
      <td className={cn("num px-2 py-2 text-right text-xs", trendTextClass(trend))}>{hasQuote ? fmtSigned(quote?.change, isIndex ? 2 : 0) : "—"}</td>
      <td className="px-2 py-2 text-right">
        <span className={cn("num inline-flex min-w-[68px] justify-end rounded-md px-1.5 py-0.5 text-xs font-semibold", trend === "up" && "bg-up-soft text-up", trend === "down" && "bg-down-soft text-down", trend === "flat" && "text-flat")}>
          {hasQuote ? fmtPct(quote?.changePct) : "—"}
        </span>
      </td>
      <td className="num px-2 py-2 text-right text-xs text-foreground/85">{hasQuote ? fmtVolume(quote?.volume) : "—"}</td>
      <td className="num hidden px-2 py-2 text-right text-xs text-muted-foreground xl:table-cell">{hasQuote ? fmtVndCompact(quote?.value) : "—"}</td>
      <td className="px-2 py-2 text-center">
        <Sparkline closes={closes} />
      </td>
      <td className="w-[92px] py-2 pl-2 pr-3 text-right">
        <div className="flex items-center justify-end gap-1 opacity-70 transition-opacity group-hover:opacity-100">
          <button
            type="button"
            title="Phân tích bằng AI"
            aria-label={`Phân tích ${item.symbol} bằng AI`}
            className="rounded-md p-1.5 text-muted-foreground hover:bg-accent hover:text-primary outline-none focus-visible:ring-2 focus-visible:ring-ring"
            onClick={(e) => {
              e.stopPropagation();
              onOpen();
            }}
          >
            <Sparkles className="size-3.5" />
          </button>
          <button
            type="button"
            title={confirmingDelete ? "Bấm lần nữa để xoá" : "Xoá khỏi danh mục"}
            aria-label={confirmingDelete ? `Xác nhận xoá ${item.symbol}` : `Xoá ${item.symbol} khỏi danh mục`}
            className={cn(
              "rounded-md p-1.5 outline-none focus-visible:ring-2 focus-visible:ring-ring",
              confirmingDelete ? "bg-down-soft text-down" : "text-muted-foreground hover:bg-down-soft hover:text-down",
            )}
            onClick={(e) => {
              e.stopPropagation();
              if (confirmingDelete) onRemove();
              else onAskRemove();
            }}
          >
            <Trash2 className="size-3.5" />
          </button>
        </div>
      </td>
    </tr>
  );
}
