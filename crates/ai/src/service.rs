//! AI service: structured symbol analysis, context-aware chat with tool use,
//! daily budget enforcement and usage accounting.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use vni_copilot_core::{CoreError, MarketDataProvider};
use vni_copilot_data::{AnalysisRecord, Store, UsageRecord, UsageSummary};

use crate::client::{
    base_url_from_env, ApiMessage, ClaudeClient, ContentBlock, StreamRequest, ToolChoice, ToolDef,
    Usage,
};
use crate::config::{estimate_cost_usd, vn_day_start_utc, ModelsConfig, TaskModel};
use crate::tools::{
    build_market_context, build_symbol_context, data_tool_defs, ContextSnapshot, MarketTools,
    ToolTrace,
};

pub const DISCLAIMER: &str = "Thông tin mang tính tham khảo, không phải khuyến nghị đầu tư.";
pub const SUBMIT_ANALYSIS_TOOL: &str = "submit_analysis";

const MAX_TOOL_ROUNDS: usize = 6;
const MAX_TOOL_CALLS_PER_RUN: usize = 16;
const MAX_CHAT_MESSAGES: usize = 24;
const MAX_CHAT_CHARS: usize = 8_000;
const MAX_BUDGET_USD: f64 = 1000.0;
const SETTING_BUDGET: &str = "daily_budget_usd";

const SYSTEM_PROMPT: &str = "\
Bạn là trợ lý phân tích thị trường chứng khoán Việt Nam trong ứng dụng VN Market Copilot.

Nguyên tắc bắt buộc:
- Chỉ dùng số liệu từ bối cảnh dữ liệu được cung cấp hoặc từ các công cụ (get_quote, get_ohlcv, get_financials, get_indicators, get_news, get_market_breadth, get_foreign_flow). Không bịa số liệu, không tự tính lại chỉ báo kỹ thuật — luôn lấy chỉ báo đã tính sẵn từ get_indicators.
- Nêu rõ nguồn dữ liệu và thời điểm lấy dữ liệu (trường meta: source, fetchedAt, stale, demo). Nếu dữ liệu cũ (stale), thiếu, hoặc là dữ liệu demo mô phỏng thì phải nói rõ.
- Giá cổ phiếu theo VND (ví dụ 93200); chỉ số theo điểm. Giá trị giao dịch có thể diễn đạt bằng tỷ đồng.
- Trả lời bằng tiếng Việt, ngắn gọn, có cấu trúc, dễ đọc. Không đưa ra lời khuyên mua/bán chắc chắn; mọi nội dung chỉ mang tính tham khảo và \"không phải khuyến nghị đầu tư\".
- Khi công cụ báo lỗi hoặc thiếu dữ liệu, hãy nói rõ dữ liệu nào không lấy được thay vì suy đoán.";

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

/// Structured analysis returned by the `submit_analysis` tool. Field names are
/// snake_case to match the webview's `AnalysisResult` TypeScript type.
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

// ---------------------------------------------------------------------------- prompts & schemas

fn system_blocks(context_text: &str) -> Vec<ContentBlock> {
    vec![
        ContentBlock::cached_text(SYSTEM_PROMPT),
        ContentBlock::cached_text(context_text),
    ]
}

fn analysis_instruction(symbol: &str) -> String {
    format!(
        "Hãy phân tích mã {symbol} dựa trên bối cảnh dữ liệu trong system prompt. Bạn có thể gọi thêm công cụ dữ liệu nếu cần (ví dụ nến tuần 1W, độ rộng thị trường, khối ngoại, tin tức).\n\
         Khi đã đủ thông tin, BẮT BUỘC gọi công cụ `{SUBMIT_ANALYSIS_TOOL}` với kết quả có cấu trúc: trend (short_term, medium_term, summary), support_resistance (supports, resistances), scenarios (bull, base, bear — mỗi kịch bản có name, thesis, target, invalidation, probability), confidence (0..1), key_risks, disclaimer=\"{DISCLAIMER}\". Không cần viết phân tích dài ngoài lời gọi `{SUBMIT_ANALYSIS_TOOL}`."
    )
}

