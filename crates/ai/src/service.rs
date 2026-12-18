//! AI service: structured symbol analysis, context-aware chat with pre-computed
//! data, daily budget enforcement and usage accounting via the local OpenCode service.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vni_copilot_core::{CoreError, MarketDataProvider};
use vni_copilot_data::{AnalysisRecord, Store, UsageRecord, UsageSummary};

use crate::config::{estimate_cost_usd, vn_day_start_utc, ModelsConfig, TaskModel};
use crate::opencode::{OpenCodeClient, OpenCodeConnection, Usage};
use crate::tools::{
    build_market_context, build_symbol_context, ContextSnapshot, MarketTools, ToolTrace,
};

pub const DISCLAIMER: &str = "Thông tin mang tính tham khảo, không phải khuyến nghị đầu tư.";

const MAX_ANALYSIS_ATTEMPTS: usize = 2;
const MAX_CHAT_MESSAGES: usize = 24;
const MAX_CHAT_CHARS: usize = 8_000;
const MAX_BUDGET_USD: f64 = 1000.0;
const SETTING_BUDGET: &str = "daily_budget_usd";

const SYSTEM_PROMPT: &str = "\
Bạn là trợ lý phân tích thị trường chứng khoán Việt Nam trong ứng dụng VN Market Copilot.

Nguyên tắc bắt buộc:
- Chỉ dùng số liệu từ BỐI CẢNH DỮ LIỆU được cung cấp kèm theo. Không bịa số liệu, không tự tính lại chỉ báo kỹ thuật — chỉ báo đã được hệ thống tính sẵn bằng Rust.
- Nêu rõ nguồn dữ liệu và thời điểm lấy dữ liệu (trường meta: source, fetchedAt, stale, demo). Nếu dữ liệu cũ (stale), thiếu, hoặc là dữ liệu demo mô phỏng thì phải nói rõ.
- Giá cổ phiếu theo VND (ví dụ 93200); chỉ số theo điểm. Giá trị giao dịch có thể diễn đạt bằng tỷ đồng.
- Trả lời bằng tiếng Việt, ngắn gọn, có cấu trúc, dễ đọc. Không đưa ra lời khuyên mua/bán chắc chắn; mọi nội dung chỉ mang tính tham khảo và \"không phải khuyến nghị đầu tư\".
- Khi dữ liệu thiếu hoặc không có trong bối cảnh, hãy nói rõ dữ liệu nào không có thay vì suy đoán.";

const ANALYSIS_RETRY_NOTE: &str = "Lần trả lời trước không phải JSON hợp lệ theo cấu trúc yêu cầu. Hãy trả lời lại CHỈ bằng một đối tượng JSON hợp lệ theo đúng cấu trúc trên, không thêm chữ nào ngoài JSON.";

