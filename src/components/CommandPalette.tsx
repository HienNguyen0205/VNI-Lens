import { useEffect, useMemo, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Command } from "cmdk";
import { CandlestickChart, LayoutDashboard, ListPlus, Moon, RefreshCw, Search, Settings, Sparkles, Sun } from "lucide-react";
import { toast } from "sonner";
import { api, errorMessage } from "@/lib/api";
import { useApp } from "@/store/app";
import { useDebounced } from "@/hooks/useDebounced";
import { useSymbolSearch } from "@/hooks/queries";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { cn } from "@/lib/utils";

const itemClass =
  "flex cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-2 text-[13px] text-foreground/90 outline-none data-[selected=true]:bg-accent data-[selected=true]:text-foreground [&_svg]:size-4 [&_svg]:text-muted-foreground";

export function CommandPalette() {
  const open = useApp((s) => s.commandOpen);
  const setOpen = useApp((s) => s.setCommandOpen);
  const navigate = useApp((s) => s.navigate);
  const openSymbol = useApp((s) => s.openSymbol);
  const watchlist = useApp((s) => s.watchlist);
  const symbol = useApp((s) => s.symbol);
  const theme = useApp((s) => s.theme);
  const applyTheme = useApp((s) => s.applyTheme);
  const queryClient = useQueryClient();

  const [query, setQuery] = useState("");
  const debounced = useDebounced(query, 180);
  const search = useSymbolSearch(debounced, open);

  useEffect(() => {
    if (!open) setQuery("");
  }, [open]);

  const close = () => setOpen(false);

  const localPages = useMemo(() => {
    const pages = [
      { id: "page-overview", label: "Tổng quan thị trường", keywords: "tong quan thi truong overview", icon: LayoutDashboard, run: () => navigate("overview") },
      { id: "page-watchlist", label: "Danh mục theo dõi", keywords: "danh muc watchlist", icon: ListPlus, run: () => navigate("watchlist") },
      { id: "page-symbol", label: `Chi tiết mã ${symbol ?? "VCB"}`, keywords: "chi tiet ma symbol chart bieu do", icon: CandlestickChart, run: () => openSymbol(symbol ?? watchlist[0]?.symbol ?? "VCB") },
      { id: "page-settings", label: "Cài đặt", keywords: "cai dat settings khoa api key", icon: Settings, run: () => navigate("settings") },
    ];
    const actions = [
      {
        id: "action-theme",
        label: theme === "dark" ? "Chuyển sang giao diện sáng" : "Chuyển sang giao diện tối",
        keywords: "giao dien theme sang toi light dark",
        icon: theme === "dark" ? Sun : Moon,
        run: () => applyTheme(theme === "dark" ? "light" : "dark"),
      },
      {
        id: "action-refresh",
        label: "Làm mới toàn bộ dữ liệu",
        keywords: "lam moi refresh tai lai du lieu",
        icon: RefreshCw,
        run: () => {
          void queryClient.invalidateQueries();
          toast.success("Đã yêu cầu làm mới dữ liệu");
        },
      },
      {
        id: "action-restart",
        label: "Khởi động lại sidecar dữ liệu",
        keywords: "khoi dong lai sidecar restart",
        icon: Sparkles,
        run: () => {
          api.sidecarRestart().then(
            () => toast.info("Đang khởi động lại sidecar…"),
            (err) => toast.error(errorMessage(err)),
          );
        },
      },
    ];
    const q = query.trim().toLowerCase();
    const match = (label: string, keywords: string) => !q || label.toLowerCase().includes(q) || keywords.includes(q);
    return {
      pages: pages.filter((p) => match(p.label, p.keywords)),
      actions: actions.filter((a) => match(a.label, a.keywords)),
    };
  }, [query, symbol, watchlist, theme, navigate, openSymbol, applyTheme, queryClient]);

  const localSymbols = useMemo(() => {
    const q = query.trim().toLowerCase();
    const seen = new Set<string>();
    const list: { symbol: string; name: string | null; exchange: string | null; source: "watchlist" | "remote" }[] = [];
    for (const item of watchlist) {
      if (!q || item.symbol.toLowerCase().includes(q) || (item.name ?? "").toLowerCase().includes(q)) {
        seen.add(item.symbol.toUpperCase());
        list.push({ symbol: item.symbol.toUpperCase(), name: item.name, exchange: item.exchange, source: "watchlist" });
      }
    }
    if (debounced.trim().length >= 1) {
      for (const r of search.data?.data ?? []) {
        const sym = r.symbol.toUpperCase();
        if (seen.has(sym)) continue;
        seen.add(sym);
        list.push({ symbol: sym, name: r.name, exchange: r.exchange, source: "remote" });
      }
    }
    return list.slice(0, 12);
  }, [watchlist, query, debounced, search.data]);

  const run = (fn: () => void) => {
    close();
    // Defer so the dialog closes cleanly before navigation/state updates.
    window.setTimeout(fn, 0);
  };

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent className="top-[14%] overflow-hidden p-0">
        <DialogTitle className="sr-only">Bảng lệnh nhanh</DialogTitle>
        <Command shouldFilter={false} loop className="flex max-h-[66vh] flex-col">
          <div className="flex items-center gap-2 border-b border-border px-3.5">
            <Search className="size-4 shrink-0 text-muted-foreground" />
            <Command.Input
              value={query}
              onValueChange={setQuery}
              autoFocus
              placeholder="Nhập mã CK (VCB, FPT…), tên trang hoặc hành động…"
              className="h-12 w-full bg-transparent text-sm text-foreground outline-none placeholder:text-muted-foreground/70"
            />
            <kbd className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground">ESC</kbd>
          </div>
          <Command.List className="min-h-0 flex-1 overflow-y-auto p-1.5">
            <Command.Empty className="py-8 text-center text-xs text-muted-foreground">Không tìm thấy kết quả phù hợp.</Command.Empty>

            {localSymbols.length > 0 ? (
              <Command.Group heading="Cổ phiếu" className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:pb-1 [&_[cmdk-group-heading]]:pt-2 [&_[cmdk-group-heading]]:text-[10.5px] [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:uppercase [&_[cmdk-group-heading]]:tracking-wider [&_[cmdk-group-heading]]:text-muted-foreground/80">
                {localSymbols.map((item) => (
                  <Command.Item key={`${item.source}-${item.symbol}`} value={`symbol-${item.source}-${item.symbol}`} onSelect={() => run(() => openSymbol(item.symbol))} className={itemClass}>
                    <CandlestickChart />
                    <span className="num w-14 font-semibold">{item.symbol}</span>
                    <span className="min-w-0 flex-1 truncate text-xs text-muted-foreground">{item.name ?? ""}</span>
                    {item.exchange ? <span className="text-[10.5px] text-muted-foreground/70">{item.exchange}</span> : null}
                    <span className="text-[10px] text-muted-foreground/60">{item.source === "watchlist" ? "Đang theo dõi" : "Kết quả tìm kiếm"}</span>
                  </Command.Item>
                ))}
              </Command.Group>
            ) : null}

            {localPages.pages.length > 0 ? (
              <Command.Group heading="Điều hướng" className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:pb-1 [&_[cmdk-group-heading]]:pt-2 [&_[cmdk-group-heading]]:text-[10.5px] [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:uppercase [&_[cmdk-group-heading]]:tracking-wider [&_[cmdk-group-heading]]:text-muted-foreground/80">
                {localPages.pages.map((p) => (
                  <Command.Item key={p.id} value={p.id} onSelect={() => run(p.run)} className={itemClass}>
                    <p.icon />
                    <span>{p.label}</span>
                  </Command.Item>
                ))}
              </Command.Group>
            ) : null}

            {localPages.actions.length > 0 ? (
              <Command.Group heading="Hành động" className="[&_[cmdk-group-heading]]:px-2 [&_[cmdk-group-heading]]:pb-1 [&_[cmdk-group-heading]]:pt-2 [&_[cmdk-group-heading]]:text-[10.5px] [&_[cmdk-group-heading]]:font-semibold [&_[cmdk-group-heading]]:uppercase [&_[cmdk-group-heading]]:tracking-wider [&_[cmdk-group-heading]]:text-muted-foreground/80">
                {localPages.actions.map((a) => (
                  <Command.Item key={a.id} value={a.id} onSelect={() => run(a.run)} className={itemClass}>
                    <a.icon />
                    <span>{a.label}</span>
                  </Command.Item>
                ))}
              </Command.Group>
            ) : null}
          </Command.List>
          <div className={cn("flex items-center justify-between border-t border-border px-3.5 py-2 text-[10.5px] text-muted-foreground/80")}>
            <span>↑↓ chọn · Enter mở · Esc đóng</span>
            <span>Alt+1…4 chuyển trang nhanh</span>
          </div>
        </Command>
      </DialogContent>
    </Dialog>
  );
}
