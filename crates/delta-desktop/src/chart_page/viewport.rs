//! Pure mathematical viewport, layout geometry, tick generation, and coordinate mapping for
//! DELTA's interactive K-line candlestick chart.

use std::ops::Range;

use chrono::{Datelike, TimeZone, Timelike, Utc};
use delta_app::market_data::{Candle, Timeframe};
use nsh_core::geometry::{Points, Size};

use crate::chart_page::indicators::IndicatorCache;
use crate::settings::{ChartDisplayPrefs, SubIndicator};

pub const MIN_VISIBLE_BARS: f64 = 15.0;
pub const MAX_VISIBLE_BARS: f64 = 360.0;
pub const DEFAULT_VISIBLE_BARS: f64 = 100.0;
pub const DEFAULT_RIGHT_MARGIN_BARS: f64 = 4.0;

pub const Y_AXIS_WIDTH: f32 = 76.0;
pub const X_AXIS_HEIGHT: f32 = 26.0;
pub const PLOT_TOP_PADDING: f32 = 8.0;
pub const VOLUME_RATIO: f32 = 0.18;
pub const OSCILLATOR_RATIO: f32 = 0.22;
pub const VOLUME_GAP: f32 = 4.0;

const MIN_CANVAS_WIDTH: f32 = 120.0;
const MIN_CANVAS_HEIGHT: f32 = 80.0;

/// Pixel geometry partitioning the K-line canvas into price pane, optional sub-indicator pane
/// (Volume / MACD / RSI), right price Y-axis, and bottom time X-axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartLayout {
    pub total_size: Size<Points>,
    pub plot_left: f32,
    pub plot_top: f32,
    pub plot_width: f32,
    pub plot_height: f32,
    pub volume_top: f32,
    pub volume_height: f32,
    pub sub_indicator: SubIndicator,
    pub x_axis_top: f32,
    pub x_axis_height: f32,
    pub y_axis_left: f32,
    pub y_axis_width: f32,
}

impl ChartLayout {
    /// Compute chart sub-regions for `canvas_size` using the legacy `show_volume` boolean.
    pub fn compute(canvas_size: Size<Points>, show_volume: bool) -> Option<Self> {
        let sub = if show_volume {
            SubIndicator::Volume
        } else {
            SubIndicator::None
        };
        Self::compute_for_sub_indicator(canvas_size, sub)
    }

    /// Compute chart sub-regions for `canvas_size` and the active [`SubIndicator`].
    /// Returns `None` when the canvas is too small to paint a legible candlestick plot.
    pub fn compute_for_sub_indicator(
        canvas_size: Size<Points>,
        sub_indicator: SubIndicator,
    ) -> Option<Self> {
        let width = canvas_size.width.0;
        let height = canvas_size.height.0;
        if !width.is_finite()
            || !height.is_finite()
            || width < MIN_CANVAS_WIDTH
            || height < MIN_CANVAS_HEIGHT
        {
            return None;
        }

        let y_axis_width = Y_AXIS_WIDTH.min(width * 0.35);
        let x_axis_height = X_AXIS_HEIGHT.min(height * 0.25);
        let plot_left = 0.0;
        let plot_top = PLOT_TOP_PADDING;
        let y_axis_left = (width - y_axis_width).max(1.0);
        let plot_width = (y_axis_left - plot_left).max(1.0);
        let x_axis_top = (height - x_axis_height).max(plot_top + 24.0);
        let content_height = (x_axis_top - plot_top).max(24.0);

        let (plot_height, volume_top, volume_height, resolved_sub) = match sub_indicator {
            SubIndicator::None => (content_height, x_axis_top, 0.0, SubIndicator::None),
            SubIndicator::Volume if content_height >= 120.0 => {
                let vol_h = (content_height * VOLUME_RATIO).clamp(28.0, content_height * 0.28);
                let price_h = (content_height - vol_h - VOLUME_GAP).max(40.0);
                let vol_top = plot_top + price_h + VOLUME_GAP;
                (
                    price_h,
                    vol_top,
                    (x_axis_top - vol_top).max(0.0),
                    SubIndicator::Volume,
                )
            }
            SubIndicator::Macd | SubIndicator::Rsi if content_height >= 120.0 => {
                let sub_h = (content_height * OSCILLATOR_RATIO)
                    .clamp(48.0, (content_height * 0.32).max(48.0));
                let price_h = (content_height - sub_h - VOLUME_GAP).max(48.0);
                let sub_top = plot_top + price_h + VOLUME_GAP;
                (
                    price_h,
                    sub_top,
                    (x_axis_top - sub_top).max(0.0),
                    sub_indicator,
                )
            }
            _ => (content_height, x_axis_top, 0.0, SubIndicator::None),
        };

        Some(Self {
            total_size: canvas_size,
            plot_left,
            plot_top,
            plot_width,
            plot_height,
            volume_top,
            volume_height,
            sub_indicator: resolved_sub,
            x_axis_top,
            x_axis_height,
            y_axis_left,
            y_axis_width,
        })
    }