// ---------------------------------------------------------------------------- DTOs

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AiEvent {
    Text {
        text: String,
    },
    Tool {
        name: String,
        summary: String,
        ok: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessageInput {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRunMeta {
    pub model: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: f64,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatResponse {
    pub reply: String,
    pub meta: AiRunMeta,
    pub tool_calls: Vec<ToolTrace>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModelOption {
    pub task: String,
    pub label: String,
    pub model: String,
    #[serde(rename = "inputPerMTok")]
    pub input_per_mtok: f64,
    #[serde(rename = "outputPerMTok")]
    pub output_per_mtok: f64,
    #[serde(rename = "cacheReadPerMTok")]
    pub cache_read_per_mtok: f64,
    #[serde(rename = "cacheWritePerMTok")]
    pub cache_write_per_mtok: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetStatus {
    pub daily_limit_usd: f64,
    pub spent_today_usd: f64,
    pub remaining_usd: f64,
    pub usage: UsageSummary,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiStatus {
    pub configured: bool,
    pub provider_error: Option<String>,
    pub models: Vec<AiModelOption>,
    pub budget: BudgetStatus,
    pub config_path: String,
    pub config_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct TrendAnalysis {
    #[serde(default)]
    pub short_term: String,
    #[serde(default)]
    pub medium_term: String,
    #[serde(default)]
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SupportResistance {
    #[serde(default)]
    pub supports: Vec<f64>,
    #[serde(default)]
    pub resistances: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Scenario {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub thesis: String,
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub invalidation: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct Scenarios {
    #[serde(default)]
    pub bull: Scenario,
    #[serde(default)]
    pub base: Scenario,
    #[serde(default)]
    pub bear: Scenario,
}

/// Structured analysis returned as JSON by the model. Field names are snake_case
/// to match the webview's `AnalysisResult` TypeScript type.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnalysisResult {
    #[serde(default)]
    pub symbol: String,
    #[serde(default)]
    pub as_of: String,
    #[serde(default)]
    pub data_used: Vec<String>,
    #[serde(default)]
    pub missing_data: Vec<String>,
    pub trend: TrendAnalysis,
    pub support_resistance: SupportResistance,
    pub scenarios: Scenarios,
    pub confidence: f64,
    #[serde(default)]
    pub key_risks: Vec<String>,
    #[serde(default)]
    pub disclaimer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_timestamps: Option<BTreeMap<String, String>>,
}

// ---------------------------------------------------------------------------- prompts & parsing

fn analysis_prompt(symbol: &str, context_text: &str) -> String {
    format!(
        "{SYSTEM_PROMPT}\n\n{context_text}\n## NHIỆM VỤ\nPhân tích mã {symbol} dựa trên bối cảnh dữ liệu ở trên và trả lời CHỈ bằng một đối tượng JSON hợp lệ (không bọc markdown, không thêm chữ ngoài JSON) theo cấu trúc:\n{{\n  \"symbol\": \"{symbol}\",\n  \"trend\": {{\"short_term\": \"...\", \"medium_term\": \"...\", \"summary\": \"...\"}},\n  \"support_resistance\": {{\"supports\": [so], \"resistances\": [so]}},\n  \"scenarios\": {{\n    \"bull\": {{\"name\": \"...\", \"thesis\": \"...\", \"target\": \"...\", \"invalidation\": \"...\", \"probability\": 0..100}},\n    \"base\": {{\"name\": \"...\", \"thesis\": \"...\", \"target\": \"...\", \"invalidation\": \"...\", \"probability\": 0..100}},\n    \"bear\": {{\"name\": \"...\", \"thesis\": \"...\", \"target\": \"...\", \"invalidation\": \"...\", \"probability\": 0..100}}\n  }},\n  \"confidence\": 0..1,\n  \"key_risks\": [\"...\"],\n  \"disclaimer\": \"{DISCLAIMER}\"\n}}\nYêu cầu: mức hỗ trợ/kháng cự là số (VND hoặc điểm); mỗi kịch bản tăng (bull), cơ sở (base), giảm (bear) phải có name, thesis, target, invalidation; confidence trong khoảng 0..1; chỉ dùng số liệu có trong bối cảnh và nêu rõ dữ liệu thiếu nếu có."
    )
}

fn retry_prompt(base: &str) -> String {
    format!("{base}\n\n{ANALYSIS_RETRY_NOTE}")
}

fn chat_prompt(history: &[ChatMessageInput], context_text: &str) -> String {
    let mut prompt = format!("{SYSTEM_PROMPT}\n\n{context_text}\n\n## LỊCH SỬ HỘI THOẠI\n");
    for msg in history {
        let role = if msg.role == "user" {
            "Người dùng"
        } else {
            "Trợ lý"
        };
        prompt.push_str(&format!("{role}: {}\n", msg.content));
    }
    prompt.push_str("\nHãy trả lời tin nhắn mới nhất của người dùng bằng tiếng Việt, ngắn gọn, có cấu trúc, chỉ dựa trên bối cảnh dữ liệu ở trên và lịch sử hội thoại. Nếu thiếu dữ liệu hoặc dữ liệu là demo/stale, nói rõ.");
    prompt
}

fn extract_json_object(raw: &str) -> Result<Value, CoreError> {
    let trimmed = raw.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if value.is_object() {
            return Ok(value);
        }
    }
    let start = trimmed
        .find('{')
        .ok_or_else(|| CoreError::Parse("Phản hồi không chứa đối tượng JSON.".into()))?;
    let end = trimmed
        .rfind('}')
        .filter(|end| *end > start)
        .ok_or_else(|| CoreError::Parse("Phản hồi không chứa đối tượng JSON hợp lệ.".into()))?;
    let value: Value = serde_json::from_str(&trimmed[start..=end])
        .map_err(|e| CoreError::Parse(format!("Không đọc được JSON từ phản hồi: {e}")))?;
    if !value.is_object() {
        return Err(CoreError::Parse(
            "Phản hồi không phải đối tượng JSON.".into(),
        ));
    }
    Ok(value)
}

fn parse_analysis(raw: &str) -> Result<AnalysisResult, CoreError> {
    let value = extract_json_object(raw)?;
    let result: AnalysisResult = serde_json::from_value(value).map_err(|e| {
        CoreError::Parse(format!("Kết quả phân tích JSON không đúng cấu trúc: {e}"))
    })?;
    validate_analysis(&result)?;
    Ok(result)
}

fn validate_analysis(result: &AnalysisResult) -> Result<(), CoreError> {
    if result.trend.short_term.trim().is_empty()
        || result.trend.medium_term.trim().is_empty()
        || result.trend.summary.trim().is_empty()
    {
        return Err(CoreError::Parse(
            "Kết quả phân tích thiếu nhận định xu hướng (short_term, medium_term, summary).".into(),
        ));
    }
    if !result.confidence.is_finite() {
        return Err(CoreError::Parse(
            "Độ tin cậy phân tích không hợp lệ.".into(),
        ));
    }
    for (label, scenario) in [
        ("bull", &result.scenarios.bull),
        ("base", &result.scenarios.base),
        ("bear", &result.scenarios.bear),
    ] {
        if scenario.name.trim().is_empty()
            || scenario.thesis.trim().is_empty()
            || scenario.target.trim().is_empty()
            || scenario.invalidation.trim().is_empty()
        {
            return Err(CoreError::Parse(format!(
                "Kịch bản {label} thiếu name/thesis/target/invalidation."
            )));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------- service

pub struct AiService {
    config_path: PathBuf,
    provider: Option<Arc<dyn MarketDataProvider>>,
    store: Store,
    connection: Option<OpenCodeConnection>,
}

impl AiService {
    pub fn new(
        config_path: PathBuf,
        provider: Option<Arc<dyn MarketDataProvider>>,
        store: Store,
    ) -> Self {
        Self {
            config_path,
            provider,
            store,
            connection: None,
        }
    }

    /// Override the discovered OpenCode service connection (tests / custom setups).
    pub fn with_connection(mut self, connection: OpenCodeConnection) -> Self {
        self.connection = Some(connection);
        self
    }

    fn connect(&self) -> Result<OpenCodeClient, CoreError> {
        let connection = match &self.connection {
            Some(connection) => connection.clone(),
            None => OpenCodeConnection::discover()?,
        };
        OpenCodeClient::new(connection)
    }

    fn load_config(&self) -> Result<ModelsConfig, CoreError> {
        ModelsConfig::load(&self.config_path)
    }

    fn provider(&self) -> Result<Arc<dyn MarketDataProvider>, CoreError> {
        self.provider.clone().ok_or_else(|| {
            CoreError::Transport("dịch vụ dữ liệu (sidecar) chưa sẵn sàng cho trợ lý AI".into())
        })
    }

    async fn daily_limit(&self) -> Result<f64, CoreError> {
        if let Some(raw) = self.store.get_setting(SETTING_BUDGET).await? {
            if let Ok(value) = raw.trim().parse::<f64>() {
                if value.is_finite() && value >= 0.0 {
                    return Ok(value);
                }
            }
        }
        Ok(self
            .load_config()
            .map(|c| c.default_daily_budget_usd)
            .unwrap_or(2.0))
    }

    pub async fn usage_today(&self) -> Result<UsageSummary, CoreError> {
        self.store.usage_since(vn_day_start_utc(Utc::now())).await
    }

    pub async fn status(&self) -> AiStatus {
        let (config, config_error) = match self.load_config() {
            Ok(c) => (Some(c), None),
            Err(err) => (None, Some(err.user_message())),
        };
        let models: Vec<AiModelOption> = config
            .as_ref()
            .map(|c| {
                c.tasks
                    .iter()
                    .map(|(task, m)| AiModelOption {
                        task: task.clone(),
                        label: m.label.clone(),
                        model: m.model.clone(),
                        input_per_mtok: m.input_per_mtok,
                        output_per_mtok: m.output_per_mtok,
                        cache_read_per_mtok: m.cache_read_per_mtok,
                        cache_write_per_mtok: m.cache_write_per_mtok,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let fallback_limit = config
            .as_ref()
            .map(|c| c.default_daily_budget_usd)
            .unwrap_or(2.0);
        let setting_limit = self
            .store
            .get_setting(SETTING_BUDGET)
            .await
            .ok()
            .flatten()
            .and_then(|raw| raw.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0);
        let daily_limit_usd = setting_limit.unwrap_or(fallback_limit);
        let (configured, connection_error) = match self.connect() {
            Ok(client) => match client.health().await {
                Ok(()) => (true, None),
                Err(err) => (false, Some(err.user_message())),
            },
            Err(err) => (false, Some(err.user_message())),
        };
        let (usage, usage_error) = match self.usage_today().await {
            Ok(u) => (u, None),
            Err(err) => (UsageSummary::default(), Some(err.user_message())),
        };
        let provider_error = connection_error.or(usage_error);
        let spent_today_usd = usage.cost_usd;
        let remaining_usd = (daily_limit_usd - spent_today_usd).max(0.0);
        AiStatus {
            configured,
            provider_error,
            models,
            budget: BudgetStatus {
                daily_limit_usd,
                spent_today_usd,
                remaining_usd,
                usage,
            },
            config_path: self.config_path.display().to_string(),
            config_error,
        }
    }

    pub async fn set_budget(&self, limit_usd: f64) -> Result<(), CoreError> {
        if !limit_usd.is_finite() || limit_usd < 0.0 || limit_usd > MAX_BUDGET_USD {
            return Err(CoreError::Config(format!(
                "Ngân sách AI phải trong khoảng 0..={MAX_BUDGET_USD} USD"
            )));
        }
        self.store
            .set_setting(SETTING_BUDGET, &format!("{limit_usd}"))
            .await
    }

    // shortcut: budget is re-checked before each API call, so two concurrent AI runs can overshoot the cap by one response; serialize runs if that matters.
    async fn check_budget(&self, limit: f64) -> Result<(), CoreError> {
        let spent = self.usage_today().await?.cost_usd;
        if limit <= 0.0 || spent >= limit {
            return Err(CoreError::BudgetExceeded { spent, limit });
        }
        Ok(())
    }

    async fn record_response(
        &self,
        task: &TaskModel,
        purpose: &str,
        usage: &Usage,
        totals: &mut Usage,
        total_cost: &mut f64,
    ) -> Result<(), CoreError> {
        let cost = estimate_cost_usd(
            task,
            usage.input_tokens,
            usage.output_tokens,
            usage.cache_read_input_tokens,
            usage.cache_creation_input_tokens,
        );
        *total_cost += cost;
        totals.add(usage);
        self.store
            .record_usage(&UsageRecord {
                model: task.model.clone(),
                purpose: purpose.to_string(),
                input_tokens: usage.input_tokens as i64,
                output_tokens: usage.output_tokens as i64,
                cache_read_tokens: usage.cache_read_input_tokens as i64,
                cache_write_tokens: usage.cache_creation_input_tokens as i64,
                cost_usd: cost,
                created_at: Utc::now(),
            })
            .await
    }

    async fn context_for(
        &self,
        tools: &MarketTools,
        symbol: Option<&str>,
        now: DateTime<Utc>,
    ) -> ContextSnapshot {
        match symbol {
            Some(sym) => build_symbol_context(tools, sym, now).await,
            None => build_market_context(tools, now).await,
        }
    }

    /// Run a structured analysis for `symbol` with pre-computed context: ask OpenCode
    /// for JSON, retry once on invalid output, normalize provenance/disclaimer, persist.
    pub async fn analyze_symbol<F: FnMut(AiEvent) + Send>(
        &self,
        symbol: &str,
        _on_event: F,
    ) -> Result<AnalysisRecord, CoreError> {
        let symbol = clean_symbol(symbol)?;
        let started = Instant::now();
        let config = self.load_config()?;
        let task = config.task("analysis")?.clone();
        let client = self.connect()?;
        let limit = self.daily_limit().await?;
        let tools = MarketTools::new(self.provider()?);

        let now = Utc::now();
        let context = build_symbol_context(&tools, &symbol, now).await;
        if context.used.is_empty() {
            return Err(CoreError::Other(format!(
                "Không lấy được dữ liệu cho mã {symbol}: {}",
                context.missing.join("; ")
            )));
        }

        let base_prompt = analysis_prompt(&symbol, &context.text);
        let mut totals = Usage::default();
        let mut total_cost = 0.0f64;
        let mut parsed: Option<AnalysisResult> = None;
        let mut last_parse_error: Option<CoreError> = None;

        for attempt in 0..MAX_ANALYSIS_ATTEMPTS {
            self.check_budget(limit).await?;
            let prompt = if attempt == 0 {
                base_prompt.clone()
            } else {
                retry_prompt(&base_prompt)
            };
            let reply = client.complete(&task.model, &prompt).await?;
            self.record_response(
                &task,
                "analysis",
                &reply.usage,
                &mut totals,
                &mut total_cost,
            )
            .await?;
            match parse_analysis(&reply.text) {
                Ok(result) => {
                    parsed = Some(result);
                    break;
                }
                Err(err) => {
                    tracing::warn!(
                        symbol = %symbol,
                        attempt = attempt + 1,
                        error = %err,
                        "OpenCode trả về kết quả phân tích không hợp lệ"
                    );
                    last_parse_error = Some(err);
                }
            }
        }

        let mut result = match parsed {
            Some(result) => result,
            None => {
                let detail = match last_parse_error {
                    Some(CoreError::Parse(message)) => message,
                    Some(other) => other.user_message(),
                    None => "phản hồi rỗng".into(),
                };
                return Err(CoreError::Parse(format!(
                    "OpenCode không trả về kết quả phân tích JSON hợp lệ sau {MAX_ANALYSIS_ATTEMPTS} lần thử: {detail}"
                )));
            }
        };

        let finished = Utc::now();
        result.symbol = symbol.clone();
        result.as_of = finished.to_rfc3339();
        result.disclaimer = DISCLAIMER.to_string();
        result.confidence = if result.confidence.is_finite() {
            result.confidence.clamp(0.0, 1.0)
        } else {
            0.0
        };
        result.data_used = context.used.clone();
        result.missing_data = context.missing.clone();
        result.data_timestamps = Some(context.timestamps);

        let record = AnalysisRecord {
            id: uuid::Uuid::new_v4().to_string(),
            symbol: symbol.clone(),
            kind: "analysis".into(),
            model: task.model.clone(),
            result_json: serde_json::to_value(&result)
                .map_err(|e| CoreError::Parse(e.to_string()))?,
            input_tokens: totals.input_tokens as i64,
            output_tokens: totals.output_tokens as i64,
            cost_usd: total_cost,
            created_at: finished,
        };
        self.store.save_analysis(&record).await?;
        tracing::info!(
            symbol = %symbol,
            model = %record.model,
            cost_usd = record.cost_usd,
            duration_ms = started.elapsed().as_millis() as u64,
            "AI analysis complete"
        );
        Ok(record)
    }

    /// Context-aware chat using the pre-computed data context and conversation history.
    pub async fn chat<F: FnMut(AiEvent) + Send>(
        &self,
        symbol: Option<&str>,
        history: Vec<ChatMessageInput>,
        _on_event: F,
    ) -> Result<ChatResponse, CoreError> {
        let started = Instant::now();
        let config = self.load_config()?;
        let task = config.task("chat")?.clone();
        let client = self.connect()?;
        let limit = self.daily_limit().await?;
        let symbol = match symbol.map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => Some(clean_symbol(raw)?),
            None => None,
        };
        let history = validate_chat_history(history)?;
        let tools = MarketTools::new(self.provider()?);
        let context = self
            .context_for(&tools, symbol.as_deref(), Utc::now())
            .await;
        self.check_budget(limit).await?;
        let reply = client
            .complete(&task.model, &chat_prompt(&history, &context.text))
            .await?;
        let mut totals = Usage::default();
        let mut total_cost = 0.0f64;
        self.record_response(&task, "chat", &reply.usage, &mut totals, &mut total_cost)
            .await?;
        let reply_text = reply.text.trim().to_string();
        if reply_text.is_empty() {
            return Err(CoreError::Parse("OpenCode trả về câu trả lời rỗng".into()));
        }
        let meta = AiRunMeta {
            model: task.model.clone(),
            input_tokens: totals.input_tokens,
            output_tokens: totals.output_tokens,
            cache_read_tokens: totals.cache_read_input_tokens,
            cache_write_tokens: totals.cache_creation_input_tokens,
            cost_usd: total_cost,
            duration_ms: started.elapsed().as_millis() as u64,
        };
        Ok(ChatResponse {
            reply: reply_text,
            meta,
            tool_calls: Vec::new(),
        })
    }
}

fn clean_symbol(raw: &str) -> Result<String, CoreError> {
    let sym = raw.trim().to_uppercase();
    if sym.is_empty() || sym.len() > 16 || !sym.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(CoreError::Config(format!("Mã không hợp lệ: {raw}")));
    }
    Ok(sym)
}

fn validate_chat_history(
    history: Vec<ChatMessageInput>,
) -> Result<Vec<ChatMessageInput>, CoreError> {
    let total = history.len();
    if total == 0 {
        return Err(CoreError::Config("Cuộc trò chuyện trống".into()));
    }
    if total > MAX_CHAT_MESSAGES {
        return Err(CoreError::Config(format!(
            "Tối đa {MAX_CHAT_MESSAGES} tin nhắn mỗi lượt"
        )));
    }
    let mut out = Vec::with_capacity(total);
    for (idx, msg) in history.into_iter().enumerate() {
        let role = msg.role.trim();
        if role != "user" && role != "assistant" {
            return Err(CoreError::Config("Vai trò tin nhắn không hợp lệ".into()));
        }
        let content = msg.content.trim().to_string();
        if content.is_empty() {
            return Err(CoreError::Config("Tin nhắn rỗng".into()));
        }
        if content.chars().count() > MAX_CHAT_CHARS {
            return Err(CoreError::Config(format!(
                "Tin nhắn quá dài (tối đa {MAX_CHAT_CHARS} ký tự)"
            )));
        }
        if idx + 1 == total && role != "user" {
            return Err(CoreError::Config(
                "Tin nhắn cuối cùng phải là của người dùng".into(),
            ));
        }
        out.push(ChatMessageInput {
            role: role.to_string(),
            content,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::test_support::FakeProvider;
    use serde_json::json;
    use std::collections::{HashMap, VecDeque};
    use std::path::Path;
    use std::sync::Mutex;
    use wiremock::matchers::any;
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    const TEST_PASSWORD: &str = "test-secret";
    const TEST_AUTH: &str = "Basic b3BlbmNvZGU6dGVzdC1zZWNyZXQ=";
    const MODEL: &str = "opencode/deepseek-v4.1-flash-free";

    fn repo_config() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("config")
            .join("models.toml")
    }

    async fn memory_store() -> Store {
        Store::connect("sqlite::memory:").await.unwrap()
    }

    fn analysis_json(symbol: &str) -> String {
        json!({
            "symbol": symbol,
            "trend": {
                "short_term": "Tăng",
                "medium_term": "Tích lũy",
                "summary": "Xu hướng tăng ngắn hạn"
            },
            "support_resistance": {"supports": [90000, 88000], "resistances": [95000]},
            "scenarios": {
                "bull": {"name": "Tăng", "thesis": "Vượt kháng cự", "target": "98000", "invalidation": "Thủng 90000", "probability": 40},
                "base": {"name": "Đi ngang", "thesis": "Tích lũy", "target": "93000", "invalidation": "Mất 88000", "probability": 40},
                "bear": {"name": "Giảm", "thesis": "Thủng hỗ trợ", "target": "85000", "invalidation": "Vượt 95000", "probability": 20}
            },
            "confidence": 0.7,
            "key_risks": ["Rủi ro thị trường chung"],
            "disclaimer": "không phải khuyến nghị đầu tư"
        })
        .to_string()
    }

    fn reply_envelope(
        text: &str,
        input: u64,
        output: u64,
        reasoning: u64,
        cache_read: u64,
        cache_write: u64,
    ) -> Value {
        json!({
            "data": [{
                "id": "a",
                "type": "assistant",
                "content": [{"type": "text", "text": text}],
                "finish": "stop",
                "tokens": {
                    "input": input,
                    "output": output,
                    "reasoning": reasoning,
                    "cache": {"read": cache_read, "write": cache_write}
                }
            }],
            "cursor": {"previous": null, "next": null}
        })
    }

    fn limit_envelope() -> Value {
        json!({
            "data": [{
                "id": "a",
                "type": "assistant",
                "content": [],
                "finish": "error",
                "error": {
                    "type": "provider.free-limit",
                    "message": "Free usage limit reached.",
                    "status": 429,
                    "retryAfterMs": 120000
                }
            }],
            "cursor": {"previous": null, "next": null}
        })
    }

    struct FakeState {
        replies: VecDeque<Value>,
        active: HashMap<String, Value>,
        next_session: usize,
        prompts: Vec<String>,
        created: usize,
        deleted: usize,
    }

    #[derive(Clone)]
    struct FakeOpenCode {
        state: Arc<Mutex<FakeState>>,
    }

    impl FakeOpenCode {
        fn new(replies: Vec<Value>) -> Self {
            Self {
                state: Arc::new(Mutex::new(FakeState {
                    replies: replies.into(),
                    active: HashMap::new(),
                    next_session: 0,
                    prompts: Vec::new(),
                    created: 0,
                    deleted: 0,
                })),
            }
        }

        fn prompts(&self) -> Vec<String> {
            self.state.lock().unwrap().prompts.clone()
        }

        fn created(&self) -> usize {
            self.state.lock().unwrap().created
        }

        fn deleted(&self) -> usize {
            self.state.lock().unwrap().deleted
        }
    }

    impl Respond for FakeOpenCode {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            let auth = request
                .headers
                .get("authorization")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("");
            if auth != TEST_AUTH {
                return ResponseTemplate::new(401)
                    .set_body_json(json!({"error": {"message": "unauthorized"}}));
            }
            let path = request.url.path();
            match (request.method.as_str(), path) {
                ("GET", "/api/info") => {
                    ResponseTemplate::new(200).set_body_json(json!({"version": "2.6.3"}))
                }
                ("POST", "/api/session") => {
                    let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
                    if body["model"]["providerID"] != "opencode"
                        || body["permissions"][0]["effect"] != "deny"
                    {
                        return ResponseTemplate::new(400);
                    }
                    let mut state = self.state.lock().unwrap();
                    let Some(reply) = state.replies.pop_front() else {
                        return ResponseTemplate::new(500);
                    };
                    state.next_session += 1;
                    let sid = format!("ses_test_{}", state.next_session);
                    state.active.insert(sid.clone(), reply);
                    state.created += 1;
                    ResponseTemplate::new(200).set_body_json(json!({"data": {"id": sid}}))
                }
                ("POST", p) if p.starts_with("/api/session/") && p.ends_with("/prompt") => {
                    let sid = p
                        .trim_start_matches("/api/session/")
                        .trim_end_matches("/prompt");
                    let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
                    let mut state = self.state.lock().unwrap();
                    if !state.active.contains_key(sid) {
                        return ResponseTemplate::new(404);
                    }
                    if let Some(text) = body.get("text").and_then(Value::as_str) {
                        state.prompts.push(text.to_string());
                    }
                    ResponseTemplate::new(200).set_body_json(json!({}))
                }
                ("POST", p)
                    if p.starts_with("/api/experimental/session/") && p.ends_with("/wait") =>
                {
                    ResponseTemplate::new(204)
                }
                ("GET", p) if p.starts_with("/api/session/") && p.ends_with("/message") => {
                    let sid = p
                        .trim_start_matches("/api/session/")
                        .trim_end_matches("/message");
                    let state = self.state.lock().unwrap();
                    match state.active.get(sid) {
                        Some(reply) => ResponseTemplate::new(200).set_body_json(reply.clone()),
                        None => ResponseTemplate::new(404),
                    }
                }
                ("DELETE", p) if p.starts_with("/api/session/") => {
                    let sid = p.trim_start_matches("/api/session/");
                    let mut state = self.state.lock().unwrap();
                    state.active.remove(sid);
                    state.deleted += 1;
                    ResponseTemplate::new(204)
                }
                _ => ResponseTemplate::new(404),
            }
        }
    }

    async fn mount_fake(replies: Vec<Value>) -> (MockServer, FakeOpenCode) {
        let server = MockServer::start().await;
        let fake = FakeOpenCode::new(replies);
        Mock::given(any())
            .respond_with(fake.clone())
            .mount(&server)
            .await;
        (server, fake)
    }

    fn service_with(store: Store, server: &MockServer) -> AiService {
        let provider: Arc<dyn MarketDataProvider> = Arc::new(FakeProvider);
        AiService::new(repo_config(), Some(provider), store).with_connection(OpenCodeConnection {
            url: server.uri(),
            password: TEST_PASSWORD.into(),
        })
    }

    #[tokio::test]
    async fn analysis_requests_json_records_usage_and_normalizes_result() {
        let (server, fake) = mount_fake(vec![reply_envelope(
            &analysis_json("WRONG"),
            1000,
            80,
            20,
            300,
            50,
        )])
        .await;
        let store = memory_store().await;
        let service = service_with(store.clone(), &server);
        let record = service
            .analyze_symbol("vcb", |_| {})
            .await
            .expect("analysis succeeds");

        assert_eq!(record.symbol, "VCB");
        assert_eq!(record.kind, "analysis");
        assert_eq!(record.model, MODEL);
        assert_eq!(record.input_tokens, 1000);
        assert_eq!(record.output_tokens, 100);
        assert_eq!(record.cost_usd, 0.0);

        let result = &record.result_json;
        assert_eq!(result["symbol"], "VCB");
        assert_eq!(result["disclaimer"], DISCLAIMER);
        assert_eq!(result["confidence"], 0.7);
        assert_eq!(result["trend"]["short_term"], "Tăng");
        assert_eq!(result["support_resistance"]["supports"][0], 90000.0);
        assert_eq!(result["scenarios"]["bear"]["invalidation"], "Vượt 95000");
        assert!(result["as_of"].as_str().unwrap().contains('T'));
        let used: Vec<&str> = result["data_used"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        for expected in [
            "get_quote",
            "get_ohlcv",
            "get_indicators",
            "get_financials",
            "get_news",
        ] {
            assert!(used.contains(&expected), "missing {expected} in {used:?}");
        }
        assert!(result["missing_data"].as_array().unwrap().is_empty());
        assert_eq!(result["data_timestamps"]["quote"], "2026-12-18T03:00:00Z");
        assert!(result["data_timestamps"]["indicators_1D"].is_string());

        let saved = store.list_analyses(Some("VCB"), 5).await.unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, record.id);
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 1);
        assert_eq!(usage.input_tokens, 1000);
        assert_eq!(usage.output_tokens, 100);
        assert_eq!(usage.cache_read_tokens, 300);
        assert_eq!(usage.cache_write_tokens, 50);
        assert_eq!(usage.cost_usd, 0.0);

        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].contains("BỐI CẢNH DỮ LIỆU — mã VCB"));
        assert!(prompts[0].contains("CHỈ bằng một đối tượng JSON"));
        assert!(prompts[0].contains("\"scenarios\""));
        assert_eq!(fake.created(), 1);
        assert_eq!(fake.deleted(), 1);
    }

    #[tokio::test]
    async fn analysis_retries_once_when_opencode_returns_invalid_json() {
        let (server, fake) = mount_fake(vec![
            reply_envelope("Xin lỗi, tôi chưa thể phân tích.", 500, 50, 0, 0, 0),
            reply_envelope(
                &format!("```json\n{}\n```", analysis_json("VCB")),
                600,
                100,
                0,
                0,
                0,
            ),
        ])
        .await;
        let store = memory_store().await;
        let service = service_with(store.clone(), &server);
        let record = service.analyze_symbol("VCB", |_| {}).await.unwrap();

        assert_eq!(record.result_json["symbol"], "VCB");
        assert_eq!(record.input_tokens, 1100);
        assert_eq!(record.output_tokens, 150);
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 2);
        assert!(prompts[1].contains(ANALYSIS_RETRY_NOTE));
        assert!(prompts[1].contains("BỐI CẢNH DỮ LIỆU — mã VCB"));
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 2);
        assert_eq!(fake.created(), 2);
        assert_eq!(fake.deleted(), 2);
    }

    #[tokio::test]
    async fn analysis_fails_after_two_invalid_json_replies() {
        let (server, fake) = mount_fake(vec![
            reply_envelope("không phải json", 100, 10, 0, 0, 0),
            reply_envelope("{\"trend\":{}}", 100, 10, 0, 0, 0),
        ])
        .await;
        let store = memory_store().await;
        let service = service_with(store.clone(), &server);
        let err = service.analyze_symbol("VCB", |_| {}).await.unwrap_err();

        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Parse);
        assert!(err.user_message().contains("OpenCode"));
        assert_eq!(fake.created(), 2);
        assert_eq!(fake.deleted(), 2);
        assert!(store
            .list_analyses(Some("VCB"), 5)
            .await
            .unwrap()
            .is_empty());
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 2);
    }

    #[tokio::test]
    async fn analysis_surfaces_free_limit_error_and_cleans_up_session() {
        let (server, fake) = mount_fake(vec![limit_envelope()]).await;
        let store = memory_store().await;
        let service = service_with(store.clone(), &server);
        let err = service.analyze_symbol("VCB", |_| {}).await.unwrap_err();

        assert_eq!(err.code(), vni_copilot_core::ErrorCode::RateLimited);
        assert!(err.is_retryable());
        let message = err.user_message();
        assert!(message.contains("miễn phí"), "{message}");
        assert!(message.contains("OpenCode"), "{message}");
        assert!(message.contains("2 phút"), "{message}");
        assert_eq!(fake.created(), 1);
        assert_eq!(fake.deleted(), 1);
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 0);
    }

    #[tokio::test]
    async fn budget_cap_blocks_calls_before_hitting_opencode() {
        let (server, fake) = mount_fake(vec![]).await;
        let store = memory_store().await;
        service_with(store.clone(), &server)
            .set_budget(0.01)
            .await
            .unwrap();
        store
            .record_usage(&UsageRecord {
                model: MODEL.into(),
                purpose: "analysis".into(),
                input_tokens: 10,
                output_tokens: 10,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                cost_usd: 0.02,
                created_at: Utc::now(),
            })
            .await
            .unwrap();
        let service = service_with(store.clone(), &server);
        let err = service.analyze_symbol("VCB", |_| {}).await.unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Budget);
        assert!(err.user_message().contains("ngân sách AI"));

        service_with(store.clone(), &server)
            .set_budget(0.0)
            .await
            .unwrap();
        let err = service
            .chat(
                None,
                vec![ChatMessageInput {
                    role: "user".into(),
                    content: "Xin chào".into(),
                }],
                |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Budget);
        assert_eq!(fake.created(), 0);
        assert!(fake.prompts().is_empty());
    }

    #[tokio::test]
    async fn set_budget_validates_and_persists() {
        let store = memory_store().await;
        let provider: Arc<dyn MarketDataProvider> = Arc::new(FakeProvider);
        let service = AiService::new(repo_config(), Some(provider), store.clone());
        for bad in [-1.0, f64::NAN, f64::INFINITY, 1000.01] {
            assert!(
                service.set_budget(bad).await.is_err(),
                "{bad} should be rejected"
            );
        }
        service.set_budget(3.25).await.unwrap();
        assert_eq!(
            store.get_setting(SETTING_BUDGET).await.unwrap().as_deref(),
            Some("3.25")
        );
        service.set_budget(0.0).await.unwrap();
        assert_eq!(
            store.get_setting(SETTING_BUDGET).await.unwrap().as_deref(),
            Some("0")
        );
        // A corrupt stored value falls back to config default.
        store
            .set_setting(SETTING_BUDGET, "not-a-number")
            .await
            .unwrap();
        assert!((service.daily_limit().await.unwrap() - 2.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn status_exposes_opencode_connection_models_budget_and_usage() {
        let (server, _fake) = mount_fake(vec![]).await;
        let store = memory_store().await;
        store.set_setting(SETTING_BUDGET, "5").await.unwrap();
        let now = Utc::now();
        store
            .record_usage(&UsageRecord {
                model: MODEL.into(),
                purpose: "analysis".into(),
                input_tokens: 100,
                output_tokens: 50,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                cost_usd: 1.25,
                created_at: now,
            })
            .await
            .unwrap();
        // Yesterday's usage must not count toward today's budget.
        store
            .record_usage(&UsageRecord {
                model: MODEL.into(),
                purpose: "analysis".into(),
                input_tokens: 999,
                output_tokens: 999,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
                cost_usd: 99.0,
                created_at: now - chrono::Duration::days(2),
            })
            .await
            .unwrap();

        let service = service_with(store.clone(), &server);
        let status = service.status().await;
        assert!(status.configured);
        assert!(status.config_error.is_none());
        assert!(status.provider_error.is_none());
        assert_eq!(status.models.len(), 3);
        let analysis = status.models.iter().find(|m| m.task == "analysis").unwrap();
        assert_eq!(analysis.model, MODEL);
        assert_eq!(analysis.input_per_mtok, 0.0);
        assert!((status.budget.daily_limit_usd - 5.0).abs() < 1e-9);
        assert!((status.budget.spent_today_usd - 1.25).abs() < 1e-9);
        assert!((status.budget.remaining_usd - 3.75).abs() < 1e-9);
        assert_eq!(status.budget.usage.requests, 1);
        assert!(status.config_path.ends_with("models.toml"));

        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["configured"], true);
        assert_eq!(value["budget"]["dailyLimitUsd"], 5.0);
        assert_eq!(value["budget"]["spentTodayUsd"], 1.25);
        assert_eq!(value["models"][0]["inputPerMTok"], 0.0);
        assert!(value["configPath"]
            .as_str()
            .unwrap()
            .ends_with("models.toml"));

        // Rejected credentials → not configured with a clear error.
        let denied = MockServer::start().await;
        Mock::given(any())
            .respond_with(ResponseTemplate::new(401))
            .mount(&denied)
            .await;
        let unavailable = service_with(memory_store().await, &denied);
        let status = unavailable.status().await;
        assert!(!status.configured);
        assert!(status.provider_error.unwrap().contains("xác thực"));

        // Missing config file is reported, not fatal (fresh store → fallback budget 2.0).
        let broken = AiService::new(
            PathBuf::from("no/such/models.toml"),
            None,
            memory_store().await,
        )
        .with_connection(OpenCodeConnection {
            url: server.uri(),
            password: TEST_PASSWORD.into(),
        });
        let status = broken.status().await;
        assert!(status.config_error.is_some());
        assert!(status.models.is_empty());
        assert!(status.configured);
        assert_eq!(status.budget.daily_limit_usd, 2.0);
        // A stored budget setting still applies when the config file is missing.
        let broken_with_setting = AiService::new(PathBuf::from("no/such/models.toml"), None, store)
            .with_connection(OpenCodeConnection {
                url: server.uri(),
                password: TEST_PASSWORD.into(),
            });
        assert_eq!(
            broken_with_setting.status().await.budget.daily_limit_usd,
            5.0
        );
    }

    #[tokio::test]
    async fn chat_builds_context_history_and_returns_meta() {
        let (server, fake) = mount_fake(vec![
            reply_envelope("Khối ngoại đang bán ròng.", 700, 120, 0, 300, 40),
            reply_envelope("VCB đang tích lũy.", 400, 60, 0, 0, 0),
        ])
        .await;
        let store = memory_store().await;
        let service = service_with(store.clone(), &server);
        let resp = service
            .chat(
                None,
                vec![ChatMessageInput {
                    role: "user".into(),
                    content: "Khối ngoại hôm nay thế nào?".into(),
                }],
                |_| {},
            )
            .await
            .unwrap();
        assert_eq!(resp.reply, "Khối ngoại đang bán ròng.");
        assert!(resp.tool_calls.is_empty());
        assert_eq!(resp.meta.model, MODEL);
        assert_eq!(resp.meta.input_tokens, 700);
        assert_eq!(resp.meta.output_tokens, 120);
        assert_eq!(resp.meta.cache_read_tokens, 300);
        assert_eq!(resp.meta.cache_write_tokens, 40);
        assert_eq!(resp.meta.cost_usd, 0.0);

        let value = serde_json::to_value(&resp).unwrap();
        assert_eq!(value["toolCalls"], json!([]));
        assert!(value["meta"]["costUsd"].is_number());
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 1);
        assert!(prompts[0].contains("toàn thị trường"));
        assert!(prompts[0].contains("Khối ngoại hôm nay thế nào?"));
        assert!(prompts[0].contains("LỊCH SỬ HỘI THOẠI"));

        // Symbol-scoped chat includes that symbol's pre-computed context.
        let resp = service
            .chat(
                Some("vcb"),
                vec![ChatMessageInput {
                    role: "user".into(),
                    content: "Xu hướng VCB?".into(),
                }],
                |_| {},
            )
            .await
            .unwrap();
        assert_eq!(resp.reply, "VCB đang tích lũy.");
        let prompts = fake.prompts();
        assert_eq!(prompts.len(), 2);
        assert!(prompts[1].contains("BỐI CẢNH DỮ LIỆU — mã VCB"));

        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 2);
        assert_eq!(usage.input_tokens, 1100);
        assert_eq!(usage.cache_read_tokens, 300);
    }

    #[tokio::test]
    async fn chat_validates_history_and_symbol() {
        let (server, fake) = mount_fake(vec![]).await;
        let store = memory_store().await;
        let service = service_with(store, &server);
        let call = |history: Vec<ChatMessageInput>| {
            let svc = &service;
            async move { svc.chat(None, history, |_| {}).await.unwrap_err() }
        };
        assert_eq!(
            call(vec![]).await.code(),
            vni_copilot_core::ErrorCode::Config
        );
        assert_eq!(
            call(vec![ChatMessageInput {
                role: "assistant".into(),
                content: "Chào".into()
            }])
            .await
            .code(),
            vni_copilot_core::ErrorCode::Config
        );
        assert_eq!(
            call(vec![ChatMessageInput {
                role: "system".into(),
                content: "x".into()
            }])
            .await
            .code(),
            vni_copilot_core::ErrorCode::Config
        );
        assert_eq!(
            call(vec![ChatMessageInput {
                role: "user".into(),
                content: "   ".into()
            }])
            .await
            .code(),
            vni_copilot_core::ErrorCode::Config
        );
        assert_eq!(
            call(vec![ChatMessageInput {
                role: "user".into(),
                content: "x".repeat(MAX_CHAT_CHARS + 1)
            }])
            .await
            .code(),
            vni_copilot_core::ErrorCode::Config
        );
        let too_many: Vec<ChatMessageInput> = (0..=MAX_CHAT_MESSAGES)
            .map(|i| ChatMessageInput {
                role: if i % 2 == 0 { "user" } else { "assistant" }.into(),
                content: "x".into(),
            })
            .collect();
        assert_eq!(
            call(too_many).await.code(),
            vni_copilot_core::ErrorCode::Config
        );

        let err = service
            .chat(
                Some("VCB; DROP"),
                vec![ChatMessageInput {
                    role: "user".into(),
                    content: "x".into(),
                }],
                |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Config);

        // No provider configured → clear unavailable error.
        let no_provider = AiService::new(repo_config(), None, memory_store().await)
            .with_connection(OpenCodeConnection {
                url: server.uri(),
                password: TEST_PASSWORD.into(),
            });
        let err = no_provider
            .chat(
                None,
                vec![ChatMessageInput {
                    role: "user".into(),
                    content: "x".into(),
                }],
                |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::SidecarUnavailable);
        assert_eq!(fake.created(), 0);
        assert!(fake.prompts().is_empty());
    }
}
