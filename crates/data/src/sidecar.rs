//! HTTP client for the local FastAPI sidecar. Implements [`MarketDataProvider`].

use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::RETRY_AFTER;
use reqwest::{Client, StatusCode};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use vni_copilot_core::{
    CoreError, Envelope, Financials, ForeignFlow, Health, MarketBreadth, MarketDataProvider,
    MarketOverview, NewsItem, OhlcvSeries, OrderBook, Quote, SectorPerf, SymbolInfo,
};

pub const TOKEN_HEADER: &str = "X-Sidecar-Token";
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone)]
pub struct SidecarClient {
    base_url: String,
    token: String,
    http: Client,
    timeout: Duration,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Deserialize)]
struct ErrorDetail {
    #[serde(default)]
    code: String,
    #[serde(default)]
    message: String,
    #[serde(default)]
    retryable: bool,
}

impl SidecarClient {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Result<Self, CoreError> {
        Self::with_timeout(base_url, token, DEFAULT_TIMEOUT)
    }

    pub fn with_timeout(
        base_url: impl Into<String>,
        token: impl Into<String>,
        timeout: Duration,
    ) -> Result<Self, CoreError> {
        let http = Client::builder()
            .user_agent(concat!("vni-market-copilot/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| CoreError::Config(format!("không tạo được HTTP client: {e}")))?;
        Ok(Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token: token.into(),
            http,
            timeout,
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, CoreError> {
        let mut req = self.http.get(self.url(path)).timeout(self.timeout);
        if !self.token.is_empty() {
            req = req.header(TOKEN_HEADER, &self.token);
        }
        if !query.is_empty() {
            req = req.query(query);
        }
        let resp = req.send().await.map_err(map_transport_error)?;
        let status = resp.status();
        let retry_after = parse_retry_after(resp.headers().get(RETRY_AFTER));
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| CoreError::Transport(format!("đọc phản hồi: {e}")))?;
        if status.is_success() {
            return serde_json::from_slice::<T>(&bytes)
                .map_err(|e| CoreError::Parse(format!("{path}: {e}")));
        }
        Err(map_error_response(path, status, &bytes, retry_after))
    }
}

fn map_transport_error(err: reqwest::Error) -> CoreError {
    if err.is_timeout() {
        CoreError::Timeout(DEFAULT_TIMEOUT)
    } else {
        CoreError::Transport(err.without_url().to_string())
    }
}

fn parse_retry_after(value: Option<&reqwest::header::HeaderValue>) -> Option<Duration> {
    value?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

fn map_error_response(
    path: &str,
    status: StatusCode,
    body: &[u8],
    retry_after: Option<Duration>,
) -> CoreError {
    if let Ok(parsed) = serde_json::from_slice::<ErrorBody>(body) {
        let message = if parsed.error.message.is_empty() {
            format!("HTTP {}", status.as_u16())
        } else {
            parsed.error.message
        };
        return CoreError::Sidecar {
            code: parsed.error.code,
            message,
            retryable: parsed.error.retryable,
            retry_after,
        };
    }
    let fallback = match status {
        StatusCode::UNAUTHORIZED => "UNAUTHORIZED",
        StatusCode::NOT_FOUND => "NOT_FOUND",
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => "BAD_REQUEST",
        StatusCode::TOO_MANY_REQUESTS => "RATE_LIMITED",
        _ => "UPSTREAM_ERROR",
    };
    CoreError::Sidecar {
        code: fallback.to_string(),
        message: format!("{path}: HTTP {}", status.as_u16()),
        retryable: status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS,
        retry_after,
    }
}

#[async_trait]
impl MarketDataProvider for SidecarClient {
    async fn health(&self) -> Result<Health, CoreError> {
        self.get_json("/health", &[]).await
    }

    async fn quotes(&self, symbols: &[String]) -> Result<Envelope<Vec<Quote>>, CoreError> {
        self.get_json("/quote", &[("symbols", symbols.join(","))])
            .await
    }

    async fn ohlcv(
        &self,
        symbol: &str,
        interval: &str,
        limit: u32,
    ) -> Result<Envelope<OhlcvSeries>, CoreError> {
        self.get_json(
            "/ohlcv",
            &[
                ("symbol", symbol.to_string()),
                ("interval", interval.to_string()),
                ("limit", limit.to_string()),
            ],
        )
        .await
    }

    async fn order_book(&self, symbol: &str) -> Result<Envelope<OrderBook>, CoreError> {
        self.get_json("/orderbook", &[("symbol", symbol.to_string())])
            .await
    }

    async fn financials(&self, symbol: &str) -> Result<Envelope<Financials>, CoreError> {
        self.get_json("/financials", &[("symbol", symbol.to_string())])
            .await
    }

    async fn news(&self, symbol: &str, limit: u32) -> Result<Envelope<Vec<NewsItem>>, CoreError> {
        self.get_json(
            "/news",
            &[("symbol", symbol.to_string()), ("limit", limit.to_string())],
        )
        .await
    }

    async fn breadth(&self) -> Result<Envelope<MarketBreadth>, CoreError> {
        self.get_json("/market/breadth", &[]).await
    }

    async fn foreign_flow(&self) -> Result<Envelope<ForeignFlow>, CoreError> {
        self.get_json("/market/foreign-flow", &[]).await
    }

    async fn sectors(&self) -> Result<Envelope<Vec<SectorPerf>>, CoreError> {
        self.get_json("/market/sectors", &[]).await
    }

    async fn overview(&self) -> Result<Envelope<MarketOverview>, CoreError> {
        self.get_json("/market/overview", &[]).await
    }

    async fn search_symbols(&self, query: &str) -> Result<Envelope<Vec<SymbolInfo>>, CoreError> {
        self.get_json("/symbols", &[("q", query.to_string())]).await
    }
}
