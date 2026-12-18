//! Data tools exposed to Claude and the pre-computed data context blocks.
//! Every number comes from the active [`MarketDataProvider`]; indicators are
//! computed in Rust by `vni-copilot-indicators`.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, FixedOffset, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use vni_copilot_core::MarketDataProvider;
use vni_copilot_indicators::build_bundle;

use crate::client::ToolDef;

pub const DATA_TOOL_NAMES: [&str; 7] = [
    "get_quote",
    "get_ohlcv",
    "get_financials",
    "get_indicators",
    "get_news",
    "get_market_breadth",
    "get_foreign_flow",
];

fn symbol_schema() -> Value {
    json!({
        "type": "string",
        "description": "Mã chứng khoán Việt Nam (chữ và số, tối đa 16 ký tự), ví dụ VCB, FPT, HPG, hoặc chỉ số VNINDEX."
    })
}

fn interval_schema() -> Value {
    json!({
        "type": "string",
        "enum": ["1D", "1W"],
        "description": "Khung thời gian: 1D = ngày (mặc định), 1W = tuần."
    })
}

pub fn data_tool_defs() -> Vec<ToolDef> {
    let def = |name: &str, description: &str, input_schema: Value| ToolDef {
        name: name.to_string(),
        description: description.to_string(),
        input_schema,
    };
    vec![
        def(
            "get_quote",
            "Lấy báo giá gần nhất (giá, thay đổi %, khối lượng, giá trị khớp, giá mở/cao/thấp/tham chiếu/trần/sàn) cho một hoặc nhiều mã.",
            json!({
                "type": "object",
                "properties": {
                    "symbols": {
                        "type": "array",
                        "items": {"type": "string"},
                        "minItems": 1,
                        "maxItems": 20,
                        "description": "Danh sách mã cần lấy báo giá."
                    }
                },
                "required": ["symbols"]
            }),
        ),
        def(
            "get_ohlcv",
            "Lấy dữ liệu nến OHLCV (thời gian Unix giây UTC, open, high, low, close, volume). Giá cổ phiếu theo VND, chỉ số theo điểm.",
            json!({
                "type": "object",
                "properties": {
                    "symbol": symbol_schema(),
                    "interval": interval_schema(),
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "Số nến gần nhất (mặc định 60)."}
                },
                "required": ["symbol"]
            }),
        ),
        def(
            "get_financials",
            "Lấy dữ liệu cơ bản: định giá (P/E, P/B, P/S, EPS), khả năng sinh lời (ROE, ROA), biên lợi nhuận, tăng trưởng doanh thu/lợi nhuận, vốn hoá và lịch sử theo kỳ.",
            json!({
                "type": "object",
                "properties": {"symbol": symbol_schema()},
                "required": ["symbol"]
            }),
        ),
        def(
            "get_indicators",
            "Lấy bộ chỉ báo kỹ thuật đã được hệ thống tính sẵn bằng Rust trên 200 nến gần nhất: SMA20/50, EMA20, RSI14, MACD 12/26/9, Bollinger 20/2, ATR14, VWAP theo ngày và volume profile (POC, vùng giá trị 70%). Luôn dùng công cụ này thay vì tự tính chỉ báo.",
            json!({
                "type": "object",
                "properties": {
                    "symbol": symbol_schema(),
                    "interval": interval_schema()
                },
                "required": ["symbol"]
            }),
        ),
        def(
            "get_news",
            "Lấy tin tức hoặc sự kiện doanh nghiệp gần nhất của mã (kind='news' là tin, kind='event' là sự kiện như đại hội/cổ tức/phát hành).",
            json!({
                "type": "object",
                "properties": {
                    "symbol": symbol_schema(),
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20, "description": "Số mục tối đa (mặc định 8)."}
                },
                "required": ["symbol"]
            }),
        ),
        def(
            "get_market_breadth",
            "Lấy độ rộng toàn thị trường: số mã tăng / giảm / đứng giá và số mã tăng trần / giảm sàn.",
            json!({"type": "object", "properties": {}}),
        ),
        def(
            "get_foreign_flow",
            "Lấy diễn biến khối ngoại: tổng giá trị mua/bán/ròng, các điểm theo thời gian và top mã được mua/bán ròng nhiều nhất.",
            json!({"type": "object", "properties": {}}),
        ),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolTrace {
    pub name: String,
    pub args: Value,
    pub ok: bool,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct ToolOutcome {
    pub ok: bool,
    pub summary: String,
    /// JSON string passed back to Claude as the tool_result content.
    pub content: String,
    pub trace: ToolTrace,
}

pub struct MarketTools {
    pub(crate) provider: Arc<dyn MarketDataProvider>,
}

#[derive(Deserialize)]
struct QuoteArgs {
    symbols: Vec<String>,
}

#[derive(Deserialize)]
struct OhlcvArgs {
    symbol: String,
    #[serde(default)]
    interval: Option<String>,
    #[serde(default)]
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct SymbolArgs {
    symbol: String,
}

#[derive(Deserialize)]
struct NewsArgs {
    symbol: String,
    #[serde(default)]
    limit: Option<u32>,
}

fn clean_symbol(raw: &str) -> Result<String, String> {
    let sym = raw.trim().to_uppercase();
    if sym.is_empty() || sym.len() > 16 || !sym.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("Mã không hợp lệ: {raw}"));
    }
    Ok(sym)
}

