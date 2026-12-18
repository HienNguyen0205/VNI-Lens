//! Deterministic "Nhận định" templates from pre-computed data (Rust-sourced facts,
//! transparent 0..100 score), plus strict validation for optional local-model rewrites.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use vni_copilot_core::{
    CoreError, Envelope, Financials, MarketDataProvider, MarketOverview, Meta, OhlcvSeries, Quote,
};
use vni_copilot_indicators::{build_bundle, IndicatorBundle};

pub const INSIGHT_DISCLAIMER: &str =
    "Thông tin mang tính tham khảo, không phải khuyến nghị đầu tư.";

pub const MAX_REWRITE_SUMMARY_CHARS: usize = 800;
pub const MAX_REWRITE_BULLETS: usize = 4;
pub const MAX_REWRITE_BULLET_CHARS: usize = 260;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InsightMetric {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Insight {
    /// "symbol" or "market".
    pub scope: String,
    pub symbol: Option<String>,
    pub title: String,
    /// "Tích cực" | "Trung tính" | "Thận trọng".
    pub stance: String,
    pub score: f64,
    pub summary: String,
    pub bullets: Vec<String>,
    pub metrics: Vec<InsightMetric>,
    pub missing: Vec<String>,
    /// Provenance: "template" or "local:<profile>".
    pub source: String,
    pub model: Option<String>,
    pub data_hash: String,
    pub stale: bool,
    pub demo: bool,
    pub source_label: String,
    pub as_of: DateTime<Utc>,
    pub generated_at: DateTime<Utc>,
    pub disclaimer: String,
}

#[derive(Debug, Clone)]
pub struct InsightTemplate {
    pub insight: Insight,
    pub prompt: String,
    pub score: f64,
    pub data_hash: String,
}

pub fn scope_key(symbol: Option<&str>) -> String {
    match symbol {
        Some(sym) => sym.trim().to_uppercase(),
        None => "market".into(),
    }
}

impl Insight {
    pub fn is_rewritten(&self) -> bool {
        self.source != "template"
    }
}

/// FNV-1a 64-bit hex digest, stable across runs/platforms for cache keys.
pub fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn group_thousands(int_part: &str) -> String {
    let bytes = int_part.as_bytes();
    let mut out = String::with_capacity(int_part.len() + int_part.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(*b as char);
    }
    out
}

/// Vietnamese-formatted number: `.` thousands separator, `,` decimal separator.
pub fn fmt_vn(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let fixed = format!("{:.digits$}", value.abs());
    let (int_part, frac) = match fixed.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (fixed.as_str(), None),
    };
    let sign = if value < 0.0 && fixed.chars().any(|c| c != '0' && c != '.') {
        "-"
    } else {
        ""
    };
    match frac {
        Some(frac) => format!("{sign}{},{}", group_thousands(int_part), frac),
        None => format!("{sign}{}", group_thousands(int_part)),
    }
}

fn fmt_price(value: f64, is_index: bool) -> String {
    fmt_vn(value, if is_index { 2 } else { 0 })
}

fn fmt_pct(value: f64) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let sign = if value > 0.0 { "+" } else { "" };
    format!("{sign}{}%", fmt_vn(value, 2))
}

fn fmt_opt_pct(value: Option<f64>) -> String {
    value.map(fmt_pct).unwrap_or_else(|| "—".into())
}

fn fmt_opt_num(value: Option<f64>, digits: usize) -> String {
    value
        .map(|v| fmt_vn(v, digits))
        .unwrap_or_else(|| "—".into())
}

fn fmt_vnd_short(value: f64) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let abs = value.abs();
    if abs >= 1e12 {
        format!("{} tỷ", fmt_vn(value / 1e9, 0))
    } else if abs >= 1e9 {
        format!("{} tỷ", fmt_vn(value / 1e9, 2))
    } else if abs >= 1e6 {
        format!("{} triệu", fmt_vn(value / 1e6, 0))
    } else {
        fmt_vn(value, 0)
    }
}

fn fmt_volume(value: i64) -> String {
    if value >= 1_000_000 {
        format!("{} triệu", fmt_vn(value as f64 / 1e6, 2))
    } else {
        fmt_vn(value as f64, 0)
    }
}

fn stance_for(score: f64) -> &'static str {
    if score >= 60.0 {
        "Tích cực"
    } else if score <= 40.0 {
        "Thận trọng"
    } else {
        "Trung tính"
    }
}

