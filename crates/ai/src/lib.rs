//! AI analyst via the local OpenCode service: session-sandboxed completions over
//! pre-computed market data context, structured JSON analysis with validation/retry,
//! model/pricing config (`config/models.toml`) and daily budget enforcement.

pub mod config;
pub mod opencode;
pub mod service;
pub mod tools;

pub use config::{estimate_cost_usd, vn_day_start_utc, ModelsConfig, TaskModel};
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
