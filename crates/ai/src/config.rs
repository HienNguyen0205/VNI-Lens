//! Model/pricing configuration loaded from `config/models.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use vni_copilot_core::CoreError;

const DEFAULT_MAX_TOKENS: u32 = 2048;
const MAX_TOKENS_CAP: u32 = 64_000;
pub const REQUIRED_TASKS: [&str; 2] = ["analysis", "chat"];
pub const REQUIRED_LOCAL_PROFILES: [&str; 2] = ["fast", "quality"];
pub const LOCAL_MAX_PARAMS_B: f64 = 8.0;
pub const LOCAL_MAX_OUTPUT_TOKENS: u32 = 200;
pub const LOCAL_MIN_INPUT_BUDGET: u32 = 256;
pub const LOCAL_MAX_INPUT_TOKENS: u32 = 1500;
pub const LOCAL_MIN_CTX: u32 = 2048;
pub const LOCAL_MAX_CTX: u32 = 4096;

fn default_max_tokens() -> u32 {
    DEFAULT_MAX_TOKENS
}

fn default_budget() -> f64 {
    2.0
}

fn default_local_base_url() -> String {
    "http://127.0.0.1:11434".into()
}

fn default_min_refresh_secs() -> u64 {
    180
}

fn default_score_delta_threshold() -> f64 {
    10.0
}

fn default_keep_alive() -> String {
    "10m".into()
}

fn default_thermal_limit_c() -> f64 {
    85.0
}

fn default_thermal_resume_c() -> f64 {
    limit_below(default_thermal_limit_c())
}

fn limit_below(limit: f64) -> f64 {
    limit - 5.0
}

fn default_background_poll_secs() -> u64 {
    30
}

fn default_benchmark_tokens() -> u32 {
    24
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LocalProfile {
    pub label: String,
    pub model: String,
    /// Declared parameter count in billions; validated against the 8B ceiling.
    pub params_b: f64,
    #[serde(default = "default_local_num_ctx")]
    pub num_ctx: u32,
    pub max_output_tokens: u32,
    pub min_tokens_per_sec: f64,
}

fn default_local_num_ctx() -> u32 {
    3072
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LocalConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_local_base_url")]
    pub base_url: String,
    #[serde(default = "default_min_refresh_secs")]
    pub min_refresh_secs: u64,
    #[serde(default = "default_score_delta_threshold")]
    pub score_delta_threshold: f64,
    #[serde(default = "default_max_tokens")]
    pub max_input_tokens: u32,
    #[serde(default = "default_keep_alive")]
    pub keep_alive: String,
    #[serde(default = "default_thermal_limit_c")]
    pub thermal_limit_c: f64,
    #[serde(default = "default_thermal_resume_c")]
    pub thermal_resume_c: f64,
    #[serde(default = "default_background_poll_secs")]
    pub background_poll_secs: u64,
    #[serde(default = "default_benchmark_tokens")]
    pub benchmark_tokens: u32,
    #[serde(default)]
    pub profiles: BTreeMap<String, LocalProfile>,
}

impl Default for LocalConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            base_url: default_local_base_url(),
            min_refresh_secs: default_min_refresh_secs(),
            score_delta_threshold: default_score_delta_threshold(),
            max_input_tokens: LOCAL_MAX_INPUT_TOKENS,
            keep_alive: default_keep_alive(),
            thermal_limit_c: default_thermal_limit_c(),
            thermal_resume_c: default_thermal_resume_c(),
            background_poll_secs: default_background_poll_secs(),
            benchmark_tokens: default_benchmark_tokens(),
            profiles: BTreeMap::new(),
        }
    }
}

/// Best-effort parameter size parsed from a model tag like `qwen2.5:7b-instruct-q4_K_M`.
fn model_params_b(model: &str) -> Option<f64> {
    let bytes = model.as_bytes();
    for (idx, b) in bytes.iter().enumerate() {
        if *b != b'b' && *b != b'B' {
            continue;
        }
        let mut start = idx;
        while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
            start -= 1;
        }
        if start == idx {
            continue;
        }
        if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
            continue;
        }
        if let Ok(value) = model[start..idx].parse::<f64>() {
            return Some(value);
        }
    }
    None
}