    pub fn plot_bottom(&self) -> f32 {
        self.plot_top + self.plot_height
    }

    pub fn sub_pane_top(&self) -> f32 {
        self.volume_top
    }

    pub fn sub_pane_height(&self) -> f32 {
        self.volume_height
    }

    pub fn sub_pane_bottom(&self) -> f32 {
        self.volume_top + self.volume_height
    }

    pub fn has_sub_pane(&self) -> bool {
        self.sub_indicator != SubIndicator::None && self.volume_height > 4.0
    }

    pub fn contains_plot_x(&self, x: f32) -> bool {
        x >= self.plot_left && x < self.y_axis_left
    }

    pub fn contains_price_point(&self, x: f32, y: f32) -> bool {
        self.contains_plot_x(x) && y >= self.plot_top && y <= self.plot_bottom()
    }

    pub fn contains_sub_pane_point(&self, x: f32, y: f32) -> bool {
        self.has_sub_pane()
            && self.contains_plot_x(x)
            && y >= self.sub_pane_top()
            && y <= self.sub_pane_bottom()
    }

    pub fn contains_chart_point(&self, x: f32, y: f32) -> bool {
        self.contains_plot_x(x) && y >= self.plot_top && y < self.x_axis_top
    }
}

/// Sliding logical viewport over a chronological `Vec<Candle>`.
///
/// Bar `i` occupies logical horizontal interval `[i, i + 1)` with its center at `i + 0.5`.
/// The plot spans `[start_idx, start_idx + visible_bars]`, leaving `right_margin_bars` of
/// breathing room to the right of the latest candle when aligned to the latest edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartViewport {
    pub start_idx: f64,
    pub visible_bars: f64,
    pub right_margin_bars: f64,
}

impl Default for ChartViewport {
    fn default() -> Self {
        Self {
            start_idx: 0.0,
            visible_bars: DEFAULT_VISIBLE_BARS,
            right_margin_bars: DEFAULT_RIGHT_MARGIN_BARS,
        }
    }
}

impl ChartViewport {
    /// Create a fresh viewport anchored to the latest bars of a series of length `total`.
    pub fn fit_latest(total: usize) -> Self {
        let right_margin_bars = DEFAULT_RIGHT_MARGIN_BARS;
        let visible_bars = if total == 0 {
            DEFAULT_VISIBLE_BARS
        } else {
            (total as f64 + right_margin_bars).clamp(MIN_VISIBLE_BARS, 110.0)
        };
        let mut vp = Self {
            start_idx: 0.0,
            visible_bars,
            right_margin_bars,
        };
        vp.align_latest(total);
        vp
    }

    /// Snap the right edge of the viewport to the latest candle plus `right_margin_bars`.
    pub fn align_latest(&mut self, total: usize) {
        self.visible_bars = self.visible_bars.clamp(MIN_VISIBLE_BARS, MAX_VISIBLE_BARS);
        if total == 0 {
            self.start_idx = 0.0;
            return;
        }
        self.start_idx = total as f64 + self.right_margin_bars - self.visible_bars;
        self.clamp(total);
    }

