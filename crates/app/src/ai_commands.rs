//! Tauri commands for the Claude AI analyst: status/budget, structured analysis
//! (streamed over a Tauri channel), history and context-aware chat.

use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::State;
use vni_copilot_ai::{AiEvent, AiService, AiStatus, ChatMessageInput, ChatResponse};
use vni_copilot_core::{CoreError, MarketDataProvider};
use vni_copilot_data::{AnalysisRecord, UsageSummary};

use crate::commands::{clean_symbol, ApiError};
use crate::keychain;
use crate::state::AppState;

fn service(state: &AppState) -> AiService {
    let provider = state
        .provider()
        .ok()
        .map(|p| p as Arc<dyn MarketDataProvider>);
    AiService::new(state.models_path.clone(), provider, state.store.clone())
}

fn require_key() -> Result<String, ApiError> {
    keychain::anthropic_key().ok_or_else(|| {
        CoreError::Ai {
            status: 401,
            code: "MISSING_API_KEY".into(),
            message: "chưa cấu hình ANTHROPIC_API_KEY".into(),
        }
        .into()
    })
}

#[tauri::command]
pub async fn ai_status(state: State<'_, AppState>) -> Result<AiStatus, ApiError> {
    Ok(service(&state)
        .status(keychain::anthropic_key().is_some())
        .await)
}

#[tauri::command]
pub async fn ai_set_budget(
    state: State<'_, AppState>,
    limit_usd: f64,
) -> Result<AiStatus, ApiError> {
    let svc = service(&state);
    svc.set_budget(limit_usd).await?;
    Ok(svc.status(keychain::anthropic_key().is_some()).await)
}

#[tauri::command]
pub async fn ai_usage_today(state: State<'_, AppState>) -> Result<UsageSummary, ApiError> {
    Ok(service(&state).usage_today().await?)
}

#[tauri::command]
pub async fn ai_analysis_history(
    state: State<'_, AppState>,
    symbol: String,
    limit: Option<u32>,
) -> Result<Vec<AnalysisRecord>, ApiError> {
    let sym = clean_symbol(&symbol)?;
    Ok(state
        .store
        .list_analyses(Some(&sym), limit.unwrap_or(10).clamp(1, 50))
        .await?)
}

#[tauri::command]
pub async fn ai_analyze_symbol(
    state: State<'_, AppState>,
    symbol: String,
    on_event: Channel<AiEvent>,
) -> Result<AnalysisRecord, ApiError> {
    let sym = clean_symbol(&symbol)?;
    let key = require_key()?;
    let svc = service(&state);
    Ok(svc
        .analyze_symbol(&sym, &key, move |ev| {
            let _ = on_event.send(ev);
        })
        .await?)
}

#[tauri::command]
pub async fn ai_chat(
    state: State<'_, AppState>,
    symbol: Option<String>,
    messages: Vec<ChatMessageInput>,
    on_event: Channel<AiEvent>,
) -> Result<ChatResponse, ApiError> {
    let sym = match symbol.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => Some(clean_symbol(raw)?),
        None => None,
    };
    let key = require_key()?;
    let svc = service(&state);
    Ok(svc
        .chat(sym.as_deref(), messages, &key, move |ev| {
            let _ = on_event.send(ev);
        })
        .await?)
}
