//! Tauri commands exposed to the webview. Every failure is a serializable [`ApiError`].

use std::collections::HashMap;
use std::sync::Arc;

use serde::Serialize;
use tauri::State;
use vni_copilot_core::{
    CoreError, Envelope, Financials, ForeignFlow, Health, MarketBreadth, MarketDataProvider,
    MarketOverview, Meta, NewsItem, OhlcvSeries, OrderBook, Priority, Quote, SectorPerf,
    SymbolInfo,
};
use vni_copilot_data::{ResilientProvider, SidecarClient, WatchlistItem};
use vni_copilot_indicators::{build_bundle, IndicatorBundle};

use crate::keychain;
use crate::state::{AppState, SidecarStatus};

pub const MAX_SYMBOLS: usize = 30;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: String,
    pub message: String,
    pub user_message: String,
    pub retryable: bool,
    pub retry_after_ms: Option<u64>,
}

impl From<CoreError> for ApiError {
    fn from(err: CoreError) -> Self {
        Self {
            code: err.code().as_str().to_string(),
            message: err.to_string(),
            user_message: err.user_message(),
            retryable: err.is_retryable(),
            retry_after_ms: err.retry_after().map(|d| d.as_millis() as u64),
        }
    }
}

fn bad_request(message: impl Into<String>) -> ApiError {
    CoreError::sidecar("BAD_REQUEST", message, false).into()
}

fn provider(state: &AppState) -> Result<Arc<ResilientProvider<SidecarClient>>, ApiError> {
    state.provider().map_err(ApiError::from)
}

pub(crate) fn clean_symbol(raw: &str) -> Result<String, ApiError> {
    let sym = raw.trim().to_uppercase();
    if sym.is_empty() || sym.len() > 16 || !sym.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(bad_request(format!("Mã không hợp lệ: {raw}")));
    }
    Ok(sym)
}