    /// Clamp `visible_bars` and `start_idx` so bars remain visible and never fly off-screen.
    pub fn clamp(&mut self, total: usize) {
        if !self.visible_bars.is_finite() {
            self.visible_bars = DEFAULT_VISIBLE_BARS;
        }
        self.visible_bars = self.visible_bars.clamp(MIN_VISIBLE_BARS, MAX_VISIBLE_BARS);

        if !self.right_margin_bars.is_finite() || self.right_margin_bars < 0.0 {
            self.right_margin_bars = DEFAULT_RIGHT_MARGIN_BARS;
        }

        if total == 0 {
            self.start_idx = 0.0;
            return;
        }

        if !self.start_idx.is_finite() {
            self.start_idx = total as f64 + self.right_margin_bars - self.visible_bars;
        }

        let fit_right = total as f64 + self.right_margin_bars - self.visible_bars;
        let (min_start, max_start) = if fit_right >= 0.0 {
            (0.0, fit_right)
        } else {
            (fit_right, 0.0)
        };
        self.start_idx = self.start_idx.clamp(min_start, max_start);
    }

    /// Index range of candles intersecting the current viewport.
    pub fn visible_slice(&self, total: usize) -> Range<usize> {
        if total == 0 {
            return 0..0;
        }
        let start = self.start_idx.floor().max(0.0) as usize;
        let end = (self.start_idx + self.visible_bars).ceil().max(0.0) as usize;
        let clamped_start = start.min(total);
        let clamped_end = end.min(total);
        if clamped_start >= clamped_end {
            total.saturating_sub(1)..total
        } else {
            clamped_start..clamped_end
        }
    }

    /// Pan horizontally by `dx` points on a plot of width `plot_width`.
    ///
    /// Positive `dx` (dragging right) moves backward in time to reveal older bars;
    /// negative `dx` (dragging left) moves forward toward newer bars.
    pub fn pan_by_pixels(&mut self, dx: f32, plot_width: f32, total: usize) {
        if total == 0 || !dx.is_finite() || !plot_width.is_finite() || plot_width <= 0.0 {
            return;
        }
        let delta_bars = -(dx as f64 / plot_width as f64) * self.visible_bars;
        self.start_idx += delta_bars;
        self.clamp(total);
    }

    /// Zoom the visible bar span by `factor` (`< 1.0` zooms in, `> 1.0` zooms out), keeping
    /// the logical bar under `cursor_x` anchored at the same screen X coordinate.
    pub fn zoom_at_x(&mut self, factor: f64, cursor_x: f32, plot_width: f32, total: usize) {
        if total == 0
            || !factor.is_finite()
            || factor <= 0.0
            || !plot_width.is_finite()
            || plot_width <= 0.0
        {
            return;
        }
        let ratio = if cursor_x.is_finite() {
            (cursor_x as f64 / plot_width as f64).clamp(0.0, 1.0)
        } else {
            0.5
        };
        let anchor_bar = self.start_idx + ratio * self.visible_bars;
        let next_visible = (self.visible_bars * factor).clamp(MIN_VISIBLE_BARS, MAX_VISIBLE_BARS);
        self.visible_bars = next_visible;
        self.start_idx = anchor_bar - ratio * next_visible;
        self.clamp(total);
    }

    /// Compute padded `(min_price, max_price)` bounds for the currently visible candles.
    ///
    /// Adds ~8% top/bottom padding and safely expands flat price series.
    pub fn price_bounds(&self, candles: &[Candle]) -> (f64, f64) {
        let range = self.visible_slice(candles.len());
        if range.is_empty() {
            return (0.0, 1.0);
        }

        let mut min_low = f64::INFINITY;
        let mut max_high = f64::NEG_INFINITY;
        for candle in &candles[range] {
            if candle.low.is_finite() && candle.low < min_low {
                min_low = candle.low;
            }
            if candle.high.is_finite() && candle.high > max_high {
                max_high = candle.high;
            }
        }

        if !min_low.is_finite() || !max_high.is_finite() {
            return (0.0, 1.0);
        }

        let span = max_high - min_low;
        let flat_eps = max_high.abs().max(1.0) * 1e-9;
        if span <= flat_eps {
            let pad = if min_low.abs() > 0.0 {
                (min_low.abs() * 0.01).max(1e-6)
            } else {
                1.0
            };
            let lo = if min_low >= 0.0 {
                (min_low - pad).max(0.0)
            } else {
                min_low - pad
            };
            let hi = max_high + pad;
            return if hi > lo { (lo, hi) } else { (lo, lo + 1.0) };
        }

        let pad = span * 0.08;
        let lo = if min_low >= 0.0 {
            (min_low - pad).max(0.0)
        } else {
            min_low - pad
        };
        (lo, max_high + pad)
    }

