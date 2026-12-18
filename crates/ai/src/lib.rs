//! Claude (Anthropic Messages API) integration: SSE streaming, tool use with the
//! Rust-side market tools, structured analysis output, prompt caching, model/pricing
//! config (`config/models.toml`) and daily budget enforcement.

pub mod client;
pub mod config;
pub mod service;
pub mod sse;
pub mod tools;

pub use client::{
    base_url_from_env, ApiMessage, CacheControl, ClaudeClient, ContentBlock, MessageResult,
    StreamRequest, ToolChoice, ToolDef, ToolInvocation, Usage, ANTHROPIC_VERSION, DEFAULT_BASE_URL,
};
pub use config::{estimate_cost_usd, vn_day_start_utc, ModelsConfig, TaskModel};
pub use service::{
    submit_analysis_tool, AiEvent, AiModelOption, AiRunMeta, AiService, AiStatus, AnalysisResult,
    BudgetStatus, ChatMessageInput, ChatResponse, Scenario, Scenarios, SupportResistance,
    TrendAnalysis, DISCLAIMER, SUBMIT_ANALYSIS_TOOL,
};
pub use tools::{
    build_market_context, build_symbol_context, data_tool_defs, ContextSnapshot, MarketTools,
    ToolOutcome, ToolTrace, DATA_TOOL_NAMES,
};
