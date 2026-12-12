//! Pure-Rust deterministic technical indicators (`MA`, `EMA`, `BOLL`, `MACD`, `RSI`),
//! precomputed candle caches, and legend formatting for DELTA's K-line chart.

use delta_app::market_data::Candle;
use nsh_core::prelude::{rgb, Hsla};

use crate::state::{format_price, format_volume};

pub const MA_PERIODS: [usize; 3] = [7, 25, 99];
pub const EMA_PERIODS: [usize; 2] = [12, 26];
pub const BOLL_PERIOD: usize = 20;
pub const BOLL_STD_MULT: f64 = 2.0;
pub const MACD_FAST: usize = 12;
pub const MACD_SLOW: usize = 26;
pub const MACD_SIGNAL: usize = 9;
pub const RSI_PERIOD: usize = 14;

/// Bollinger Bands series (`upper`, `middle`, `lower`) aligned 1:1 with the input candle slice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BollSeries {
    pub upper: Vec<Option<f64>>,
    pub middle: Vec<Option<f64>>,
    pub lower: Vec<Option<f64>>,
}

/// MACD(12, 26, 9) series (`dif`, `dea`, `hist = dif - dea`) aligned 1:1 with the input candle slice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MacdSeries {
    pub dif: Vec<Option<f64>>,
    pub dea: Vec<Option<f64>>,
    pub hist: Vec<Option<f64>>,
}

/// Precomputed cache of all supported technical indicators for a loaded candle series.
/// Computed once per dataset load/revision rather than per frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IndicatorCache {
    pub ma7: Vec<Option<f64>>,
    pub ma25: Vec<Option<f64>>,
    pub ma99: Vec<Option<f64>>,
    pub ema12: Vec<Option<f64>>,
    pub ema26: Vec<Option<f64>>,
    pub boll: BollSeries,
    pub macd: MacdSeries,
    pub rsi14: Vec<Option<f64>>,
}

impl IndicatorCache {
    /// Compute all supported indicators deterministically from `candles`.
    pub fn compute(candles: &[Candle]) -> Self {
        Self {
            ma7: compute_sma(candles, MA_PERIODS[0]),
            ma25: compute_sma(candles, MA_PERIODS[1]),
            ma99: compute_sma(candles, MA_PERIODS[2]),
            ema12: compute_ema(candles, EMA_PERIODS[0]),
            ema26: compute_ema(candles, EMA_PERIODS[1]),
            boll: compute_boll(candles, BOLL_PERIOD, BOLL_STD_MULT),
            macd: compute_macd(candles, MACD_FAST, MACD_SLOW, MACD_SIGNAL),
            rsi14: compute_rsi(candles, RSI_PERIOD),
        }
    }

    /// Extract indicator values at bar index `idx` (falling back safely to `None` when out of bounds).
    pub fn readout_at(&self, candles: &[Candle], idx: usize) -> IndicatorReadout {
        let get = |series: &[Option<f64>]| series.get(idx).copied().flatten();
        let volume = candles.get(idx).map(|c| c.volume).filter(|v| v.is_finite());
        IndicatorReadout {
            ma7: get(&self.ma7),
            ma25: get(&self.ma25),
            ma99: get(&self.ma99),
            ema12: get(&self.ema12),
            ema26: get(&self.ema26),
            boll_upper: get(&self.boll.upper),
            boll_mid: get(&self.boll.middle),
            boll_lower: get(&self.boll.lower),
            macd_dif: get(&self.macd.dif),
            macd_dea: get(&self.macd.dea),
            macd_hist: get(&self.macd.hist),
            rsi14: get(&self.rsi14),
            volume,
        }
    }
}

