import { Moon, Search, Sun } from "lucide-react";
import { useApp } from "@/store/app";
import { api } from "@/lib/api";
import { SidecarPill } from "./SidecarPill";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";

const TITLES: Record<string, { title: string; subtitle: string }> = {
  overview: { title: "Tổng quan thị trường", subtitle: "Chỉ số, độ rộng, thanh khoản, khối ngoại và ngành" },
  watchlist: { title: "Danh mục theo dõi", subtitle: "Giá realtime, biến động, khối lượng và sparkline" },
  symbol: { title: "Chi tiết mã", subtitle: "Nến, chỉ báo kỹ thuật, sổ lệnh, cơ bản, tin tức và AI" },
  settings: { title: "Cài đặt", subtitle: "Nguồn dữ liệu, khoá API, giao diện và ngân sách AI" },
};

export function Topbar() {
  const page = useApp((s) => s.page);
  const symbol = useApp((s) => s.symbol);
  const theme = useApp((s) => s.theme);
  const refreshSec = useApp((s) => s.settings.refresh_sec ?? "10");
  const applyTheme = useApp((s) => s.applyTheme);
  const setCommandOpen = useApp((s) => s.setCommandOpen);
  const setSettingLocal = useApp((s) => s.setSettingLocal);

  const info = TITLES[page] ?? TITLES.overview;

  const changeRefresh = async (value: string) => {
    setSettingLocal("refresh_sec", value);
    try {
      await api.settings.set("refresh_sec", value);
    } catch {
      // non-critical: polling cadence still applies for this session
    }
  };

  return (
    <header className="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-border bg-surface/80 px-5 backdrop-blur">
      <div className="min-w-0">
        <div className="flex items-baseline gap-2">
          <h1 className="truncate text-[15px] font-semibold tracking-tight text-foreground">
            {info.title}
            {page === "symbol" && symbol ? <span className="num ml-2 text-primary">{symbol}</span> : null}
          </h1>
        </div>
        <p className="truncate text-[11px] text-muted-foreground">{info.subtitle}</p>
      </div>

      <div className="flex shrink-0 items-center gap-2">
        <button
          type="button"
          onClick={() => setCommandOpen(true)}
          className="flex h-8 w-56 items-center justify-between gap-2 rounded-lg border border-border bg-card px-2.5 text-xs text-muted-foreground transition-colors hover:border-border-strong hover:text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
        >
          <span className="flex items-center gap-1.5">
            <Search className="size-3.5" /> Tìm mã, trang, hành động…
          </span>
          <kbd className="rounded border border-border bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground">Ctrl K</kbd>
        </button>

        <label className="flex h-8 items-center gap-1.5 rounded-lg border border-border bg-card px-2 text-xs text-muted-foreground" title="Chu kỳ tự làm mới giá (giây)">
          <span className="hidden xl:inline">Làm mới</span>
          <select
            value={["5", "10", "15", "30", "60"].includes(refreshSec) ? refreshSec : "10"}
            onChange={(e) => void changeRefresh(e.target.value)}
            className="h-7 rounded-md border border-border bg-card px-1.5 text-xs text-foreground outline-none focus-visible:ring-2 focus-visible:ring-ring"
            aria-label="Chu kỳ làm mới dữ liệu"
          >
            <option value="5">5 giây</option>
            <option value="10">10 giây</option>
            <option value="15">15 giây</option>
            <option value="30">30 giây</option>
            <option value="60">60 giây</option>
          </select>
        </label>

        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="outline" size="icon" onClick={() => applyTheme(theme === "dark" ? "light" : "dark")} aria-label="Đổi giao diện sáng/tối">
              {theme === "dark" ? <Sun className="size-4" /> : <Moon className="size-4" />}
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom">Giao diện {theme === "dark" ? "tối" : "sáng"} · Ctrl+Shift+T</TooltipContent>
        </Tooltip>

        <SidecarPill />
      </div>
    </header>
  );
}