fn scenario_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "name": {"type": "string", "description": "Tên kịch bản"},
            "thesis": {"type": "string", "description": "Luận điểm chính của kịch bản"},
            "target": {"type": "string", "description": "Vùng mục tiêu giá (VND) hoặc mô tả mục tiêu"},
            "invalidation": {"type": "string", "description": "Điều kiện vô hiệu hoá kịch bản"},
            "probability": {"type": "number", "minimum": 0, "maximum": 100, "description": "Xác suất ước lượng (%)"}
        },
        "required": ["name", "thesis", "target", "invalidation"]
    })
}

pub fn submit_analysis_tool() -> ToolDef {
    ToolDef {
        name: SUBMIT_ANALYSIS_TOOL.to_string(),
        description: "Gửi kết quả phân tích có cấu trúc cho mã đang phân tích. Chỉ gọi đúng một lần khi đã đủ thông tin.".to_string(),
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "symbol": {"type": "string", "description": "Mã đang phân tích"},
                "trend": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "short_term": {"type": "string", "description": "Xu hướng ngắn hạn"},
                        "medium_term": {"type": "string", "description": "Xu hướng trung hạn"},
                        "summary": {"type": "string", "description": "Tóm tắt xu hướng"}
                    },
                    "required": ["short_term", "medium_term", "summary"]
                },
                "support_resistance": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "supports": {"type": "array", "items": {"type": "number"}, "description": "Các mức hỗ trợ (VND hoặc điểm)"},
                        "resistances": {"type": "array", "items": {"type": "number"}, "description": "Các mức kháng cự (VND hoặc điểm)"}
                    },
                    "required": ["supports", "resistances"]
                },
                "scenarios": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "bull": scenario_schema(),
                        "base": scenario_schema(),
                        "bear": scenario_schema()
                    },
                    "required": ["bull", "base", "bear"]
                },
                "confidence": {"type": "number", "minimum": 0, "maximum": 1, "description": "Độ tin cậy 0..1"},
                "key_risks": {"type": "array", "items": {"type": "string"}, "description": "Các rủi ro chính"},
                "data_used": {"type": "array", "items": {"type": "string"}},
                "missing_data": {"type": "array", "items": {"type": "string"}},
                "disclaimer": {"type": "string", "description": format!("Ghi rõ: {DISCLAIMER}")}
            },
            "required": ["symbol", "trend", "support_resistance", "scenarios", "confidence", "key_risks", "disclaimer"]
        }),
    }
}

// ---------------------------------------------------------------------------- service

