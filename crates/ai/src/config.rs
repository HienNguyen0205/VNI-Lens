//! Model/pricing configuration loaded from `config/models.toml`.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, FixedOffset, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use vni_copilot_core::CoreError;

const DEFAULT_MAX_TOKENS: u32 = 2048;
const MAX_TOKENS_CAP: u32 = 64_000;
pub const REQUIRED_TASKS: [&str; 2] = ["analysis", "chat"];

fn default_max_tokens() -> u32 {
    DEFAULT_MAX_TOKENS
}

fn default_budget() -> f64 {
    2.0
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
