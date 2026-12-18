// Wire types mirroring crates/core/src/models.rs and crates/app command DTOs.

export interface Meta {
  source: string;
  fetchedAt: string;
  stale: boolean;
  demo: boolean;
  note: string | null;
}

export interface Envelope<T> {
  data: T;
  meta: Meta;
}

export interface Quote {
  symbol: string;
  name: string | null;
  exchange: string | null;
  price: number;
  change: number;
  changePct: number;
  volume: number;
  value: number | null;
  open: number | null;
  high: number | null;
  low: number | null;
  referencePrice: number | null;
  ceiling: number | null;
  floor: number | null;
  updatedAt: string;
  isIndex: boolean;
  advance: number | null;
  decline: number | null;
  unchanged: number | null;
}

export interface OhlcvBar {
  time: number;
  open: number;
  high: number;
  low: number;
  close: number;
  volume: number;
}

export interface OhlcvSeries {
  symbol: string;
  interval: string;
  bars: OhlcvBar[];
}

export interface IndicatorPoint {
  time: number;
  value: number;
}

export interface VolumeLevel {
  priceLow: number;
  priceHigh: number;
  volume: number;
}

export interface VolumeProfile {
  levels: VolumeLevel[];
  poc: number | null;
  valueAreaLow: number | null;
  valueAreaHigh: number | null;
}

export interface IndicatorLatest {
  price: number | null;
  sma20: number | null;
  sma50: number | null;
  ema20: number | null;
  rsi14: number | null;
  macd: number | null;
  macdSignal: number | null;
  macdHistogram: number | null;
  bbUpper: number | null;
  bbMiddle: number | null;
  bbLower: number | null;
  atr14: number | null;
  vwap: number | null;
}

export interface IndicatorBundle {
  barsCount: number;
  latest: IndicatorLatest;
  sma20: IndicatorPoint[];
  sma50: IndicatorPoint[];
  ema20: IndicatorPoint[];
  rsi14: IndicatorPoint[];
  macd: { macd: IndicatorPoint[]; signal: IndicatorPoint[]; histogram: IndicatorPoint[] };
  bollinger: { upper: IndicatorPoint[]; middle: IndicatorPoint[]; lower: IndicatorPoint[] };
  atr14: IndicatorPoint[];
  vwap: IndicatorPoint[];
  volumeProfile: VolumeProfile;
}

export interface IndicatorsResponse {
  symbol: string;
  interval: string;
  meta: Meta;
  bundle: IndicatorBundle;
}

export interface PriceLevel {
  price: number;
  volume: number;
}

export interface OrderBook {
  symbol: string;
  bids: PriceLevel[];
  asks: PriceLevel[];
  totalBidVolume: number;
  totalAskVolume: number;
}

export interface FinancialMetrics {
  pe: number | null;
  pb: number | null;
  ps: number | null;
  roe: number | null;
  roa: number | null;
  eps: number | null;
  dividendYield: number | null;
  debtToEquity: number | null;
  grossMargin: number | null;
  netMargin: number | null;
  marketCap: number | null;
  revenueGrowth: number | null;
  profitGrowth: number | null;
  industryPe: number | null;
  industryPb: number | null;
}

export interface FinancialPeriod {
  period: string;
  pe: number | null;
  pb: number | null;
  roe: number | null;
  roa: number | null;
  eps: number | null;
  revenue: number | null;
  netProfit: number | null;
  revenueGrowth: number | null;
  profitGrowth: number | null;
}

export interface Financials {
  symbol: string;
  period: string | null;
  metrics: FinancialMetrics;
  history: FinancialPeriod[];
  updatedAt: string | null;
}

export interface NewsItem {
  id: string;
  title: string;
  summary: string;
  publishedAt: string;
  source: string;
  url: string | null;
  kind: "news" | "event" | string;
  sentiment: string | null;
}

export interface MarketBreadth {
  asOf: string;
  advance: number;
  decline: number;
  unchanged: number;
  ceiling: number;
  floor: number;
  total: number;
}

export interface ForeignFlowPoint {
  time: string;
  buyValue: number;
  sellValue: number;
  netValue: number;
}

export interface SymbolFlow {
  symbol: string;
  name: string | null;
  netValue: number;
}

export interface ForeignFlow {
  points: ForeignFlowPoint[];
  totalNetValue: number;
  buyValue: number;
  sellValue: number;
  topBuy: SymbolFlow[];
  topSell: SymbolFlow[];
}

export interface SectorPerf {
  slug: string;
  name: string;
  changePct: number;
  marketCap: number;
  value: number;
  weight: number;
  constituents: number;
  advance: number;
  decline: number;
  unchanged: number;
}

export interface Liquidity {
  totalValue: number;
  totalVolume: number;
}

export interface MarketOverview {
  indices: Quote[];
  breadth: MarketBreadth;
  foreign: ForeignFlow;
  sectors: SectorPerf[];
  liquidity: Liquidity;
  topGainers: Quote[];
  topLosers: Quote[];
}

export interface SymbolInfo {
  symbol: string;
  name: string;
  exchange: string | null;
  sector: string | null;
  isIndex: boolean;
}

export interface SourceStatus {
  id: string;
  configured: boolean;
  preferred: boolean;
}

export interface Health {
  status: string;
  version: string;
  demo: boolean;
  activeSource: string;
  sources: SourceStatus[];
  vnstockVersion: string | null;
  notes: string[];
}