fn merge_meta(metas: &[&Meta]) -> Option<Meta> {
    let first = metas.first()?;
    Some(Meta {
        source: first.source.clone(),
        fetched_at: metas
            .iter()
            .map(|m| m.fetched_at)
            .max()
            .unwrap_or(first.fetched_at),
        stale: metas.iter().any(|m| m.stale),
        demo: metas.iter().any(|m| m.demo),
        note: metas.iter().find_map(|m| m.note.clone()),
    })
}

fn opt_fmt(value: Option<f64>) -> String {
    value
        .map(|v| format!("{v:.4}"))
        .unwrap_or_else(|| "na".into())
}

// ---------------------------------------------------------------------------- symbol template

pub async fn build_symbol_insight(
    provider: &dyn MarketDataProvider,
    symbol: &str,
    now: DateTime<Utc>,
) -> Result<InsightTemplate, CoreError> {
    let sym = symbol.trim().to_uppercase();
    if sym.is_empty() {
        return Err(CoreError::Config("mã chứng khoán rỗng".into()));
    }
    let mut missing: Vec<String> = Vec::new();
    let mut metas: Vec<Meta> = Vec::new();

    let quote_result = provider.quotes(std::slice::from_ref(&sym)).await;
    let bars_result = provider.ohlcv(&sym, "1D", 60).await;
    let fin_result = provider.financials(&sym).await;

    let quote: Option<Quote> = match quote_result {
        Ok(env) => {
            metas.push(env.meta.clone());
            let found = env
                .data
                .into_iter()
                .find(|q| q.symbol.eq_ignore_ascii_case(&sym));
            if found.is_none() {
                missing.push("Báo giá".into());
            }
            found
        }
        Err(err) => {
            missing.push(format!("Báo giá: {}", err.user_message()));
            None
        }
    };
    let bars: Vec<vni_copilot_core::OhlcvBar> = match bars_result {
        Ok(env) => {
            metas.push(env.meta.clone());
            let OhlcvSeries { bars, .. } = env.data;
            if bars.is_empty() {
                missing.push("Nến ngày".into());
            }
            bars
        }
        Err(err) => {
            missing.push(format!("Nến ngày: {}", err.user_message()));
            vec![]
        }
    };
    let financials: Option<Financials> = match fin_result {
        Ok(env) => {
            metas.push(env.meta.clone());
            Some(env.data)
        }
        Err(err) => {
            missing.push(format!("Dữ liệu cơ bản: {}", err.user_message()));
            None
        }
    };
    if quote.is_none() && bars.is_empty() && financials.is_none() {
        return Err(CoreError::Parse(format!(
            "Không có dữ liệu để tạo nhận định cho {sym}."
        )));
    }
    let bundle: Option<IndicatorBundle> = if bars.is_empty() {
        None
    } else {
        Some(build_bundle(&bars))
    };
    let latest = bundle.as_ref().map(|b| &b.latest);
    let is_index = quote.as_ref().map(|q| q.is_index).unwrap_or(false);
    let display_name = quote
        .as_ref()
        .and_then(|q| q.name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| sym.clone());
    let metrics_fin = financials.as_ref().map(|f| &f.metrics);

    let mut score = 50.0_f64;
    let close = latest
        .and_then(|l| l.price)
        .or_else(|| bars.last().map(|b| b.close));
    let sma20 = latest.and_then(|l| l.sma20);
    let sma50 = latest.and_then(|l| l.sma50);
    let rsi14 = latest.and_then(|l| l.rsi14);
    let macd_hist = latest.and_then(|l| l.macd_histogram);
    let bb_upper = latest.and_then(|l| l.bb_upper);
    let bb_lower = latest.and_then(|l| l.bb_lower);
    let atr14 = latest.and_then(|l| l.atr14);

    if let (Some(price), Some(s20)) = (close, sma20) {
        score += if price >= s20 { 10.0 } else { -10.0 };
    }
    if let (Some(s20), Some(s50)) = (sma20, sma50) {
        score += if s20 >= s50 { 10.0 } else { -10.0 };
    }
    if let Some(rsi) = rsi14 {
        score += match rsi {
            r if r > 75.0 => -6.0,
            r if r < 30.0 => 4.0,
            r if r >= 45.0 => 4.0,
            _ => 0.0,
        };
    }
    if let Some(hist) = macd_hist {
        score += if hist > 0.0 { 8.0 } else { -8.0 };
    }
    if let (Some(price), Some(up), Some(low)) = (close, bb_upper, bb_lower) {
        if price >= up {
            score -= 4.0;
        } else if price <= low {
            score += 4.0;
        }
    }
    let ret20 = if bars.len() >= 21 {
        let start = bars[bars.len() - 21].close;
        if start > 0.0 {
            Some((bars[bars.len() - 1].close / start - 1.0) * 100.0)
        } else {
            None
        }
    } else {
        None
    };
    if let Some(ret) = ret20 {
        score += if ret > 3.0 {
            5.0
        } else if ret < -3.0 {
            -5.0
        } else {
            0.0
        };
    }
    if let Some(m) = metrics_fin {
        if let Some(pe) = m.pe.filter(|v| v.is_finite() && *v > 0.0) {
            score += if pe <= 20.0 {
                4.0
            } else if pe > 35.0 {
                -4.0
            } else {
                0.0
            };
        }
        if let Some(roe) = m.roe.filter(|v| v.is_finite()) {
            score += if roe >= 15.0 {
                4.0
            } else if roe < 5.0 {
                -4.0
            } else {
                0.0
            };
        }
        if let Some(g) = m.profit_growth.filter(|v| v.is_finite()) {
            score += if g > 0.0 {
                4.0
            } else if g < -10.0 {
                -4.0
            } else {
                0.0
            };
        }
    }
    if let Some(pct) = quote
        .as_ref()
        .map(|q| q.change_pct)
        .filter(|v| v.is_finite())
    {
        if pct >= 1.0 {
            score += 4.0;
        } else if pct <= -1.0 {
            score -= 4.0;
        }
    }
    let score = score.clamp(0.0, 100.0);
    let stance = stance_for(score);
    let meta = merge_meta(&metas.iter().collect::<Vec<_>>());

    let mut metrics: Vec<InsightMetric> = Vec::new();
    let mut push_metric = |label: &str, value: String| {
        metrics.push(InsightMetric {
            label: label.into(),
            value,
        });
    };
    if let Some(q) = quote.as_ref() {
        push_metric("Giá", fmt_price(q.price, is_index));
        push_metric("Thay đổi", fmt_pct(q.change_pct));
        if q.volume > 0 {
            push_metric("Khối lượng", fmt_volume(q.volume));
        }
    } else if let Some(price) = close {
        push_metric("Giá đóng cửa", fmt_price(price, false));
    }
    if let Some(v) = rsi14 {
        push_metric("RSI14", fmt_vn(v, 1));
    }
    if let Some(v) = sma20 {
        push_metric("SMA20", fmt_price(v, is_index));
    }
    if let Some(v) = sma50 {
        push_metric("SMA50", fmt_price(v, is_index));
    }
    if let Some(v) = macd_hist {
        push_metric("MACD histogram", fmt_vn(v, 1));
    }
    if let Some(v) = atr14 {
        push_metric("ATR14", fmt_vn(v, 1));
    }
    if let Some(m) = metrics_fin {
        if let Some(pe) = m.pe.filter(|v| v.is_finite()) {
            push_metric("P/E", fmt_vn(pe, 1));
        }
        if let Some(pb) = m.pb.filter(|v| v.is_finite()) {
            push_metric("P/B", fmt_vn(pb, 2));
        }
        if let Some(roe) = m.roe.filter(|v| v.is_finite()) {
            push_metric("ROE", format!("{}%", fmt_vn(roe, 1)));
        }
    }

    let price_text = quote
        .as_ref()
        .map(|q| fmt_price(q.price, is_index))
        .or_else(|| close.map(|c| fmt_price(c, is_index)))
        .unwrap_or_else(|| "—".into());
    let change_text = quote
        .as_ref()
        .map(|q| {
            format!(
                "{} ({})",
                fmt_pct(q.change_pct),
                fmt_price(q.change, is_index)
            )
        })
        .unwrap_or_else(|| "—".into());
    let trend_relation = match (close, sma20) {
        (Some(price), Some(s20)) if price >= s20 => "trên SMA20",
        (Some(_), Some(_)) => "dưới SMA20",
        _ => "chưa đủ dữ liệu SMA20",
    };
    let sma_relation = match (sma20, sma50) {
        (Some(s20), Some(s50)) if s20 >= s50 => "SMA20 nằm trên SMA50",
        (Some(_), Some(_)) => "SMA20 nằm dưới SMA50",
        _ => "chưa đủ dữ liệu SMA50",
    };
    let summary = format!(
        "{display_name} ({sym}): {} — giá {} ({}), {}. {}; RSI14 {}, MACD histogram {}, P/E {}.",
        stance.to_lowercase(),
        price_text,
        change_text,
        trend_relation,
        sma_relation,
        fmt_opt_num(rsi14, 1),
        fmt_opt_num(macd_hist, 1),
        metrics_fin
            .and_then(|m| m.pe)
            .map(|v| fmt_vn(v, 1))
            .unwrap_or_else(|| "—".into())
    );

    let mut bullets = Vec::new();
    bullets.push(format!(
        "Xu hướng: giá {} {}, {}; lợi nhuận 20 phiên {}.",
        price_text,
        trend_relation,
        sma_relation,
        ret20.map(fmt_pct).unwrap_or_else(|| "—".into())
    ));
    bullets.push(format!(
        "Động lượng: RSI14 {}, MACD histogram {}; Bollinger trên {} / dưới {}, ATR14 {}.",
        fmt_opt_num(rsi14, 1),
        fmt_opt_num(macd_hist, 1),
        fmt_opt_num(bb_upper, if is_index { 2 } else { 0 }),
        fmt_opt_num(bb_lower, if is_index { 2 } else { 0 }),
        fmt_opt_num(atr14, 1)
    ));
    if let Some(m) = metrics_fin {
        bullets.push(format!(
            "Cơ bản: P/E {}, P/B {}, ROE {}, tăng trưởng lợi nhuận {}.",
            fmt_opt_num(m.pe, 1),
            fmt_opt_num(m.pb, 2),
            m.roe
                .map(|v| format!("{}%", fmt_vn(v, 1)))
                .unwrap_or_else(|| "—".into()),
            fmt_opt_pct(m.profit_growth)
        ));
    } else {
        bullets.push("Cơ bản: chưa có dữ liệu chỉ tiêu tài chính.".into());
    }
    if let Some(poc) = bundle.as_ref().and_then(|b| b.volume_profile.poc) {
        bullets.push(format!(
            "Vùng giá giao dịch nhiều nhất (POC 60 phiên): {}.",
            fmt_price(poc, is_index)
        ));
    }
    if !missing.is_empty() {
        bullets.push(format!("Thiếu dữ liệu: {}.", missing.join("; ")));
    }

    let hash_input = format!(
        "sym|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        sym,
        quote
            .as_ref()
            .map(|q| format!(
                "{}|{:.4}|{}|{}",
                q.price, q.change_pct, q.volume, q.is_index
            ))
            .unwrap_or_default(),
        bars.len(),
        bars.last()
            .map(|b| format!("{:.4}|{}|{}", b.close, b.volume, b.time))
            .unwrap_or_default(),
        opt_fmt(sma20),
        opt_fmt(sma50),
        opt_fmt(rsi14),
        opt_fmt(macd_hist),
        opt_fmt(bb_upper),
        opt_fmt(bb_lower),
        opt_fmt(atr14),
        opt_fmt(ret20),
        opt_fmt(metrics_fin.and_then(|m| m.pe)),
        opt_fmt(metrics_fin.and_then(|m| m.pb)),
        opt_fmt(metrics_fin.and_then(|m| m.roe)),
        opt_fmt(metrics_fin.and_then(|m| m.profit_growth)),
        missing.join("|"),
        meta.as_ref()
            .map(|m| format!("{}|{}|{}", m.stale, m.demo, m.source))
            .unwrap_or_default(),
        bundle
            .as_ref()
            .and_then(|b| b.volume_profile.poc)
            .map(|v| format!("{v:.2}"))
            .unwrap_or_default(),
    );
    let data_hash = fnv1a_hex(&hash_input);
    let (stale, demo, source_label, as_of) = match meta {
        Some(m) => (m.stale, m.demo, m.source, m.fetched_at),
        None => (false, false, "unknown".into(), now),
    };

    let insight = Insight {
        scope: "symbol".into(),
        symbol: Some(sym),
        title: format!("Nhận định {display_name}"),
        stance: stance.into(),
        score,
        summary,
        bullets,
        metrics,
        missing: missing.clone(),
        source: "template".into(),
        model: None,
        data_hash: data_hash.clone(),
        stale,
        demo,
        source_label,
        as_of,
        generated_at: now,
        disclaimer: INSIGHT_DISCLAIMER.into(),
    };
    let prompt = rewrite_prompt(&insight);
    Ok(InsightTemplate {
        insight,
        prompt,
        score,
        data_hash,
    })
}

