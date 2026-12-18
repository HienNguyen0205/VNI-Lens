import { AlertTriangle, CandlestickChart, Loader2 } from "lucide-react";
import { useApp, useSidecarReady } from "@/store/app";
import { useAppInit, useGlobalShortcuts, useSidecarReadyInvalidation } from "@/hooks/useAppInit";
import { Sidebar } from "@/components/layout/Sidebar";
import { Topbar } from "@/components/layout/Topbar";
import { DemoBanner } from "@/components/layout/DemoBanner";
import { CommandPalette } from "@/components/CommandPalette";
import { OverviewPage } from "@/views/OverviewPage";
import { WatchlistPage } from "@/views/WatchlistPage";
import { SymbolPage } from "@/views/SymbolPage";
import { SettingsPage } from "@/views/SettingsPage";
import { Button } from "@/components/ui/button";
import { isTauri } from "@/lib/api";

export default function App() {
  useAppInit();
  useSidecarReadyInvalidation();
  useGlobalShortcuts();
  const booted = useApp((s) => s.booted);
  const bootError = useApp((s) => s.bootError);
  const page = useApp((s) => s.page);
  const ready = useSidecarReady();

  if (!booted) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 bg-background text-foreground">
        <div className="grid size-12 place-items-center rounded-2xl bg-gradient-to-br from-primary to-teal-700 text-primary-foreground shadow-xl shadow-primary/20">
          <CandlestickChart className="size-6" />
        </div>
        <div className="flex items-center gap-2 text-sm text-muted-foreground">
          <Loader2 className="size-4 animate-spin" /> Đang khởi động VN Market Copilot…
        </div>
      </div>
    );
  }

  if (bootError) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 bg-background px-6 text-center text-foreground">
        <div className="grid size-11 place-items-center rounded-2xl border border-down/30 bg-down-soft text-down">
          <AlertTriangle className="size-5" />
        </div>
        <h1 className="text-base font-semibold">Không khởi tạo được ứng dụng</h1>
        <p className="max-w-md text-xs leading-relaxed text-muted-foreground">{bootError}</p>
        {!isTauri() ? (
          <p className="max-w-md text-[11px] leading-relaxed text-muted-foreground/80">
            Giao diện đang được mở trực tiếp trong trình duyệt. Hãy chạy ứng dụng desktop bằng <code className="num">npm run tauri dev</code>.
          </p>
        ) : null}
        <Button variant="outline" size="sm" onClick={() => window.location.reload()}>
          Thử lại
        </Button>
      </div>
    );
  }

  return (
    <div className="flex h-full text-foreground">
      <Sidebar />
      <div className="flex min-w-0 flex-1 flex-col">
        <Topbar />
        <DemoBanner />
        <main className="subtle-grid relative min-h-0 flex-1 overflow-hidden" aria-busy={!ready}>
          {page === "overview" ? <OverviewPage /> : null}
          {page === "watchlist" ? <WatchlistPage /> : null}
          {page === "symbol" ? <SymbolPage /> : null}
          {page === "settings" ? <SettingsPage /> : null}
        </main>
      </div>
      <CommandPalette />
    </div>
  );
}