export interface SidecarStatus {
  state: "starting" | "ready" | "restarting" | "failed" | string;
  attempt: number;
  demo: boolean;
  port: number | null;
  health: Health | null;
  error: string | null;
  updatedAt: string;
}

export interface WatchlistItem {
  symbol: string;
  name: string | null;
  exchange: string | null;
  sortOrder: number;
  addedAt: string;
}

export interface KeyFieldStatus {
  env: string;
  label: string;
  configured: boolean;
}

export interface SourceKeyStatus {
  id: string;
  label: string;
  hint: string;
  kind: "data" | "ai" | string;
  configured: boolean;
  fields: KeyFieldStatus[];
}

export interface Bootstrap {
  version: string;
  sidecar: SidecarStatus;
  watchlist: WatchlistItem[];
  settings: Record<string, string>;
  keys: SourceKeyStatus[];
}

export interface ApiErrorShape {
  code: string;
  message: string;
  userMessage: string;
  retryable: boolean;
  retryAfterMs: number | null;
}

// ---- AI (Phase 4) ----
export interface AnalysisScenario {
  name: string;
  thesis: string;
  target: string;
  invalidation: string;
  probability?: number | null;
}

export interface AnalysisResult {
  symbol: string;
  as_of: string;
  data_used: string[];
  missing_data: string[];
  trend: {
    short_term: string;
    medium_term: string;
    summary: string;
  };
  support_resistance: {
    supports: number[];
    resistances: number[];
  };
  scenarios: {
    bull: AnalysisScenario;
    base: AnalysisScenario;
    bear: AnalysisScenario;
  };
  confidence: number;
  key_risks: string[];
  disclaimer: string;
  data_timestamps?: Record<string, string>;
}

export interface AiChatMessage {
  id: string;
  role: "user" | "assistant" | "system";
  content: string;
  createdAt: string;
  toolCalls?: AiToolTrace[];
  costUsd?: number | null;
  isError?: boolean;
}

export interface AiToolTrace {
  name: string;
  args: Record<string, unknown>;
  ok: boolean;
  summary: string;
}

export interface AiRunMeta {
  model: string;
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  costUsd: number;
  durationMs: number;
}

export interface UsageSummary {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  cacheWriteTokens: number;
  costUsd: number;
  requests: number;
}

export interface AiStatus {
  configured: boolean;
  providerError: string | null;
  models: AiModelOption[];
  budget: {
    dailyLimitUsd: number;
    spentTodayUsd: number;
    remainingUsd: number;
    usage: UsageSummary;
  };
  configPath: string;
  configError: string | null;
}

export interface AiModelOption {
  task: string;
  label: string;
  model: string;
  inputPerMTok: number;
  outputPerMTok: number;
  cacheReadPerMTok: number;
  cacheWritePerMTok: number;
}

export interface AnalysisRecord {
  id: string;
  symbol: string;
  kind: string;
  model: string;
  resultJson: AnalysisResult | Record<string, unknown>;
  inputTokens: number;
  outputTokens: number;
  costUsd: number;
  createdAt: string;
}

/** Streaming events sent from the Rust AI commands over a Tauri channel. */
export type AiStreamEvent =
  | { kind: "text"; text: string }
  | { kind: "tool"; name: string; summary: string; ok: boolean };

export interface AiChatResponse {
  reply: string;
  meta: AiRunMeta;
  toolCalls: AiToolTrace[];
}

// ---- Local-model insights (Phase 3d) ----
export interface InsightMetric {
  label: string;
  value: string;
}

export interface Insight {
  scope: "symbol" | "market" | string;
  symbol: string | null;
  title: string;
  stance: string;
  score: number;
  summary: string;
  bullets: string[];
  metrics: InsightMetric[];
  missing: string[];
  /** "template" or "local:<profile>" */
  source: string;
  model: string | null;
  dataHash: string;
  stale: boolean;
  demo: boolean;
  sourceLabel: string;
  asOf: string;
  generatedAt: string;
  disclaimer: string;
}

export interface InsightResponse {
  insight: Insight;
  rewritten: boolean;
  cached: boolean;
  fallbackReason: string | null;
}

export interface LocalProfileStatus {
  name: string;
  label: string;
  model: string;
  paramsB: number;
  numCtx: number;
  maxOutputTokens: number;
  minTokensPerSec: number;
  benchmarkTps: number | null;
  benchmarkOk: boolean;
  benchmarkAt: string | null;
  status: string;
  detail: string | null;
}

export interface LocalStatus {
  enabled: boolean;
  baseUrl: string;
  ollamaAvailable: boolean | null;
  ollamaVersion: string | null;
  activeProfile: string | null;
  activeModel: string | null;
  loadedModel: string | null;
  gpuRatioPct: number | null;
  vramUsedMb: number | null;
  ramUsedMb: number | null;
  ramTotalMb: number | null;
  gpuTempC: number | null;
  gpuUtilPct: number | null;
  pausedForThermal: boolean;
  profiles: LocalProfileStatus[];
  fallbackReason: string | null;
  queueLen: number;
  backgroundBusy: boolean;
  lastRewriteAt: string | null;
  minRefreshSecs: number;
  scoreDeltaThreshold: number;
  configError: string | null;
  ollamaInstallHint: string | null;
}