// ---------------------------------------------------------------------------- market template

pub async fn build_market_insight(
    provider: &dyn MarketDataProvider,
    now: DateTime<Utc>,
) -> Result<InsightTemplate, CoreError> {
    let env: Envelope<MarketOverview> = provider.overview().await?;
    let meta = env.meta.clone();
    let ov = env.data;
    let mut missing: Vec<String> = Vec::new();
    if ov.indices.is_empty() {
        missing.push("Chỉ số thị trường".into());
    }
    if ov.sectors.is_empty() {
        missing.push("Hiệu suất ngành".into());
    }
    let breadth = &ov.breadth;
    let adv_dec = breadth.advance + breadth.decline;
    let breadth_ratio = if adv_dec > 0 {
        Some(breadth.advance as f64 / adv_dec as f64)
    } else {
        None
    };
    let avg_index_pct: Option<f64> = if ov.indices.is_empty() {
        None
    } else {
        Some(ov.indices.iter().map(|q| q.change_pct).sum::<f64>() / ov.indices.len() as f64)
    };
    let sector_pos = ov.sectors.iter().filter(|s| s.change_pct > 0.0).count();
    let sector_ratio = if ov.sectors.is_empty() {
        None
    } else {
        Some(sector_pos as f64 / ov.sectors.len() as f64)
    };

    let mut score = 50.0_f64;
    if let Some(ratio) = breadth_ratio {
        score += if ratio >= 0.65 {
            14.0
        } else if ratio >= 0.55 {
            8.0
        } else if ratio >= 0.45 {
            0.0
        } else if ratio >= 0.35 {
            -8.0
        } else {
            -14.0
        };
    }
    if let Some(avg) = avg_index_pct {
        score += if avg >= 0.5 {
            8.0
        } else if avg > 0.0 {
            4.0
        } else if avg <= -0.5 {
            -8.0
        } else if avg < 0.0 {
            -4.0
        } else {
            0.0
        };
    }
    let net = ov.foreign.total_net_value;
    if net.is_finite() {
        score += if net > 50e9 {
            8.0
        } else if net > 0.0 {
            4.0
        } else if net < -50e9 {
            -8.0
        } else if net < 0.0 {
            -4.0
        } else {
            0.0
        };
    }
    if let Some(ratio) = sector_ratio {
        score += if ratio >= 0.6 {
            8.0
        } else if ratio <= 0.4 {
            -8.0
        } else {
            0.0
        };
    }
    let score = score.clamp(0.0, 100.0);
    let stance = stance_for(score);

    let mut metrics: Vec<InsightMetric> = Vec::new();
    let mut push_metric = |label: &str, value: String| {
        metrics.push(InsightMetric {
            label: label.into(),
            value,
        });
    };
    if let Some(vn) = ov
        .indices
        .iter()
        .find(|q| q.symbol == "VNINDEX" || q.symbol == "VN-INDEX")
        .or_else(|| ov.indices.first())
    {
        push_metric("VN-Index", fmt_vn(vn.price, 2));
        push_metric("VN-Index %", fmt_pct(vn.change_pct));
    }
    if breadth.total > 0 || adv_dec > 0 {
        push_metric(
            "Độ rộng",
            format!(
                "{} tăng / {} giảm / {} đứng",
                breadth.advance, breadth.decline, breadth.unchanged
            ),
        );
    }
    push_metric("Khối ngoại ròng", format!("{} đồng", fmt_vnd_short(net)));
    if ov.liquidity.total_value > 0.0 {
        push_metric(
            "Thanh khoản",
            format!("{} đồng", fmt_vnd_short(ov.liquidity.total_value)),
        );
    }
    if let Some(ratio) = sector_ratio {
        push_metric(
            "Ngành tăng",
            format!(
                "{}/{} ({})",
                sector_pos,
                ov.sectors.len(),
                fmt_vn(ratio * 100.0, 0) + "%"
            ),
        );
    }

    let summary = format!(
        "Thị trường {}: độ rộng {} tăng / {} giảm / {} đứng{}, khối ngoại ròng {} đồng, {} ngành tăng trên {} ngành{}.",
        stance.to_lowercase(),
        breadth.advance,
        breadth.decline,
        breadth.unchanged,
        avg_index_pct
            .map(|avg| format!(", bình quân chỉ số {}", fmt_pct(avg)))
            .unwrap_or_default(),
        fmt_vnd_short(net),
        sector_pos,
        ov.sectors.len(),
        missing
            .is_empty()
            .then(String::new)
            .unwrap_or_else(|| format!(" (thiếu: {})", missing.join("; ")))
    );
    let mut bullets = Vec::new();
    for idx in ov.indices.iter().take(4) {
        bullets.push(format!(
            "{}: {} điểm ({}).",
            idx.name.clone().unwrap_or_else(|| idx.symbol.clone()),
            fmt_vn(idx.price, 2),
            fmt_pct(idx.change_pct)
        ));
    }
    if let Some(ratio) = breadth_ratio {
        bullets.push(format!(
            "Độ rộng: tỷ lệ tăng/giảm {} ({} tăng / {} giảm), trần {} / sàn {}.",
            fmt_vn(ratio * 100.0, 0) + "%",
            breadth.advance,
            breadth.decline,
            breadth.ceiling,
            breadth.floor
        ));
    }
    bullets.push(format!(
        "Khối ngoại: ròng {} đồng (mua {} / bán {}).",
        fmt_vnd_short(net),
        fmt_vnd_short(ov.foreign.buy_value),
        fmt_vnd_short(ov.foreign.sell_value)
    ));
    if let Some(lead) = ov
        .sectors
        .iter()
        .max_by(|a, b| a.change_pct.total_cmp(&b.change_pct))
    {
        bullets.push(format!(
            "Ngành dẫn dắt: {} ({}); thanh khoản thị trường {} đồng, {} cổ phiếu.",
            lead.name,
            fmt_pct(lead.change_pct),
            fmt_vnd_short(ov.liquidity.total_value),
            fmt_volume(ov.liquidity.total_volume)
        ));
    }
    if !missing.is_empty() {
        bullets.push(format!("Thiếu dữ liệu: {}.", missing.join("; ")));
    }

    let hash_input = format!(
        "market|{}|{}|{}|{}|{}|{}|{}|{:.2}|{:.2}|{:.2}|{:.2}|{}|{}|{}|{}",
        breadth.advance,
        breadth.decline,
        breadth.unchanged,
        breadth.ceiling,
        breadth.floor,
        breadth.total,
        opt_fmt(avg_index_pct),
        net,
        ov.foreign.buy_value,
        ov.foreign.sell_value,
        ov.liquidity.total_value,
        ov.sectors.len(),
        opt_fmt(sector_ratio),
        missing.join("|"),
        meta.stale
    );
    let data_hash = fnv1a_hex(&hash_input);
    let insight = Insight {
        scope: "market".into(),
        symbol: None,
        title: "Nhận định thị trường".into(),
        stance: stance.into(),
        score,
        summary,
        bullets,
        metrics,
        missing,
        source: "template".into(),
        model: None,
        data_hash: data_hash.clone(),
        stale: meta.stale,
        demo: meta.demo,
        source_label: meta.source,
        as_of: meta.fetched_at,
        generated_at: now,
        disclaimer: INSIGHT_DISCLAIMER.into(),
    };
    let prompt = rewrite_prompt(&insight);
    Ok(InsightTemplate {
        insight,
        prompt,
        score,
        data_hash,
    })
}