fn parse_interval(raw: Option<&str>) -> Result<String, String> {
    match raw.unwrap_or("1D").trim().to_uppercase().as_str() {
        "1D" => Ok("1D".into()),
        "1W" => Ok("1W".into()),
        other => Err(format!(
            "Khung thời gian không được hỗ trợ: {other} (chỉ hỗ trợ 1D, 1W)"
        )),
    }
}

fn parse_args<T: for<'de> Deserialize<'de>>(args: &Value) -> Result<T, String> {
    serde_json::from_value(args.clone()).map_err(|e| format!("Tham số công cụ không hợp lệ: {e}"))
}

fn to_value<T: Serialize>(value: &T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| format!("Không chuyển được dữ liệu: {e}"))
}

fn fmt_price(value: f64, is_index: bool) -> String {
    if is_index {
        format!("{value:.2}")
    } else {
        format!("{value:.0}")
    }
}

fn fmt_opt(value: Option<f64>, decimals: usize) -> String {
    match value {
        Some(v) => format!("{v:.decimals$}"),
        None => "—".to_string(),
    }
}

pub fn fmt_vnd_short(value: f64) -> String {
    let abs = value.abs();
    if abs >= 1e9 {
        format!("{:.1} tỷ", value / 1e9)
    } else if abs >= 1e6 {
        format!("{:.1} triệu", value / 1e6)
    } else {
        format!("{value:.0}")
    }
}

fn vn_time(now: DateTime<Utc>) -> String {
    let tz = FixedOffset::east_opt(7 * 3600).expect("valid +07:00");
    now.with_timezone(&tz)
        .format("%d/%m/%Y %H:%M:%S")
        .to_string()
}

impl MarketTools {
    pub fn new(provider: Arc<dyn MarketDataProvider>) -> Self {
        Self { provider }
    }

    /// Execute a data tool. Failures become `ok = false` outcomes so Claude can recover.
    pub async fn execute(&self, name: &str, args: &Value) -> ToolOutcome {
        match self.run(name, args).await {
            Ok((summary, value)) => ToolOutcome {
                ok: true,
                summary: summary.clone(),
                content: value.to_string(),
                trace: ToolTrace {
                    name: name.to_string(),
                    args: args.clone(),
                    ok: true,
                    summary,
                },
            },
            Err(message) => ToolOutcome {
                ok: false,
                summary: message.clone(),
                content: json!({ "error": message }).to_string(),
                trace: ToolTrace {
                    name: name.to_string(),
                    args: args.clone(),
                    ok: false,
                    summary: truncate(&message, 160),
                },
            },
        }
    }

    async fn run(&self, name: &str, args: &Value) -> Result<(String, Value), String> {
        match name {
            "get_quote" => self.get_quote(args).await,
            "get_ohlcv" => self.get_ohlcv(args).await,
            "get_financials" => self.get_financials(args).await,
            "get_indicators" => self.get_indicators(args).await,
            "get_news" => self.get_news(args).await,
            "get_market_breadth" => self.get_market_breadth().await,
            "get_foreign_flow" => self.get_foreign_flow().await,
            other => Err(format!("Công cụ không được hỗ trợ: {other}")),
        }
    }

