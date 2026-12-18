import { CandlestickChart, LayoutDashboard, ListPlus, Settings, Sparkles } from "lucide-react";
import { useApp, type Page } from "@/store/app";
import { cn } from "@/lib/utils";

const NAV: { page: Page; label: string; icon: React.ComponentType<{ className?: string }>; hint: string }[] = [
  { page: "overview", label: "Tổng quan thị trường", icon: LayoutDashboard, hint: "Alt+1" },
  { page: "watchlist", label: "Danh mục theo dõi", icon: ListPlus, hint: "Alt+2" },
  { page: "symbol", label: "Chi tiết mã", icon: CandlestickChart, hint: "Alt+3" },
  { page: "settings", label: "Cài đặt", icon: Settings, hint: "Alt+4" },
];

export function Sidebar() {
  const page = useApp((s) => s.page);
  const symbol = useApp((s) => s.symbol);
  const watchlist = useApp((s) => s.watchlist);
  const navigate = useApp((s) => s.navigate);
  const openSymbol = useApp((s) => s.openSymbol);

  const go = (target: Page) => {
    if (target === "symbol") openSymbol(symbol ?? watchlist[0]?.symbol ?? "VCB");
    else navigate(target);
  };

  return (
    <aside className="flex w-[228px] shrink-0 flex-col border-r border-border bg-surface">
      <div className="flex items-center gap-2.5 px-4 pb-4 pt-4">
        <div className="grid size-9 place-items-center rounded-xl bg-gradient-to-br from-primary to-teal-700 text-primary-foreground shadow-lg shadow-primary/20">
          <CandlestickChart className="size-5" />
        </div>
        <div className="leading-tight">
          <p className="text-[13px] font-semibold tracking-tight text-foreground">VN Market Copilot</p>
          <p className="text-[10.5px] text-muted-foreground">Chứng khoán Việt Nam · AI</p>
        </div>
      </div>

      <nav className="mt-1 space-y-0.5 px-2.5" aria-label="Điều hướng chính">
        {NAV.map((item) => {
          const active = page === item.page;
          const Icon = item.icon;
          return (
            <button
              key={item.page}
              type="button"
              onClick={() => go(item.page)}
              aria-current={active ? "page" : undefined}
              className={cn(
                "group flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-left text-[13px] font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring",
                active ? "bg-accent text-foreground shadow-sm" : "text-muted-foreground hover:bg-accent/50 hover:text-foreground",
              )}
            >
              <Icon className={cn("size-4 shrink-0", active ? "text-primary" : "text-muted-foreground group-hover:text-foreground")} />
              <span className="flex-1 truncate">{item.label}</span>
              <kbd className="hidden text-[10px] text-muted-foreground/60 group-hover:inline">{item.hint}</kbd>
            </button>
          );
        })}
      </nav>

      <div className="mt-5 flex min-h-0 flex-1 flex-col px-2.5">
        <div className="flex items-center justify-between px-2 pb-1.5">
          <span className="text-[10.5px] font-semibold uppercase tracking-wider text-muted-foreground/80">Theo dõi nhanh</span>
          <span className="num text-[10px] text-muted-foreground/60">{watchlist.length}</span>
        </div>
        <div className="min-h-0 flex-1 space-y-0.5 overflow-y-auto pr-0.5">
          {watchlist.length === 0 ? (
            <p className="px-2 py-2 text-[11px] leading-relaxed text-muted-foreground/80">Thêm mã vào danh mục để truy cập nhanh.</p>
          ) : (
            watchlist.map((item) => (
              <button
                key={item.symbol}
                type="button"
                onClick={() => openSymbol(item.symbol)}
                className={cn(
                  "flex w-full items-center justify-between gap-2 rounded-md px-2 py-1.5 text-left text-xs transition-colors hover:bg-accent/60",
                  page === "symbol" && symbol === item.symbol ? "bg-accent text-foreground" : "text-muted-foreground",
                )}
              >
                <span className="num font-semibold text-foreground/90">{item.symbol}</span>
                <span className="truncate text-[10.5px] text-muted-foreground/80">{item.exchange ?? ""}</span>
              </button>
            ))
          )}
        </div>
      </div>

      <div className="border-t border-border px-4 py-3">
        <div className="flex items-start gap-2 text-[10.5px] leading-snug text-muted-foreground/80">
          <Sparkles className="mt-0.5 size-3.5 shrink-0 text-primary/80" />
          <span>Thông tin chỉ mang tính tham khảo, không phải khuyến nghị đầu tư.</span>
        </div>
      </div>
    </aside>
  );
}
