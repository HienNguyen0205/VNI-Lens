//! Technical indicators computed in Rust. Output series are aligned with the input
//! bars (index `i` corresponds to bar `i`); warm-up positions are `None`.

use serde::{Deserialize, Serialize};
use vni_copilot_core::OhlcvBar;

pub const DEFAULT_SMA_SHORT: usize = 20;
pub const DEFAULT_SMA_LONG: usize = 50;
pub const DEFAULT_EMA: usize = 20;
pub const DEFAULT_RSI: usize = 14;
pub const DEFAULT_ATR: usize = 14;
pub const DEFAULT_BB_PERIOD: usize = 20;
pub const DEFAULT_BB_K: f64 = 2.0;
pub const DEFAULT_MACD_FAST: usize = 12;
pub const DEFAULT_MACD_SLOW: usize = 26;
pub const DEFAULT_MACD_SIGNAL: usize = 9;
pub const DEFAULT_PROFILE_BINS: usize = 24;

/// Simple moving average (SMA).
pub fn sma(values: &[f64], period: usize) -> Vec<Option<f64>> {
    let mut out = vec![None; values.len()];
    if period == 0 || values.len() < period {
        return out;
    }
    for i in period - 1..values.len() {
        let window_sum: f64 = values[i + 1 - period..=i].iter().sum();
        out[i] = Some(window_sum / period as f64);
    }
    out
}

/// Exponential moving average, seeded with the SMA of the first `period` values.
pub fn ema(values: &[f64], period: usize) -> Vec<Option<f64>> {
    let mut out = vec![None; values.len()];
    if period == 0 || values.len() < period {
        return out;
    }
    let seed: f64 = values[..period].iter().sum::<f64>() / period as f64;
    out[period - 1] = Some(seed);
    let k = 2.0 / (period as f64 + 1.0);
    let mut prev = seed;
    for i in period..values.len() {
        prev = values[i] * k + prev * (1.0 - k);
        out[i] = Some(prev);
    }
    out
}

/// Relative Strength Index using Wilder's smoothing.
pub fn rsi(values: &[f64], period: usize) -> Vec<Option<f64>> {
    let mut out = vec![None; values.len()];
    if period == 0 || values.len() <= period {
        return out;
    }
    let mut gain_sum = 0.0;
    let mut loss_sum = 0.0;
    for i in 1..=period {
        let diff = values[i] - values[i - 1];
        if diff > 0.0 {
            gain_sum += diff;
        } else {
            loss_sum -= diff;
        }
    }
    let mut avg_gain = gain_sum / period as f64;
    let mut avg_loss = loss_sum / period as f64;
    out[period] = Some(rsi_from_avgs(avg_gain, avg_loss));
    for i in period + 1..values.len() {
        let diff = values[i] - values[i - 1];
        let gain = if diff > 0.0 { diff } else { 0.0 };
        let loss = if diff < 0.0 { -diff } else { 0.0 };
        avg_gain = (avg_gain * (period as f64 - 1.0) + gain) / period as f64;
        avg_loss = (avg_loss * (period as f64 - 1.0) + loss) / period as f64;
        out[i] = Some(rsi_from_avgs(avg_gain, avg_loss));
    }
    out
}

fn rsi_from_avgs(avg_gain: f64, avg_loss: f64) -> f64 {
    if avg_loss == 0.0 {
        if avg_gain == 0.0 {
            50.0
        } else {
            100.0
        }
    } else {
        let rs = avg_gain / avg_loss;
        100.0 - 100.0 / (1.0 + rs)
    }
}

pub struct MacdSeries {
    pub macd: Vec<Option<f64>>,
    pub signal: Vec<Option<f64>>,
    pub histogram: Vec<Option<f64>>,
}