    async fn get_quote(&self, args: &Value) -> Result<(String, Value), String> {
        let a: QuoteArgs = parse_args(args)?;
        if a.symbols.is_empty() || a.symbols.len() > 20 {
            return Err("symbols phải có từ 1 đến 20 mã".into());
        }
        let syms = a
            .symbols
            .iter()
            .map(|s| clean_symbol(s))
            .collect::<Result<Vec<_>, _>>()?;
        let env = self
            .provider
            .quotes(&syms)
            .await
            .map_err(|e| e.user_message())?;
        let summary = match env.data.first() {
            Some(q) => {
                let mut s = format!(
                    "{} {} ({:+.2}%)",
                    q.symbol,
                    fmt_price(q.price, q.is_index),
                    q.change_pct
                );
                if env.data.len() > 1 {
                    s.push_str(&format!(" +{} mã khác", env.data.len() - 1));
                }
                s
            }
            None => format!("{} mã: không có dữ liệu", syms.len()),
        };
        Ok((summary, to_value(&env)?))
    }

    async fn get_ohlcv(&self, args: &Value) -> Result<(String, Value), String> {
        let a: OhlcvArgs = parse_args(args)?;
        let sym = clean_symbol(&a.symbol)?;
        let interval = parse_interval(a.interval.as_deref())?;
        let limit = a.limit.unwrap_or(60).clamp(1, 200);
        let env = self
            .provider
            .ohlcv(&sym, &interval, limit)
            .await
            .map_err(|e| e.user_message())?;
        let summary = format!(
            "{} {} nến {}",
            env.data.symbol,
            env.data.bars.len(),
            env.data.interval
        );
        Ok((summary, to_value(&env)?))
    }

    async fn get_financials(&self, args: &Value) -> Result<(String, Value), String> {
        let a: SymbolArgs = parse_args(args)?;
        let sym = clean_symbol(&a.symbol)?;
        let env = self
            .provider
            .financials(&sym)
            .await
            .map_err(|e| e.user_message())?;
        let m = &env.data.metrics;
        let summary = format!(
            "{}: P/E {}, P/B {}, ROE {}",
            env.data.symbol,
            fmt_opt(m.pe, 1),
            fmt_opt(m.pb, 2),
            m.roe
                .map(|v| format!("{v:.1}%"))
                .unwrap_or_else(|| "—".into())
        );
        Ok((summary, to_value(&env)?))
    }

    async fn get_indicators(&self, args: &Value) -> Result<(String, Value), String> {
        let a: OhlcvArgs = parse_args(args)?;
        let sym = clean_symbol(&a.symbol)?;
        let interval = parse_interval(a.interval.as_deref())?;
        let env = self
            .provider
            .ohlcv(&sym, &interval, 200)
            .await
            .map_err(|e| e.user_message())?;
        let bundle = build_bundle(&env.data.bars);
        let l = &bundle.latest;
        let summary = format!(
            "{} {}: {} nến, giá {}, RSI {}, MACD {}, histogram {}",
            env.data.symbol,
            env.data.interval,
            bundle.bars_count,
            fmt_opt(l.price, 0),
            fmt_opt(l.rsi14, 1),
            fmt_opt(l.macd, 1),
            fmt_opt(l.macd_histogram, 1)
        );
        let value = json!({
            "meta": env.meta,
            "symbol": env.data.symbol,
            "interval": env.data.interval,
            "barsCount": bundle.bars_count,
            "latest": bundle.latest,
            "volumeProfile": bundle.volume_profile,
            "note": "Chỉ báo được tính xác định bằng Rust trên chuỗi nến (SMA20/50, EMA20, RSI14 Wilder, MACD 12/26/9, Bollinger 20/2, ATR14, VWAP theo ngày UTC+7, volume profile 24 mức)."
        });
        Ok((summary, value))
    }

