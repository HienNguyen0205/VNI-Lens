//! Optional local-model insight service: sequential single-model queue (user jobs
//! first), SQLite cache keyed `(scope, data_hash)`, background throttling by score
//! delta + cooldown, startup tok/s benchmark with auto-disable fallback, thermal
//! pause for background work, and status for Settings.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, RwLock};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use vni_copilot_core::{CoreError, MarketDataProvider};
use vni_copilot_data::Store;

use crate::config::{LocalConfig, LocalProfile, ModelsConfig};
use crate::insight::{
    build_market_insight, build_symbol_insight, scope_key, validate_rewrite, Insight,
    InsightTemplate, REWRITE_SCHEMA,
};
use crate::monitor::{sample_system, SystemSample, ThermalGate};
use crate::ollama::{OllamaClient, OllamaPsModel};

pub const SETTING_ENABLED: &str = "local_model_enabled";
pub const SETTING_BENCHMARKS: &str = "local_benchmarks";
pub const PROFILE_FAST: &str = "fast";
pub const PROFILE_QUALITY: &str = "quality";
const CACHE_KEEP_PER_SCOPE: i64 = 8;
const MONITOR_INTERVAL_SECS: u64 = 5;
const OLLAMA_STATUS_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkRecord {
    pub tps: f64,
    pub ok: bool,
    pub at: DateTime<Utc>,
    /// "ok" | "below_threshold" | "missing" | "error"
    pub status: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalProfileStatus {
    pub name: String,
    pub label: String,
    pub model: String,
    pub params_b: f64,
    pub num_ctx: u32,
    pub max_output_tokens: u32,
    pub min_tokens_per_sec: f64,
    pub benchmark_tps: Option<f64>,
    pub benchmark_ok: bool,
    pub benchmark_at: Option<DateTime<Utc>>,
    pub status: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LocalStatus {
    pub enabled: bool,
    pub base_url: String,
    pub ollama_available: Option<bool>,
    pub ollama_version: Option<String>,
    pub active_profile: Option<String>,
    pub active_model: Option<String>,
    pub loaded_model: Option<String>,
    pub gpu_ratio_pct: Option<f64>,
    pub vram_used_mb: Option<u64>,
    pub ram_used_mb: Option<u64>,
    pub ram_total_mb: Option<u64>,
    pub gpu_temp_c: Option<f64>,
    pub gpu_util_pct: Option<f64>,
    pub paused_for_thermal: bool,
    pub profiles: Vec<LocalProfileStatus>,
    pub fallback_reason: Option<String>,
    pub queue_len: usize,
    pub background_busy: bool,
    pub last_rewrite_at: Option<DateTime<Utc>>,
    pub min_refresh_secs: u64,
    pub score_delta_threshold: f64,
    pub config_error: Option<String>,
    pub ollama_install_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InsightResponse {
    pub insight: Insight,
    pub rewritten: bool,
    pub cached: bool,
    pub fallback_reason: Option<String>,
}

#[derive(Debug, Clone)]
struct PolicyState {
    last_rewrite_at: DateTime<Utc>,
    last_score: f64,
}

#[derive(Default)]
struct Runtime {
    ollama_available: Option<bool>,
    ollama_version: Option<String>,
    loaded_model: Option<String>,
    gpu_ratio_pct: Option<f64>,
    vram_used_mb: Option<u64>,
    active_profile: Option<String>,
    active_model: Option<String>,
    background_busy: bool,
    paused_for_thermal: bool,
    fallback_reason: Option<String>,
    last_rewrite_at: Option<DateTime<Utc>>,
    system: SystemSample,
    benchmarks: BTreeMap<String, BenchmarkRecord>,
    benchmarks_loaded: bool,
    policy: BTreeMap<String, PolicyState>,
}

pub struct LocalService {
    models_path: PathBuf,
    provider: RwLock<Option<Arc<dyn MarketDataProvider>>>,
    store: Store,
    runtime: RwLock<Runtime>,
    thermal_gate: StdMutex<ThermalGate>,
    /// Serializes every Ollama operation so only one job/model runs at a time.
    work: tokio::sync::Mutex<()>,
    user_pending: AtomicUsize,
}

struct PendingGuard<'a>(&'a LocalService);

impl<'a> PendingGuard<'a> {
    fn new(svc: &'a LocalService) -> Self {
        svc.user_pending.fetch_add(1, Ordering::SeqCst);
        Self(svc)
    }
}

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.0.user_pending.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Pure background eligibility rule: first rewrite allowed; afterwards both the
/// minimum cooldown (2–5 min) and the score delta threshold must be satisfied.
pub fn background_eligible(
    previous: Option<(f64, DateTime<Utc>)>,
    score: f64,
    now: DateTime<Utc>,
    score_delta_threshold: f64,
    min_refresh_secs: u64,
) -> bool {
    let Some((last_score, last_at)) = previous else {
        return true;
    };
    let elapsed = now.signed_duration_since(last_at).num_seconds();
    elapsed >= min_refresh_secs as i64 && (score - last_score).abs() >= score_delta_threshold
}

impl LocalService {
    pub fn new(models_path: PathBuf, store: Store) -> Self {
        Self {
            models_path,
            provider: RwLock::new(None),
            store,
            runtime: RwLock::new(Runtime::default()),
            thermal_gate: StdMutex::new(ThermalGate::default()),
            work: tokio::sync::Mutex::new(()),
            user_pending: AtomicUsize::new(0),
        }
    }

    pub fn set_provider(&self, provider: Option<Arc<dyn MarketDataProvider>>) {
        *self.provider.write().unwrap() = provider;
    }

    fn provider(&self) -> Result<Arc<dyn MarketDataProvider>, CoreError> {
        self.provider.read().unwrap().clone().ok_or_else(|| {
            CoreError::Transport("dịch vụ dữ liệu (sidecar) chưa sẵn sàng cho nhận định".into())
        })
    }

    fn load_config(&self) -> Result<ModelsConfig, CoreError> {
        ModelsConfig::load(&self.models_path)
    }

    async fn effective_enabled(&self, local: &LocalConfig) -> Result<bool, CoreError> {
        match self.store.get_setting(SETTING_ENABLED).await? {
            Some(v) if matches!(v.trim(), "1" | "true") => Ok(true),
            Some(v) if matches!(v.trim(), "0" | "false") => Ok(false),
            _ => Ok(local.enabled),
        }
    }

    async fn ensure_benchmarks_loaded(&self) {
        if self.runtime.read().unwrap().benchmarks_loaded {
            return;
        }
        let saved = match self.store.get_setting(SETTING_BENCHMARKS).await {
            Ok(Some(raw)) => serde_json::from_str::<BTreeMap<String, BenchmarkRecord>>(&raw).ok(),
            _ => None,
        };
        let mut rt = self.runtime.write().unwrap();
        if !rt.benchmarks_loaded {
            if let Some(map) = saved {
                rt.benchmarks = map;
            }
            rt.benchmarks_loaded = true;
        }
    }

    fn set_fallback(&self, reason: Option<String>) {
        self.runtime.write().unwrap().fallback_reason = reason;
    }

    fn update_loaded(&self, models: &[OllamaPsModel]) {
        let mut rt = self.runtime.write().unwrap();
        match models.first() {
            Some(m) => {
                rt.loaded_model = Some(m.display_name().to_string());
                rt.gpu_ratio_pct = Some(m.gpu_ratio_pct());
                rt.vram_used_mb = Some(m.vram_mb());
            }
            None => {
                rt.loaded_model = None;
                rt.gpu_ratio_pct = None;
                rt.vram_used_mb = None;
            }
        }
    }

    fn record_policy(&self, key: &str, score: f64, now: DateTime<Utc>) {
        self.runtime.write().unwrap().policy.insert(
            key.to_string(),
            PolicyState {
                last_rewrite_at: now,
                last_score: score,
            },
        );
    }

    async fn cache_insight(
        &self,
        key: &str,
        data_hash: &str,
        insight: &Insight,
    ) -> Result<(), CoreError> {
        let json = serde_json::to_string(insight)
            .map_err(|e| CoreError::Other(format!("mã hoá nhận định: {e}")))?;
        self.store
            .save_insight(
                key,
                data_hash,
                &insight.scope,
                insight.symbol.as_deref(),
                &json,
                insight.score,
                &insight.source,
                &insight.generated_at.to_rfc3339(),
            )
            .await
    }

    // ------------------------------------------------------------------ public API

    /// Build template insight (and serve cache if same data hash) or explicitly
    /// request a local-model rewrite (user priority, quality profile, no cooldown).
    pub async fn get_insight(
        &self,
        symbol: Option<&str>,
        rewrite: bool,
    ) -> Result<InsightResponse, CoreError> {
        let provider = self.provider()?;
        self.ensure_benchmarks_loaded().await;
        let now = Utc::now();
        let key = scope_key(symbol);
        let tpl = match symbol {
            Some(sym) => build_symbol_insight(provider.as_ref(), sym, now).await?,
            None => build_market_insight(provider.as_ref(), now).await?,
        };
        let cfg = self.load_config();
        let local = cfg.as_ref().map(|c| c.local.clone()).unwrap_or_default();

        if !rewrite {
            if let Ok(Some(row)) = self.store.get_insight(&key, &tpl.data_hash).await {
                if let Ok(cached) = serde_json::from_str::<Insight>(&row.insight_json) {
                    return Ok(InsightResponse {
                        rewritten: cached.is_rewritten(),
                        insight: cached,
                        cached: true,
                        fallback_reason: None,
                    });
                }
            }
            let _ = self.cache_insight(&key, &tpl.data_hash, &tpl.insight).await;
            return Ok(InsightResponse {
                insight: tpl.insight.clone(),
                rewritten: false,
                cached: false,
                fallback_reason: None,
            });
        }

        let had_cache = self
            .store
            .get_insight(&key, &tpl.data_hash)
            .await
            .ok()
            .flatten()
            .is_some();
        let enabled = self.effective_enabled(&local).await.unwrap_or(false);
        if !enabled {
            let _ = self.cache_insight(&key, &tpl.data_hash, &tpl.insight).await;
            return Ok(InsightResponse {
                insight: tpl.insight,
                rewritten: false,
                cached: had_cache,
                fallback_reason: Some(
                    "Model local đang tắt — đang dùng mẫu nhận định. Bật trong Cài đặt để viết lại.".into(),
                ),
            });
        }

        let _pending = PendingGuard::new(self);
        let _guard = self.work.lock().await;
        match self.rewrite_template(&local, PROFILE_QUALITY, &tpl).await {
            Ok(insight) => {
                let _ = self.cache_insight(&key, &tpl.data_hash, &insight).await;
                self.record_policy(&key, tpl.score, Utc::now());
                let _ = self.store.prune_insights(CACHE_KEEP_PER_SCOPE).await;
                self.set_fallback(None);
                Ok(InsightResponse {
                    insight,
                    rewritten: true,
                    cached: false,
                    fallback_reason: None,
                })
            }
            Err(reason) => {
                self.set_fallback(Some(reason.clone()));
                let _ = self.cache_insight(&key, &tpl.data_hash, &tpl.insight).await;
                Ok(InsightResponse {
                    insight: tpl.insight,
                    rewritten: false,
                    cached: had_cache,
                    fallback_reason: Some(reason),
                })
            }
        }
    }

    /// Caller must hold `work` lock. Rewrites wording only; facts remain from template.
    async fn rewrite_template(
        &self,
        local: &LocalConfig,
        profile_name: &str,
        tpl: &InsightTemplate,
    ) -> Result<Insight, String> {
        let profile = local.profile(profile_name).map_err(|e| e.user_message())?;
        {
            let rt = self.runtime.read().unwrap();
            let Some(rec) = rt.benchmarks.get(profile_name) else {
                return Err(format!(
                    "Chưa kiểm tra tốc độ hồ sơ {} — bấm \"Kiểm tra lại\" trong Cài đặt.",
                    profile.label
                ));
            };
            if !rec.ok {
                return Err(rec.detail.clone().unwrap_or_else(|| {
                    format!(
                        "Hồ sơ {} chưa đạt ngưỡng tốc độ — đang dùng mẫu.",
                        profile.label
                    )
                }));
            }
        }
        let client = OllamaClient::new(&local.base_url).map_err(|e| e.user_message())?;
        client
            .ensure_only_model(&profile.model)
            .await
            .map_err(|e| e.user_message())?;
        let max_chars = (local.max_input_tokens as usize).saturating_mul(3).max(600);
        let prompt: String = tpl.prompt.chars().take(max_chars).collect();
        let schema: serde_json::Value =
            serde_json::from_str(REWRITE_SCHEMA).map_err(|e| format!("schema lỗi: {e}"))?;
        let reply = client
            .chat_json(
                &profile.model,
                &prompt,
                &schema,
                profile.num_ctx,
                profile.max_output_tokens,
                &local.keep_alive,
            )
            .await
            .map_err(|e| e.user_message())?;
        let (summary, bullets) = validate_rewrite(&reply.text, &tpl.insight).map_err(|reason| {
            format!("Model local trả lời không hợp lệ ({reason}) — đang dùng mẫu.")
        })?;
        let mut insight = tpl.insight.clone();
        insight.summary = summary;
        insight.bullets = bullets;
        insight.source = format!("local:{profile_name}");
        insight.model = Some(profile.model.clone());
        insight.generated_at = Utc::now();
        {
            let mut rt = self.runtime.write().unwrap();
            rt.active_profile = Some(profile_name.to_string());
            rt.active_model = Some(profile.model.clone());
            rt.loaded_model = Some(profile.model.clone());
            rt.last_rewrite_at = Some(Utc::now());
            rt.fallback_reason = None;
        }
        Ok(insight)
    }

    async fn benchmark_record(
        &self,
        local: &LocalConfig,
        client: &OllamaClient,
        profile: &LocalProfile,
    ) -> BenchmarkRecord {
        let now = Utc::now();
        if let Err(err) = client.ensure_only_model(&profile.model).await {
            return failed_record(err, now);
        }
        match client
            .benchmark(
                &profile.model,
                profile.num_ctx,
                local.benchmark_tokens,
                &local.keep_alive,
            )
            .await
        {
            Ok(reply) => {
                let ok = reply.tokens_per_sec >= profile.min_tokens_per_sec;
                BenchmarkRecord {
                    tps: reply.tokens_per_sec,
                    ok,
                    at: now,
                    status: if ok { "ok" } else { "below_threshold" }.into(),
                    detail: if ok {
                        None
                    } else {
                        Some(format!(
                            "Hồ sơ {} đạt {:.1} tok/s, dưới ngưỡng {:.1} tok/s — đã tự tắt và quay về mẫu.",
                            profile.label, reply.tokens_per_sec, profile.min_tokens_per_sec
                        ))
                    },
                }
            }
            Err(err) => failed_record(err, now),
        }
    }

    async fn benchmark_all(
        &self,
        local: &LocalConfig,
        client: &OllamaClient,
    ) -> BTreeMap<String, BenchmarkRecord> {
        let mut records = BTreeMap::new();
        // Quality first (heavier), then fast stays loaded for background work.
        for name in [PROFILE_QUALITY, PROFILE_FAST] {
            let Some(profile) = local.profiles.get(name) else {
                continue;
            };
            let rec = self.benchmark_record(local, client, profile).await;
            records.insert(name.to_string(), rec);
        }
        if let Ok(json) = serde_json::to_string(&records) {
            let _ = self.store.set_setting(SETTING_BENCHMARKS, &json).await;
        }
        let reasons: Vec<String> = records
            .values()
            .filter(|r| !r.ok)
            .filter_map(|r| r.detail.clone())
            .collect();
        let fallback = if reasons.is_empty() {
            None
        } else {
            Some(reasons.join(" "))
        };
        {
            let mut rt = self.runtime.write().unwrap();
            rt.benchmarks = records.clone();
            rt.benchmarks_loaded = true;
            rt.fallback_reason = fallback;
        }
        records
    }

    /// Check Ollama, run the startup/recheck benchmark when enabled and update status.
    pub async fn recheck(&self) -> Result<LocalStatus, CoreError> {
        let cfg = self.load_config()?;
        let client = OllamaClient::new(&cfg.local.base_url)?;
        let enabled = self.effective_enabled(&cfg.local).await?;
        let _pending = PendingGuard::new(self);
        let _guard = self.work.lock().await;
        let check = match tokio::time::timeout(OLLAMA_STATUS_TIMEOUT, client.version()).await {
            Ok(Ok(version)) => Ok(version),
            Ok(Err(err)) => Err(err.user_message()),
            Err(_) => Err(
                "Ollama không phản hồi trong 2 giây. Hãy kiểm tra dịch vụ Ollama rồi thử lại."
                    .to_string(),
            ),
        };
        match check {
            Ok(version) => {
                {
                    let mut rt = self.runtime.write().unwrap();
                    rt.ollama_available = Some(true);
                    rt.ollama_version = Some(version);
                }
                if enabled {
                    let _ = self.benchmark_all(&cfg.local, &client).await;
                    if let Ok(Ok(models)) =
                        tokio::time::timeout(OLLAMA_STATUS_TIMEOUT, client.loaded_models()).await
                    {
                        self.update_loaded(&models);
                    }
                } else {
                    self.set_fallback(None);
                }
            }
            Err(message) => {
                {
                    let mut rt = self.runtime.write().unwrap();
                    rt.ollama_available = Some(false);
                    rt.ollama_version = None;
                    rt.loaded_model = None;
                    rt.gpu_ratio_pct = None;
                    rt.vram_used_mb = None;
                }
                if enabled {
                    self.set_fallback(Some(message));
                }
            }
        }
        drop(_guard);
        drop(_pending);
        Ok(self.status().await)
    }

    /// Save the toggle in `local_model_enabled`; enabling runs the benchmark immediately.
    pub async fn set_enabled(&self, enabled: bool) -> Result<LocalStatus, CoreError> {
        self.store
            .set_setting(SETTING_ENABLED, if enabled { "1" } else { "0" })
            .await?;
        if enabled {
            return self.recheck().await;
        }
        {
            let mut rt = self.runtime.write().unwrap();
            rt.active_profile = None;
            rt.active_model = None;
            rt.fallback_reason = None;
        }
        Ok(self.status().await)
    }

    pub async fn status(&self) -> LocalStatus {
        self.ensure_benchmarks_loaded().await;
        let (cfg, config_error) = match self.load_config() {
            Ok(c) => (Some(c), None),
            Err(err) => (None, Some(err.user_message())),
        };
        let local = cfg.as_ref().map(|c| c.local.clone()).unwrap_or_default();
        let enabled = match cfg.as_ref() {
            Some(c) => self.effective_enabled(&c.local).await.unwrap_or(false),
            None => false,
        };

        // Lightweight live check of Ollama + loaded model split (GPU/CPU VRAM ratio).
        if let Ok(client) = OllamaClient::new(&local.base_url) {
            match tokio::time::timeout(OLLAMA_STATUS_TIMEOUT, client.version()).await {
                Ok(Ok(version)) => {
                    let mut rt = self.runtime.write().unwrap();
                    rt.ollama_available = Some(true);
                    rt.ollama_version = Some(version);
                }
                _ => {
                    let mut rt = self.runtime.write().unwrap();
                    rt.ollama_available = Some(false);
                    rt.ollama_version = None;
                    rt.loaded_model = None;
                    rt.gpu_ratio_pct = None;
                    rt.vram_used_mb = None;
                }
            }
            if self.runtime.read().unwrap().ollama_available == Some(true) {
                if let Ok(Ok(models)) =
                    tokio::time::timeout(OLLAMA_STATUS_TIMEOUT, client.loaded_models()).await
                {
                    self.update_loaded(&models);
                }
            }
        }

        let rt = self.runtime.read().unwrap();
        let profiles: Vec<LocalProfileStatus> = local
            .profiles
            .iter()
            .map(|(name, profile)| {
                let rec = rt.benchmarks.get(name);
                LocalProfileStatus {
                    name: name.clone(),
                    label: profile.label.clone(),
                    model: profile.model.clone(),
                    params_b: profile.params_b,
                    num_ctx: profile.num_ctx,
                    max_output_tokens: profile.max_output_tokens,
                    min_tokens_per_sec: profile.min_tokens_per_sec,
                    benchmark_tps: rec.map(|r| r.tps),
                    benchmark_ok: rec.map(|r| r.ok).unwrap_or(false),
                    benchmark_at: rec.map(|r| r.at),
                    status: rec
                        .map(|r| r.status.clone())
                        .unwrap_or_else(|| "not_benchmarked".into()),
                    detail: rec.and_then(|r| r.detail.clone()),
                }
            })
            .collect();
        let ollama_available = rt.ollama_available;
        let mut fallback_reason = rt.fallback_reason.clone();
        if enabled && ollama_available == Some(false) && fallback_reason.is_none() {
            fallback_reason = Some(
                "Không kết nối được Ollama — mục \"Nhận định\" đang dùng mẫu. Hãy mở Ollama rồi kiểm tra lại."
                    .into(),
            );
        }
        if !enabled {
            fallback_reason = None;
        }
        let queue_len = self.user_pending.load(Ordering::SeqCst) + usize::from(rt.background_busy);
        LocalStatus {
            enabled,
            base_url: local.base_url.clone(),
            ollama_available,
            ollama_version: rt.ollama_version.clone(),
            active_profile: rt.active_profile.clone(),
            active_model: rt.active_model.clone(),
            loaded_model: rt.loaded_model.clone(),
            gpu_ratio_pct: rt.gpu_ratio_pct,
            vram_used_mb: rt.vram_used_mb,
            ram_used_mb: rt.system.ram_used_mb,
            ram_total_mb: rt.system.ram_total_mb,
            gpu_temp_c: rt.system.gpu_temp_c,
            gpu_util_pct: rt.system.gpu_util_pct,
            paused_for_thermal: rt.paused_for_thermal,
            profiles,
            fallback_reason,
            queue_len,
            background_busy: rt.background_busy,
            last_rewrite_at: rt.last_rewrite_at,
            min_refresh_secs: local.min_refresh_secs,
            score_delta_threshold: local.score_delta_threshold,
            config_error,
            ollama_install_hint: if ollama_available == Some(false) {
                Some(
                    "Cài Ollama từ ollama.com rồi chạy: ollama pull qwen2.5:3b-instruct-q4_K_M && ollama pull qwen2.5:7b-instruct-q4_K_M"
                        .into(),
                )
            } else {
                None
            },
        }
    }

    // ------------------------------------------------------------------ background loops

    pub fn start(self: Arc<Self>) {
        let monitor_svc = self.clone();
        tokio::spawn(async move { monitor_svc.monitor_loop().await });
        let bg_svc = self;
        tokio::spawn(async move {
            // Startup: load saved benchmarks, check Ollama and self-benchmark if enabled.
            bg_svc.ensure_benchmarks_loaded().await;
            match bg_svc.load_config() {
                Ok(cfg) => {
                    let enabled = bg_svc.effective_enabled(&cfg.local).await.unwrap_or(false);
                    if enabled {
                        if let Err(err) = bg_svc.recheck().await {
                            tracing::warn!(error = %err, "kiểm tra model local thất bại");
                        }
                    } else if let Ok(client) = OllamaClient::new(&cfg.local.base_url) {
                        match tokio::time::timeout(OLLAMA_STATUS_TIMEOUT, client.version()).await {
                            Ok(Ok(version)) => {
                                let mut rt = bg_svc.runtime.write().unwrap();
                                rt.ollama_available = Some(true);
                                rt.ollama_version = Some(version);
                            }
                            _ => {
                                bg_svc.runtime.write().unwrap().ollama_available = Some(false);
                            }
                        }
                    }
                }
                Err(err) => tracing::warn!(error = %err, "không đọc được cấu hình model local"),
            }
            bg_svc.background_loop().await;
        });
    }

    async fn monitor_loop(&self) {
        loop {
            let sample = sample_system().await;
            let (limit, resume) = match self.load_config() {
                Ok(cfg) => (cfg.local.thermal_limit_c, cfg.local.thermal_resume_c),
                Err(_) => (85.0, 80.0),
            };
            let paused = {
                let mut gate = self.thermal_gate.lock().unwrap();
                gate.update(sample.gpu_temp_c, limit, resume)
            };
            {
                let mut rt = self.runtime.write().unwrap();
                rt.system = sample;
                rt.paused_for_thermal = paused;
            }
            tokio::time::sleep(Duration::from_secs(MONITOR_INTERVAL_SECS)).await;
        }
    }

    async fn background_loop(&self) {
        tokio::time::sleep(Duration::from_secs(8)).await;
        loop {
            let poll_secs = self
                .load_config()
                .map(|c| c.local.background_poll_secs)
                .unwrap_or(30)
                .clamp(10, 300);
            self.background_tick().await;
            tokio::time::sleep(Duration::from_secs(poll_secs)).await;
        }
    }

    async fn background_tick(&self) {
        let Ok(provider) = self.provider() else {
            return;
        };
        let Ok(cfg) = self.load_config() else {
            return;
        };
        let enabled = self.effective_enabled(&cfg.local).await.unwrap_or(false);
        if !enabled {
            return;
        }
        if self.runtime.read().unwrap().paused_for_thermal {
            return;
        }
        let fast_ok = {
            let rt = self.runtime.read().unwrap();
            rt.benchmarks
                .get(PROFILE_FAST)
                .map(|r| r.ok)
                .unwrap_or(false)
        };
        let now = Utc::now();
        let mut templates: Vec<InsightTemplate> = Vec::new();
        match build_market_insight(provider.as_ref(), now).await {
            Ok(t) => templates.push(t),
            Err(err) => tracing::debug!(error = %err, "bỏ qua nhận định thị trường"),
        }
        let watchlist = self.store.watchlist().await.unwrap_or_default();
        for item in watchlist.into_iter().take(30) {
            match build_symbol_insight(provider.as_ref(), &item.symbol, now).await {
                Ok(t) => templates.push(t),
                Err(err) => {
                    tracing::debug!(symbol = %item.symbol, error = %err, "bỏ qua nhận định mã")
                }
            }
        }

        for tpl in templates {
            let key = scope_key(tpl.insight.symbol.as_deref());
            let cached = match self.store.get_insight(&key, &tpl.data_hash).await {
                Ok(Some(row)) => serde_json::from_str::<Insight>(&row.insight_json).ok(),
                _ => None,
            };
            if let Some(existing) = cached.as_ref() {
                if existing.is_rewritten() {
                    continue;
                }
            } else {
                let _ = self.cache_insight(&key, &tpl.data_hash, &tpl.insight).await;
            }
            if !fast_ok {
                continue;
            }
            {
                let rt = self.runtime.read().unwrap();
                let prev = rt
                    .policy
                    .get(&key)
                    .map(|p| (p.last_score, p.last_rewrite_at));
                if !background_eligible(
                    prev,
                    tpl.score,
                    now,
                    cfg.local.score_delta_threshold,
                    cfg.local.min_refresh_secs,
                ) {
                    continue;
                }
            }
            if self.user_pending.load(Ordering::SeqCst) > 0 {
                continue;
            }
            let Ok(_guard) = self.work.try_lock() else {
                continue;
            };
            if self.user_pending.load(Ordering::SeqCst) > 0
                || self.runtime.read().unwrap().paused_for_thermal
            {
                continue;
            }
            self.runtime.write().unwrap().background_busy = true;
            let result = self.rewrite_template(&cfg.local, PROFILE_FAST, &tpl).await;
            self.runtime.write().unwrap().background_busy = false;
            match result {
                Ok(insight) => {
                    let _ = self.cache_insight(&key, &tpl.data_hash, &insight).await;
                    self.record_policy(&key, tpl.score, Utc::now());
                }
                Err(reason) => {
                    tracing::debug!(scope = %key, error = %reason, "viết lại nền thất bại, giữ mẫu");
                    self.set_fallback(Some(reason));
                }
            }
        }
        let _ = self.store.prune_insights(CACHE_KEEP_PER_SCOPE).await;
    }
}

fn failed_record(err: CoreError, at: DateTime<Utc>) -> BenchmarkRecord {
    let status = match &err {
        CoreError::Ai { code, .. } if code == "OLLAMA_MODEL_MISSING" => "missing",
        _ => "error",
    };
    BenchmarkRecord {
        tps: 0.0,
        ok: false,
        at,
        status: status.into(),
        detail: Some(err.user_message()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::test_support::FakeProvider;
    use chrono::TimeZone;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn ts(minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 18, 4, minute, 0).unwrap()
    }

    #[test]
    fn background_policy_needs_both_cooldown_and_score_delta() {
        let prev = Some((55.0, ts(0)));
        assert!(!background_eligible(prev, 80.0, ts(1), 10.0, 180));
        assert!(!background_eligible(prev, 60.0, ts(5), 10.0, 180));
        assert!(background_eligible(prev, 65.0, ts(3), 10.0, 180));
        assert!(background_eligible(None, 50.0, ts(0), 10.0, 180));
    }

    async fn repo_config_with_url(url: &str) -> PathBuf {
        let raw = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("config")
                .join("models.toml"),
        )
        .unwrap();
        let patched = raw.replace("http://127.0.0.1:11434", url);
        let dir = std::env::temp_dir().join(format!(
            "vni-copilot-local-test-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("models.toml");
        std::fs::write(&path, patched).unwrap();
        path
    }

    async fn service_with_mock(
        chat_reply: Option<&str>,
        benchmarks_ok: bool,
    ) -> (LocalService, MockServer, PathBuf) {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/version"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"version":"0.40.0"})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/ps"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"models":[]})),
            )
            .mount(&server)
            .await;
        if let Some(reply) = chat_reply {
            Mock::given(method("POST"))
                .and(path("/api/chat"))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                    "message": { "content": reply },
                    "prompt_eval_count": 100,
                    "eval_count": 40,
                    "eval_duration": 1_000_000_000u64
                })))
                .mount(&server)
                .await;
        }
        let cfg_path = repo_config_with_url(&server.uri()).await;
        let store = Store::connect("sqlite::memory:").await.unwrap();
        store.set_setting(SETTING_ENABLED, "1").await.unwrap();
        let bench = serde_json::json!({
            "fast": {"tps": 25.0, "ok": benchmarks_ok, "at": "2026-12-18T04:00:00Z", "status": if benchmarks_ok {"ok"} else {"below_threshold"}, "detail": if benchmarks_ok { serde_json::Value::Null } else { serde_json::json!("dưới ngưỡng") }},
            "quality": {"tps": 8.0, "ok": benchmarks_ok, "at": "2026-12-18T04:00:00Z", "status": if benchmarks_ok {"ok"} else {"below_threshold"}, "detail": if benchmarks_ok { serde_json::Value::Null } else { serde_json::json!("dưới ngưỡng") }}
        });
        store
            .set_setting(SETTING_BENCHMARKS, &bench.to_string())
            .await
            .unwrap();
        let svc = LocalService::new(cfg_path.clone(), store);
        svc.set_provider(Some(Arc::new(FakeProvider)));
        (svc, server, cfg_path)
    }

    #[tokio::test]
    async fn template_insight_works_without_ollama_and_is_cached() {
        let (svc, _server, cfg_path) = service_with_mock(None, true).await;
        let first = svc.get_insight(Some("VCB"), false).await.unwrap();
        assert!(!first.rewritten && !first.cached);
        assert_eq!(first.insight.source, "template");
        let second = svc.get_insight(Some("VCB"), false).await.unwrap();
        assert!(second.cached);
        assert_eq!(second.insight.data_hash, first.insight.data_hash);
        let market = svc.get_insight(None, false).await.unwrap();
        assert_eq!(market.insight.scope, "market");
        let _ = std::fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[tokio::test]
    async fn user_rewrite_uses_quality_profile_and_caches_result() {
        let reply = r#"{"summary":"Nhận định tham khảo cho mã này.","bullets":["Diễn đạt lại ngắn gọn theo mẫu."]}"#;
        let (svc, _server, cfg_path) = service_with_mock(Some(reply), true).await;
        let res = svc.get_insight(Some("VCB"), true).await.unwrap();
        assert!(res.rewritten, "fallback: {:?}", res.fallback_reason);
        assert_eq!(res.insight.source, "local:quality");
        assert_eq!(res.insight.bullets.len(), 1);
        assert!(res.insight.summary.contains("tham khảo"));
        let cached = svc.get_insight(Some("VCB"), false).await.unwrap();
        assert!(cached.cached && cached.rewritten);
        assert_eq!(cached.insight.source, "local:quality");
        let status = svc.status().await;
        assert_eq!(status.active_profile.as_deref(), Some("quality"));
        let _ = std::fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[tokio::test]
    async fn rewrite_falls_back_when_model_invents_numbers_or_profile_disabled() {
        let invented =
            r#"{"summary":"Giá sẽ tăng 99,9% trong tuần tới.","bullets":["Kỳ vọng mạnh."]}"#;
        let (svc, _server, cfg_path) = service_with_mock(Some(invented), true).await;
        let res = svc.get_insight(Some("VCB"), true).await.unwrap();
        assert!(!res.rewritten);
        assert_eq!(res.insight.source, "template");
        assert!(res.fallback_reason.unwrap().contains("số liệu"));
        let _ = std::fs::remove_dir_all(cfg_path.parent().unwrap());

        let (svc2, _s2, cfg2) = service_with_mock(Some(invented), false).await;
        let res2 = svc2.get_insight(Some("VCB"), true).await.unwrap();
        assert!(!res2.rewritten);
        assert!(res2.fallback_reason.unwrap().contains("dưới ngưỡng"));
        let _ = std::fs::remove_dir_all(cfg2.parent().unwrap());
    }

    #[tokio::test]
    async fn disabled_rewrite_returns_template_reason() {
        let (svc, _server, cfg_path) = service_with_mock(None, true).await;
        svc.store.set_setting(SETTING_ENABLED, "0").await.unwrap();
        let res = svc.get_insight(None, true).await.unwrap();
        assert!(!res.rewritten);
        assert!(res.fallback_reason.unwrap().contains("đang tắt"));
        let _ = std::fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    /// Real hardware self-check (needs Ollama running and both Qwen2.5 models pulled):
    /// `cargo test -p vni-copilot-ai real_ollama -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "requires real Ollama with both Qwen2.5 models pulled"]
    async fn real_ollama_benchmark_rewrite_and_cache() {
        let cfg_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("config")
            .join("models.toml");
        let store = Store::connect("sqlite::memory:").await.unwrap();
        store.set_setting(SETTING_ENABLED, "1").await.unwrap();
        let svc = LocalService::new(cfg_path, store);
        svc.set_provider(Some(Arc::new(FakeProvider)));

        let after_benchmark = svc.set_enabled(true).await.unwrap();
        println!(
            "STATUS_AFTER_BENCHMARK={}",
            serde_json::to_string(&after_benchmark).unwrap()
        );
        let rewrite = svc.get_insight(Some("VCB"), true).await.unwrap();
        println!("REWRITE={}", serde_json::to_string(&rewrite).unwrap());
        let after_rewrite = svc.status().await;
        println!(
            "STATUS_AFTER_REWRITE={}",
            serde_json::to_string(&after_rewrite).unwrap()
        );
        let cached = svc.get_insight(Some("VCB"), false).await.unwrap();
        println!("CACHED={}", serde_json::to_string(&cached).unwrap());
        let client = OllamaClient::new("http://127.0.0.1:11434").unwrap();
        let loaded = client.loaded_models().await.unwrap();
        let ps: Vec<serde_json::Value> = loaded
            .iter()
            .map(|m| {
                serde_json::json!({
                    "name": m.display_name(),
                    "size": m.size,
                    "size_vram": m.size_vram,
                    "gpu_ratio_pct": m.gpu_ratio_pct()
                })
            })
            .collect();
        println!("API_PS={}", serde_json::to_string(&ps).unwrap());
    }
}