fn normalize_symbols(symbols: Vec<String>) -> Result<Vec<String>, ApiError> {
    let mut out: Vec<String> = Vec::new();
    for raw in symbols {
        let sym = clean_symbol(&raw)?;
        if !out.contains(&sym) {
            out.push(sym);
        }
    }
    if out.is_empty() {
        return Err(bad_request("Cần ít nhất một mã"));
    }
    if out.len() > MAX_SYMBOLS {
        return Err(bad_request(format!("Tối đa {MAX_SYMBOLS} mã mỗi lần")));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------- status / bootstrap

#[tauri::command]
pub async fn get_sidecar_status(state: State<'_, AppState>) -> Result<SidecarStatus, ApiError> {
    Ok(state.sidecar_status())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyFieldStatus {
    pub env: String,
    pub label: String,
    pub configured: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceKeyStatus {
    pub id: String,
    pub label: String,
    pub hint: String,
    pub kind: String,
    pub configured: bool,
    pub fields: Vec<KeyFieldStatus>,
}

fn field_configured(env: &str) -> bool {
    keychain::get_secret(env).ok().flatten().is_some()
        || std::env::var(env)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
}

pub fn build_key_statuses() -> Vec<SourceKeyStatus> {
    keychain::SOURCES
        .iter()
        .map(|src| {
            let fields: Vec<KeyFieldStatus> = src
                .fields
                .iter()
                .map(|f| KeyFieldStatus {
                    env: f.env.to_string(),
                    label: f.label.to_string(),
                    configured: field_configured(f.env),
                })
                .collect();
            SourceKeyStatus {
                id: src.id.to_string(),
                label: src.label.to_string(),
                hint: src.hint.to_string(),
                kind: src.kind.as_str().to_string(),
                configured: fields.iter().all(|f| f.configured),
                fields,
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub version: String,
    pub sidecar: SidecarStatus,
    pub watchlist: Vec<WatchlistItem>,
    pub settings: HashMap<String, String>,
    pub keys: Vec<SourceKeyStatus>,
}

#[tauri::command]
pub async fn get_bootstrap(state: State<'_, AppState>) -> Result<Bootstrap, ApiError> {
    let watchlist = state.store.watchlist().await?;
    let settings = state.store.all_settings().await?;
    let keys = build_key_statuses();
    Ok(Bootstrap {
        version: env!("CARGO_PKG_VERSION").to_string(),
        sidecar: state.sidecar_status(),
        watchlist,
        settings,
        keys,
    })
}

#[tauri::command]
pub async fn get_health(state: State<'_, AppState>) -> Result<Health, ApiError> {
    Ok(provider(&state)?.health().await?)
}

// ---------------------------------------------------------------------------- market data

#[tauri::command]
pub async fn get_quotes(
    state: State<'_, AppState>,
    symbols: Vec<String>,
    priority: Option<String>,
) -> Result<Envelope<Vec<Quote>>, ApiError> {
    let syms = normalize_symbols(symbols)?;
    let prio = if priority.as_deref() == Some("high") {
        Priority::High
    } else {
        Priority::Normal
    };
    Ok(provider(&state)?.quotes_with_priority(&syms, prio).await?)
}

#[tauri::command]
pub async fn get_ohlcv(
    state: State<'_, AppState>,
    symbol: String,
    interval: Option<String>,
    limit: Option<u32>,
) -> Result<Envelope<OhlcvSeries>, ApiError> {
    let sym = clean_symbol(&symbol)?;
    let interval = interval.unwrap_or_else(|| "1D".into());
    let interval = interval.trim().to_string();
    if interval.is_empty() || interval.len() > 8 {
        return Err(bad_request("Khung thời gian không hợp lệ"));
    }
    let limit = limit.unwrap_or(200).clamp(1, 1000);
    Ok(provider(&state)?.ohlcv(&sym, &interval, limit).await?)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorsResponse {
    pub symbol: String,
    pub interval: String,
    pub meta: Meta,
    pub bundle: IndicatorBundle,
}

#[tauri::command]
pub async fn get_indicators(
    state: State<'_, AppState>,
    symbol: String,
    interval: Option<String>,
    limit: Option<u32>,
) -> Result<IndicatorsResponse, ApiError> {
    let sym = clean_symbol(&symbol)?;
    let interval = interval.unwrap_or_else(|| "1D".into());
    let interval = interval.trim().to_string();
    if interval.is_empty() || interval.len() > 8 {
        return Err(bad_request("Khung thời gian không hợp lệ"));
    }
    let limit = limit.unwrap_or(200).clamp(1, 1000);
    let env = provider(&state)?.ohlcv(&sym, &interval, limit).await?;
    let bundle = build_bundle(&env.data.bars);
    Ok(IndicatorsResponse {
        symbol: env.data.symbol,
        interval: env.data.interval,
        meta: env.meta,
        bundle,
    })
}

#[tauri::command]
pub async fn get_order_book(
    state: State<'_, AppState>,
    symbol: String,
) -> Result<Envelope<OrderBook>, ApiError> {
    let sym = clean_symbol(&symbol)?;
    Ok(provider(&state)?.order_book(&sym).await?)
}

#[tauri::command]
pub async fn get_financials(
    state: State<'_, AppState>,
    symbol: String,
) -> Result<Envelope<Financials>, ApiError> {
    let sym = clean_symbol(&symbol)?;
    Ok(provider(&state)?.financials(&sym).await?)
}

#[tauri::command]
pub async fn get_news(
    state: State<'_, AppState>,
    symbol: String,
    limit: Option<u32>,
) -> Result<Envelope<Vec<NewsItem>>, ApiError> {
    let sym = clean_symbol(&symbol)?;
    Ok(provider(&state)?
        .news(&sym, limit.unwrap_or(12).clamp(1, 50))
        .await?)
}

#[tauri::command]
pub async fn get_overview(
    state: State<'_, AppState>,
) -> Result<Envelope<MarketOverview>, ApiError> {
    Ok(provider(&state)?.overview().await?)
}

#[tauri::command]
pub async fn get_breadth(state: State<'_, AppState>) -> Result<Envelope<MarketBreadth>, ApiError> {
    Ok(provider(&state)?.breadth().await?)
}

#[tauri::command]
pub async fn get_foreign_flow(
    state: State<'_, AppState>,
) -> Result<Envelope<ForeignFlow>, ApiError> {
    Ok(provider(&state)?.foreign_flow().await?)
}

#[tauri::command]
pub async fn get_sectors(
    state: State<'_, AppState>,
) -> Result<Envelope<Vec<SectorPerf>>, ApiError> {
    Ok(provider(&state)?.sectors().await?)
}

#[tauri::command]
pub async fn search_symbols(
    state: State<'_, AppState>,
    query: String,
) -> Result<Envelope<Vec<SymbolInfo>>, ApiError> {
    let q = query.trim().to_string();
    if q.chars().count() > 64 {
        return Err(bad_request("Từ khoá quá dài"));
    }
    Ok(provider(&state)?.search_symbols(&q).await?)
}

// ---------------------------------------------------------------------------- watchlist

#[tauri::command]
pub async fn watchlist_list(state: State<'_, AppState>) -> Result<Vec<WatchlistItem>, ApiError> {
    Ok(state.store.watchlist().await?)
}

#[tauri::command]
pub async fn watchlist_add(
    state: State<'_, AppState>,
    symbol: String,
    name: Option<String>,
    exchange: Option<String>,
) -> Result<Vec<WatchlistItem>, ApiError> {
    let sym = clean_symbol(&symbol)?;
    state
        .store
        .add_to_watchlist(&sym, name.as_deref(), exchange.as_deref())
        .await?;
    Ok(state.store.watchlist().await?)
}

#[tauri::command]
pub async fn watchlist_remove(
    state: State<'_, AppState>,
    symbol: String,
) -> Result<Vec<WatchlistItem>, ApiError> {
    let sym = clean_symbol(&symbol)?;
    state.store.remove_from_watchlist(&sym).await?;
    Ok(state.store.watchlist().await?)
}

#[tauri::command]
pub async fn watchlist_reorder(
    state: State<'_, AppState>,
    symbols: Vec<String>,
) -> Result<Vec<WatchlistItem>, ApiError> {
    let syms: Vec<String> = symbols
        .iter()
        .filter_map(|s| clean_symbol(s).ok())
        .collect();
    state.store.reorder_watchlist(&syms).await?;
    Ok(state.store.watchlist().await?)
}

// ---------------------------------------------------------------------------- settings

fn validate_setting(key: &str, value: &str) -> Result<(), ApiError> {
    if key.is_empty()
        || key.len() > 64
        || !key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return Err(bad_request(format!("Tên cài đặt không hợp lệ: {key}")));
    }
    if value.len() > 256 * 1024 {
        return Err(bad_request("Giá trị cài đặt quá lớn"));
    }
    match key {
        "theme" if !matches!(value, "dark" | "light") => {
            Err(bad_request("theme phải là dark hoặc light"))
        }
        "demo_mode" if !matches!(value, "auto" | "on" | "off") => {
            Err(bad_request("demo_mode phải là auto, on hoặc off"))
        }
        "local_model_enabled" if !matches!(value, "0" | "1" | "true" | "false") => Err(
            bad_request("local_model_enabled phải là 0/1 hoặc true/false"),
        ),
        "daily_budget_usd" => value
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .map(|_| ())
            .ok_or_else(|| bad_request("Ngân sách AI không hợp lệ")),
        _ => Ok(()),
    }
}

#[tauri::command]
pub async fn settings_get_all(
    state: State<'_, AppState>,
) -> Result<HashMap<String, String>, ApiError> {
    Ok(state.store.all_settings().await?)
}

#[tauri::command]
pub async fn settings_set(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), ApiError> {
    let key = key.trim().to_string();
    validate_setting(&key, &value)?;
    state.store.set_setting(&key, &value).await?;
    if matches!(key.as_str(), "demo_mode" | "sources_prefs") {
        state.request_restart();
    }
    Ok(())
}

// ---------------------------------------------------------------------------- API keys

#[tauri::command]
pub async fn keys_status() -> Result<Vec<SourceKeyStatus>, ApiError> {
    Ok(build_key_statuses())
}

#[tauri::command]
pub async fn keys_save(
    state: State<'_, AppState>,
    values: HashMap<String, String>,
) -> Result<Vec<SourceKeyStatus>, ApiError> {
    let mut touches_data = false;
    for (account, value) in &values {
        if !keychain::is_known_account(account) {
            return Err(bad_request(format!("Khoá không được hỗ trợ: {account}")));
        }
        keychain::set_secret(account, value)?;
        touches_data = touches_data
            || keychain::data_sources().any(|s| s.fields.iter().any(|f| f.env == account));
    }
    if touches_data {
        state.request_restart();
    }
    Ok(build_key_statuses())
}

#[tauri::command]
pub async fn keys_clear(
    state: State<'_, AppState>,
    account: String,
) -> Result<Vec<SourceKeyStatus>, ApiError> {
    if !keychain::is_known_account(&account) {
        return Err(bad_request(format!("Khoá không được hỗ trợ: {account}")));
    }
    keychain::delete_secret(&account)?;
    if keychain::data_sources().any(|s| s.fields.iter().any(|f| f.env == account)) {
        state.request_restart();
    }
    Ok(build_key_statuses())
}

#[tauri::command]
pub async fn sidecar_restart(state: State<'_, AppState>) -> Result<(), ApiError> {
    state.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_are_normalized_deduped_and_validated() {
        assert_eq!(
            normalize_symbols(vec![" vcb ".into(), "VCB".into(), "bid".into()]).unwrap(),
            vec!["VCB", "BID"]
        );
        assert!(normalize_symbols(vec![]).is_err());
        assert!(normalize_symbols(vec!["VCB; DROP".into()]).is_err());
        assert!(normalize_symbols(vec!["A".repeat(17)]).is_err());
        let too_many: Vec<String> = (0..31).map(|i| format!("S{i}")).collect();
        assert!(normalize_symbols(too_many).is_err());
    }

    #[test]
    fn setting_validation() {
        assert!(validate_setting("theme", "dark").is_ok());
        assert!(validate_setting("theme", "blue").is_err());
        assert!(validate_setting("demo_mode", "auto").is_ok());
        assert!(validate_setting("demo_mode", "maybe").is_err());
        assert!(validate_setting("daily_budget_usd", "2.5").is_ok());
        assert!(validate_setting("daily_budget_usd", "-1").is_err());
        assert!(validate_setting("daily_budget_usd", "NaN").is_err());
        assert!(validate_setting("Bad Key", "x").is_err());
        assert!(validate_setting("layout_dashboard", "{}").is_ok());
    }

    #[test]
    fn api_error_maps_codes_and_messages() {
        let e: ApiError = CoreError::sidecar("NO_SOURCE_KEYS", "no keys", false).into();
        assert_eq!(e.code, "NO_SOURCE_KEYS");
        assert!(e.user_message.contains("Cài đặt"));
        let e: ApiError = CoreError::sidecar("UNKNOWN_SYMBOL", "x", false).into();
        assert_eq!(e.code, "NOT_FOUND");
        let e: ApiError = CoreError::BudgetExceeded {
            spent: 2.0,
            limit: 2.0,
        }
        .into();
        assert_eq!(e.code, "BUDGET_EXCEEDED");
    }

    #[test]
    fn key_status_serializes_camel_case_without_values() {
        let statuses = build_key_statuses();
        let json = serde_json::to_string(&statuses).unwrap();
        assert!(json.contains("\"kind\":\"data\""));
        assert!(json.contains("\"configured\":"));
        assert!(!json.to_lowercase().contains("password"));
        assert_eq!(statuses.len(), keychain::SOURCES.len());
    }
}