/// MACD line = EMA(fast) - EMA(slow); signal = EMA of the MACD line; histogram = line - signal.
pub fn macd(values: &[f64], fast: usize, slow: usize, signal_period: usize) -> MacdSeries {
    let n = values.len();
    let mut macd_line = vec![None; n];
    let mut signal = vec![None; n];
    let mut histogram = vec![None; n];
    if fast == 0 || slow == 0 || signal_period == 0 || fast >= slow || n < slow {
        return MacdSeries {
            macd: macd_line,
            signal,
            histogram,
        };
    }
    let ema_fast = ema(values, fast);
    let ema_slow = ema(values, slow);
    for i in 0..n {
        if let (Some(f), Some(s)) = (ema_fast[i], ema_slow[i]) {
            macd_line[i] = Some(f - s);
        }
    }
    // The MACD line is defined from `slow - 1`; smooth only defined values.
    let defined: Vec<(usize, f64)> = macd_line
        .iter()
        .enumerate()
        .filter_map(|(i, v)| v.map(|x| (i, x)))
        .collect();
    if defined.len() < signal_period {
        return MacdSeries {
            macd: macd_line,
            signal,
            histogram,
        };
    }
    let vals: Vec<f64> = defined.iter().map(|(_, v)| *v).collect();
    let sig = ema(&vals, signal_period);
    for (j, (idx, m)) in defined.iter().enumerate() {
        if let Some(s) = sig[j] {
            signal[*idx] = Some(s);
            histogram[*idx] = Some(*m - s);
        }
    }
    MacdSeries {
        macd: macd_line,
        signal,
        histogram,
    }
}

pub struct BollingerSeries {
    pub upper: Vec<Option<f64>>,
    pub middle: Vec<Option<f64>>,
    pub lower: Vec<Option<f64>>,
}

/// Bollinger Bands using the population standard deviation over `period` values.
pub fn bollinger(values: &[f64], period: usize, k: f64) -> BollingerSeries {
    let n = values.len();
    let mut upper = vec![None; n];
    let mut middle = vec![None; n];
    let mut lower = vec![None; n];
    if period == 0 || n < period {
        return BollingerSeries {
            upper,
            middle,
            lower,
        };
    }
    for i in period - 1..n {
        let window = &values[i + 1 - period..=i];
        let mean = window.iter().sum::<f64>() / period as f64;
        let variance = window.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / period as f64;
        let sd = variance.sqrt();
        middle[i] = Some(mean);
        upper[i] = Some(mean + k * sd);
        lower[i] = Some(mean - k * sd);
    }
    BollingerSeries {
        upper,
        middle,
        lower,
    }
}

/// Average True Range (Wilder smoothing). The first value lands at index `period - 1`.
pub fn atr(bars: &[OhlcvBar], period: usize) -> Vec<Option<f64>> {
    let n = bars.len();
    let mut out = vec![None; n];
    if period == 0 || n < period {
        return out;
    }
    let tr: Vec<f64> = bars
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let prev_close = if i == 0 { b.close } else { bars[i - 1].close };
            (b.high - b.low)
                .max((b.high - prev_close).abs())
                .max((b.low - prev_close).abs())
        })
        .collect();
    let first: f64 = tr[..period].iter().sum::<f64>() / period as f64;
    out[period - 1] = Some(first);
    let mut prev = first;
    for i in period..n {
        prev = (prev * (period as f64 - 1.0) + tr[i]) / period as f64;
        out[i] = Some(prev);
    }
    out
}

fn vn_session_day(unix_seconds: i64) -> i64 {
    // Vietnam is UTC+7 all year with no DST.
    (unix_seconds + 7 * 3600).div_euclid(86_400)
}

