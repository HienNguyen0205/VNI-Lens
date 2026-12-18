import { useEffect } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { api, errorMessage, isTauri } from "@/lib/api";
import type { SidecarStatus } from "@/lib/types";
import { useApp } from "@/store/app";

export const DEFAULT_WATCHLIST = ["VCB", "FPT", "HPG", "VNM", "TCB", "MWG"];

/** Load bootstrap state once, subscribe to sidecar status events, and seed a starter watchlist. */
export function useAppInit() {
  const hydrate = useApp((s) => s.hydrate);
  const setBootError = useApp((s) => s.setBootError);
  const setSidecar = useApp((s) => s.setSidecar);
  const setWatchlist = useApp((s) => s.setWatchlist);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;

    (async () => {
      try {
        if (isTauri()) {
          const { listen } = await import("@tauri-apps/api/event");
          const off = await listen<SidecarStatus>("sidecar-status", (event) => {
            if (!disposed) setSidecar(event.payload);
          });
          if (disposed) off();
          else unlisten = off;
        }
        const data = await api.bootstrap();
        if (disposed) return;
        hydrate(data);

        // First launch: give the user something to look at, and remember we did.
        if (data.watchlist.length === 0 && !data.settings.watchlist_seeded) {
          await api.settings.set("watchlist_seeded", "1");
          useApp.getState().setSettingLocal("watchlist_seeded", "1");
          for (const sym of DEFAULT_WATCHLIST) {
            try {
              const items = await api.watchlist.add(sym);
              if (!disposed) setWatchlist(items);
            } catch {
              // A single bad symbol should not abort seeding the rest.
            }
          }
        }
      } catch (err) {
        if (!disposed) setBootError(errorMessage(err));
      }
    })();

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [hydrate, setBootError, setSidecar, setWatchlist]);
}

/** Invalidate cached market data whenever the sidecar becomes ready. */
export function useSidecarReadyInvalidation() {
  const queryClient = useQueryClient();
  const state = useApp((s) => s.sidecar.state);
  useEffect(() => {
    if (state === "ready") {
      void queryClient.invalidateQueries({ queryKey: ["quotes"] });
      void queryClient.invalidateQueries({ queryKey: ["overview"] });
      void queryClient.invalidateQueries({ queryKey: ["ohlcv"] });
      void queryClient.invalidateQueries({ queryKey: ["orderbook"] });
      void queryClient.invalidateQueries({ queryKey: ["financials"] });
      void queryClient.invalidateQueries({ queryKey: ["news"] });
      void queryClient.invalidateQueries({ queryKey: ["indicators"] });
      void queryClient.invalidateQueries({ queryKey: ["ai-status"] });
    }
  }, [state, queryClient]);
}

/** Global keyboard shortcuts: Ctrl/Cmd+K palette, Alt+1..4 pages, Ctrl/Cmd+Shift+T theme. */
export function useGlobalShortcuts() {
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const typing = !!target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable);
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        const s = useApp.getState();
        s.setCommandOpen(!s.commandOpen);
        return;
      }
      if (e.altKey && !typing && ["1", "2", "3", "4"].includes(e.key)) {
        e.preventDefault();
        const s = useApp.getState();
        if (e.key === "1") s.navigate("overview");
        if (e.key === "2") s.navigate("watchlist");
        if (e.key === "3") s.openSymbol(s.symbol ?? s.watchlist[0]?.symbol ?? "VCB");
        if (e.key === "4") s.navigate("settings");
        return;
      }
      if (mod && e.shiftKey && e.key.toLowerCase() === "t") {
        e.preventDefault();
        const s = useApp.getState();
        s.applyTheme(s.theme === "dark" ? "light" : "dark");
        toast.success(s.theme === "dark" ? "Đã chuyển sang giao diện sáng" : "Đã chuyển sang giao diện tối");
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
}