    /// Compute padded `(min_price, max_price)` bounds for the currently visible candles,
    /// optionally expanding to encompass visible Bollinger Band envelopes when enabled so
    /// renderer and pointer-click price conversions share identical Y-axis scaling.
    pub fn effective_price_bounds(
        &self,
        candles: &[Candle],
        prefs: &ChartDisplayPrefs,
        indicators: Option<&IndicatorCache>,
    ) -> (f64, f64) {
        let range = self.visible_slice(candles.len());
        if range.is_empty() {
            return (0.0, 1.0);
        }

        let mut min_low = f64::INFINITY;
        let mut max_high = f64::NEG_INFINITY;
        for candle in &candles[range.clone()] {
            if candle.low.is_finite() && candle.low < min_low {
                min_low = candle.low;
            }
            if candle.high.is_finite() && candle.high > max_high {
                max_high = candle.high;
            }
        }

        if prefs.show_boll {
            if let Some(cache) = indicators {
                for idx in range {
                    if let Some(lo) = cache.boll.lower.get(idx).copied().flatten() {
                        if lo.is_finite() && lo < min_low {
                            min_low = lo;
                        }
                    }
                    if let Some(hi) = cache.boll.upper.get(idx).copied().flatten() {
                        if hi.is_finite() && hi > max_high {
                            max_high = hi;
                        }
                    }
                }
            }
        }

        pad_price_bounds(min_low, max_high)
    }

    /// Width in points of one bar slot.
    pub fn bar_pitch(&self, plot_width: f32) -> f32 {
        if plot_width <= 0.0 || self.visible_bars <= 0.0 {
            return 1.0;
        }
        plot_width / self.visible_bars as f32
    }

    /// Plot-local horizontal center X coordinate of bar `idx`.
    pub fn bar_center_x(&self, idx: usize, plot_width: f32) -> f32 {
        self.logical_bar_center_x(idx as f64, plot_width)
    }

    /// Plot-local horizontal center X coordinate for a continuous logical bar index
    /// (supports interpolated and right-margin timestamps for persistent drawings).
    pub fn logical_bar_center_x(&self, logical_idx: f64, plot_width: f32) -> f32 {
        (((logical_idx + 0.5) - self.start_idx) / self.visible_bars * plot_width as f64) as f32
    }

    /// Map a plot-local X coordinate back to a continuous logical bar index.
    pub fn x_to_logical_index(&self, x: f32, plot_width: f32) -> Option<f64> {
        if !x.is_finite()
            || !plot_width.is_finite()
            || plot_width <= 0.0
            || self.visible_bars <= 0.0
            || x < 0.0
            || x > plot_width
        {
            return None;
        }
        Some((x as f64 / plot_width as f64) * self.visible_bars + self.start_idx)
    }

    /// Map a plot-local X coordinate back to a valid bar index in `0..total`.
    pub fn x_to_bar_index(&self, x: f32, plot_width: f32, total: usize) -> Option<usize> {
        if total == 0 {
            return None;
        }
        let logical = self.x_to_logical_index(x, plot_width)?;
        let raw = logical.floor() as isize;
        if raw >= 0 && (raw as usize) < total {
            Some(raw as usize)
        } else {
            None
        }
    }
}

fn pad_price_bounds(min_low: f64, max_high: f64) -> (f64, f64) {
    if !min_low.is_finite() || !max_high.is_finite() {
        return (0.0, 1.0);
    }

    let span = max_high - min_low;
    let flat_eps = max_high.abs().max(1.0) * 1e-9;
    if span <= flat_eps {
        let pad = if min_low.abs() > 0.0 {
            (min_low.abs() * 0.01).max(1e-6)
        } else {
            1.0
        };
        let lo = if min_low >= 0.0 {
            (min_low - pad).max(0.0)
        } else {
            min_low - pad
        };
        let hi = max_high + pad;
        return if hi > lo { (lo, hi) } else { (lo, lo + 1.0) };
    }

    let pad = span * 0.08;
    let lo = if min_low >= 0.0 {
        (min_low - pad).max(0.0)
    } else {
        min_low - pad
    };
    (lo, max_high + pad)
}