// ---------------------------------------------------------------------------- rewrite prompt & validation

pub const REWRITE_SCHEMA: &str = r#"{
  "type": "object",
  "properties": {
    "summary": { "type": "string" },
    "bullets": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": 4 }
  },
  "required": ["summary", "bullets"],
  "additionalProperties": false
}"#;

pub fn rewrite_prompt(insight: &Insight) -> String {
    let mut out = String::new();
    out.push_str(
        "Bạn viết lại văn phong tiếng Việt cho mục \"Nhận định\" của ứng dụng VN Market Copilot.\n\
         Quy tắc bắt buộc:\n\
         - Giữ nguyên mọi số liệu, mức giá, phần trăm và tên chỉ tiêu đã có; KHÔNG thêm bất kỳ con số nào mới.\n\
         - Không đưa ra lời khuyên mua/bán; chỉ diễn đạt trung tính, ngắn gọn, rõ ràng.\n\
         - Trả lời CHỈ bằng một đối tượng JSON: {\"summary\": \"...\", \"bullets\": [\"...\"]} (1–4 gạch đầu dòng).\n\n",
    );
    out.push_str("DỮ LIỆU GỐC:\n");
    out.push_str(&format!("Tiêu đề: {}\n", insight.title));
    out.push_str(&format!(
        "Trạng thái: {} (điểm {})\n",
        insight.stance,
        fmt_vn(insight.score, 0)
    ));
    out.push_str(&format!("Tóm tắt: {}\n", insight.summary));
    for b in &insight.bullets {
        out.push_str(&format!("- {b}\n"));
    }
    for m in &insight.metrics {
        out.push_str(&format!("Chỉ tiêu {}: {}\n", m.label, m.value));
    }
    out.push_str(&format!("Miễn trừ: {}\n", insight.disclaimer));
    out
}

