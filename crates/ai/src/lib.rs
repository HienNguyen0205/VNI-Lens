//! AI analyst via the local OpenCode service: session-sandboxed completions over
//! pre-computed market data context, structured JSON analysis with validation/retry,
//! model/pricing config (`config/models.toml`) and daily budget enforcement.

pub mod config;
pub mod insight;
pub mod local;
pub mod monitor;
pub mod ollama;
pub mod opencode;
pub mod service;
pub mod tools;

pub use config::{estimate_cost_usd, vn_day_start_utc, ModelsConfig, TaskModel};
pub use insight::{
    build_market_insight, build_symbol_insight, scope_key, validate_rewrite, Insight,
    InsightMetric, InsightTemplate, INSIGHT_DISCLAIMER,
};
pub use local::{
    background_eligible, InsightResponse, LocalProfileStatus, LocalService, LocalStatus,
};
pub use monitor::{sample_system, SystemSample, ThermalGate};
pub use ollama::{OllamaClient, OllamaPsModel, OllamaReply};
pub use opencode::{OpenCodeClient, OpenCodeConnection, OpenCodeReply, Usage};
pub use service::{
    AiEvent, AiModelOption, AiRunMeta, AiService, AiStatus, AnalysisResult, BudgetStatus,
    ChatMessageInput, ChatResponse, Scenario, Scenarios, SupportResistance, TrendAnalysis,
    DISCLAIMER,
};
pub use tools::{
    build_market_context, build_symbol_context, ContextSnapshot, MarketTools, ToolOutcome,
    ToolTrace,
};
