#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai_commands;
mod commands;
mod keychain;
mod state;
mod supervisor;

use std::path::PathBuf;

use tauri::Manager;
use tracing_subscriber::EnvFilter;
use vni_copilot_data::Store;

use crate::state::AppState;

/// Resolve `config/models.toml`: explicit env override → bundled resource → next to the
/// executable → repo fallback for dev runs.
fn resolve_models_path(app: &tauri::AppHandle) -> PathBuf {
    if let Ok(raw) = std::env::var("VN_COPILOT_MODELS_CONFIG") {
        let raw = raw.trim();
        if !raw.is_empty() {
            return PathBuf::from(raw);
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = app.path().resource_dir() {
        candidates.push(dir.join("config").join("models.toml"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("config").join("models.toml"));
        }
    }
    let fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("config")
        .join("models.toml");
    candidates.push(fallback.clone());
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .unwrap_or(fallback)
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| {
            EnvFilter::new("info,vni_copilot_app=debug,vn_market_copilot=debug")
        }))
        .with_target(false)
        .init();

    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = handle.path().app_data_dir()?;
            let db_path = data_dir.join("vn-market-copilot.db");
            let models_path = resolve_models_path(&handle);
            let store = tauri::async_runtime::block_on(Store::open(&db_path))?;
            tracing::info!(db = %db_path.display(), models = %models_path.display(), "local store ready");
            let state = AppState::new_with_models(store, models_path);
            let local = state.local.clone();
            app.manage(state);
            local.start();
            tauri::async_runtime::spawn(supervisor::run(handle));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_sidecar_status,
            commands::get_bootstrap,
            commands::get_health,
            commands::get_quotes,
            commands::get_ohlcv,
            commands::get_indicators,
            commands::get_order_book,
            commands::get_financials,
            commands::get_news,
            commands::get_overview,
            commands::get_breadth,
            commands::get_foreign_flow,
            commands::get_sectors,
            commands::search_symbols,
            commands::watchlist_list,
            commands::watchlist_add,
            commands::watchlist_remove,
            commands::watchlist_reorder,
            commands::settings_get_all,
            commands::settings_set,
            commands::keys_status,
            commands::keys_save,
            commands::keys_clear,
            commands::sidecar_restart,
            ai_commands::ai_status,
            ai_commands::ai_set_budget,
            ai_commands::ai_usage_today,
            ai_commands::ai_analysis_history,
            ai_commands::ai_analyze_symbol,
            ai_commands::ai_chat,
            ai_commands::local_status,
            ai_commands::local_set_enabled,
            ai_commands::local_recheck,
            ai_commands::local_insight,
        ])
        .build(tauri::generate_context!())
        .expect("error while building VN Market Copilot")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                let state = app_handle.state::<AppState>();
                tauri::async_runtime::block_on(state.kill_child());
            }
        });
}