/// VWAP reset at the start of each Vietnam trading day (UTC+7).
pub fn vwap(bars: &[OhlcvBar]) -> Vec<Option<f64>> {
    let mut out = Vec::with_capacity(bars.len());
    let mut current_day: Option<i64> = None;
    let mut pv = 0.0;
    let mut vol = 0.0;
    for bar in bars {
        let day = vn_session_day(bar.time);
        if current_day != Some(day) {
            current_day = Some(day);
            pv = 0.0;
            vol = 0.0;
        }
        let typical = (bar.high + bar.low + bar.close) / 3.0;
        pv += typical * bar.volume as f64;
        vol += bar.volume as f64;
        out.push(if vol > 0.0 { Some(pv / vol) } else { None });
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VolumeLevel {
    pub price_low: f64,
    pub price_high: f64,
    pub volume: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VolumeProfile {
    pub levels: Vec<VolumeLevel>,
    /// Price at the middle of the highest-volume bin.
    pub poc: Option<f64>,
    pub value_area_low: Option<f64>,
    pub value_area_high: Option<f64>,
}

/// Volume profile over the price range of the bars, assigning each bar's volume to the
/// bin containing its typical price. Value area = smallest set of bins holding 70% of volume.
pub fn volume_profile(bars: &[OhlcvBar], bins: usize) -> VolumeProfile {
    let bins = bins.clamp(1, 200);
    let empty = VolumeProfile {
        levels: Vec::new(),
        poc: None,
        value_area_low: None,
        value_area_high: None,
    };
    if bars.is_empty() {
        return empty;
    }
    let low = bars.iter().map(|b| b.low).fold(f64::INFINITY, f64::min);
    let high = bars
        .iter()
        .map(|b| b.high)
        .fold(f64::NEG_INFINITY, f64::max);
    if !low.is_finite() || !high.is_finite() {
        return empty;
    }
    let range = high - low;
    let actual_bins = if range <= 0.0 { 1 } else { bins };
    let width = if actual_bins == 1 {
        range.max(0.0)
    } else {
        range / actual_bins as f64
    };
    let mut volumes = vec![0i64; actual_bins];
    for bar in bars {
        let typical = (bar.high + bar.low + bar.close) / 3.0;
        let idx = if range <= 0.0 || width <= 0.0 {
            0
        } else {
            (((typical - low) / width).floor() as usize).min(actual_bins - 1)
        };
        volumes[idx] += bar.volume.max(0);
    }
    let levels: Vec<VolumeLevel> = volumes
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let start = low + width * i as f64;
            let end = if i + 1 == actual_bins {
                high
            } else {
                low + width * (i + 1) as f64
            };
            VolumeLevel {
                price_low: start,
                price_high: end,
                volume: *v,
            }
        })
        .collect();
    let total: i64 = volumes.iter().sum();
    let (poc_idx, max_vol) =
        volumes.iter().enumerate().fold(
            (0usize, i64::MIN),
            |acc, (i, v)| if *v > acc.1 { (i, *v) } else { acc },
        );
    let poc = if max_vol > 0 {
        Some((levels[poc_idx].price_low + levels[poc_idx].price_high) / 2.0)
    } else {
        None
    };

    let mut order: Vec<usize> = (0..actual_bins).collect();
    order.sort_by(|a, b| volumes[*b].cmp(&volumes[*a]).then(a.cmp(b)));
    let target = (total as f64 * 0.70).ceil();
    let mut acc = 0i64;
    let mut selected: Vec<usize> = Vec::new();
    for idx in order {
        if total <= 0 || acc as f64 >= target {
            break;
        }
        acc += volumes[idx];
        selected.push(idx);
    }
    let (value_area_low, value_area_high) = if selected.is_empty() || total <= 0 {
        (None, None)
    } else {
        let lo = selected.iter().min().copied().unwrap_or(0);
        let hi = selected.iter().max().copied().unwrap_or(0);
        (Some(levels[lo].price_low), Some(levels[hi].price_high))
    };
    VolumeProfile {
        levels,
        poc,
        value_area_low,
        value_area_high,
    }
}

// ---------------------------------------------------------------------------- wire bundle

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorPoint {
    pub time: i64,
    pub value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MacdBundle {
    pub macd: Vec<IndicatorPoint>,
    pub signal: Vec<IndicatorPoint>,
    pub histogram: Vec<IndicatorPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BollingerBundle {
    pub upper: Vec<IndicatorPoint>,
    pub middle: Vec<IndicatorPoint>,
    pub lower: Vec<IndicatorPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorLatest {
    pub price: Option<f64>,
    pub sma20: Option<f64>,
    pub sma50: Option<f64>,
    pub ema20: Option<f64>,
    pub rsi14: Option<f64>,
    pub macd: Option<f64>,
    pub macd_signal: Option<f64>,
    pub macd_histogram: Option<f64>,
    pub bb_upper: Option<f64>,
    pub bb_middle: Option<f64>,
    pub bb_lower: Option<f64>,
    pub atr14: Option<f64>,
    pub vwap: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IndicatorBundle {
    pub bars_count: usize,
    pub latest: IndicatorLatest,
    pub sma20: Vec<IndicatorPoint>,
    pub sma50: Vec<IndicatorPoint>,
    pub ema20: Vec<IndicatorPoint>,
    pub rsi14: Vec<IndicatorPoint>,
    pub macd: MacdBundle,
    pub bollinger: BollingerBundle,
    pub atr14: Vec<IndicatorPoint>,
    pub vwap: Vec<IndicatorPoint>,
    pub volume_profile: VolumeProfile,
}

fn to_points(bars: &[OhlcvBar], series: &[Option<f64>]) -> Vec<IndicatorPoint> {
    bars.iter()
        .zip(series.iter())
        .filter_map(|(b, v)| {
            v.map(|value| IndicatorPoint {
                time: b.time,
                value,
            })
        })
        .collect()
}

/// Compute the standard indicator set used by the chart, AI tool and snapshot views.
pub fn build_bundle(bars: &[OhlcvBar]) -> IndicatorBundle {
    let closes: Vec<f64> = bars.iter().map(|b| b.close).collect();
    let sma20 = sma(&closes, DEFAULT_SMA_SHORT);
    let sma50 = sma(&closes, DEFAULT_SMA_LONG);
    let ema20 = ema(&closes, DEFAULT_EMA);
    let rsi14 = rsi(&closes, DEFAULT_RSI);
    let macd_series = macd(
        &closes,
        DEFAULT_MACD_FAST,
        DEFAULT_MACD_SLOW,
        DEFAULT_MACD_SIGNAL,
    );
    let bb = bollinger(&closes, DEFAULT_BB_PERIOD, DEFAULT_BB_K);
    let atr14 = atr(bars, DEFAULT_ATR);
    let vwap_series = vwap(bars);
    let profile = volume_profile(bars, DEFAULT_PROFILE_BINS);
    let last = |s: &[Option<f64>]| s.last().copied().flatten();
    let latest = IndicatorLatest {
        price: closes.last().copied(),
        sma20: last(&sma20),
        sma50: last(&sma50),
        ema20: last(&ema20),
        rsi14: last(&rsi14),
        macd: last(&macd_series.macd),
        macd_signal: last(&macd_series.signal),
        macd_histogram: last(&macd_series.histogram),
        bb_upper: last(&bb.upper),
        bb_middle: last(&bb.middle),
        bb_lower: last(&bb.lower),
        atr14: last(&atr14),
        vwap: last(&vwap_series),
    };
    IndicatorBundle {
        bars_count: bars.len(),
        latest,
        sma20: to_points(bars, &sma20),
        sma50: to_points(bars, &sma50),
        ema20: to_points(bars, &ema20),
        rsi14: to_points(bars, &rsi14),
        macd: MacdBundle {
            macd: to_points(bars, &macd_series.macd),
            signal: to_points(bars, &macd_series.signal),
            histogram: to_points(bars, &macd_series.histogram),
        },
        bollinger: BollingerBundle {
            upper: to_points(bars, &bb.upper),
            middle: to_points(bars, &bb.middle),
            lower: to_points(bars, &bb.lower),
        },
        atr14: to_points(bars, &atr14),
        vwap: to_points(bars, &vwap_series),
        volume_profile: profile,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: Option<f64>, expected: f64, tol: f64) {
        let a = actual.expect("expected Some value");
        assert!((a - expected).abs() <= tol, "expected {expected}, got {a}");
    }

    fn bar(time: i64, open: f64, high: f64, low: f64, close: f64, volume: i64) -> OhlcvBar {
        OhlcvBar {
            time,
            open,
            high,
            low,
            close,
            volume,
        }
    }

    #[test]
    fn sma_aligns_warmup_as_none() {
        let out = sma(&[1.0, 2.0, 3.0, 4.0, 5.0], 3);
        assert_eq!(out, vec![None, None, Some(2.0), Some(3.0), Some(4.0)]);
        assert_eq!(sma(&[1.0, 2.0], 3), vec![None, None]);
        assert!(sma(&[1.0], 0).iter().all(|v| v.is_none()));
    }

    #[test]
    fn ema_seeds_with_sma_then_smooths() {
        let out = ema(&[1.0, 2.0, 3.0, 4.0, 5.0], 3);
        assert_eq!(out[0], None);
        assert_eq!(out[1], None);
        assert_close(out[2], 2.0, 1e-9);
        assert_close(out[3], 3.0, 1e-9);
        assert_close(out[4], 4.0, 1e-9);
    }

    #[test]
    fn rsi_matches_wilder_smoothing() {
        let out = rsi(&[10.0, 11.0, 12.0, 11.0, 12.0], 2);
        assert_eq!(out[0], None);
        assert_eq!(out[1], None);
        assert_close(out[2], 100.0, 1e-9);
        assert_close(out[3], 50.0, 1e-9);
        assert_close(out[4], 75.0, 1e-9);
        // Flat series has neither gains nor losses.
        assert_close(rsi(&[5.0, 5.0, 5.0], 2)[2], 50.0, 1e-9);
        // Monotonic decline hits zero.
        assert_close(rsi(&[5.0, 4.0, 3.0], 2)[2], 0.0, 1e-9);
    }

    #[test]
    fn macd_histogram_is_line_minus_signal() {
        let vals: Vec<f64> = (1..=40).map(|i| i as f64).collect();
        let out = macd(&vals, 5, 10, 4);
        let first_macd = out.macd.iter().position(|v| v.is_some()).unwrap();
        assert_eq!(first_macd, 9);
        let last = vals.len() - 1;
        assert!(out.macd[last].is_some());
        assert!(out.signal[last].is_some());
        let hist = out.histogram[last].unwrap();
        let expected = out.macd[last].unwrap() - out.signal[last].unwrap();
        assert!((hist - expected).abs() < 1e-9);
        // Constant series => zero momentum.
        let flat = macd(&[10.0; 40], 5, 10, 4);
        assert!(flat.macd[39].unwrap().abs() < 1e-9);
        assert!(flat.histogram[39].unwrap().abs() < 1e-9);
        // Signal needs enough defined MACD points.
        let short = macd(&vals[..12], 5, 10, 4);
        assert!(short.signal.iter().all(|v| v.is_none()));
    }

    #[test]
    fn bollinger_uses_population_std_dev() {
        let out = bollinger(&[1.0, 2.0, 3.0, 4.0, 5.0], 3, 2.0);
        assert_eq!(out.middle[1], None);
        assert_close(out.middle[2], 2.0, 1e-9);
        let sd = (2.0f64 / 3.0).sqrt();
        assert_close(out.upper[2], 2.0 + 2.0 * sd, 1e-9);
        assert_close(out.lower[2], 2.0 - 2.0 * sd, 1e-9);
        assert_close(out.middle[4], 4.0, 1e-9);
        // Flat window collapses bands onto the mean.
        let flat = bollinger(&[7.0; 4], 3, 2.0);
        assert_close(flat.upper[3], 7.0, 1e-9);
        assert_close(flat.lower[3], 7.0, 1e-9);
    }

    #[test]
    fn atr_handles_gaps_and_constant_ranges() {
        let bars = vec![
            bar(0, 10.0, 11.0, 9.0, 10.0, 100),
            bar(1, 10.0, 12.0, 10.0, 11.0, 100),
            bar(2, 11.0, 13.0, 11.0, 12.0, 100),
            bar(3, 12.0, 14.0, 12.0, 13.0, 100),
        ];
        // TR: 2, max(2, |12-10|, |10-10|)=2, 2, 2 => ATR(3) = 2 at index 2.
        let out = atr(&bars, 3);
        assert_eq!(out[0], None);
        assert_eq!(out[1], None);
        assert_close(out[2], 2.0, 1e-9);
        assert_close(out[3], 2.0, 1e-9);

        // Gap up: TR[1] = max(1-0.5? ) verify with a big gap.
        let gap = vec![
            bar(0, 10.0, 10.5, 9.5, 10.0, 1),
            bar(1, 12.0, 12.5, 11.5, 12.0, 1),
        ];
        let out = atr(&gap, 1);
        assert_close(out[0], 1.0, 1e-9);
        // prev close 10 -> TR = max(1, |12.5-10|=2.5, |11.5-10|=1.5) = 2.5
        assert_close(out[1], 2.5, 1e-9);
    }

    #[test]
    fn vwap_resets_per_vietnam_trading_day() {
        // 2026-01-05 02:00 UTC = 09:00 VN; 03:00 UTC same day; 2026-01-06 02:00 UTC next day.
        let d1_0900 = 1_767_578_400; // 2026-01-05T02:00:00Z
        let d1_1000 = d1_0900 + 3600;
        let d2_0900 = d1_0900 + 86_400;
        let bars = vec![
            bar(d1_0900, 10.0, 12.0, 8.0, 10.0, 100),  // typical = 10
            bar(d1_1000, 10.0, 22.0, 18.0, 20.0, 300), // typical = 20
            bar(d2_0900, 10.0, 14.0, 10.0, 13.0, 50),  // new session; typical = 37/3
        ];
        let out = vwap(&bars);
        assert_close(out[0], 10.0, 1e-9);
        // (10*100 + 20*300) / 400 = 17.5
        assert_close(out[1], 17.5, 1e-9);
        assert_close(out[2], (14.0 + 10.0 + 13.0) / 3.0, 1e-9);
    }

    #[test]
    fn volume_profile_finds_poc_and_value_area() {
        let bars = vec![
            bar(0, 10.0, 11.0, 9.0, 10.0, 10),
            bar(1, 11.0, 12.0, 10.0, 11.0, 50),
            bar(2, 12.0, 13.0, 11.0, 12.0, 20),
            bar(3, 13.0, 14.0, 12.0, 13.0, 20),
        ];
        let profile = volume_profile(&bars, 5);
        assert_eq!(profile.levels.len(), 5);
        let total: i64 = profile.levels.iter().map(|l| l.volume).sum();
        assert_eq!(total, 100);
        assert!(profile.poc.unwrap() >= 10.0 && profile.poc.unwrap() <= 12.0);
        let va_low = profile.value_area_low.unwrap();
        let va_high = profile.value_area_high.unwrap();
        assert!(va_low <= profile.poc.unwrap() && profile.poc.unwrap() <= va_high);
        // The highest-volume bin must be included in the value area.
        let va_vol: i64 = profile
            .levels
            .iter()
            .filter(|l| l.price_low >= va_low && l.price_high <= va_high)
            .map(|l| l.volume)
            .sum();
        assert!(va_vol >= 70);

        let empty = volume_profile(&[], 10);
        assert!(empty.levels.is_empty() && empty.poc.is_none());
        let flat = volume_profile(&[bar(0, 5.0, 5.0, 5.0, 5.0, 30)], 10);
        assert_eq!(flat.levels.len(), 1);
        assert_eq!(flat.poc, Some(5.0));
    }

    #[test]
    fn bundle_serializes_latest_snapshot() {
        let bars: Vec<OhlcvBar> = (0..80)
            .map(|i| {
                let base = 10.0 + (i as f64) * 0.25 + ((i % 7) as f64) * 0.1;
                bar(
                    1_700_000_000 + i * 86_400,
                    base,
                    base + 0.5,
                    base - 0.5,
                    base + 0.1,
                    1_000 + i * 10,
                )
            })
            .collect();
        let bundle = build_bundle(&bars);
        assert_eq!(bundle.bars_count, 80);
        assert!(bundle.latest.sma20.is_some());
        assert!(bundle.latest.sma50.is_some());
        assert!(bundle.latest.rsi14.unwrap() > 0.0);
        assert!(bundle.latest.atr14.unwrap() > 0.0);
        assert!(bundle.latest.vwap.is_some());
        assert!(bundle.volume_profile.poc.is_some());
        assert_eq!(bundle.sma20.len(), 80 - 20 + 1);
        assert_eq!(bundle.sma50.len(), 80 - 50 + 1);
        assert_eq!(bundle.rsi14.len(), 80 - 14);
        assert_eq!(bundle.macd.macd.len(), 80 - 26 + 1);
        assert_eq!(bundle.macd.signal.len(), 80 - 26 + 1 - 9 + 1);
        let json = serde_json::to_string(&bundle).unwrap();
        assert!(json.contains("\"barsCount\":80"));
        assert!(json.contains("\"volumeProfile\""));
        let empty = build_bundle(&[]);
        assert_eq!(empty.bars_count, 0);
        assert!(empty.latest.price.is_none());
    }
}
