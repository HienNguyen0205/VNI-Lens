//! Wire + domain models. JSON field names mirror the sidecar (camelCase).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    pub source: String,
    pub fetched_at: DateTime<Utc>,
    #[serde(default)]
    pub stale: bool,
    #[serde(default)]
    pub demo: bool,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Envelope<T> {
    pub data: T,
    pub meta: Meta,
}

impl<T> Envelope<T> {
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Envelope<U> {
        Envelope {
            data: f(self.data),
            meta: self.meta,
        }
    }

    pub fn mark_stale(&mut self) {
        self.meta.stale = true;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Quote {
    pub symbol: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub exchange: Option<String>,
    pub price: f64,
    #[serde(default)]
    pub change: f64,
    #[serde(default)]
    pub change_pct: f64,
    #[serde(default)]
    pub volume: i64,
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub open: Option<f64>,
    #[serde(default)]
    pub high: Option<f64>,
    #[serde(default)]
    pub low: Option<f64>,
    #[serde(default)]
    pub reference_price: Option<f64>,
    #[serde(default)]
    pub ceiling: Option<f64>,
    #[serde(default)]
    pub floor: Option<f64>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub is_index: bool,
    #[serde(default)]
    pub advance: Option<i64>,
    #[serde(default)]
    pub decline: Option<i64>,
    #[serde(default)]
    pub unchanged: Option<i64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct OhlcvBar {
    /// Unix seconds, UTC.
    pub time: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OhlcvSeries {
    pub symbol: String,
    pub interval: String,
    pub bars: Vec<OhlcvBar>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct PriceLevel {
    pub price: f64,
    pub volume: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct OrderBook {
    pub symbol: String,
    #[serde(default)]
    pub bids: Vec<PriceLevel>,
    #[serde(default)]
    pub asks: Vec<PriceLevel>,
    #[serde(default)]
    pub total_bid_volume: i64,
    #[serde(default)]
    pub total_ask_volume: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FinancialMetrics {
    #[serde(default)]
    pub pe: Option<f64>,
    #[serde(default)]
    pub pb: Option<f64>,
    #[serde(default)]
    pub ps: Option<f64>,
    #[serde(default)]
    pub roe: Option<f64>,
    #[serde(default)]
    pub roa: Option<f64>,
    #[serde(default)]
    pub eps: Option<f64>,
    #[serde(default)]
    pub dividend_yield: Option<f64>,
    #[serde(default)]
    pub debt_to_equity: Option<f64>,
    #[serde(default)]
    pub gross_margin: Option<f64>,
    #[serde(default)]
    pub net_margin: Option<f64>,
    #[serde(default)]
    pub market_cap: Option<f64>,
    #[serde(default)]
    pub revenue_growth: Option<f64>,
    #[serde(default)]
    pub profit_growth: Option<f64>,
    #[serde(default)]
    pub industry_pe: Option<f64>,
    #[serde(default)]
    pub industry_pb: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FinancialPeriod {
    pub period: String,
    #[serde(default)]
    pub pe: Option<f64>,
    #[serde(default)]
    pub pb: Option<f64>,
    #[serde(default)]
    pub roe: Option<f64>,
    #[serde(default)]
    pub roa: Option<f64>,
    #[serde(default)]
    pub eps: Option<f64>,
    #[serde(default)]
    pub revenue: Option<f64>,
    #[serde(default)]
    pub net_profit: Option<f64>,
    #[serde(default)]
    pub revenue_growth: Option<f64>,
    #[serde(default)]
    pub profit_growth: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Financials {
    pub symbol: String,
    #[serde(default)]
    pub period: Option<String>,
    pub metrics: FinancialMetrics,
    #[serde(default)]
    pub history: Vec<FinancialPeriod>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NewsItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    pub published_at: DateTime<Utc>,
    pub source: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default = "default_news_kind")]
    pub kind: String,
    #[serde(default)]
    pub sentiment: Option<String>,
}

fn default_news_kind() -> String {
    "news".to_string()
}

impl NewsItem {
    pub fn is_event(&self) -> bool {
        self.kind == "event"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarketBreadth {
    pub as_of: DateTime<Utc>,
    #[serde(default)]
    pub advance: i64,
    #[serde(default)]
    pub decline: i64,
    #[serde(default)]
    pub unchanged: i64,
    #[serde(default)]
    pub ceiling: i64,
    #[serde(default)]
    pub floor: i64,
    #[serde(default)]
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ForeignFlowPoint {
    pub time: String,
    #[serde(default)]
    pub buy_value: f64,
    #[serde(default)]
    pub sell_value: f64,
    #[serde(default)]
    pub net_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SymbolFlow {
    pub symbol: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub net_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ForeignFlow {
    #[serde(default)]
    pub points: Vec<ForeignFlowPoint>,
    #[serde(default)]
    pub total_net_value: f64,
    #[serde(default)]
    pub buy_value: f64,
    #[serde(default)]
    pub sell_value: f64,
    #[serde(default)]
    pub top_buy: Vec<SymbolFlow>,
    #[serde(default)]
    pub top_sell: Vec<SymbolFlow>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SectorPerf {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub change_pct: f64,
    #[serde(default)]
    pub market_cap: f64,
    #[serde(default)]
    pub value: f64,
    #[serde(default)]
    pub weight: f64,
    #[serde(default)]
    pub constituents: i64,
    #[serde(default)]
    pub advance: i64,
    #[serde(default)]
    pub decline: i64,
    #[serde(default)]
    pub unchanged: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Liquidity {
    #[serde(default)]
    pub total_value: f64,
    #[serde(default)]
    pub total_volume: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarketOverview {
    #[serde(default)]
    pub indices: Vec<Quote>,
    pub breadth: MarketBreadth,
    pub foreign: ForeignFlow,
    #[serde(default)]
    pub sectors: Vec<SectorPerf>,
    pub liquidity: Liquidity,
    #[serde(default)]
    pub top_gainers: Vec<Quote>,
    #[serde(default)]
    pub top_losers: Vec<Quote>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SymbolInfo {
    pub symbol: String,
    pub name: String,
    #[serde(default)]
    pub exchange: Option<String>,
    #[serde(default)]
    pub sector: Option<String>,
    #[serde(default)]
    pub is_index: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatus {
    pub id: String,
    pub configured: bool,
    #[serde(default)]
    pub preferred: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub status: String,
    pub version: String,
    pub demo: bool,
    pub active_source: String,
    #[serde(default)]
    pub sources: Vec<SourceStatus>,
    #[serde(default)]
    pub vnstock_version: Option<String>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_roundtrips_sidecar_json() {
        let raw = r#"{
            "data": [{
                "symbol": "VCB", "exchange": "HOSE", "price": 93200.0, "change": 1200.0,
                "changePct": 1.3, "volume": 1000, "updatedAt": "2026-12-18T03:00:00Z", "isIndex": false
            }],
            "meta": {"source": "demo", "fetchedAt": "2026-12-18T03:00:00+00:00", "stale": false, "demo": true}
        }"#;
        let env: Envelope<Vec<Quote>> = serde_json::from_str(raw).unwrap();
        assert_eq!(env.data[0].symbol, "VCB");
        assert_eq!(env.data[0].updated_at.timestamp(), 1_797_562_800);
        assert!(env.meta.demo && !env.meta.stale);
        assert!(env.meta.note.is_none());
    }

    #[test]
    fn health_ignores_unknown_fields() {
        let raw = r#"{"status":"ok","version":"0.1.0","demo":true,"activeSource":"demo","sources":[],"serverTime":"2026-12-18T03:00:00Z"}"#;
        let h: Health = serde_json::from_str(raw).unwrap();
        assert_eq!(h.active_source, "demo");
        assert!(h.notes.is_empty());
    }

    #[test]
    fn error_codes_are_stable() {
        assert_eq!(crate::ErrorCode::NoSource.as_str(), "NO_SOURCE_KEYS");
        let err = crate::CoreError::sidecar("UNKNOWN_SYMBOL", "x", false);
        assert_eq!(err.code(), crate::ErrorCode::NotFound);
        assert!(!err.is_retryable());
        let err = crate::CoreError::sidecar("RATE_LIMITED", "x", false);
        assert!(err.is_retryable());
        let key_err =
            crate::CoreError::sidecar("AUTH_KEY_INVALID", "Khoá FHSC không hợp lệ", false);
        assert_eq!(key_err.code(), crate::ErrorCode::Unauthorized);
        assert!(!key_err.is_retryable());
        assert_eq!(key_err.user_message(), "Khoá FHSC không hợp lệ");
        let policy_err =
            crate::CoreError::sidecar("KEY_POLICY_BLOCKED", "Dùng khoá Open API của nguồn", false);
        assert_eq!(policy_err.code(), crate::ErrorCode::Unauthorized);
        assert!(!policy_err.is_retryable());
        assert_eq!(policy_err.user_message(), "Dùng khoá Open API của nguồn");
    }
}