impl LocalConfig {
    pub fn profile(&self, name: &str) -> Result<&LocalProfile, CoreError> {
        self.profiles.get(name).ok_or_else(|| {
            CoreError::Config(format!(
                "không có profile model cục bộ '{name}' trong [local.profiles]"
            ))
        })
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        let base = self.base_url.trim().trim_end_matches('/');
        if !(base.starts_with("http://") || base.starts_with("https://")) || base.len() > 256 {
            return Err(CoreError::Config(
                "local.base_url phải là URL http(s) hợp lệ".into(),
            ));
        }
        if !(120..=300).contains(&self.min_refresh_secs) {
            return Err(CoreError::Config(
                "local.min_refresh_secs phải trong 120..=300 giây (2–5 phút)".into(),
            ));
        }
        if !self.score_delta_threshold.is_finite()
            || self.score_delta_threshold <= 0.0
            || self.score_delta_threshold > 100.0
        {
            return Err(CoreError::Config(
                "local.score_delta_threshold phải trong (0, 100]".into(),
            ));
        }
        if !(LOCAL_MIN_INPUT_BUDGET..=LOCAL_MAX_INPUT_TOKENS).contains(&self.max_input_tokens) {
            return Err(CoreError::Config(format!(
                "local.max_input_tokens phải trong {LOCAL_MIN_INPUT_BUDGET}..={LOCAL_MAX_INPUT_TOKENS}"
            )));
        }
        if self.keep_alive.trim().is_empty() || self.keep_alive.len() > 32 {
            return Err(CoreError::Config(
                "local.keep_alive không được rỗng hoặc quá 32 ký tự".into(),
            ));
        }
        if !self.thermal_limit_c.is_finite()
            || !self.thermal_resume_c.is_finite()
            || self.thermal_limit_c < 50.0
            || self.thermal_limit_c > 110.0
            || self.thermal_resume_c < 40.0
            || self.thermal_resume_c >= self.thermal_limit_c
        {
            return Err(CoreError::Config(
                "local.thermal_limit_c/thermal_resume_c không hợp lệ (resume < limit, 50..=110°C)"
                    .into(),
            ));
        }
        if !(10..=300).contains(&self.background_poll_secs) {
            return Err(CoreError::Config(
                "local.background_poll_secs phải trong 10..=300".into(),
            ));
        }
        if !(8..=64).contains(&self.benchmark_tokens) {
            return Err(CoreError::Config(
                "local.benchmark_tokens phải trong 8..=64".into(),
            ));
        }
        for name in REQUIRED_LOCAL_PROFILES {
            if !self.profiles.contains_key(name) {
                return Err(CoreError::Config(format!(
                    "thiếu [local.profiles.{name}] trong config/models.toml"
                )));
            }
        }
        for (name, profile) in &self.profiles {
            if profile.label.trim().is_empty() || profile.model.trim().is_empty() {
                return Err(CoreError::Config(format!(
                    "local.profiles.{name} thiếu label hoặc model"
                )));
            }
            if !profile.params_b.is_finite()
                || profile.params_b <= 0.0
                || profile.params_b > LOCAL_MAX_PARAMS_B
            {
                return Err(CoreError::Config(format!(
                    "local.profiles.{name}.params_b phải trong (0, {LOCAL_MAX_PARAMS_B}] — không dùng model >8B"
                )));
            }
            if let Some(parsed) = model_params_b(&profile.model) {
                if parsed > LOCAL_MAX_PARAMS_B {
                    return Err(CoreError::Config(format!(
                        "local.profiles.{name}.model có tham số {parsed}B > {LOCAL_MAX_PARAMS_B}B"
                    )));
                }
            }
            if !(LOCAL_MIN_CTX..=LOCAL_MAX_CTX).contains(&profile.num_ctx) {
                return Err(CoreError::Config(format!(
                    "local.profiles.{name}.num_ctx phải trong {LOCAL_MIN_CTX}..={LOCAL_MAX_CTX}"
                )));
            }
            if profile.max_output_tokens == 0 || profile.max_output_tokens > LOCAL_MAX_OUTPUT_TOKENS
            {
                return Err(CoreError::Config(format!(
                    "local.profiles.{name}.max_output_tokens phải trong 1..={LOCAL_MAX_OUTPUT_TOKENS}"
                )));
            }
            if !profile.min_tokens_per_sec.is_finite() || profile.min_tokens_per_sec <= 0.0 {
                return Err(CoreError::Config(format!(
                    "local.profiles.{name}.min_tokens_per_sec phải > 0"
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TaskModel {
    pub label: String,
    pub model: String,
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
    #[serde(default)]
    pub cache_read_per_mtok: f64,
    #[serde(default)]
    pub cache_write_per_mtok: f64,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelsConfig {
    #[serde(default = "default_budget")]
    pub default_daily_budget_usd: f64,
    pub tasks: BTreeMap<String, TaskModel>,
    #[serde(default)]
    pub local: LocalConfig,
}

impl ModelsConfig {
    pub fn load(path: &Path) -> Result<Self, CoreError> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| CoreError::Config(format!("không đọc được {}: {e}", path.display())))?;
        let cfg: ModelsConfig = toml::from_str(&raw)
            .map_err(|e| CoreError::Config(format!("config/models.toml không hợp lệ: {e}")))?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        if !self.default_daily_budget_usd.is_finite() || self.default_daily_budget_usd < 0.0 {
            return Err(CoreError::Config(
                "default_daily_budget_usd không hợp lệ".into(),
            ));
        }
        for task in REQUIRED_TASKS {
            if !self.tasks.contains_key(task) {
                return Err(CoreError::Config(format!(
                    "thiếu [tasks.{task}] trong config/models.toml"
                )));
            }
        }
        for (name, task) in &self.tasks {
            if task.model.trim().is_empty() {
                return Err(CoreError::Config(format!("tasks.{name}.model rỗng")));
            }
            if task.label.trim().is_empty() {
                return Err(CoreError::Config(format!("tasks.{name}.label rỗng")));
            }
            for (field, value) in [
                ("input_per_mtok", task.input_per_mtok),
                ("output_per_mtok", task.output_per_mtok),
                ("cache_read_per_mtok", task.cache_read_per_mtok),
                ("cache_write_per_mtok", task.cache_write_per_mtok),
            ] {
                if !value.is_finite() || value < 0.0 {
                    return Err(CoreError::Config(format!(
                        "tasks.{name}.{field} không hợp lệ"
                    )));
                }
            }
            if task.max_tokens == 0 || task.max_tokens > MAX_TOKENS_CAP {
                return Err(CoreError::Config(format!(
                    "tasks.{name}.max_tokens phải trong 1..={MAX_TOKENS_CAP}"
                )));
            }
        }
        self.local.validate()?;
        Ok(())
    }

    pub fn task(&self, name: &str) -> Result<&TaskModel, CoreError> {
        self.tasks
            .get(name)
            .ok_or_else(|| CoreError::Config(format!("không có tác vụ AI '{name}' trong cấu hình")))
    }
}

/// Estimate USD cost for one API response. Prices are per million tokens.
pub fn estimate_cost_usd(
    task: &TaskModel,
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
) -> f64 {
    let per_tok = |price: f64| price / 1_000_000.0;
    input_tokens as f64 * per_tok(task.input_per_mtok)
        + output_tokens as f64 * per_tok(task.output_per_mtok)
        + cache_read_tokens as f64 * per_tok(task.cache_read_per_mtok)
        + cache_write_tokens as f64 * per_tok(task.cache_write_per_mtok)
}

/// Start of the current calendar day in Vietnam (UTC+7) as a UTC instant.
pub fn vn_day_start_utc(now: DateTime<Utc>) -> DateTime<Utc> {
    let tz = FixedOffset::east_opt(7 * 3600).expect("valid +07:00 offset");
    let local = now.with_timezone(&tz);
    let midnight = tz
        .from_local_datetime(
            &local
                .date_naive()
                .and_hms_opt(0, 0, 0)
                .expect("midnight is valid"),
        )
        .single()
        .expect("fixed offset has no gaps");
    midnight.with_timezone(&Utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_config() -> ModelsConfig {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("config")
            .join("models.toml");
        ModelsConfig::load(&path).expect("config/models.toml loads")
    }

    #[test]
    fn repo_config_parses_and_has_required_tasks() {
        let cfg = repo_config();
        assert!(cfg.tasks.contains_key("analysis"));
        assert!(cfg.tasks.contains_key("chat"));
        let analysis = cfg.task("analysis").unwrap();
        assert_eq!(analysis.label, "Phân tích mã");
        assert_eq!(analysis.model, "opencode/deepseek-v4.1-flash-free");
        assert!(analysis.max_tokens >= 2048);
        assert!(analysis.input_per_mtok >= 0.0);
        assert_eq!(estimate_cost_usd(analysis, 1_000_000, 1_000_000, 0, 0), 0.0);
        assert!(cfg.task("nope").is_err());
    }

    #[test]
    fn cost_estimate_uses_all_token_types() {
        let task = TaskModel {
            label: "x".into(),
            model: "m".into(),
            input_per_mtok: 2.0,
            output_per_mtok: 10.0,
            cache_read_per_mtok: 0.2,
            cache_write_per_mtok: 2.5,
            max_tokens: 100,
        };
        // 1M input = 2, 100k output = 1, 500k cache read = 0.1, 200k cache write = 0.5
        let cost = estimate_cost_usd(&task, 1_000_000, 100_000, 500_000, 200_000);
        assert!((cost - 3.6).abs() < 1e-9);
        assert_eq!(estimate_cost_usd(&task, 0, 0, 0, 0), 0.0);
    }

    #[test]
    fn validation_rejects_bad_configs() {
        let mut cfg = repo_config();
        cfg.tasks.remove("chat");
        assert!(cfg.validate().is_err());

        let mut cfg = repo_config();
        cfg.tasks.get_mut("analysis").unwrap().model = "  ".into();
        assert!(cfg.validate().is_err());

        let mut cfg = repo_config();
        cfg.tasks.get_mut("analysis").unwrap().output_per_mtok = -1.0;
        assert!(cfg.validate().is_err());

        let mut cfg = repo_config();
        cfg.tasks.get_mut("analysis").unwrap().max_tokens = 0;
        assert!(cfg.validate().is_err());

        let err = ModelsConfig::load(Path::new("definitely/not/here.toml")).unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Config);
    }

    #[test]
    fn local_config_is_bounded_and_rejects_large_models() {
        let cfg = repo_config();
        assert!(!cfg.local.enabled, "local rewrite is opt-in by default");
        assert_eq!(cfg.local.profile("fast").unwrap().params_b, 3.0);
        assert_eq!(cfg.local.profile("quality").unwrap().params_b, 7.0);
        assert_eq!(
            cfg.local.profile("fast").unwrap().model,
            "qwen2.5:3b-instruct-q4_K_M"
        );
        assert_eq!(model_params_b("qwen2.5:7b-instruct-q4_K_M"), Some(7.0));

        let mut bad = cfg.clone();
        bad.local.profiles.get_mut("fast").unwrap().num_ctx = 8192;
        assert!(bad.validate().is_err());
        let mut bad = cfg.clone();
        bad.local
            .profiles
            .get_mut("quality")
            .unwrap()
            .max_output_tokens = 512;
        assert!(bad.validate().is_err());
        let mut bad = cfg.clone();
        bad.local.profiles.get_mut("quality").unwrap().model = "qwen2.5:14b".into();
        assert!(bad.validate().is_err());
        let mut bad = cfg.clone();
        bad.local.profiles.get_mut("quality").unwrap().params_b = 9.0;
        assert!(bad.validate().is_err());
        let mut bad = cfg.clone();
        bad.local.min_refresh_secs = 30;
        assert!(bad.validate().is_err());
        let mut bad = cfg.clone();
        bad.local.max_input_tokens = 4000;
        assert!(bad.validate().is_err());
        let mut bad = cfg.clone();
        bad.local.profiles.remove("quality");
        assert!(bad.validate().is_err());
    }

    #[test]
    fn vn_day_starts_at_utc_1700_previous_day() {
        let now = Utc.with_ymd_and_hms(2026, 12, 18, 3, 30, 0).unwrap(); // 10:30 in VN
        let start = vn_day_start_utc(now);
        assert_eq!(start, Utc.with_ymd_and_hms(2026, 12, 17, 17, 0, 0).unwrap());
        // Just after VN midnight rolls over to the new day.
        let late = Utc.with_ymd_and_hms(2026, 12, 18, 17, 5, 0).unwrap();
        assert_eq!(
            vn_day_start_utc(late),
            Utc.with_ymd_and_hms(2026, 12, 18, 17, 0, 0).unwrap()
        );
    }
}
