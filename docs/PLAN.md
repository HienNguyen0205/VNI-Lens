# VN Market Copilot — Design & Plan

Date: 2026-12-18

## Intent

Local-first desktop app for tracking the Vietnamese stock market in (near) real time and
analysing it with the local OpenCode service. Everything runs on the user's machine; data
source API keys live in the OS keychain and are only sent to the sidecar over localhost, and
AI requests go through the OpenCode service already running locally.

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
        ├── crates/ai ────────┴──► OpenCode local service HTTP API (session, tools denied)
        │                         └─► Ollama 127.0.0.1:11434 (optional insight rewriter, one model at a time)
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
- **AI via local OpenCode service**: free OpenCode models only run through OpenCode itself,
  so `crates/ai` bridges to the running local service discovered from
  `~/.local/state/opencode/service.json`. Each analysis/chat call creates a throwaway
  session with all tool permissions denied, sends a prompt with pre-computed market data
  context (indicators always computed in Rust), waits until idle, reads the assistant reply
  and token usage, and deletes the session. Analysis asks for JSON matching the
  `AnalysisResult` schema; output is validated and retried once on invalid JSON. Chat
  returns text using context + history. Models/pricing per task live in
  `config/models.toml` (default free `opencode/deepseek-v4.1-flash-free`, price 0), with a
  daily USD budget enforced against a SQLite ledger; `provider.free-limit` / 429 errors are
  surfaced clearly.
- **Local insight templates + optional Ollama rewriter (3d)**: the "Nhận định" views
  (symbol page and market-overview widget) are deterministic Rust templates built from
  pre-computed quotes/indicators/overview data, with a transparent 0–100 score, explicit
  missing-data list and disclaimer. Ollama (localhost) is optional and may only rewrite
  wording when the user enables it in Settings; numbers/stance/score stay from Rust and
  the reply is rejected if it invents any numeric token, breaks JSON shape or exceeds
  length limits. Hardware constraints: max 8B Q4 models (Qwen2.5 3B fast / 7B quality),
  `num_ctx` 2048–4096, input ≤ ~1500 tokens, output ≤ 200 tokens, JSON-schema format,
  `OLLAMA_NUM_PARALLEL=1` + `OLLAMA_MAX_LOADED_MODELS=1`, app unloads other models via
  `/api/ps`, `keep_alive` on. One shared sequential queue with user-request priority over
  background watchlist/market rewrites; SQLite cache keyed `(scope, data_hash)`;
  background rewrites need both a score delta threshold and a 120–300s cooldown;
  startup self-benchmark records tok/s per profile and auto-disables/falls back to the
  template below threshold; system monitor (sysinfo + nvidia-smi) pauses background
  rewrites above the thermal limit with hysteresis; Settings shows VRAM/RAM, GPU/CPU
  load ratio, tok/s vs threshold and fallback state.

## MVP scope

1. Market overview: VN-Index, VN30, HNX, UPCoM, breadth, liquidity, foreign flow, sector
   treemap, top gainers/losers.
2. Watchlist realtime: price, %, volume, mini sparkline, green/red flash on ticks.
3. Symbol detail: candlestick + volume + indicators, order book, fundamentals, news/events.
4. AI analyst: "Phân tích mã này" (structured JSON result), context-aware chat,
   token/cost estimate per run, daily budget, disclaimer everywhere.
5. Command palette (Ctrl+K), shortcuts, drag-and-drop persisted panel layouts.
6. Local insight templates + optional local model rewrite (Ollama Qwen2.5 3B/7B Q4),
   sequential queue, cache, self-benchmark fallback, thermal gate, Settings monitoring.

## Non-goals

- Placing orders, brokerage connectivity, user accounts, telemetry.
- Multi-user sync or a cloud backend.

## Phases (each ends with a real build/test run)

1. Sidecar (vnstock v6 + demo provider) + Rust `core`/`data` client, rate limiter, cache, store.
2. Tauri shell + UI skeleton + watchlist realtime.
3. Symbol detail + Rust indicators.
4. AI integration via OpenCode local server bridge (structured output, chat, budget).
5. Market overview (trending panels, heatmap, breadth, foreign flow).
6. Polish: command palette, shortcuts, layouts, settings, CI, README.
7. Optional local model insights (Ollama) with deterministic templates by default.

## Security & privacy

- Data-source API keys live only in the OS keychain (keyring) and go to the sidecar via
  process env only; never logged, never returned to the webview (masked status only).
- Sidecar binds 127.0.0.1, requires a random per-launch `X-Sidecar-Token`.
- No personal data leaves the machine except the prompt context sent through the local
  OpenCode service to its configured model provider when the user runs an AI action, and
  market queries to the user's chosen vnstock source. Optional insight rewrites go only to
  Ollama on `127.0.0.1` and never leave the machine.