    async fn get_news(&self, args: &Value) -> Result<(String, Value), String> {
        let a: NewsArgs = parse_args(args)?;
        let sym = clean_symbol(&a.symbol)?;
        let limit = a.limit.unwrap_or(8).clamp(1, 20);
        let env = self
            .provider
            .news(&sym, limit)
            .await
            .map_err(|e| e.user_message())?;
        let summary = format!("{} {} tin/sự kiện", sym, env.data.len());
        Ok((summary, to_value(&env)?))
    }

    async fn get_market_breadth(&self) -> Result<(String, Value), String> {
        let env = self
            .provider
            .breadth()
            .await
            .map_err(|e| e.user_message())?;
        let b = &env.data;
        let summary = format!(
            "Tăng {} / Giảm {} / Đứng {} (trần {} / sàn {})",
            b.advance, b.decline, b.unchanged, b.ceiling, b.floor
        );
        Ok((summary, to_value(&env)?))
    }

    async fn get_foreign_flow(&self) -> Result<(String, Value), String> {
        let env = self
            .provider
            .foreign_flow()
            .await
            .map_err(|e| e.user_message())?;
        let summary = format!(
            "Khối ngoại ròng {} (mua {} / bán {})",
            fmt_vnd_short(env.data.total_net_value),
            fmt_vnd_short(env.data.buy_value),
            fmt_vnd_short(env.data.sell_value)
        );
        let mut value = to_value(&env)?;
        trim_points(&mut value["data"], 30);
        Ok((summary, value))
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let cut: String = text.chars().take(max_chars).collect();
        format!("{cut}…")
    }
}

/// Keep only the last `max` entries of a `points` array to bound prompt size.
fn trim_points(data: &mut Value, max: usize) {
    if let Some(points) = data.get_mut("points").and_then(|p| p.as_array_mut()) {
        if points.len() > max {
            let start = points.len() - max;
            points.drain(0..start);
        }
    }
}

fn header_text(symbol: Option<&str>, now: DateTime<Utc>) -> String {
    match symbol {
        Some(sym) => format!(
            "# BỐI CẢNH DỮ LIỆU — mã {sym}\nThu thập lúc {} (giờ Việt Nam {}). Các khối bên dưới do hệ thống lấy trực tiếp từ nguồn dữ liệu; trường meta ghi nguồn, thời điểm, cờ stale/demo.\n",
            now.to_rfc3339(),
            vn_time(now)
        ),
        None => format!(
            "# BỐI CẢNH DỮ LIỆU — toàn thị trường\nThu thập lúc {} (giờ Việt Nam {}). Các khối bên dưới do hệ thống lấy trực tiếp từ nguồn dữ liệu; trường meta ghi nguồn, thời điểm, cờ stale/demo.\n",
            now.to_rfc3339(),
            vn_time(now)
        ),
    }
}

#[derive(Debug, Clone, Default)]
pub struct ContextSnapshot {
    pub text: String,
    pub timestamps: BTreeMap<String, String>,
    pub used: Vec<String>,
    pub missing: Vec<String>,
}

fn meta_fetched_at(content: &str) -> Option<String> {
    let value: Value = serde_json::from_str(content).ok()?;
    value
        .get("meta")?
        .get("fetchedAt")?
        .as_str()
        .map(|s| s.to_string())
}

/// Gather the pre-computed data block for one symbol (quote, daily candles, indicators, financials, news).
pub async fn build_symbol_context(
    tools: &MarketTools,
    symbol: &str,
    now: DateTime<Utc>,
) -> ContextSnapshot {
    let sym = symbol.trim().to_uppercase();
    let mut snap = ContextSnapshot {
        text: header_text(Some(&sym), now),
        ..Default::default()
    };
    let calls: [(&str, &str, &str, Value); 5] = [
        ("quote", "get_quote", "Báo giá", json!({"symbols": [sym]})),
        (
            "ohlcv_1D",
            "get_ohlcv",
            "Nến ngày (60 phiên gần nhất)",
            json!({"symbol": sym, "interval": "1D", "limit": 60}),
        ),
        (
            "indicators_1D",
            "get_indicators",
            "Chỉ báo kỹ thuật (1D)",
            json!({"symbol": sym, "interval": "1D"}),
        ),
        (
            "financials",
            "get_financials",
            "Dữ liệu cơ bản",
            json!({"symbol": sym}),
        ),
        (
            "news",
            "get_news",
            "Tin tức & sự kiện",
            json!({"symbol": sym, "limit": 8}),
        ),
    ];
    for (key, tool, title, args) in calls {
        let outcome = tools.execute(tool, &args).await;
        if outcome.ok {
            if let Some(ts) = meta_fetched_at(&outcome.content) {
                snap.timestamps.insert(key.to_string(), ts);
            }
            if !snap.used.iter().any(|u| u == tool) {
                snap.used.push(tool.to_string());
            }
            snap.text
                .push_str(&format!("\n## {title} [{tool}]\n{}\n", outcome.content));
        } else {
            snap.missing
                .push(format!("{title} [{tool}]: {}", outcome.summary));
        }
    }
    snap
}

