import { create } from "zustand";
import { api } from "@/lib/api";
import type { AiChatMessage, AiStatus, SidecarStatus, SourceKeyStatus, WatchlistItem } from "@/lib/types";

export type Page = "overview" | "watchlist" | "symbol" | "settings";
export type Theme = "dark" | "light";

export interface ChatEntry {
  role: "user" | "assistant";
  content: string;
  toolCalls?: AiChatMessage["toolCalls"];
  meta?: { model: string; costUsd: number } | null;
  isError?: boolean;
}

interface AppStore {
  booted: boolean;
  bootError: string | null;
  version: string;
  sidecar: SidecarStatus;
  watchlist: WatchlistItem[];
  settings: Record<string, string>;
  keys: SourceKeyStatus[];
  aiStatus: AiStatus | null;
  theme: Theme;
  page: Page;
  symbol: string | null;
  commandOpen: boolean;
  /** Symbol chat transcripts kept in memory per symbol ("" = general market chat). */
  chats: Record<string, ChatEntry[]>;

  hydrate: (data: {
    version: string;
    sidecar: SidecarStatus;
    watchlist: WatchlistItem[];
    settings: Record<string, string>;
    keys: SourceKeyStatus[];
  }) => void;
  setBootError: (message: string | null) => void;
  setSidecar: (status: SidecarStatus) => void;
  setWatchlist: (items: WatchlistItem[]) => void;
  setSettingLocal: (key: string, value: string) => void;
  setKeys: (keys: SourceKeyStatus[]) => void;
  setAiStatus: (status: AiStatus | null) => void;
  applyTheme: (theme: Theme, persist?: boolean) => void;
  navigate: (page: Page, symbol?: string | null) => void;
  openSymbol: (symbol: string) => void;
  setCommandOpen: (open: boolean) => void;
  setChat: (symbol: string, updater: (prev: ChatEntry[]) => ChatEntry[]) => void;
}

const initialSidecar: SidecarStatus = {
  state: "starting",
  attempt: 0,
  demo: true,
  port: null,
  health: null,
  error: null,
  updatedAt: new Date().toISOString(),
};

function readInitialTheme(): Theme {
  try {
    return localStorage.getItem("vni-theme") === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

function applyThemeToDocument(theme: Theme) {
  if (typeof document !== "undefined") {
    document.documentElement.dataset.theme = theme;
  }
  try {
    localStorage.setItem("vni-theme", theme);
  } catch {
    // storage may be unavailable; theme still applies for this session
  }
}

export const useApp = create<AppStore>((set, get) => ({
  booted: false,
  bootError: null,
  version: "",
  sidecar: initialSidecar,
  watchlist: [],
  settings: {},
  keys: [],
  aiStatus: null,
  theme: readInitialTheme(),
  page: "overview",
  symbol: null,
  commandOpen: false,
  chats: {},

  hydrate: (data) => {
    const storedTheme = data.settings.theme === "light" || data.settings.theme === "dark" ? data.settings.theme : null;
    let localTheme: Theme | null = null;
    try {
      const raw = localStorage.getItem("vni-theme");
      if (raw === "light" || raw === "dark") localTheme = raw;
    } catch {
      // ignore
    }
    const theme: Theme = storedTheme ?? localTheme ?? get().theme;
    applyThemeToDocument(theme);
    set({
      booted: true,
      bootError: null,
      version: data.version,
      sidecar: data.sidecar,
      watchlist: data.watchlist,
      settings: data.settings,
      keys: data.keys,
      theme,
    });
  },

  setBootError: (message) => set({ bootError: message, booted: true }),
  setSidecar: (status) => set({ sidecar: status }),
  setWatchlist: (items) => set({ watchlist: items }),
  setSettingLocal: (key, value) => set((s) => ({ settings: { ...s.settings, [key]: value } })),
  setKeys: (keys) => set({ keys }),
  setAiStatus: (aiStatus) => set({ aiStatus }),

  applyTheme: (theme, persist = true) => {
    applyThemeToDocument(theme);
    set((s) => ({ theme, settings: { ...s.settings, theme } }));
    if (persist) {
      api.settings.set("theme", theme).catch(() => undefined);
    }
  },

  navigate: (page, symbol) =>
    set((s) => ({
      page,
      symbol: page === "symbol" ? (symbol ?? s.symbol ?? "VCB").toUpperCase() : s.symbol,
    })),

  openSymbol: (symbol) => set({ page: "symbol", symbol: symbol.trim().toUpperCase() }),
  setCommandOpen: (commandOpen) => set({ commandOpen }),
  setChat: (symbol, updater) => set((s) => ({ chats: { ...s.chats, [symbol]: updater(s.chats[symbol] ?? []) } })),
}));

/** True when the sidecar is ready to serve requests. */
export function useSidecarReady(): boolean {
  return useApp((s) => s.sidecar.state === "ready");
}

/** Refresh cadence in ms from settings (default 10s, minimum 3s). */
export function useRefreshMs(): number {
  const raw = useApp((s) => s.settings.refresh_sec);
  const sec = raw ? Number.parseInt(raw, 10) : 10;
  if (!Number.isFinite(sec) || sec <= 0) return 10_000;
  return Math.max(3, Math.min(120, sec)) * 1000;
}