pub struct AiService {
    config_path: PathBuf,
    provider: Option<Arc<dyn MarketDataProvider>>,
    store: Store,
    base_url: Option<String>,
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
            base_url: None,
        }
    }

    /// Override the Anthropic API base URL (tests / proxies).
    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = Some(base_url.into());
        self
    }

    fn load_config(&self) -> Result<ModelsConfig, CoreError> {
        ModelsConfig::load(&self.config_path)
    }

    fn provider(&self) -> Result<Arc<dyn MarketDataProvider>, CoreError> {
        self.provider.clone().ok_or_else(|| {
            CoreError::Transport("dịch vụ dữ liệu (sidecar) chưa sẵn sàng cho trợ lý AI".into())
        })
    }

    fn client(&self, api_key: &str) -> Result<ClaudeClient, CoreError> {
        let base = self.base_url.clone().unwrap_or_else(base_url_from_env);
        ClaudeClient::new(base, api_key)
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

    pub async fn status(&self, configured: bool) -> AiStatus {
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
        let (usage, provider_error) = match self.usage_today().await {
            Ok(u) => (u, None),
            Err(err) => (UsageSummary::default(), Some(err.user_message())),
        };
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

    /// Run a structured analysis for `symbol`: pre-computed context block, tool loop,
    /// forced `submit_analysis` tool, provenance/disclaimer normalization, persistence.
    pub async fn analyze_symbol<F: FnMut(AiEvent) + Send>(
        &self,
        symbol: &str,
        api_key: &str,
        mut on_event: F,
    ) -> Result<AnalysisRecord, CoreError> {
        let symbol = clean_symbol(symbol)?;
        let started = Instant::now();
        let config = self.load_config()?;
        let task = config.task("analysis")?.clone();
        let client = self.client(api_key)?;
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

        let mut tool_defs = data_tool_defs();
        tool_defs.push(submit_analysis_tool());
        let system = system_blocks(&context.text);
        let mut messages = vec![ApiMessage::user_text(analysis_instruction(&symbol))];
        let mut totals = Usage::default();
        let mut total_cost = 0.0f64;
        let mut traces: Vec<ToolTrace> = Vec::new();
        let mut parsed: Option<AnalysisResult> = None;

        for _round in 1..=MAX_TOOL_ROUNDS {
            self.check_budget(limit).await?;
            let mut req = StreamRequest::new(task.model.clone(), task.max_tokens);
            req.system = system.clone();
            req.messages = messages.clone();
            req.tools = tool_defs.clone();
            req.tool_choice = Some(ToolChoice::Auto);
            let result = client
                .stream_message(&req, &mut |delta| {
                    on_event(AiEvent::Text {
                        text: delta.to_string(),
                    })
                })
                .await?;
            self.record_response(
                &task,
                "analysis",
                &result.usage,
                &mut totals,
                &mut total_cost,
            )
            .await?;

            if let Some(call) = result
                .tool_uses
                .iter()
                .find(|t| t.name == SUBMIT_ANALYSIS_TOOL)
            {
                parsed = Some(parse_analysis(&call.input)?);
                break;
            }
            if result.tool_uses.is_empty() {
                if result.content.is_empty() {
                    break;
                }
                messages.push(ApiMessage {
                    role: "assistant".into(),
                    content: result.content,
                });
                messages.push(ApiMessage::user_text(format!(
                    "Vui lòng gọi công cụ `{SUBMIT_ANALYSIS_TOOL}` để gửi kết quả phân tích {symbol} có cấu trúc."
                )));
                continue;
            }
            if result.content.is_empty() {
                return Err(CoreError::Parse("Phản hồi Claude rỗng".into()));
            }
            if traces.len() + result.tool_uses.len() > MAX_TOOL_CALLS_PER_RUN {
                return Err(CoreError::Other(
                    "Trợ lý gọi quá nhiều công cụ trong một lượt phân tích.".into(),
                ));
            }
            let mut result_blocks = Vec::with_capacity(result.tool_uses.len());
            for call in &result.tool_uses {
                let outcome = tools.execute(&call.name, &call.input).await;
                on_event(AiEvent::Tool {
                    name: outcome.trace.name.clone(),
                    summary: outcome.trace.summary.clone(),
                    ok: outcome.trace.ok,
                });
                traces.push(outcome.trace.clone());
                result_blocks.push(ContentBlock::ToolResult {
                    tool_use_id: call.id.clone(),
                    content: outcome.content,
                    is_error: if outcome.ok { None } else { Some(true) },
                });
            }
            messages.push(ApiMessage {
                role: "assistant".into(),
                content: result.content,
            });
            messages.push(ApiMessage {
                role: "user".into(),
                content: result_blocks,
            });
        }

        if parsed.is_none() {
            // Forced-at-the-end structured output.
            self.check_budget(limit).await?;
            messages.push(ApiMessage::user_text(format!(
                "Hãy gọi công cụ `{SUBMIT_ANALYSIS_TOOL}` ngay với kết quả phân tích {symbol} đã có."
            )));
            let mut req = StreamRequest::new(task.model.clone(), task.max_tokens);
            req.system = system.clone();
            req.messages = messages;
            req.tools = tool_defs;
            req.tool_choice = Some(ToolChoice::Tool {
                name: SUBMIT_ANALYSIS_TOOL.to_string(),
            });
            let result = client
                .stream_message(&req, &mut |delta| {
                    on_event(AiEvent::Text {
                        text: delta.to_string(),
                    })
                })
                .await?;
            self.record_response(
                &task,
                "analysis",
                &result.usage,
                &mut totals,
                &mut total_cost,
            )
            .await?;
            let call = result
                .tool_uses
                .iter()
                .find(|t| t.name == SUBMIT_ANALYSIS_TOOL)
                .ok_or_else(|| {
                    CoreError::Parse("Claude không trả về kết quả submit_analysis".into())
                })?;
            parsed = Some(parse_analysis(&call.input)?);
        }

        let finished = Utc::now();
        let mut result = parsed.expect("parsed is set above");
        result.symbol = symbol.clone();
        result.as_of = finished.to_rfc3339();
        result.disclaimer = DISCLAIMER.to_string();
        result.confidence = if result.confidence.is_finite() {
            result.confidence.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut data_used = context.used.clone();
        for t in &traces {
            if t.ok && !data_used.contains(&t.name) {
                data_used.push(t.name.clone());
            }
        }
        result.data_used = data_used;
        let mut missing = context.missing.clone();
        for t in &traces {
            if !t.ok {
                missing.push(format!("{}: {}", t.name, t.summary));
            }
        }
        result.missing_data = missing;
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

    /// Context-aware chat with tool use. `symbol = None` means a general market conversation.
    pub async fn chat<F: FnMut(AiEvent) + Send>(
        &self,
        symbol: Option<&str>,
        history: Vec<ChatMessageInput>,
        api_key: &str,
        mut on_event: F,
    ) -> Result<ChatResponse, CoreError> {
        let started = Instant::now();
        let config = self.load_config()?;
        let task = config.task("chat")?.clone();
        let client = self.client(api_key)?;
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
        let system = system_blocks(&context.text);
        let tool_defs = data_tool_defs();
        let mut messages: Vec<ApiMessage> = history
            .into_iter()
            .map(|m| ApiMessage {
                role: m.role,
                content: vec![ContentBlock::text(m.content)],
            })
            .collect();
        let mut totals = Usage::default();
        let mut total_cost = 0.0f64;
        let mut traces: Vec<ToolTrace> = Vec::new();

        for round in 1..=MAX_TOOL_ROUNDS {
            self.check_budget(limit).await?;
            let mut req = StreamRequest::new(task.model.clone(), task.max_tokens);
            req.system = system.clone();
            req.messages = messages.clone();
            req.tools = tool_defs.clone();
            req.tool_choice = Some(if round == MAX_TOOL_ROUNDS {
                ToolChoice::None
            } else {
                ToolChoice::Auto
            });
            let result = client
                .stream_message(&req, &mut |delta| {
                    on_event(AiEvent::Text {
                        text: delta.to_string(),
                    })
                })
                .await?;
            self.record_response(&task, "chat", &result.usage, &mut totals, &mut total_cost)
                .await?;

            if result.tool_uses.is_empty() {
                let reply = result.text.trim().to_string();
                if reply.is_empty() {
                    return Err(CoreError::Parse("Claude trả về câu trả lời rỗng".into()));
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
                return Ok(ChatResponse {
                    reply,
                    meta,
                    tool_calls: traces,
                });
            }
            if traces.len() + result.tool_uses.len() > MAX_TOOL_CALLS_PER_RUN {
                return Err(CoreError::Other(
                    "Trợ lý gọi quá nhiều công cụ trong một lượt. Vui lòng thử lại với câu hỏi cụ thể hơn.".into(),
                ));
            }
            let mut result_blocks = Vec::with_capacity(result.tool_uses.len());
            for call in &result.tool_uses {
                let outcome = tools.execute(&call.name, &call.input).await;
                on_event(AiEvent::Tool {
                    name: outcome.trace.name.clone(),
                    summary: outcome.trace.summary.clone(),
                    ok: outcome.trace.ok,
                });
                traces.push(outcome.trace.clone());
                result_blocks.push(ContentBlock::ToolResult {
                    tool_use_id: call.id.clone(),
                    content: outcome.content,
                    is_error: if outcome.ok { None } else { Some(true) },
                });
            }
            messages.push(ApiMessage {
                role: "assistant".into(),
                content: result.content,
            });
            messages.push(ApiMessage {
                role: "user".into(),
                content: result_blocks,
            });
        }
        Err(CoreError::Other(
            "Trợ lý chưa hoàn tất câu trả lời. Vui lòng thử lại.".into(),
        ))
    }
}

fn parse_analysis(input: &Value) -> Result<AnalysisResult, CoreError> {
    serde_json::from_value::<AnalysisResult>(input.clone())
        .map_err(|e| CoreError::Parse(format!("Kết quả phân tích có cấu trúc không hợp lệ: {e}")))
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
    use std::path::Path;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

    struct Scripted<F: Fn(&Request) -> String + Send + Sync>(F);

    impl<F: Fn(&Request) -> String + Send + Sync> Respond for Scripted<F> {
        fn respond(&self, request: &Request) -> ResponseTemplate {
            ResponseTemplate::new(200)
                .insert_header("content-type", "text/event-stream")
                .set_body_string((self.0)(request))
        }
    }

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

    fn sse(events: &[Value]) -> String {
        events
            .iter()
            .map(|e| {
                format!(
                    "event: {}\ndata: {}\n\n",
                    e["type"].as_str().unwrap_or("x"),
                    e
                )
            })
            .collect()
    }

    /// Build a Messages API SSE body with optional text and one tool_use.
    fn sse_response(
        text: Option<&str>,
        tool: Option<(&str, &str, Value)>,
        usage: (u64, u64, u64, u64),
    ) -> String {
        let (input, output, cache_read, cache_write) = usage;
        let mut events = vec![json!({
            "type": "message_start",
            "message": {"id": "msg_test", "type": "message", "role": "assistant", "content": [], "model": "claude-sonnet-5-5", "stop_reason": null,
                "usage": {"input_tokens": input, "output_tokens": 0, "cache_read_input_tokens": cache_read, "cache_creation_input_tokens": cache_write}}
        })];
        let mut idx = 0usize;
        if let Some(t) = text {
            events.push(json!({"type": "content_block_start", "index": idx, "content_block": {"type": "text", "text": ""}}));
            events.push(json!({"type": "content_block_delta", "index": idx, "delta": {"type": "text_delta", "text": t}}));
            events.push(json!({"type": "content_block_stop", "index": idx}));
            idx += 1;
        }
        if let Some((id, name, input)) = &tool {
            events.push(json!({"type": "content_block_start", "index": idx, "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}}));
            let raw = input.to_string();
            // Split partial JSON across two deltas like the real API.
            let mid = raw.len() / 2;
            let mid = (0..=mid)
                .rev()
                .find(|i| raw.is_char_boundary(*i))
                .unwrap_or(0);
            events.push(json!({"type": "content_block_delta", "index": idx, "delta": {"type": "input_json_delta", "partial_json": &raw[..mid]}}));
            events.push(json!({"type": "content_block_delta", "index": idx, "delta": {"type": "input_json_delta", "partial_json": &raw[mid..]}}));
            events.push(json!({"type": "content_block_stop", "index": idx}));
        }
        events.push(json!({
            "type": "message_delta",
            "delta": {"stop_reason": if tool.is_some() { "tool_use" } else { "end_turn" }, "stop_sequence": null},
            "usage": {"output_tokens": output}
        }));
        events.push(json!({"type": "message_stop"}));
        sse(&events)
    }

    fn submit_input(symbol: &str) -> Value {
        json!({
            "symbol": symbol,
            "trend": {"short_term": "Tăng", "medium_term": "Tích lũy", "summary": "Xu hướng tăng ngắn hạn"},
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
    }

    fn service_with(store: Store, base_url: String) -> AiService {
        let provider: Arc<dyn MarketDataProvider> = Arc::new(FakeProvider);
        AiService::new(repo_config(), Some(provider), store).with_base_url(base_url)
    }

    fn body_json(request: &Request) -> Value {
        serde_json::from_slice(&request.body).unwrap()
    }

    #[tokio::test]
    async fn analysis_submits_structured_result_and_records_usage() {
        let server = MockServer::start().await;
        let tool_input = submit_input("WRONG");
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(Scripted(move |_req| {
                sse_response(
                    Some("Đang phân tích…"),
                    Some(("toolu_sub", SUBMIT_ANALYSIS_TOOL, tool_input.clone())),
                    (1000, 500, 200, 100),
                )
            }))
            .expect(1)
            .mount(&server)
            .await;

        let store = memory_store().await;
        let service = service_with(store.clone(), server.uri());
        let mut events = Vec::new();
        let record = service
            .analyze_symbol("vcb", "test-key", |ev| events.push(ev))
            .await
            .expect("analysis succeeds");

        assert_eq!(record.symbol, "VCB");
        assert_eq!(record.kind, "analysis");
        assert_eq!(record.model, "claude-sonnet-5-5");
        assert_eq!(record.input_tokens, 1000);
        assert_eq!(record.output_tokens, 500);
        let expected_cost =
            1000.0 * 2.0 / 1e6 + 500.0 * 10.0 / 1e6 + 200.0 * 0.2 / 1e6 + 100.0 * 2.5 / 1e6;
        assert!(
            (record.cost_usd - expected_cost).abs() < 1e-12,
            "cost was {}",
            record.cost_usd
        );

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

        // Persisted + ledger updated.
        let saved = store.list_analyses(Some("VCB"), 5).await.unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, record.id);
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 1);
        assert_eq!(usage.input_tokens, 1000);
        assert_eq!(usage.output_tokens, 500);
        assert_eq!(usage.cache_read_tokens, 200);
        assert_eq!(usage.cache_write_tokens, 100);
        assert!((usage.cost_usd - expected_cost).abs() < 1e-12);

        // Streamed text came through as an event; submit_analysis itself is not a tool trace.
        assert!(events
            .iter()
            .any(|e| matches!(e, AiEvent::Text { text } if text == "Đang phân tích…")));
        assert!(!events
            .iter()
            .any(|e| matches!(e, AiEvent::Tool { name, .. } if name == SUBMIT_ANALYSIS_TOOL)));

        // Request carried cached system/context blocks, data tools + submit_analysis.
        let requests = server.received_requests().await.unwrap();
        let body = body_json(&requests[0]);
        assert_eq!(body["stream"], true);
        assert_eq!(body["system"].as_array().unwrap().len(), 2);
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["system"][1]["cache_control"]["type"], "ephemeral");
        assert!(body["system"][1]["text"]
            .as_str()
            .unwrap()
            .contains("BỐI CẢNH DỮ LIỆU — mã VCB"));
        let tool_names: Vec<&str> = body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        for name in crate::tools::DATA_TOOL_NAMES {
            assert!(tool_names.contains(&name), "missing tool {name}");
        }
        assert!(tool_names.contains(&SUBMIT_ANALYSIS_TOOL));
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["tool_choice"]["type"], "auto");
    }

    #[tokio::test]
    async fn analysis_runs_data_tools_then_submits() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(Scripted(|req| {
                let body = String::from_utf8_lossy(&req.body);
                if body.contains("\"type\":\"tool_result\"") {
                    sse_response(
                        None,
                        Some(("toolu_sub", SUBMIT_ANALYSIS_TOOL, submit_input("VCB"))),
                        (800, 400, 0, 0),
                    )
                } else {
                    sse_response(
                        Some("Cần thêm độ rộng thị trường. "),
                        Some(("toolu_b", "get_market_breadth", json!({}))),
                        (600, 100, 0, 0),
                    )
                }
            }))
            .expect(2)
            .mount(&server)
            .await;

        let store = memory_store().await;
        let service = service_with(store.clone(), server.uri());
        let mut events = Vec::new();
        let record = service
            .analyze_symbol("VCB", "k", |ev| events.push(ev))
            .await
            .unwrap();

        assert!(events.iter().any(
            |e| matches!(e, AiEvent::Tool { name, ok, .. } if name == "get_market_breadth" && *ok)
        ));
        let used: Vec<&str> = record.result_json["data_used"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert!(used.contains(&"get_market_breadth"));
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 2);
        assert_eq!(usage.input_tokens, 1400);
        assert_eq!(usage.output_tokens, 500);

        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 2);
        let second = body_json(&requests[1]);
        let msgs = second["messages"].as_array().unwrap();
        // user instruction, assistant(tool_use), user(tool_result)
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[2]["content"][0]["type"], "tool_result");
        assert_eq!(msgs[2]["content"][0]["tool_use_id"], "toolu_b");
        assert!(msgs[2]["content"][0]["content"]
            .as_str()
            .unwrap()
            .contains("advance"));
    }

    #[tokio::test]
    async fn analysis_forces_submit_analysis_when_model_only_writes_text() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(Scripted(|req| {
                let body = String::from_utf8_lossy(&req.body);
                let forced = body
                    .contains("\"tool_choice\":{\"type\":\"tool\",\"name\":\"submit_analysis\"}");
                if forced {
                    sse_response(
                        None,
                        Some(("toolu_forced", SUBMIT_ANALYSIS_TOOL, submit_input("VCB"))),
                        (500, 200, 0, 0),
                    )
                } else {
                    sse_response(Some("Tôi sẽ phân tích sau."), None, (500, 50, 0, 0))
                }
            }))
            .mount(&server)
            .await;

        let store = memory_store().await;
        let service = service_with(store.clone(), server.uri());
        let record = service.analyze_symbol("VCB", "k", |_| {}).await.unwrap();
        assert_eq!(record.result_json["symbol"], "VCB");
        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), MAX_TOOL_ROUNDS + 1);
        let last = body_json(requests.last().unwrap());
        assert_eq!(
            last["tool_choice"],
            json!({"type": "tool", "name": SUBMIT_ANALYSIS_TOOL})
        );
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, (MAX_TOOL_ROUNDS + 1) as i64);
    }

    #[tokio::test]
    async fn budget_cap_blocks_calls_before_hitting_the_network() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;

        let store = memory_store().await;
        service_with(store.clone(), server.uri())
            .set_budget(0.01)
            .await
            .unwrap();
        store
            .record_usage(&UsageRecord {
                model: "claude-sonnet-5-5".into(),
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
        let service = service_with(store.clone(), server.uri());
        let err = service
            .analyze_symbol("VCB", "k", |_| {})
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Budget);
        assert!(err.user_message().contains("ngân sách AI"));

        // Budget 0 blocks everything.
        service_with(store.clone(), server.uri())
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
                "k",
                |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Budget);
        assert!(server.received_requests().await.unwrap().is_empty());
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
    async fn status_exposes_models_budget_and_usage() {
        let store = memory_store().await;
        store.set_setting(SETTING_BUDGET, "5").await.unwrap();
        let now = Utc::now();
        store
            .record_usage(&UsageRecord {
                model: "claude-sonnet-5-5".into(),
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
                model: "claude-sonnet-5-5".into(),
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

        let provider: Arc<dyn MarketDataProvider> = Arc::new(FakeProvider);
        let service = AiService::new(repo_config(), Some(provider), store.clone());
        let status = service.status(true).await;
        assert!(status.configured);
        assert!(status.config_error.is_none());
        assert!(status.provider_error.is_none());
        assert_eq!(status.models.len(), 3);
        let analysis = status.models.iter().find(|m| m.task == "analysis").unwrap();
        assert_eq!(analysis.model, "claude-sonnet-5-5");
        assert_eq!(analysis.input_per_mtok, 2.0);
        assert!((status.budget.daily_limit_usd - 5.0).abs() < 1e-9);
        assert!((status.budget.spent_today_usd - 1.25).abs() < 1e-9);
        assert!((status.budget.remaining_usd - 3.75).abs() < 1e-9);
        assert_eq!(status.budget.usage.requests, 1);
        assert!(status.config_path.ends_with("models.toml"));

        let value = serde_json::to_value(&service.status(false).await).unwrap();
        assert_eq!(value["configured"], false);
        assert_eq!(value["budget"]["dailyLimitUsd"], 5.0);
        assert_eq!(value["budget"]["spentTodayUsd"], 1.25);
        assert_eq!(value["models"][0]["inputPerMTok"], 2.0);
        assert!(value["configPath"]
            .as_str()
            .unwrap()
            .ends_with("models.toml"));

        // Missing config file is reported, not fatal (fresh store → fallback budget 2.0).
        let broken = AiService::new(
            PathBuf::from("no/such/models.toml"),
            None,
            memory_store().await,
        );
        let status = broken.status(false).await;
        assert!(status.config_error.is_some());
        assert!(status.models.is_empty());
        assert_eq!(status.budget.daily_limit_usd, 2.0);
        // A stored budget setting still applies when the config file is missing.
        let broken_with_setting = AiService::new(PathBuf::from("no/such/models.toml"), None, store);
        assert_eq!(
            broken_with_setting
                .status(false)
                .await
                .budget
                .daily_limit_usd,
            5.0
        );
    }

    #[tokio::test]
    async fn chat_runs_tool_loop_and_returns_meta() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/messages"))
            .respond_with(Scripted(|req| {
                let body = String::from_utf8_lossy(&req.body);
                if body.contains("\"type\":\"tool_result\"") {
                    sse_response(Some("Khối ngoại đang bán ròng."), None, (700, 120, 300, 0))
                } else {
                    sse_response(
                        None,
                        Some(("toolu_f", "get_foreign_flow", json!({}))),
                        (600, 80, 0, 40),
                    )
                }
            }))
            .expect(2)
            .mount(&server)
            .await;

        let store = memory_store().await;
        let service = service_with(store.clone(), server.uri());
        let mut events = Vec::new();
        let resp = service
            .chat(
                None,
                vec![ChatMessageInput {
                    role: "user".into(),
                    content: "Khối ngoại hôm nay thế nào?".into(),
                }],
                "k",
                |ev| events.push(ev),
            )
            .await
            .unwrap();
        assert_eq!(resp.reply, "Khối ngoại đang bán ròng.");
        assert_eq!(resp.tool_calls.len(), 1);
        assert_eq!(resp.tool_calls[0].name, "get_foreign_flow");
        assert!(resp.tool_calls[0].ok);
        assert_eq!(resp.meta.model, "claude-sonnet-5-5");
        assert_eq!(resp.meta.input_tokens, 1300);
        assert_eq!(resp.meta.output_tokens, 200);
        assert_eq!(resp.meta.cache_read_tokens, 300);
        assert_eq!(resp.meta.cache_write_tokens, 40);
        let expected_cost = 600.0 * 2.0 / 1e6
            + 80.0 * 10.0 / 1e6
            + 40.0 * 2.5 / 1e6
            + 700.0 * 2.0 / 1e6
            + 120.0 * 10.0 / 1e6
            + 300.0 * 0.2 / 1e6;
        assert!((resp.meta.cost_usd - expected_cost).abs() < 1e-9);
        assert!(events
            .iter()
            .any(|e| matches!(e, AiEvent::Tool { name, .. } if name == "get_foreign_flow")));
        assert!(events
            .iter()
            .any(|e| matches!(e, AiEvent::Text { text } if text.contains("bán ròng"))));

        let value = serde_json::to_value(&resp).unwrap();
        assert!(value["toolCalls"][0]["summary"].is_string());
        assert!(value["meta"]["costUsd"].is_number());

        let requests = server.received_requests().await.unwrap();
        let first = body_json(&requests[0]);
        let tool_names: Vec<&str> = first["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(tool_names, crate::tools::DATA_TOOL_NAMES);
        assert!(!tool_names.contains(&SUBMIT_ANALYSIS_TOOL));
        assert!(first["system"][1]["text"]
            .as_str()
            .unwrap()
            .contains("toàn thị trường"));
        assert_eq!(first["messages"][0]["content"][0]["type"], "text");
        // Usage recorded for both API calls.
        let usage = store
            .usage_since(vn_day_start_utc(Utc::now()))
            .await
            .unwrap();
        assert_eq!(usage.requests, 2);
    }

    #[tokio::test]
    async fn chat_validates_history_and_symbol() {
        let store = memory_store().await;
        let service = service_with(store, "http://127.0.0.1:9".into());
        let call = |history: Vec<ChatMessageInput>| {
            let svc = &service;
            async move { svc.chat(None, history, "k", |_| {}).await.unwrap_err() }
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
                "k",
                |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::Config);

        // No provider configured → clear unavailable error.
        let no_provider = AiService::new(repo_config(), None, memory_store().await);
        let err = no_provider
            .chat(
                None,
                vec![ChatMessageInput {
                    role: "user".into(),
                    content: "x".into(),
                }],
                "k",
                |_| {},
            )
            .await
            .unwrap_err();
        assert_eq!(err.code(), vni_copilot_core::ErrorCode::SidecarUnavailable);
    }
}