/// Gather the pre-computed market block used for general (symbol-less) chat.
pub async fn build_market_context(tools: &MarketTools, now: DateTime<Utc>) -> ContextSnapshot {
    let mut snap = ContextSnapshot {
        text: header_text(None, now),
        ..Default::default()
    };
    match tools.provider.overview().await {
        Ok(env) => {
            snap.timestamps
                .insert("overview".into(), env.meta.fetched_at.to_rfc3339());
            snap.used.push("get_overview".into());
            let mut data = to_value(&env.data).unwrap_or(Value::Null);
            trim_points(&mut data["foreign"], 20);
            let payload = json!({"data": data, "meta": env.meta});
            snap.text.push_str(&format!("\n## Tổng quan thị trường (chỉ số, độ rộng, khối ngoại, ngành, thanh khoản, tăng/giảm mạnh nhất)\n{payload}\n"));
            return snap;
        }
        Err(err) => {
            snap.missing
                .push(format!("Tổng quan thị trường: {}", err.user_message()));
        }
    }
    // Fallback: at least breadth and foreign flow when the combined overview endpoint fails.
    for (key, tool, title) in [
        ("breadth", "get_market_breadth", "Độ rộng thị trường"),
        ("foreign", "get_foreign_flow", "Khối ngoại"),
    ] {
        let outcome = tools.execute(tool, &json!({})).await;
        if outcome.ok {
            if let Some(ts) = meta_fetched_at(&outcome.content) {
                snap.timestamps.insert(key.into(), ts);
            }
            snap.used.push(tool.into());
            snap.text
                .push_str(&format!("\n## {title} [{tool}]\n{}\n", outcome.content));
        } else {
            snap.missing
                .push(format!("{title} [{tool}]: {}", outcome.summary));
        }
    }
    snap
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use vni_copilot_core::*;

    /// Minimal deterministic provider used by tools/service tests.
    pub struct FakeProvider;

    fn meta() -> Meta {
        Meta {
            source: "fake".into(),
            fetched_at: DateTime::parse_from_rfc3339("2026-12-18T03:00:00Z")
                .unwrap()
                .with_timezone(&Utc),
            stale: false,
            demo: true,
            note: None,
        }
    }

    fn bars(n: usize) -> Vec<OhlcvBar> {
        (0..n)
            .map(|i| OhlcvBar {
                time: 1_790_000_000 + i as i64 * 86_400,
                open: 90.0 + i as f64,
                high: 92.0 + i as f64,
                low: 89.0 + i as f64,
                close: 91.0 + i as f64,
                volume: 1_000_000,
            })
            .collect()
    }

    #[async_trait::async_trait]
    impl MarketDataProvider for FakeProvider {
        async fn health(&self) -> Result<Health, CoreError> {
            Ok(Health {
                status: "ok".into(),
                version: "0".into(),
                demo: true,
                active_source: "fake".into(),
                ..Default::default()
            })
        }
        async fn quotes(&self, symbols: &[String]) -> Result<Envelope<Vec<Quote>>, CoreError> {
            if symbols.iter().any(|s| s == "BAD") {
                return Err(CoreError::sidecar(
                    "UNKNOWN_SYMBOL",
                    "Mã không tồn tại",
                    false,
                ));
            }
            Ok(Envelope {
                data: symbols
                    .iter()
                    .map(|s| Quote {
                        symbol: s.clone(),
                        name: Some("Ngân hàng".into()),
                        exchange: Some("HOSE".into()),
                        price: 93200.0,
                        change: 1200.0,
                        change_pct: 1.3,
                        volume: 1234500,
                        updated_at: meta().fetched_at,
                        ..Default::default()
                    })
                    .collect(),
                meta: meta(),
            })
        }
        async fn ohlcv(
            &self,
            symbol: &str,
            interval: &str,
            limit: u32,
        ) -> Result<Envelope<OhlcvSeries>, CoreError> {
            Ok(Envelope {
                data: OhlcvSeries {
                    symbol: symbol.to_uppercase(),
                    interval: interval.into(),
                    bars: bars(limit.clamp(1, 200) as usize),
                },
                meta: meta(),
            })
        }
        async fn order_book(&self, symbol: &str) -> Result<Envelope<OrderBook>, CoreError> {
            Ok(Envelope {
                data: OrderBook {
                    symbol: symbol.into(),
                    ..Default::default()
                },
                meta: meta(),
            })
        }
        async fn financials(&self, symbol: &str) -> Result<Envelope<Financials>, CoreError> {
            Ok(Envelope {
                data: Financials {
                    symbol: symbol.into(),
                    period: Some("2026Q3".into()),
                    metrics: FinancialMetrics {
                        pe: Some(10.2),
                        pb: Some(1.6),
                        roe: Some(18.5),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                meta: meta(),
            })
        }
        async fn news(
            &self,
            _symbol: &str,
            limit: u32,
        ) -> Result<Envelope<Vec<NewsItem>>, CoreError> {
            Ok(Envelope {
                data: vec![NewsItem {
                    id: "e1".into(),
                    title: "Đại hội cổ đông".into(),
                    summary: String::new(),
                    published_at: meta().fetched_at,
                    source: "fake".into(),
                    url: None,
                    kind: "event".into(),
                    sentiment: None,
                }]
                .into_iter()
                .take(limit as usize)
                .collect(),
                meta: meta(),
            })
        }
        async fn breadth(&self) -> Result<Envelope<MarketBreadth>, CoreError> {
            Ok(Envelope {
                data: MarketBreadth {
                    as_of: meta().fetched_at,
                    advance: 250,
                    decline: 120,
                    unchanged: 50,
                    ceiling: 5,
                    floor: 2,
                    total: 420,
                },
                meta: meta(),
            })
        }
        async fn foreign_flow(&self) -> Result<Envelope<ForeignFlow>, CoreError> {
            Ok(Envelope {
                data: ForeignFlow {
                    total_net_value: -150_000_000_000.0,
                    buy_value: 500_000_000_000.0,
                    sell_value: 650_000_000_000.0,
                    ..Default::default()
                },
                meta: meta(),
            })
        }
        async fn sectors(&self) -> Result<Envelope<Vec<SectorPerf>>, CoreError> {
            Ok(Envelope {
                data: vec![],
                meta: meta(),
            })
        }
        async fn overview(&self) -> Result<Envelope<MarketOverview>, CoreError> {
            Ok(Envelope {
                data: MarketOverview {
                    indices: vec![],
                    breadth: self.breadth().await?.data,
                    foreign: self.foreign_flow().await?.data,
                    sectors: vec![],
                    liquidity: Liquidity::default(),
                    top_gainers: vec![],
                    top_losers: vec![],
                },
                meta: meta(),
            })
        }
        async fn search_symbols(
            &self,
            _query: &str,
        ) -> Result<Envelope<Vec<SymbolInfo>>, CoreError> {
            Ok(Envelope {
                data: vec![],
                meta: meta(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::FakeProvider;
    use super::*;

    fn tools() -> MarketTools {
        MarketTools::new(Arc::new(FakeProvider))
    }

    #[test]
    fn tool_definitions_cover_the_seven_required_tools() {
        let defs = data_tool_defs();
        let names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, DATA_TOOL_NAMES);
        for def in &defs {
            assert!(!def.description.is_empty());
            assert_eq!(def.input_schema["type"], "object");
        }
        assert!(defs[0].input_schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "symbols"));
    }

    #[test]
    fn symbol_and_interval_validation() {
        assert_eq!(clean_symbol(" vcb ").unwrap(), "VCB");
        assert!(clean_symbol("VCB; DROP").is_err());
        assert!(clean_symbol("").is_err());
        assert!(clean_symbol(&"A".repeat(17)).is_err());
        assert_eq!(parse_interval(None).unwrap(), "1D");
        assert_eq!(parse_interval(Some("1w")).unwrap(), "1W");
        assert!(parse_interval(Some("5m")).is_err());
    }

    #[tokio::test]
    async fn quote_tool_summarizes_and_errors_are_soft() {
        let t = tools();
        let out = t
            .execute("get_quote", &json!({"symbols": ["VCB", "FPT"]}))
            .await;
        assert!(out.ok);
        assert!(
            out.summary.starts_with("VCB 93200 (+1.30%)"),
            "summary was {}",
            out.summary
        );
        assert!(out.summary.contains("+1 mã khác"));
        let content: Value = serde_json::from_str(&out.content).unwrap();
        assert_eq!(content["meta"]["source"], "fake");
        assert_eq!(content["data"][0]["symbol"], "VCB");
        assert!(out.trace.ok);

        let bad = t.execute("get_quote", &json!({"symbols": ["BAD"]})).await;
        assert!(!bad.ok);
        assert!(!bad.trace.ok);
        let err: Value = serde_json::from_str(&bad.content).unwrap();
        assert!(
            err["error"].as_str().unwrap().contains("UNKNOWN_SYMBOL")
                || err["error"].as_str().unwrap().contains("không tồn tại")
        );

        let missing_args = t.execute("get_ohlcv", &json!({})).await;
        assert!(!missing_args.ok);
        let unknown = t.execute("delete_everything", &json!({})).await;
        assert!(!unknown.ok);
    }

    #[tokio::test]
    async fn indicators_tool_uses_rust_bundle() {
        let t = tools();
        let out = t
            .execute(
                "get_indicators",
                &json!({"symbol": "VCB", "interval": "1D"}),
            )
            .await;
        assert!(out.ok, "{}", out.summary);
        let content: Value = serde_json::from_str(&out.content).unwrap();
        assert_eq!(content["barsCount"], 200);
        assert!(content["latest"]["sma20"].is_number());
        assert!(content["latest"]["rsi14"].is_number());
        assert!(content["volumeProfile"]["poc"].is_number());
        assert!(out.summary.contains("RSI"));
    }

    #[tokio::test]
    async fn breadth_and_foreign_flow_summaries() {
        let t = tools();
        let breadth = t.execute("get_market_breadth", &json!({})).await;
        assert!(breadth.ok);
        assert_eq!(
            breadth.summary,
            "Tăng 250 / Giảm 120 / Đứng 50 (trần 5 / sàn 2)"
        );
        let flow = t.execute("get_foreign_flow", &json!({})).await;
        assert!(flow.ok);
        assert!(flow.summary.contains("Khối ngoại ròng -150.0 tỷ"));
    }

    #[tokio::test]
    async fn symbol_context_includes_provenance_and_timestamps() {
        let t = tools();
        let now = DateTime::parse_from_rfc3339("2026-12-18T03:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let snap = build_symbol_context(&t, "vcb", now).await;
        assert!(snap.missing.is_empty(), "missing: {:?}", snap.missing);
        assert_eq!(
            snap.used,
            vec![
                "get_quote",
                "get_ohlcv",
                "get_indicators",
                "get_financials",
                "get_news"
            ]
        );
        assert!(snap.text.contains("mã VCB"));
        assert!(snap.text.contains("giờ Việt Nam 18/12/2026 10:30:00"));
        assert!(snap.text.contains("\"source\":\"fake\""));
        assert_eq!(snap.timestamps["quote"], "2026-12-18T03:00:00Z");
        assert_eq!(snap.timestamps.len(), 5);
    }

    #[tokio::test]
    async fn market_context_uses_overview() {
        let t = tools();
        let now = Utc::now();
        let snap = build_market_context(&t, now).await;
        assert!(snap.missing.is_empty());
        assert_eq!(snap.used, vec!["get_overview"]);
        assert!(snap.text.contains("BỐI CẢNH DỮ LIỆU — toàn thị trường"));
        assert!(snap.text.contains("\"advance\":250"));
    }
}
