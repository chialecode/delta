//! Pure-Rust deterministic technical indicators (`MA`, `EMA`, `BOLL`, `MACD`, `RSI`),
//! precomputed candle caches driven by the user's [`ChartIndicatorsConfig`], and legend
//! formatting for DELTA's K-line chart.

use delta_app::market_data::Candle;
use nsh_core::prelude::{rgb, Hsla};

use crate::settings::{ChartIndicatorsConfig, MaLineConfig};
use crate::state::{format_price, format_volume};

/// Fallback stroke color used when a persisted hex color is malformed.
pub const FALLBACK_INDICATOR_COLOR: &str = "#3B82F6";

/// Bollinger Bands series (`upper`, `middle`, `lower`) aligned 1:1 with the input candle slice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BollSeries {
    pub upper: Vec<Option<f64>>,
    pub middle: Vec<Option<f64>>,
    pub lower: Vec<Option<f64>>,
}

/// MACD(fast, slow, signal) series (`dif`, `dea`, `hist = dif - dea`) aligned 1:1 with the
/// input candle slice.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MacdSeries {
    pub dif: Vec<Option<f64>>,
    pub dea: Vec<Option<f64>>,
    pub hist: Vec<Option<f64>>,
}

/// One computed MA / EMA line carrying its configured period, visibility, color and width.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ComputedMaLine {
    pub period: usize,
    pub enabled: bool,
    pub color: String,
    pub width_px: f32,
    pub values: Vec<Option<f64>>,
}

impl ComputedMaLine {
    fn from_config(line: &MaLineConfig, values: Vec<Option<f64>>) -> Self {
        Self {
            period: line.clamped_period(),
            enabled: line.enabled,
            color: line.normalized_color(FALLBACK_INDICATOR_COLOR),
            width_px: line.width_px(),
            values,
        }
    }
}

/// Precomputed cache of all supported technical indicators for a loaded candle series.
/// Computed once per dataset load/revision or indicator-config change rather than per frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IndicatorCache {
    /// The exact configuration these series were computed with.
    pub config: ChartIndicatorsConfig,
    pub ma_lines: Vec<ComputedMaLine>,
    pub ema_lines: Vec<ComputedMaLine>,
    pub boll: BollSeries,
    pub macd: MacdSeries,
    pub rsi: Vec<Option<f64>>,
}

impl IndicatorCache {
    /// Compute all supported indicators deterministically from `candles` using `cfg`.
    pub fn compute(candles: &[Candle], cfg: &ChartIndicatorsConfig) -> Self {
        let ma_lines = cfg
            .ma
            .lines
            .iter()
            .map(|line| {
                ComputedMaLine::from_config(line, compute_sma(candles, line.clamped_period()))
            })
            .collect();
        let ema_lines = cfg
            .ema
            .lines
            .iter()
            .map(|line| {
                ComputedMaLine::from_config(line, compute_ema(candles, line.clamped_period()))
            })
            .collect();
        let (fast, slow, signal) = cfg.macd.clamped_periods();
        Self {
            config: cfg.clone(),
            ma_lines,
            ema_lines,
            boll: compute_boll(candles, cfg.boll.clamped_period(), cfg.boll.std_dev()),
            macd: compute_macd(candles, fast, slow, signal),
            rsi: compute_rsi(candles, cfg.rsi.clamped_period()),
        }
    }

    /// Extract indicator values at bar index `idx` (falling back safely to `None` when out of bounds).
    pub fn readout_at(&self, candles: &[Candle], idx: usize) -> IndicatorReadout {
        let get = |series: &[Option<f64>]| series.get(idx).copied().flatten();
        let lines = |list: &[ComputedMaLine], prefix: &str| -> Vec<LineReadout> {
            list.iter()
                .filter(|line| line.enabled)
                .map(|line| LineReadout {
                    label: format!("{prefix}{}", line.period),
                    color: line.color.clone(),
                    value: get(&line.values),
                })
                .collect()
        };
        let volume = candles.get(idx).map(|c| c.volume).filter(|v| v.is_finite());
        IndicatorReadout {
            ma: lines(&self.ma_lines, "MA"),
            ema: lines(&self.ema_lines, "EMA"),
            boll_upper: get(&self.boll.upper),
            boll_mid: get(&self.boll.middle),
            boll_lower: get(&self.boll.lower),
            macd_dif: get(&self.macd.dif),
            macd_dea: get(&self.macd.dea),
            macd_hist: get(&self.macd.hist),
            rsi: get(&self.rsi),
            volume,
        }
    }
}

/// One labelled MA / EMA value in the live legend (`MA7 46,812.40`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LineReadout {
    pub label: String,
    pub color: String,
    pub value: Option<f64>,
}

/// Hovered or latest indicator values displayed in the live chart legend strip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IndicatorReadout {
    /// Enabled MA lines in configured order.
    pub ma: Vec<LineReadout>,
    /// Enabled EMA lines in configured order.
    pub ema: Vec<LineReadout>,
    pub boll_upper: Option<f64>,
    pub boll_mid: Option<f64>,
    pub boll_lower: Option<f64>,
    pub macd_dif: Option<f64>,
    pub macd_dea: Option<f64>,
    pub macd_hist: Option<f64>,
    pub rsi: Option<f64>,
    pub volume: Option<f64>,
}

/// Neutral indicator chrome (guides, band fills) adapted for Light and Dark modes. Line colors
/// themselves come from the user's [`ChartIndicatorsConfig`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IndicatorPalette {
    /// Alpha applied to the BOLL upper color for the translucent band envelope.
    pub boll_fill_alpha: f32,
    /// Alpha applied to the RSI line color for the overbought/oversold band.
    pub rsi_band_alpha: f32,
    /// Dashed reference guides (RSI bounds) and neutral legend entries (VOL).
    pub rsi_guide: Hsla,
}

impl IndicatorPalette {
    pub fn light() -> Self {
        Self {
            boll_fill_alpha: 0.08,
            rsi_band_alpha: 0.06,
            rsi_guide: rgb(0x94A3B8).into(),
        }
    }

    pub fn dark() -> Self {
        Self {
            boll_fill_alpha: 0.11,
            rsi_band_alpha: 0.09,
            rsi_guide: rgb(0x64748B).into(),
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
