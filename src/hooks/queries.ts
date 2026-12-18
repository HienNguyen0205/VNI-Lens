import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { api, type Priority } from "@/lib/api";
import { useApp, useRefreshMs, useSidecarReady } from "@/store/app";

export function useQuotes(symbols: string[], opts?: { priority?: Priority; refetchInterval?: number | false }) {
  const ready = useSidecarReady();
  const refreshMs = useRefreshMs();
  const key = [...symbols].map((s) => s.toUpperCase()).sort().join(",");
  return useQuery({
    queryKey: ["quotes", key],
    queryFn: () => api.quotes(symbols, opts?.priority ?? "normal"),
    enabled: ready && symbols.length > 0,
    refetchInterval: opts?.refetchInterval === false ? false : (opts?.refetchInterval ?? refreshMs),
    placeholderData: keepPreviousData,
    staleTime: 2_000,
  });
}

export function useOhlcv(symbol: string | null, interval = "1D", limit = 200, enabled = true) {
  const ready = useSidecarReady();
  return useQuery({
    queryKey: ["ohlcv", symbol, interval, limit],
    queryFn: () => api.ohlcv(symbol as string, interval, limit),
    enabled: ready && !!symbol && enabled,
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });
}

export function useIndicators(symbol: string | null, interval = "1D", limit = 200, enabled = true) {
  const ready = useSidecarReady();
  return useQuery({
    queryKey: ["indicators", symbol, interval, limit],
    queryFn: () => api.indicators(symbol as string, interval, limit),
    enabled: ready && !!symbol && enabled,
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });
}

export function useOrderBook(symbol: string | null, enabled = true) {
  const ready = useSidecarReady();
  const refreshMs = useRefreshMs();
  return useQuery({
    queryKey: ["orderbook", symbol],
    queryFn: () => api.orderBook(symbol as string),
    enabled: ready && !!symbol && enabled,
    placeholderData: keepPreviousData,
    refetchInterval: refreshMs,
    staleTime: 2_000,
  });
}

export function useFinancials(symbol: string | null, enabled = true) {
  const ready = useSidecarReady();
  return useQuery({
    queryKey: ["financials", symbol],
    queryFn: () => api.financials(symbol as string),
    enabled: ready && !!symbol && enabled,
    placeholderData: keepPreviousData,
    staleTime: 10 * 60_000,
  });
}

export function useNews(symbol: string | null, enabled = true) {
  const ready = useSidecarReady();
  return useQuery({
    queryKey: ["news", symbol],
    queryFn: () => api.news(symbol as string, 12),
    enabled: ready && !!symbol && enabled,
    placeholderData: keepPreviousData,
    staleTime: 5 * 60_000,
  });
}

export function useOverview() {
  const ready = useSidecarReady();
  const refreshMs = useRefreshMs();
  return useQuery({
    queryKey: ["overview"],
    queryFn: () => api.overview(),
    enabled: ready,
    placeholderData: keepPreviousData,
    refetchInterval: Math.max(refreshMs, 15_000),
    staleTime: 5_000,
  });
}

export function useSymbolSearch(query: string, enabled = true) {
  const ready = useSidecarReady();
  const q = query.trim();
  return useQuery({
    queryKey: ["symbols", q],
    queryFn: () => api.searchSymbols(q),
    enabled: ready && enabled && q.length >= 1,
    staleTime: 60_000,
  });
}

export function useSparklines(symbols: string[], enabled = true) {
  const ready = useSidecarReady();
  return useQuery({
    queryKey: ["sparklines", [...symbols].sort().join(",")],
    enabled: ready && enabled && symbols.length > 0,
    staleTime: 5 * 60_000,
    queryFn: async () => {
      const out: Record<string, number[]> = {};
      for (const sym of symbols) {
        try {
          const res = await api.ohlcv(sym, "1D", 30);
          out[sym] = res.data.bars.map((b) => b.close);
        } catch {
          out[sym] = [];
        }
      }
      return out;
    },
  });
}

/** AI status/budget comes from the local store + config, so it does not need the sidecar. */
export function useAiStatusQuery(enabled = true) {
  return useQuery({
    queryKey: ["ai-status"],
    queryFn: () => api.ai.status(),
    enabled,
    staleTime: 15_000,
    retry: false,
  });
}

/** Previously saved AI analyses for a symbol (local SQLite). */
export function useAiHistory(symbol: string | null, limit = 8, enabled = true) {
  return useQuery({
    queryKey: ["ai-history", symbol, limit],
    queryFn: () => api.ai.history(symbol as string, limit),
    enabled: !!symbol && enabled,
    staleTime: 10_000,
    retry: false,
  });
}

/** Local Ollama status comes from the Rust service + config, so it does not need the sidecar. */
export function useLocalStatusQuery(enabled = true) {
  return useQuery({
    queryKey: ["local-status"],
    queryFn: () => api.local.status(),
    enabled,
    staleTime: 10_000,
    refetchInterval: 15_000,
    retry: false,
  });
}

/** Deterministic insight (or cached local rewrite) for a symbol or the whole market. */
export function useInsight(symbol: string | null, enabled = true) {
  const ready = useSidecarReady();
  return useQuery({
    queryKey: ["insight", symbol ?? "market"],
    queryFn: () => api.local.insight(symbol, false),
    enabled: ready && enabled,
    staleTime: 60_000,
    retry: false,
  });
}

export function useAppNavigation() {
  const navigate = useApp((s) => s.navigate);
  return navigate;
}