/// Hovered or latest indicator values displayed in the live chart legend strip.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct IndicatorReadout {
    pub ma7: Option<f64>,
    pub ma25: Option<f64>,
    pub ma99: Option<f64>,
    pub ema12: Option<f64>,
    pub ema26: Option<f64>,
    pub boll_upper: Option<f64>,
    pub boll_mid: Option<f64>,
    pub boll_lower: Option<f64>,
    pub macd_dif: Option<f64>,
    pub macd_dea: Option<f64>,
    pub macd_hist: Option<f64>,
    pub rsi14: Option<f64>,
    pub volume: Option<f64>,
}

/// Indicator stroke & fill palette adapted for Light and Dark modes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IndicatorPalette {
    pub ma7: Hsla,
    pub ma25: Hsla,
    pub ma99: Hsla,
    pub ema12: Hsla,
    pub ema26: Hsla,
    pub boll_upper: Hsla,
    pub boll_mid: Hsla,
    pub boll_lower: Hsla,
    pub boll_fill: Hsla,
    pub macd_dif: Hsla,
    pub macd_dea: Hsla,
    pub rsi: Hsla,
    pub rsi_band_fill: Hsla,
    pub rsi_guide: Hsla,
    pub drawing_hline: Hsla,
    pub drawing_trend: Hsla,
}

impl IndicatorPalette {
    pub fn light() -> Self {
        let boll_edge: Hsla = rgb(0x6366F1).into();
        let rsi_color: Hsla = rgb(0x7C3AED).into();
        Self {
            ma7: rgb(0xD97706).into(),
            ma25: rgb(0x0284C7).into(),
            ma99: rgb(0x9333EA).into(),
            ema12: rgb(0x0D9488).into(),
            ema26: rgb(0xEA580C).into(),
            boll_upper: boll_edge,
            boll_mid: rgb(0xD97706).into(),
            boll_lower: boll_edge,
            boll_fill: boll_edge.alpha(0.08),
            macd_dif: rgb(0x2563EB).into(),
            macd_dea: rgb(0xD97706).into(),
            rsi: rsi_color,
            rsi_band_fill: rsi_color.alpha(0.06),
            rsi_guide: rgb(0x94A3B8).into(),
            drawing_hline: rgb(0x2563EB).into(),
            drawing_trend: rgb(0xD97706).into(),
        }
    }

    pub fn dark() -> Self {
        let boll_edge: Hsla = rgb(0x818CF8).into();
        let rsi_color: Hsla = rgb(0xA78BFA).into();
        Self {
            ma7: rgb(0xFBBF24).into(),
            ma25: rgb(0x38BDF8).into(),
            ma99: rgb(0xC084FC).into(),
            ema12: rgb(0x2DD4BF).into(),
            ema26: rgb(0xFB923C).into(),
            boll_upper: boll_edge,
            boll_mid: rgb(0xFBBF24).into(),
            boll_lower: boll_edge,
            boll_fill: boll_edge.alpha(0.11),
            macd_dif: rgb(0x60A5FA).into(),
            macd_dea: rgb(0xFBBF24).into(),
            rsi: rsi_color,
            rsi_band_fill: rsi_color.alpha(0.09),
            rsi_guide: rgb(0x64748B).into(),
            drawing_hline: rgb(0x60A5FA).into(),
            drawing_trend: rgb(0xFBBF24).into(),
        }
    }

