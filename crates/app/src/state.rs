use std::sync::{Arc, RwLock};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tokio::process::Child;
use tokio::sync::{Mutex as AsyncMutex, Notify};
use vni_copilot_ai::LocalService;
use vni_copilot_core::{CoreError, Health};
use vni_copilot_data::{ResilientProvider, SidecarClient, Store};

use crate::keychain;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SidecarStatus {
    /// "starting" | "ready" | "restarting" | "failed"
    pub state: String,
    pub attempt: u32,
    pub demo: bool,
    pub port: Option<u16>,
    pub health: Option<Health>,
    pub error: Option<String>,
    pub updated_at: DateTime<Utc>,
}

impl SidecarStatus {
    fn base(state: &str, attempt: u32, demo: bool) -> Self {
        Self {
            state: state.to_string(),
            attempt,
            demo,
            port: None,
            health: None,
            error: None,
            updated_at: Utc::now(),
        }
    }
    pub fn starting(attempt: u32, demo: bool) -> Self {
        Self::base("starting", attempt, demo)
    }
    pub fn restarting(attempt: u32, demo: bool, error: Option<String>) -> Self {
        Self {
            error,
            ..Self::base("restarting", attempt, demo)
        }
    }
    pub fn failed(attempt: u32, demo: bool, error: String) -> Self {
        Self {
            error: Some(error),
            ..Self::base("failed", attempt, demo)
        }
    }
    pub fn ready(attempt: u32, demo: bool, health: Health, port: u16) -> Self {
        Self {
            port: Some(port),
            health: Some(health),
            ..Self::base("ready", attempt, demo)
        }
    }
}

pub struct Launch {
    pub port: u16,
    pub token: String,
    pub demo: bool,
    pub sources: Option<String>,
    pub secrets: Vec<(String, String)>,
}

pub struct AppState {
    pub store: Store,
    /// Path to `config/models.toml` (AI model & pricing configuration).
    pub models_path: std::path::PathBuf,
    /// Optional local Ollama insight service (templates + background rewrites).
    pub local: Arc<LocalService>,
    provider: RwLock<Option<Arc<ResilientProvider<SidecarClient>>>>,
    sidecar: RwLock<SidecarStatus>,
    /// Signalled when the sidecar must be restarted (settings/keys changed).
    pub restart: Notify,
    /// Currently running sidecar process, if any.
    pub child: AsyncMutex<Option<Child>>,
}

pub fn default_models_path() -> std::path::PathBuf {
    if let Ok(raw) = std::env::var("VN_COPILOT_MODELS_CONFIG") {
        let raw = raw.trim();
        if !raw.is_empty() {
            return std::path::PathBuf::from(raw);
        }
    }
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("config")
        .join("models.toml")
}

impl AppState {
    #[allow(dead_code)]
    pub fn new(store: Store) -> Self {
        Self::new_with_models(store, default_models_path())
    }

    pub fn new_with_models(store: Store, models_path: std::path::PathBuf) -> Self {
        let local = Arc::new(LocalService::new(models_path.clone(), store.clone()));
        Self {
            store,
            models_path,
            local,
            provider: RwLock::new(None),
            sidecar: RwLock::new(SidecarStatus::starting(0, true)),
            restart: Notify::new(),
            child: AsyncMutex::new(None),
        }
    }

    pub fn provider(&self) -> Result<Arc<ResilientProvider<SidecarClient>>, CoreError> {
        self.provider
            .read()
            .unwrap()
            .clone()
            .ok_or_else(|| CoreError::Transport("sidecar chưa sẵn sàng".into()))
    }

    pub fn set_provider(&self, provider: Option<Arc<ResilientProvider<SidecarClient>>>) {
        *self.provider.write().unwrap() = provider;
    }

    pub fn sidecar_status(&self) -> SidecarStatus {
        self.sidecar.read().unwrap().clone()
    }

    pub fn set_sidecar_status(&self, status: SidecarStatus) {
        *self.sidecar.write().unwrap() = status;
    }

    pub fn request_restart(&self) {
        self.restart.notify_one();
    }

    pub async fn kill_child(&self) {
        if let Some(mut child) = self.child.lock().await.take() {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }

    /// Decide demo vs real mode, gather secrets and pick a fresh port/token for the sidecar.
    pub async fn prepare_launch(&self) -> Result<Launch, CoreError> {
        let demo_pref = self
            .store
            .get_setting("demo_mode")
            .await?
            .unwrap_or_else(|| "auto".into());
        let sources = self
            .store
            .get_setting("sources_prefs")
            .await?
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let secrets = keychain::collect_data_secrets();
        let has_keys = !secrets.is_empty();
        let demo = match demo_pref.as_str() {
            "on" => true,
            "off" => false,
            _ => !has_keys,
        };
        // Developer override, e.g. VN_COPILOT_DEMO=0 to force real mode.
        let demo = match std::env::var("VN_COPILOT_DEMO").ok().as_deref() {
            Some("1") | Some("true") | Some("yes") => true,
            Some("0") | Some("false") | Some("no") => false,
            _ => demo,
        };
        let token = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        Ok(Launch {
            port: find_free_port()?,
            token,
            demo,
            sources,
            secrets,
        })
    }
}

pub fn find_free_port() -> Result<u16, CoreError> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| CoreError::Other(format!("tìm cổng trống: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| CoreError::Other(format!("địa chỉ cổng: {e}")))?
        .port();
    drop(listener);
    Ok(port)
}