fn extract_json_object(raw: &str) -> Result<Value, String> {
    let trimmed = raw.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed) {
        if value.is_object() {
            return Ok(value);
        }
    }
    let start = trimmed
        .find('{')
        .ok_or_else(|| "phản hồi không chứa đối tượng JSON".to_string())?;
    let end = trimmed
        .rfind('}')
        .filter(|e| *e > start)
        .ok_or_else(|| "phản hồi không chứa JSON hợp lệ".to_string())?;
    let value: Value = serde_json::from_str(&trimmed[start..=end])
        .map_err(|e| format!("JSON không hợp lệ: {e}"))?;
    if !value.is_object() {
        return Err("phản hồi không phải đối tượng JSON".into());
    }
    Ok(value)
}

/// Extract digit sequences (grouping separators removed) so rewrite output cannot invent facts.
fn numeric_tokens(text: &str) -> BTreeSet<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = BTreeSet::new();
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let mut token = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_digit() {
                token.push(c);
                i += 1;
            } else if (c == '.' || c == ',') && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()
            {
                i += 1; // separator inside a number
            } else {
                break;
            }
        }
        if !token.is_empty() {
            tokens.insert(token);
        }
    }
    tokens
}

/// Validate model rewrite: shape/length bounds and no novel numeric token beyond template facts.
pub fn validate_rewrite(raw: &str, template: &Insight) -> Result<(String, Vec<String>), String> {
    let value = extract_json_object(raw)?;
    let summary = value
        .get("summary")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "thiếu trường summary".to_string())?
        .to_string();
    if summary.chars().count() > MAX_REWRITE_SUMMARY_CHARS {
        return Err(format!(
            "summary vượt quá {MAX_REWRITE_SUMMARY_CHARS} ký tự"
        ));
    }
    let bullets_value = value
        .get("bullets")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "thiếu mảng bullets".to_string())?;
    if bullets_value.is_empty() || bullets_value.len() > MAX_REWRITE_BULLETS {
        return Err(format!(
            "bullets phải có từ 1 đến {MAX_REWRITE_BULLETS} mục"
        ));
    }
    let mut bullets: Vec<String> = Vec::new();
    for item in bullets_value {
        let text = item
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "bullet rỗng hoặc không phải chuỗi".to_string())?;
        if text.chars().count() > MAX_REWRITE_BULLET_CHARS {
            return Err(format!("bullet vượt quá {MAX_REWRITE_BULLET_CHARS} ký tự"));
        }
        bullets.push(text.to_string());
    }

    let mut allowed_text = format!(
        "{} {} {} {}",
        template.title,
        template.stance,
        fmt_vn(template.score, 0),
        template.summary,
    );
    for b in &template.bullets {
        allowed_text.push(' ');
        allowed_text.push_str(b);
    }
    for metric in &template.metrics {
        allowed_text.push(' ');
        allowed_text.push_str(&metric.label);
        allowed_text.push(' ');
        allowed_text.push_str(&metric.value);
    }
    let allowed = numeric_tokens(&allowed_text);
    let mut candidate_text = summary.clone();
    for b in &bullets {
        candidate_text.push(' ');
        candidate_text.push_str(b);
    }
    let novel: Vec<String> = numeric_tokens(&candidate_text)
        .into_iter()
        .filter(|t| !allowed.contains(t))
        .collect();
    if !novel.is_empty() {
        return Err(format!(
            "nội dung model thêm số liệu không có trong dữ liệu mẫu: {}",
            novel.join(", ")
        ));
    }
    let total_chars =
        summary.chars().count() + bullets.iter().map(|b| b.chars().count()).sum::<usize>();
    if total_chars > 1600 {
        return Err("nội dung model quá dài".into());
    }
    Ok((summary, bullets))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::test_support::FakeProvider;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 18, 4, 0, 0).unwrap()
    }

    #[tokio::test]
    async fn symbol_insight_is_deterministic_and_scored() {
        let provider = FakeProvider;
        let a = build_symbol_insight(&provider, "vcb", now()).await.unwrap();
        let b = build_symbol_insight(&provider, "VCB", now()).await.unwrap();
        assert_eq!(a.data_hash, b.data_hash);
        assert_eq!(a.insight.summary, b.insight.summary);
        assert!(a.score >= 0.0 && a.score <= 100.0);
        assert_eq!(a.insight.scope, "symbol");
        assert_eq!(a.insight.symbol.as_deref(), Some("VCB"));
        assert_eq!(a.insight.source, "template");
        assert!(a.insight.summary.contains("93.200"));
        assert!(a
            .insight
            .disclaimer
            .contains("không phải khuyến nghị đầu tư"));
        assert!(!a.prompt.is_empty());
    }

    #[tokio::test]
    async fn market_insight_handles_minimal_overview() {
        let provider = FakeProvider;
        let tpl = build_market_insight(&provider, now()).await.unwrap();
        assert_eq!(tpl.insight.scope, "market");
        assert_eq!(tpl.insight.symbol, None);
        assert!(tpl.score >= 0.0 && tpl.score <= 100.0);
        assert!(!tpl.insight.summary.is_empty());
        assert!(tpl.insight.missing.iter().any(|m| m.contains("Chỉ số")));
        assert_eq!(
            tpl.data_hash,
            build_market_insight(&provider, now())
                .await
                .unwrap()
                .data_hash
        );
    }

    #[tokio::test]
    async fn validate_rewrite_rejects_new_numbers_and_bad_shape() {
        let tpl = build_market_insight(&FakeProvider, now()).await.unwrap();
        let valid = r#"{"summary":"Thị trường trung tính, khối ngoại ròng -150,00 tỷ đồng.","bullets":["Độ rộng 250 tăng / 120 giảm."]}"#;
        let (summary, bullets) = validate_rewrite(valid, &tpl.insight).unwrap();
        assert!(summary.contains("-150,00"));
        assert_eq!(bullets.len(), 1);

        let invented = r#"{"summary":"Thị trường sẽ tăng 12,5% nhờ dòng tiền 999 tỷ.","bullets":["Tích cực."]}"#;
        assert!(validate_rewrite(invented, &tpl.insight).is_err());

        let missing = r#"{"summary":"Thiếu bullets"}"#;
        assert!(validate_rewrite(missing, &tpl.insight).is_err());

        // The score and stance are shown to the model in the prompt, so mentioning them is a fact.
        let score = fmt_vn(tpl.insight.score, 0);
        let with_score = format!(
            r#"{{"summary":"Điểm {} ({}), thị trường trung tính.","bullets":["Khối ngoại ròng -150,00 tỷ đồng."]}}"#,
            score, tpl.insight.stance
        );
        assert!(validate_rewrite(&with_score, &tpl.insight).is_ok());

        let too_long = format!(
            r#"{{"summary":"{}","bullets":["ok"]}}"#,
            "a".repeat(MAX_REWRITE_SUMMARY_CHARS + 1)
        );
        assert!(validate_rewrite(&too_long, &tpl.insight).is_err());
    }

    #[test]
    fn vn_formatting_and_hash_are_stable() {
        assert_eq!(fmt_vn(93200.0, 0), "93.200");
        assert_eq!(fmt_vn(-150.5, 2), "-150,50");
        assert_eq!(fmt_vn(1250.25, 2), "1.250,25");
        assert_eq!(fnv1a_hex("abc"), fnv1a_hex("abc"));
        assert_ne!(fnv1a_hex("abc"), fnv1a_hex("abd"));
    }
}