/// Convert a price to canvas Y coordinate (`max_price` at `plot_top`, `min_price` at bottom).
pub fn price_to_y(
    price: f64,
    min_price: f64,
    max_price: f64,
    plot_top: f32,
    plot_height: f32,
) -> f32 {
    let span = max_price - min_price;
    if !span.is_finite() || span <= 0.0 || plot_height <= 0.0 {
        return plot_top + plot_height * 0.5;
    }
    let ratio = (max_price - price) / span;
    plot_top + (ratio * plot_height as f64) as f32
}

/// Inverse of [`price_to_y`]: convert a canvas Y coordinate back into a market price.
pub fn y_to_price(y: f32, min_price: f64, max_price: f64, plot_top: f32, plot_height: f32) -> f64 {
    let span = max_price - min_price;
    if !span.is_finite() || span <= 0.0 || plot_height <= 0.0 {
        return min_price;
    }
    let ratio = (y - plot_top) as f64 / plot_height as f64;
    max_price - ratio * span
}

/// Compute clean human-readable price ticks (`1, 2, 2.5, 5 * 10^n`) spanning `[min, max]`.
pub fn nice_price_ticks(min: f64, max: f64, target_count: usize) -> Vec<f64> {
    if !min.is_finite() || !max.is_finite() || max <= min || target_count == 0 {
        return Vec::new();
    }
    let span = max - min;
    let rough_step = span / target_count.max(2) as f64;
    if !rough_step.is_finite() || rough_step <= 0.0 {
        return Vec::new();
    }

    let exponent = rough_step.log10().floor();
    let pow10 = 10_f64.powf(exponent);
    if !pow10.is_finite() || pow10 <= 0.0 {
        return Vec::new();
    }
    let fraction = rough_step / pow10;
    let multiplier = if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 2.5 {
        2.5
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    let step = multiplier * pow10;
    if !step.is_finite() || step <= 0.0 {
        return Vec::new();
    }

    let start_k = (min / step).ceil() as i64;
    let end_k = (max / step).floor() as i64;
    if end_k < start_k {
        return Vec::new();
    }

    let mut ticks = Vec::new();
    let max_ticks = 64usize;
    for k in start_k..=end_k {
        if ticks.len() >= max_ticks {
            break;
        }
        let mut value = k as f64 * step;
        if value.abs() < step * 1e-9 {
            value = 0.0;
        }
        if value >= min - step * 1e-9 && value <= max + step * 1e-9 {
            ticks.push(value);
        }
    }
    ticks
}

/// Find the bar index and value of the maximum high and minimum low inside `range`.
///
/// Returns `Some((high_idx, max_high, low_idx, min_low))`.
pub fn visible_high_low(
    candles: &[Candle],
    range: Range<usize>,
) -> Option<(usize, f64, usize, f64)> {
    let start = range.start.min(candles.len());
    let end = range.end.min(candles.len());
    if start >= end {
        return None;
    }

    let mut high_idx = start;
    let mut max_high = f64::NEG_INFINITY;
    let mut low_idx = start;
    let mut min_low = f64::INFINITY;

    for (offset, candle) in candles[start..end].iter().enumerate() {
        let idx = start + offset;
        if candle.high.is_finite() && candle.high > max_high {
            max_high = candle.high;
            high_idx = idx;
        }
        if candle.low.is_finite() && candle.low < min_low {
            min_low = candle.low;
            low_idx = idx;
        }
    }

    if max_high.is_finite() && min_low.is_finite() {
        Some((high_idx, max_high, low_idx, min_low))
    } else {
        None
    }
}

/// Choose a clean bar-step multiple for X-axis ticks so labels align naturally and never overlap.
fn snap_bar_step(raw_step: usize, timeframe: Timeframe) -> usize {
    const INTRADAY_CANDIDATES: &[usize] = &[
        1, 2, 3, 4, 6, 8, 12, 16, 20, 24, 30, 36, 48, 60, 72, 96, 120, 144, 192, 240, 288,
    ];
    const DAILY_CANDIDATES: &[usize] = &[1, 2, 3, 5, 7, 10, 14, 21, 30, 45, 60, 90, 120, 180];

    let table = match timeframe {
        Timeframe::D1 | Timeframe::W1 => DAILY_CANDIDATES,
        _ => INTRADAY_CANDIDATES,
    };
    for &candidate in table {
        if candidate >= raw_step {
            return candidate;
        }
    }
    raw_step.max(1)
}

/// Format an X-axis timestamp label concisely for the given timeframe and boundary context.
pub fn format_axis_timestamp(
    ts_ms: i64,
    timeframe: Timeframe,
    day_changed: bool,
    year_changed: bool,
) -> String {
    let Some(dt) = Utc.timestamp_millis_opt(ts_ms).single() else {
        return "-".to_string();
    };
    match timeframe {
        Timeframe::M1
        | Timeframe::M5
        | Timeframe::M15
        | Timeframe::M30
        | Timeframe::H1
        | Timeframe::H4 => {
            if day_changed {
                if dt.hour() == 0 && dt.minute() == 0 {
                    dt.format("%m-%d").to_string()
                } else {
                    dt.format("%m-%d %H:%M").to_string()
                }
            } else {
                dt.format("%H:%M").to_string()
            }
        }
        Timeframe::D1 => {
            if year_changed {
                dt.format("%Y-%m-%d").to_string()
            } else {
                dt.format("%m-%d").to_string()
            }
        }
        Timeframe::W1 => dt.format("%Y-%m-%d").to_string(),
    }
}

/// Format a hovered bar's timestamp for the bottom X-axis crosshair pill badge.
pub fn format_crosshair_timestamp(ts_ms: i64, timeframe: Timeframe) -> String {
    let Some(dt) = Utc.timestamp_millis_opt(ts_ms).single() else {
        return "-".to_string();
    };
    match timeframe {
        Timeframe::D1 | Timeframe::W1 => dt.format("%Y-%m-%d").to_string(),
        _ => dt.format("%Y-%m-%d %H:%M").to_string(),
    }
}

/// Select non-overlapping `(bar_index, label)` ticks across `range` for the X-axis.
pub fn time_ticks(
    candles: &[Candle],
    range: Range<usize>,
    plot_width: f32,
    timeframe: Timeframe,
) -> Vec<(usize, String)> {
    let start = range.start.min(candles.len());
    let end = range.end.min(candles.len());
    if start >= end || !plot_width.is_finite() || plot_width <= 0.0 {
        return Vec::new();
    }

    let visible_count = end - start;
    // Keep generous spacing (~96pt per label) so labels never collide horizontally.
    let max_labels = ((plot_width / 96.0).floor() as usize).clamp(1, 12);
    let raw_step = ((visible_count as f64) / (max_labels as f64))
        .ceil()
        .max(1.0) as usize;
    let step = snap_bar_step(raw_step, timeframe);

    // Align the first tick to a multiple of `step` for stable scrolling.
    let first_tick = if start.is_multiple_of(step) {
        start
    } else {
        start + (step - (start % step))
    };

    let mut ticks = Vec::new();
    let mut prev_date: Option<(i32, u32, u32)> = None;

    let mut idx = first_tick;
    while idx < end {
        let ts_ms = candles[idx].open_time_ms;
        let dt_opt = Utc.timestamp_millis_opt(ts_ms).single();
        let (day_changed, year_changed) = match (prev_date, dt_opt) {
            (Some((py, pm, pd)), Some(dt)) => {
                let d_changed = py != dt.year() || pm != dt.month() || pd != dt.day();
                let y_changed = py != dt.year();
                (d_changed, y_changed)
            }
            (None, Some(dt)) => {
                // On intraday charts, show the date on the first tick if it lands on midnight
                // or if the visible range spans multiple days.
                let spans_days = Utc
                    .timestamp_millis_opt(candles[end - 1].open_time_ms)
                    .single()
                    .is_some_and(|last_dt| {
                        last_dt.year() != dt.year()
                            || last_dt.month() != dt.month()
                            || last_dt.day() != dt.day()
                    });
                (spans_days && dt.hour() == 0 && dt.minute() == 0, false)
            }
            _ => (false, false),
        };

        if let Some(dt) = dt_opt {
            prev_date = Some((dt.year(), dt.month(), dt.day()));
        }
        let label = format_axis_timestamp(ts_ms, timeframe, day_changed, year_changed);
        ticks.push((idx, label));

        match idx.checked_add(step) {
            Some(next) => idx = next,
            None => break,
        }
    }

    // Guarantee at least one label for tiny ranges when `first_tick >= end`.
    if ticks.is_empty() && start < end {
        let mid = start + (end - start) / 2;
        let label = format_axis_timestamp(candles[mid].open_time_ms, timeframe, false, false);
        ticks.push((mid, label));
    }

    ticks
}
