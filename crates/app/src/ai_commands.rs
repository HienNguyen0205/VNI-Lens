//! Tauri commands for the OpenCode-backed AI analyst: status/budget, structured
//! analysis, history and context-aware chat.

use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::State;
use vni_copilot_ai::{AiEvent, AiService, AiStatus, ChatMessageInput, ChatResponse};
use vni_copilot_core::MarketDataProvider;
use vni_copilot_data::{AnalysisRecord, UsageSummary};

use crate::commands::{clean_symbol, ApiError};
use crate::state::AppState;

fn service(state: &AppState) -> AiService {
    let provider = state
        .provider()
        .ok()
        .map(|p| p as Arc<dyn MarketDataProvider>);
    AiService::new(state.models_path.clone(), provider, state.store.clone())
}

#[tauri::command]
pub async fn ai_status(state: State<'_, AppState>) -> Result<AiStatus, ApiError> {
    Ok(service(&state).status().await)
}

#[tauri::command]
pub async fn ai_set_budget(
    state: State<'_, AppState>,
    limit_usd: f64,
) -> Result<AiStatus, ApiError> {
    let svc = service(&state);
    svc.set_budget(limit_usd).await?;
    Ok(svc.status().await)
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
    let svc = service(&state);
    Ok(svc
        .analyze_symbol(&sym, move |ev| {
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
    let svc = service(&state);
    Ok(svc
        .chat(sym.as_deref(), messages, move |ev| {
            let _ = on_event.send(ev);
        })
        .await?)
}
