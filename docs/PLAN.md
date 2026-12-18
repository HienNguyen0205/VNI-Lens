# VN Market Copilot — Design & Plan

Date: 2026-12-18

## Intent

Local-first desktop app for tracking the Vietnamese stock market in (near) real time and
analysing it with Claude. Everything runs on the user's machine; API keys live in the OS
keychain and are only sent to their own provider (Anthropic, or the sidecar over localhost).

## Architecture

```
React + TS + Tailwind UI (Tauri WebView)
        │  invoke() / events
        ▼
crates/app  (Tauri 2 shell, commands, sidecar supervisor, keychain, quote poller)
        │                     │
        ├── crates/data ──────┼──► sidecar FastAPI (localhost, token-auth) ──► vnstock 6.x
        │   rate limiter,     │                                             (fhsc / ssi / dnse / tcbs)
        │   TTL cache, SQLite │
        ├── crates/ai ────────┴──► Anthropic Messages API (SSE, tools, prompt cache)
        ├── crates/indicators (SMA/EMA/RSI/MACD/Bollinger/ATR/VWAP/Volume Profile)
        └── crates/core (domain types, MarketDataProvider trait, errors)
```

### Why these choices

- **Tauri + React** (chosen by the brief): small binaries, native WebView, rich charting
  ecosystem. Trade-off vs a pure-Rust UI (Dioxus/Slint): pure Rust means one language and
  smaller attack surface, but the charting/component ecosystem for trading UIs is weaker;
  the brief already picked Tauri, so this trade-off is not taken.
- **vnstock v6 via a Python sidecar**: vnstock is Python-only and its 6.x core ships as a
  compiled wheel. The sidecar isolates Python, is supervised by Tauri (health-check,
  restart with backoff), and speaks camelCase JSON envelopes with provenance metadata.
- **vnstock reality check (Dec 2026)**: v5 (`KBS`, single 60 rpm community key) was retired
  2026-11-10 and is no longer on PyPI. v6 uses per-source Open API keys
  (`FHSC_API_KEY`, `SSI_API_KEY`/`SSI_API_SECRET`, `DNSE_API_KEY`/`DNSE_API_SECRET`,
  `TCBS_API_KEY`), and has no KBS source and no news route. We therefore:
  - default source preference `fhsc → ssi → dnse → tcbs`, configurable, tried per route
    (fundamentals/breadth/sectors exist only on `fhsc`; quote on `fhsc`/`tcbs`; OHLCV on
    all four; foreign flow on `fhsc`/`ssi`/`dnse`),
  - keep the 60 req/min app-wide token bucket, priorities, coalescing, TTL cache and
    backoff on the Rust side,
  - use corporate events as the real-mode stand-in for news (clearly labelled),
  - provide a **demo provider** (`VN_COPILOT_DEMO=1`) whose data is labelled `demo` in
    every envelope and in the UI. Real mode is the default once source keys exist.
- **Claude**: Messages API over SSE. Tool use drives data access (`get_quote`, `get_ohlcv`,
  `get_financials`, `get_indicators`, `get_news`, `get_market_breadth`,
  `get_foreign_flow`). Indicators are always computed in Rust and passed as pre-computed
  numbers. Structured analysis is obtained through a forced-at-the-end `submit_analysis`
  tool whose input schema is the analysis JSON schema. Prompt caching breakpoints sit on
  the system prompt and the pre-computed data context block. Models/pricing per task live
  in `config/models.toml` (quick label + alert → Haiku 5.5; analysis + chat → Sonnet 5.5).
  Daily USD budget is enforced server-side against a SQLite ledger.

## MVP scope

1. Market overview: VN-Index, VN30, HNX, UPCoM, breadth, liquidity, foreign flow, sector
   treemap, top gainers/losers.
2. Watchlist realtime: price, %, volume, mini sparkline, green/red flash on ticks.
3. Symbol detail: candlestick + volume + indicators, order book, fundamentals, news/events.
4. AI analyst: "Phân tích mã này" (structured streaming result), context-aware chat,
   tool activity, token cost per run, daily budget, disclaimer everywhere.
5. Command palette (Ctrl+K), shortcuts, drag-and-drop persisted panel layouts.

## Non-goals

- Placing orders, brokerage connectivity, user accounts, telemetry.
- Multi-user sync or a cloud backend.

## Phases (each ends with a real build/test run)

1. Sidecar (vnstock v6 + demo provider) + Rust `core`/`data` client, rate limiter, cache, store.
2. Tauri shell + UI skeleton + watchlist realtime.
3. Symbol detail + Rust indicators.
4. Claude integration (streaming, tools, structured output, budget).
5. Market overview (trending panels, heatmap, breadth, foreign flow).
6. Polish: command palette, shortcuts, layouts, settings, CI, README.

## Security & privacy

- API keys only in OS keychain (keyring); passed to sidecar via process env only; never
  logged, never returned to the webview (masked status only).
- Sidecar binds 127.0.0.1, requires a random per-launch `X-Sidecar-Token`.
- No personal data leaves the machine except the prompt data sent to Anthropic when the
  user runs an AI action, and market queries to the user's chosen vnstock source.
