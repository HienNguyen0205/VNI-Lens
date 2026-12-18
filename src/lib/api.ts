import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  AiChatResponse,
  AiStatus,
  AiStreamEvent,
  AnalysisRecord,
  ApiErrorShape,
  Bootstrap,
  Envelope,
  Financials,
  ForeignFlow,
  Health,
  IndicatorsResponse,
  InsightResponse,
  LocalStatus,
  MarketBreadth,
  MarketOverview,
  NewsItem,
  OhlcvSeries,
  OrderBook,
  Quote,
  SectorPerf,
  SidecarStatus,
  SourceKeyStatus,
  SymbolInfo,
  UsageSummary,
  WatchlistItem,
} from "./types";

/** True when running inside the Tauri webview. */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export class ApiErr extends Error {
  code: string;
  userMessage: string;
  retryable: boolean;
  retryAfterMs: number | null;

  constructor(shape: Partial<ApiErrorShape> & { message?: string }) {
    const userMessage = shape.userMessage || shape.message || "Đã xảy ra lỗi không xác định";
    super(userMessage);
    this.name = "ApiErr";
    this.code = shape.code || "INTERNAL";
    this.userMessage = userMessage;
    this.retryable = shape.retryable ?? false;
    this.retryAfterMs = shape.retryAfterMs ?? null;
  }

  static from(err: unknown): ApiErr {
    if (err instanceof ApiErr) return err;
    if (typeof err === "string") {
      try {
        const parsed = JSON.parse(err) as ApiErrorShape;
        if (parsed && typeof parsed === "object" && "code" in parsed) return new ApiErr(parsed);
      } catch {
        // plain string error
      }
      return new ApiErr({ code: "INTERNAL", message: err, userMessage: err });
    }
    if (err && typeof err === "object") {
      return new ApiErr(err as Partial<ApiErrorShape>);
    }
    return new ApiErr({ code: "INTERNAL", message: String(err) });
  }
}

export function errorMessage(err: unknown): string {
  return ApiErr.from(err).userMessage;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (err) {
    throw ApiErr.from(err);
  }
}

function streamChannel(onEvent?: (event: AiStreamEvent) => void): Channel<AiStreamEvent> {
  const channel = new Channel<AiStreamEvent>();
  if (onEvent) channel.onmessage = onEvent;
  return channel;
}

export type Priority = "high" | "normal";

export const api = {
  sidecarStatus: () => call<SidecarStatus>("get_sidecar_status"),
  bootstrap: () => call<Bootstrap>("get_bootstrap"),
  health: () => call<Health>("get_health"),
  sidecarRestart: () => call<void>("sidecar_restart"),

  quotes: (symbols: string[], priority: Priority = "normal") => call<Envelope<Quote[]>>("get_quotes", { symbols, priority }),
  ohlcv: (symbol: string, interval = "1D", limit = 200) =>
    call<Envelope<OhlcvSeries>>("get_ohlcv", { symbol, interval, limit }),
  indicators: (symbol: string, interval = "1D", limit = 200) =>
    call<IndicatorsResponse>("get_indicators", { symbol, interval, limit }),
  orderBook: (symbol: string) => call<Envelope<OrderBook>>("get_order_book", { symbol }),
  financials: (symbol: string) => call<Envelope<Financials>>("get_financials", { symbol }),
  news: (symbol: string, limit = 12) => call<Envelope<NewsItem[]>>("get_news", { symbol, limit }),
  overview: () => call<Envelope<MarketOverview>>("get_overview"),
  breadth: () => call<Envelope<MarketBreadth>>("get_breadth"),
  foreignFlow: () => call<Envelope<ForeignFlow>>("get_foreign_flow"),
  sectors: () => call<Envelope<SectorPerf[]>>("get_sectors"),
  searchSymbols: (query: string) => call<Envelope<SymbolInfo[]>>("search_symbols", { query }),

  watchlist: {
    list: () => call<WatchlistItem[]>("watchlist_list"),
    add: (symbol: string, name?: string | null, exchange?: string | null) =>
      call<WatchlistItem[]>("watchlist_add", { symbol, name: name ?? null, exchange: exchange ?? null }),
    remove: (symbol: string) => call<WatchlistItem[]>("watchlist_remove", { symbol }),
    reorder: (symbols: string[]) => call<WatchlistItem[]>("watchlist_reorder", { symbols }),
  },

  settings: {
    set: (key: string, value: string) => call<void>("settings_set", { key, value }),
  },

  keys: {
    status: () => call<SourceKeyStatus[]>("keys_status"),
    save: (values: Record<string, string>) => call<SourceKeyStatus[]>("keys_save", { values }),
    clear: (account: string) => call<SourceKeyStatus[]>("keys_clear", { account }),
  },

  ai: {
    status: () => call<AiStatus>("ai_status"),
    setBudget: (limitUsd: number) => call<AiStatus>("ai_set_budget", { limitUsd }),
    analyze: async (symbol: string, onEvent?: (event: AiStreamEvent) => void) => {
      try {
        return await invoke<AnalysisRecord>("ai_analyze_symbol", { symbol, onEvent: streamChannel(onEvent) });
      } catch (err) {
        throw ApiErr.from(err);
      }
    },
    history: (symbol: string, limit = 10) => call<AnalysisRecord[]>("ai_analysis_history", { symbol, limit }),
    chat: async (
      symbol: string | null,
      messages: { role: string; content: string }[],
      onEvent?: (event: AiStreamEvent) => void,
    ) => {
      try {
        return await invoke<AiChatResponse>("ai_chat", { symbol, messages, onEvent: streamChannel(onEvent) });
      } catch (err) {
        throw ApiErr.from(err);
      }
    },
    usage: () => call<UsageSummary>("ai_usage_today"),
  },

  local: {
    status: () => call<LocalStatus>("local_status"),
    setEnabled: (enabled: boolean) => call<LocalStatus>("local_set_enabled", { enabled }),
    recheck: () => call<LocalStatus>("local_recheck"),
    insight: (symbol: string | null, rewrite = false) =>
      call<InsightResponse>("local_insight", { symbol, rewrite }),
  },
};
