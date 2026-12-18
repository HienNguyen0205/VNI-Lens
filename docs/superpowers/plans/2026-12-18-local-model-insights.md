# Local Model Insights (3d) Implementation Plan

**Goal:** Add deterministic Rust "Nhận định" templates for symbols, watchlist and the
market overview, plus an optional local Ollama rewriter with fast/quality profiles,
strict hardware limits, queue/cache, startup self-benchmark, thermal pause and settings
visibility. Rust templates remain the default; Ollama is opt-in.

**Tech stack:** Rust (crates/ai + crates/app), SQLite (sqlx), Ollama HTTP API (`/api/chat`,
`/api/ps`, `/api/tags`), `sysinfo` + `nvidia-smi`, React/TS/TanStack Query.

### Task 1 — Config and deterministic insight model (`crates/ai/src/config.rs`, `insight.rs`)

- Extend `config/models.toml` with `[local]` (enabled=false, base_url, refresh interval
  120–300s, score delta threshold, input/output token caps, ctx 2048–4096, keep_alive,
  thermal limits, per-profile benchmark thresholds) and `[local.profiles.fast|quality]`
  (Qwen2.5 3B/7B Q4, params <= 8B, ctx in 2048..=4096, max output <= 200).
- Validate every bound in `ModelsConfig::validate` (model params <= 8B, ctx, output,
  refresh interval 120..=300, non-negative thresholds) and add config tests.
- Add `insight.rs`: `Insight`, `InsightMetric`, `InsightTemplate`, `InsightTarget`
  (symbol/market), deterministic FNV-1a data hash, template builders from
  `MarketDataProvider` (quote + 200 daily bars + Rust indicator bundle for symbols;
  overview for market), transparent scoring (trend/RSI/MACD/Bollinger/ATR/fundamentals;
  breadth/indices/foreign flow/sectors/liquidity), exact formatted numbers, missing-data
  notes, and tests with a fake provider (score range, hash stability, market template).
- Add `validate_rewrite`: accept JSON from model only when required fields exist, no
  novel numeric tokens appear, and lengths stay bounded; otherwise fall back to template.

### Task 2 — Ollama client and system monitor (`crates/ai/src/ollama.rs`, `monitor.rs`)

- `OllamaClient`: health/version, `/api/ps` loaded models, unload others, `ensure_single_model`,
  JSON-schema `chat_json` (`stream:false`, `format` schema, `keep_alive`, `options.num_ctx`,
  `num_predict`, no `num_gpu` so Ollama auto-offloads), parse `eval_count/eval_duration`
  to tok/s. Wiremock tests for payload shape, single-model unload, stats and errors.
- `monitor.rs`: sample RAM/CPU (sysinfo), GPU temp/util/VRAM (nvidia-smi if present);
  thermal pause threshold + hysteresis. Pure parse/thermal tests.

### Task 3 — Queue, cache, benchmark and service (`crates/data/src/store.rs`, `crates/ai/src/local.rs`)

- SQLite `insights` table keyed `(scope_key, data_hash)` with insert/update/list/prune
  methods; tests for cache roundtrip and pruning.
- `LocalService`: shared runtime snapshot (benchmarks persisted in settings
  `local_benchmarks`, toggle in `local_model_enabled`, queue stats, system/thermal state,
  loaded model GPU/CPU ratio). Sequential priority queue (user > background, thermal
  pause only blocks background), single Ollama operation lock, user rewrite uses quality
  profile; background uses fast profile.
- Insight API: cached template by `(scope_key, data_hash)`; explicit user rewrite bypasses
  throttles; background eligibility requires no prior rewrite OR (`|Δscore| >= threshold`
  AND elapsed >= min refresh); build prompt <= ~1500 tokens, JSON schema output <= 200
  tokens; fallback to template on invalid output/error.
- Startup benchmark loop for both profiles (quality then fast, unload between models),
  auto-disable failing profiles below tok/s threshold, fallback reason/status; background
  loop for watchlist + market; monitor loop updates thermal pause. Unit tests with mock
  provider + wiremock Ollama (thresholds, eligibility, fallback, single loaded model).

### Task 4 — Tauri wiring (`crates/app/src/{state,main,ai_commands,commands}.rs`)

- Hold `Arc<LocalService>` in `AppState`; spawn `local.start(provider_getter)` in setup.
- Commands: `local_status`, `local_set_enabled`, `local_recheck`, `local_insight(symbol?, rewrite)`.
  Validate `local_model_enabled` setting. Register handlers.
- Extend tests in app crate where practical; run workspace fmt/clippy/test.

### Task 5 — Frontend (`src/lib/{types,api}.ts`, `src/hooks/queries.ts`, new insight/settings components)

- Types + API + hooks (`useLocalStatusQuery`, `useInsight`).
- `InsightContent`/`InsightCard`: displays template/rewritten insight, score/stance,
  metrics, bullets, provenance, missing data, disclaimer; button "Viết lại bằng model local"
  (quality profile) disabled with clear reason when off/fallback; shows source badge.
- SymbolPage: insight card above AI panel. OverviewPage: new "Nhận định thị trường"
  widget in `overviewLayout.ts` appended without breaking saved layouts.
- Settings: local model card with toggle, Ollama/fallback status, active profile,
  VRAM/RAM, loaded model GPU/CPU ratio, tok/s per profile vs threshold, queue/thermal
  state, recheck button, install/pull hint.
- Update `docs/PLAN.md` and `README.md` including env constraints `OLLAMA_NUM_PARALLEL=1`,
  `OLLAMA_MAX_LOADED_MODELS=1`, install/pull commands, model limits, privacy/fallback.

### Task 6 — Real hardware verification

- Install Ollama, pull `qwen2.5:3b-instruct-q4_K_M` and `qwen2.5:7b-instruct-q4_K_M`.
- Start Ollama with single-parallel/single-model env, run app service benchmark and one
  real rewrite against `/api/ps`; record tok/s, GPU/CPU ratio and confirm fallback paths.
- Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `pnpm typecheck`, `pnpm test`, `pnpm build`.