    pub fn for_mode(is_dark: bool) -> Self {
        if is_dark {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

/// Simple Moving Average (`SMA`) over candle closing prices.
///
/// Indices `< period - 1` (or whenever `period == 0` / `candles.len() < period`) yield `None`.
pub fn compute_sma(candles: &[Candle], period: usize) -> Vec<Option<f64>> {
    let n = candles.len();
    let mut out = vec![None; n];
    if period == 0 || n < period {
        return out;
    }

    for i in (period - 1)..n {
        let window = &candles[(i + 1 - period)..=i];
        let mut sum = 0.0_f64;
        let mut valid = true;
        for c in window {
            if !c.close.is_finite() {
                valid = false;
                break;
            }
            sum += c.close;
        }
        if valid {
            out[i] = Some(sum / period as f64);
        }
    }
    out
}

/// Exponential Moving Average (`EMA`) over candle closing prices, seeded with the SMA of the
/// first `period` closes and smoothed with multiplier `k = 2 / (period + 1)`.
pub fn compute_ema(candles: &[Candle], period: usize) -> Vec<Option<f64>> {
    let values: Vec<Option<f64>> = candles
        .iter()
        .map(|c| c.close.is_finite().then_some(c.close))
        .collect();
    compute_ema_over_opt(&values, period)
}

/// Compute EMA over an optional series, seeding with the SMA of the first `period` contiguous
/// valid (`Some`) values.
fn compute_ema_over_opt(values: &[Option<f64>], period: usize) -> Vec<Option<f64>> {
    let n = values.len();
    let mut out = vec![None; n];
    if period == 0 || n < period {
        return out;
    }

    let k = 2.0 / (period as f64 + 1.0);
    let mut run_len = 0usize;
    let mut seed_sum = 0.0_f64;
    let mut prev_ema: Option<f64> = None;

    for i in 0..n {
        let Some(v) = values[i].filter(|v| v.is_finite()) else {
            run_len = 0;
            seed_sum = 0.0;
            prev_ema = None;
            continue;
        };

        if let Some(prev) = prev_ema {
            let next = v * k + prev * (1.0 - k);
            out[i] = Some(next);
            prev_ema = Some(next);
        } else {
            seed_sum += v;
            run_len += 1;
            if run_len == period {
                let seed = seed_sum / period as f64;
                out[i] = Some(seed);
                prev_ema = Some(seed);
            }
        }
    }
    out
}

/// Bollinger Bands (`BOLL(period, std_mult)`) using population standard deviation over each
/// rolling `period`-bar window of closing prices.
pub fn compute_boll(candles: &[Candle], period: usize, std_mult: f64) -> BollSeries {
    let n = candles.len();
    let mut upper = vec![None; n];
    let mut middle = vec![None; n];
    let mut lower = vec![None; n];
    if period == 0 || !std_mult.is_finite() || std_mult < 0.0 || n < period {
        return BollSeries {
            upper,
            middle,
            lower,
        };
    }

    let period_f = period as f64;
    for i in (period - 1)..n {
        let window = &candles[(i + 1 - period)..=i];
        let mut sum = 0.0_f64;
        let mut valid = true;
        for c in window {
            if !c.close.is_finite() {
                valid = false;
                break;
            }
            sum += c.close;
        }
        if !valid {
            continue;
        }
        let mean = sum / period_f;
        let var = window
            .iter()
            .map(|c| {
                let d = c.close - mean;
                d * d
            })
            .sum::<f64>()
            / period_f;
        let stddev = var.max(0.0).sqrt();
        middle[i] = Some(mean);
        upper[i] = Some(mean + std_mult * stddev);
        lower[i] = Some(mean - std_mult * stddev);
    }

    BollSeries {
        upper,
        middle,
        lower,
    }
}

/// Moving Average Convergence Divergence (`MACD(fast, slow, signal)`):
/// `dif = EMA(fast) - EMA(slow)`, `dea = EMA(dif, signal)`, `hist = dif - dea`.
pub fn compute_macd(candles: &[Candle], fast: usize, slow: usize, signal: usize) -> MacdSeries {
    let n = candles.len();
    if fast == 0 || slow == 0 || signal == 0 || n == 0 {
        return MacdSeries {
            dif: vec![None; n],
            dea: vec![None; n],
            hist: vec![None; n],
        };
    }

    let ema_fast = compute_ema(candles, fast);
    let ema_slow = compute_ema(candles, slow);
    let dif: Vec<Option<f64>> = (0..n)
        .map(|i| match (ema_fast[i], ema_slow[i]) {
            (Some(f), Some(s)) => Some(f - s),
            _ => None,
        })
        .collect();
    let dea = compute_ema_over_opt(&dif, signal);
    let hist: Vec<Option<f64>> = (0..n)
        .map(|i| match (dif[i], dea[i]) {
            (Some(d), Some(e)) => Some(d - e),
            _ => None,
        })
        .collect();

    MacdSeries { dif, dea, hist }
}

/// Wilder's Relative Strength Index (`RSI(period)`), bounded to `[0.0, 100.0]`.
///
/// Requires at least `period + 1` candles. Completely flat windows (`avg_gain == 0 && avg_loss == 0`)
/// evaluate cleanly to `50.0`.
pub fn compute_rsi(candles: &[Candle], period: usize) -> Vec<Option<f64>> {
    let n = candles.len();
    let mut out = vec![None; n];
    if period == 0 || n <= period {
        return out;
    }

    let period_f = period as f64;
    let mut gain_sum = 0.0_f64;
    let mut loss_sum = 0.0_f64;

    for i in 1..=period {
        let prev = candles[i - 1].close;
        let curr = candles[i].close;
        if !prev.is_finite() || !curr.is_finite() {
            return out;
        }
        let delta = curr - prev;
        if delta > 0.0 {
            gain_sum += delta;
        } else {
            loss_sum += -delta;
        }
    }

    let mut avg_gain = gain_sum / period_f;
    let mut avg_loss = loss_sum / period_f;
    out[period] = Some(rsi_from_averages(avg_gain, avg_loss));

    for i in (period + 1)..n {
        let prev = candles[i - 1].close;
        let curr = candles[i].close;
        if !prev.is_finite() || !curr.is_finite() {
            out[i] = None;
            continue;
        }
        let delta = curr - prev;
        let gain = delta.max(0.0);
        let loss = (-delta).max(0.0);
        avg_gain = (avg_gain * (period_f - 1.0) + gain) / period_f;
        avg_loss = (avg_loss * (period_f - 1.0) + loss) / period_f;
        out[i] = Some(rsi_from_averages(avg_gain, avg_loss));
    }

    out
}

fn rsi_from_averages(avg_gain: f64, avg_loss: f64) -> f64 {
    if avg_gain <= 0.0 && avg_loss <= 0.0 {
        50.0
    } else if avg_loss <= 0.0 {
        100.0
    } else if avg_gain <= 0.0 {
        0.0
    } else {
        let rs = avg_gain / avg_loss;
        (100.0 - 100.0 / (1.0 + rs)).clamp(0.0, 100.0)
    }
}

/// Format an optional price-scale indicator value (MA/EMA/BOLL), returning `"-"` when unavailable
/// (never fabricating `"0"` for missing warm-up bars).
pub fn format_indicator_price(value: Option<f64>) -> String {
    match value {
        Some(v) if v.is_finite() => format_price(v),
        _ => "-".to_string(),
    }
}

/// Format an optional oscillator value (MACD DIF/DEA/hist), adapting precision to magnitude.
pub fn format_macd_value(value: Option<f64>) -> String {
    match value {
        Some(v) if v.is_finite() => {
            let abs = v.abs();
            if abs == 0.0 || abs >= 10.0 {
                format!("{v:.2}")
            } else if abs >= 0.1 {
                format!("{v:.3}")
            } else {
                format!("{v:.5}")
            }
        }
        _ => "-".to_string(),
    }
}

/// Format an optional RSI value (`0.00..=100.00`), returning `"-"` when unavailable.
pub fn format_rsi_value(value: Option<f64>) -> String {
    match value {
        Some(v) if v.is_finite() => format!("{v:.2}"),
        _ => "-".to_string(),
    }
}

/// Format an optional volume value for the sub-pane legend, returning `"-"` when unavailable.
pub fn format_optional_volume(value: Option<f64>) -> String {
    match value {
        Some(v) if v.is_finite() => format_volume(v),
        _ => "-".to_string(),
    }
}
