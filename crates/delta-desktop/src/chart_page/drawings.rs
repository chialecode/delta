//! Interactive drawing tools (`Cursor`, `HorizontalLine`, `TrendLine`, `MeasureRange`),
//! data-coordinate projection, measure statistics, and persistence bridge to `MarketDataStore`.

use chrono::{DateTime, NaiveDateTime};
use delta_app::market_data::{Candle, ChartDrawing, DatasetKey, DrawingStyle, Timeframe};
use nsh_core::geometry::{Point, Points};

use crate::chart_page::viewport::{price_to_y, y_to_price, ChartLayout, ChartViewport};
use crate::state::{format_price, sanitize_ui_error, WorkspaceState};

/// Active interactive drawing tool for the K-line chart canvas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DrawingTool {
    #[default]
    Cursor,
    HorizontalLine,
    TrendLine,
    MeasureRange,
}

impl DrawingTool {
    pub const ALL: [DrawingTool; 4] = [
        Self::Cursor,
        Self::HorizontalLine,
        Self::TrendLine,
        Self::MeasureRange,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cursor => "指针",
            Self::HorizontalLine => "水平线",
            Self::TrendLine => "趋势线",
            Self::MeasureRange => "测距尺",
        }
    }

    pub const fn test_id(self) -> &'static str {
        match self {
            Self::Cursor => "chart-tool-cursor",
            Self::HorizontalLine => "chart-tool-hline",
            Self::TrendLine => "chart-tool-trendline",
            Self::MeasureRange => "chart-tool-measure",
        }
    }

    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::Cursor => "指针平移模式 (Esc)",
            Self::HorizontalLine => "水平线：点击画布放置价格参考线",
            Self::TrendLine => "趋势线：先后点击起点与终点连线",
            Self::MeasureRange => "测距尺：点击两点测量涨跌幅度与周期",
        }
    }
}

/// Data-coordinate anchor pinned to a UTC candle timestamp and market price.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingAnchor {
    pub time_ms: i64,
    pub price: f64,
}

/// Live rubber-band preview while placing a two-point drawing (`TrendLine` or `MeasureRange`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingPreview {
    pub tool: DrawingTool,
    pub start: DrawingAnchor,
    pub current: DrawingAnchor,
}

/// Result of handling a single canvas click under the active [`DrawingTool`].
#[derive(Debug, Clone, PartialEq)]
pub enum DrawingClickOutcome {
    Noop,
    AnchorStarted(DrawingAnchor),
    DrawingAdded(ChartDrawing),
}

/// Computed metrics for a [`ChartDrawing::MeasureRange`] annotation or live preview.
#[derive(Debug, Clone, PartialEq)]
pub struct MeasureStats {
    pub price_delta: f64,
    pub pct_change: f64,
    pub bar_count: isize,
    pub duration_ms: i64,
    pub is_positive: bool,
}

/// Generate a unique non-empty identifier for a newly created drawing.
pub fn new_drawing_id(prefix: &str) -> String {
    format!("{prefix}-{}", uuid::Uuid::new_v4().simple())
}

/// Advance the interactive drawing placement state machine on a price-pane click.
pub fn handle_drawing_click(
    tool: DrawingTool,
    pending: Option<DrawingAnchor>,
    anchor: DrawingAnchor,
) -> DrawingClickOutcome {
    if anchor.time_ms <= 0 || !anchor.price.is_finite() || anchor.price <= 0.0 {
        return DrawingClickOutcome::Noop;
    }

    match tool {
        DrawingTool::Cursor => DrawingClickOutcome::Noop,
        DrawingTool::HorizontalLine => {
            DrawingClickOutcome::DrawingAdded(ChartDrawing::HorizontalLine {
                id: new_drawing_id("hline"),
                price: anchor.price,
                label: None,
                style: DrawingStyle::default(),
            })
        }
        DrawingTool::TrendLine => match pending {
            None => DrawingClickOutcome::AnchorStarted(anchor),
            Some(start) => DrawingClickOutcome::DrawingAdded(ChartDrawing::TrendLine {
                id: new_drawing_id("trend"),
                start_time_ms: start.time_ms,
                start_price: start.price,
                end_time_ms: anchor.time_ms,
                end_price: anchor.price,
                style: DrawingStyle::default(),
            }),
        },
        DrawingTool::MeasureRange => match pending {
            None => DrawingClickOutcome::AnchorStarted(anchor),
            Some(start) => DrawingClickOutcome::DrawingAdded(ChartDrawing::MeasureRange {
                id: new_drawing_id("measure"),
                start_time_ms: start.time_ms,
                start_price: start.price,
                end_time_ms: anchor.time_ms,
                end_price: anchor.price,
                style: DrawingStyle::default(),
            }),
        },
    }
}

/// Map a UTC timestamp (`time_ms`) to a continuous logical bar index over chronological `candles`.
///
/// Exact candle timestamps map to `idx as f64`; intermediate timestamps interpolate linearly
/// between neighboring bars; timestamps outside `[first, last]` extrapolate using `timeframe`.
pub fn time_ms_to_logical_index(
    candles: &[Candle],
    timeframe: Timeframe,
    time_ms: i64,
) -> Option<f64> {
    if candles.is_empty() {
        return None;
    }
    let step = timeframe.millis().max(1) as f64;
    match candles.binary_search_by_key(&time_ms, |c| c.open_time_ms) {
        Ok(idx) => Some(idx as f64),
        Err(0) => {
            let dt = (time_ms - candles[0].open_time_ms) as f64;
            Some(dt / step)
        }
        Err(idx) if idx >= candles.len() => {
            let last_idx = candles.len() - 1;
            let dt = (time_ms - candles[last_idx].open_time_ms) as f64;
            Some(last_idx as f64 + dt / step)
        }
        Err(idx) => {
            let t0 = candles[idx - 1].open_time_ms;
            let t1 = candles[idx].open_time_ms;
            let span = (t1 - t0).max(1) as f64;
            Some((idx - 1) as f64 + (time_ms - t0) as f64 / span)
        }
    }
}

/// Convert a UTC timestamp directly into a plot-local screen X coordinate under `viewport`.
pub fn time_ms_to_screen_x(
    candles: &[Candle],
    timeframe: Timeframe,
    time_ms: i64,
    viewport: &ChartViewport,
    plot_width: f32,
) -> Option<f32> {
    let logical_idx = time_ms_to_logical_index(candles, timeframe, time_ms)?;
    Some(viewport.logical_bar_center_x(logical_idx, plot_width))
}

/// Convert a canvas-local pointer coordinate inside the price pane into a validated data-space
/// [`DrawingAnchor`], snapping X to the hovered bar timestamp (or extrapolated margin bar).
pub fn screen_point_to_anchor(
    pt: Point<Points>,
    candles: &[Candle],
    timeframe: Timeframe,
    viewport: &ChartViewport,
    layout: &ChartLayout,
    min_price: f64,
    max_price: f64,
) -> Option<DrawingAnchor> {
    if candles.is_empty() || !layout.contains_price_point(pt.x.0, pt.y.0) {
        return None;
    }

    let raw_price = y_to_price(
        pt.y.0,
        min_price,
        max_price,
        layout.plot_top,
        layout.plot_height,
    );
    if !raw_price.is_finite() {
        return None;
    }
    let price = if raw_price > 0.0 {
        raw_price
    } else if max_price > 0.0 {
        (max_price * 1e-6).max(1e-8)
    } else {
        return None;
    };

    let time_ms =
        if let Some(idx) = viewport.x_to_bar_index(pt.x.0, layout.plot_width, candles.len()) {
            candles[idx].open_time_ms
        } else {
            let logical = viewport.x_to_logical_index(pt.x.0, layout.plot_width)?;
            let snapped_bar = logical.floor() as i64;
            let step = timeframe.millis().max(1);
            if snapped_bar < 0 {
                candles[0]
                    .open_time_ms
                    .saturating_add(snapped_bar.saturating_mul(step))
                    .max(1)
            } else {
                let last_idx = (candles.len() - 1) as i64;
                let extra = snapped_bar.saturating_sub(last_idx);
                candles[candles.len() - 1]
                    .open_time_ms
                    .saturating_add(extra.saturating_mul(step))
                    .max(1)
            }
        };

    if time_ms <= 0 {
        return None;
    }

    Some(DrawingAnchor { time_ms, price })
}

/// Compute price change, percentage change, bar span, and elapsed duration for a measure ruler.
pub fn compute_measure_stats(
    candles: &[Candle],
    timeframe: Timeframe,
    start_time_ms: i64,
    start_price: f64,
    end_time_ms: i64,
    end_price: f64,
) -> MeasureStats {
    let price_delta = end_price - start_price;
    let pct_change = if start_price > 0.0 && start_price.is_finite() && end_price.is_finite() {
        (price_delta / start_price) * 100.0
    } else {
        0.0
    };
    let duration_ms = (end_time_ms - start_time_ms).abs();
    let bar_count = match (
        time_ms_to_logical_index(candles, timeframe, start_time_ms),
        time_ms_to_logical_index(candles, timeframe, end_time_ms),
    ) {
        (Some(s), Some(e)) => (e - s).round() as isize,
        _ => {
            let step = timeframe.millis().max(1);
            ((end_time_ms - start_time_ms) / step) as isize
        }
    };
    MeasureStats {
        price_delta,
        pct_change,
        bar_count,
        duration_ms,
        is_positive: price_delta >= 0.0,
    }
}

/// Format an elapsed millisecond duration concisely in Chinese (`30分`, `2时15分`, `3天4时`).
pub fn format_duration_zh(duration_ms: i64) -> String {
    let total_mins = (duration_ms.max(0)) / 60_000;
    let days = total_mins / (60 * 24);
    let hours = (total_mins % (60 * 24)) / 60;
    let mins = total_mins % 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}天{hours}时")
        } else {
            format!("{days}天")
        }
    } else if hours > 0 {
        if mins > 0 {
            format!("{hours}时{mins}分")
        } else {
            format!("{hours}时")
        }
    } else {
        format!("{mins}分")
    }
}

/// Format the floating callout label displayed on a measure ruler box.
pub fn format_measure_label(stats: &MeasureStats) -> String {
    let sign = if stats.price_delta >= 0.0 { "+" } else { "-" };
    let delta_abs = format_price(stats.price_delta.abs());
    let bars_abs = stats.bar_count.unsigned_abs();
    let dur = format_duration_zh(stats.duration_ms);
    format!(
        "{sign}{delta_abs} ({:+.2}%) · {bars_abs}根 · {dur}",
        stats.pct_change
    )
}

/// Load the effective drawings for `key` (timeframe-local `drawings.json` merged with the
/// symbol-level cross-timeframe `synced_drawings.json`); returns an empty vec in memory mode.
pub fn load_dataset_drawings(
    state: WorkspaceState,
    key: &DatasetKey,
) -> Result<Vec<ChartDrawing>, String> {
    let Some(svc) = state.market_service() else {
        return Ok(Vec::new());
    };
    svc.store()
        .load_effective_drawings(key)
        .map_err(|err| sanitize_ui_error(&err.to_string()))
}

/// Persist `drawings` for `key`, splitting timeframe-local drawings into `drawings.json` and
/// cross-timeframe synced drawings into the symbol-level `synced_drawings.json`.
pub fn save_dataset_drawings(
    state: WorkspaceState,
    key: &DatasetKey,
    drawings: &[ChartDrawing],
) -> Result<(), String> {
    let Some(svc) = state.market_service() else {
        return Ok(());
    };
    svc.store()
        .save_effective_drawings(key, drawings)
        .map_err(|err| sanitize_ui_error(&err.to_string()))
}

/// Pixel radius within which a pointer grabs a drawing's start/end handle.
pub const HANDLE_HIT_RADIUS_PX: f32 = 10.0;
/// Default pixel tolerance for grabbing a drawing's body (line / box border).
pub const BODY_HIT_TOLERANCE_PX: f32 = 8.0;

/// Which part of a drawing a pointer grabbed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrawingHitPart {
    Body,
    StartHandle,
    EndHandle,
}

/// A drawing (by id) and the part of it under the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingHit {
    pub id: String,
    pub part: DrawingHitPart,
}

/// Screen-space geometry of a drawing inside the price pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawingScreenShape {
    /// Horizontal line at canvas Y spanning the plot width.
    Horizontal { y: f32 },
    /// Two-point segment (trend line).
    Segment { start: (f32, f32), end: (f32, f32) },
    /// Two-corner box (measure range).
    Box { start: (f32, f32), end: (f32, f32) },
}

/// Project `drawing` into canvas coordinates under the current viewport and price bounds.
pub fn drawing_screen_shape(
    drawing: &ChartDrawing,
    candles: &[Candle],
    timeframe: Timeframe,
    layout: &ChartLayout,
    viewport: &ChartViewport,
    price_bounds: (f64, f64),
) -> Option<DrawingScreenShape> {
    let (lo, hi) = price_bounds;
    let y = |price: f64| price_to_y(price, lo, hi, layout.plot_top, layout.plot_height);
    let x = |time_ms: i64| {
        time_ms_to_screen_x(candles, timeframe, time_ms, viewport, layout.plot_width)
            .map(|px| px + layout.plot_left)
    };
    match drawing {
        ChartDrawing::HorizontalLine { price, .. } => price
            .is_finite()
            .then(|| DrawingScreenShape::Horizontal { y: y(*price) }),
        ChartDrawing::TrendLine {
            start_time_ms,
            start_price,
            end_time_ms,
            end_price,
            ..
        } => Some(DrawingScreenShape::Segment {
            start: (x(*start_time_ms)?, y(*start_price)),
            end: (x(*end_time_ms)?, y(*end_price)),
        }),
        ChartDrawing::MeasureRange {
            start_time_ms,
            start_price,
            end_time_ms,
            end_price,
            ..
        } => Some(DrawingScreenShape::Box {
            start: (x(*start_time_ms)?, y(*start_price)),
            end: (x(*end_time_ms)?, y(*end_price)),
        }),
    }
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Shortest distance from `p` to segment `a`-`b`.
pub fn point_segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len_sq = dx * dx + dy * dy;
    if len_sq <= f32::EPSILON {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len_sq).clamp(0.0, 1.0);
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// Find the top-most drawing under `pos` (canvas-local), preferring start/end handles within
/// [`HANDLE_HIT_RADIUS_PX`] over bodies within `tolerance_px`. Drawings are scanned newest-first.
#[allow(clippy::too_many_arguments)]
pub fn hit_test_drawings(
    pos: Point<Points>,
    drawings: &[ChartDrawing],
    candles: &[Candle],
    timeframe: Timeframe,
    layout: &ChartLayout,
    viewport: &ChartViewport,
    price_bounds: (f64, f64),
    tolerance_px: f32,
) -> Option<DrawingHit> {
    let p = (pos.x.0, pos.y.0);
    if !layout.contains_price_point(p.0, p.1) {
        return None;
    }
    let shapes: Vec<(&ChartDrawing, DrawingScreenShape)> = drawings
        .iter()
        .rev()
        .filter_map(|d| {
            drawing_screen_shape(d, candles, timeframe, layout, viewport, price_bounds)
                .map(|s| (d, s))
        })
        .collect();
    let hit = |d: &ChartDrawing, part| {
        Some(DrawingHit {
            id: d.id().to_string(),
            part,
        })
    };

    // Pass 1: endpoint handles of two-point drawings.
    for (drawing, shape) in &shapes {
        if let DrawingScreenShape::Segment { start, end } | DrawingScreenShape::Box { start, end } =
            shape
        {
            if dist(p, *start) <= HANDLE_HIT_RADIUS_PX {
                return hit(drawing, DrawingHitPart::StartHandle);
            }
            if dist(p, *end) <= HANDLE_HIT_RADIUS_PX {
                return hit(drawing, DrawingHitPart::EndHandle);
            }
        }
    }

    // Pass 2: bodies (line, segment, box border or interior).
    for (drawing, shape) in &shapes {
        let on_body = match shape {
            DrawingScreenShape::Horizontal { y } => (p.1 - y).abs() <= tolerance_px,
            DrawingScreenShape::Segment { start, end } => {
                point_segment_distance(p, *start, *end) <= tolerance_px
            }
            DrawingScreenShape::Box { start, end } => {
                let (left, right) = (start.0.min(end.0), start.0.max(end.0));
                let (top, bottom) = (start.1.min(end.1), start.1.max(end.1));
                p.0 >= left - tolerance_px
                    && p.0 <= right + tolerance_px
                    && p.1 >= top - tolerance_px
                    && p.1 <= bottom + tolerance_px
            }
        };
        if on_body {
            return hit(drawing, DrawingHitPart::Body);
        }
    }
    None
}

/// Convert a canvas-local point to continuous `(logical_bar_index, price)` data coordinates.
pub fn screen_point_to_data(
    pt: Point<Points>,
    layout: &ChartLayout,
    viewport: &ChartViewport,
    price_bounds: (f64, f64),
) -> Option<(f64, f64)> {
    let logical = viewport.x_to_logical_index(pt.x.0 - layout.plot_left, layout.plot_width)?;
    let price = y_to_price(
        pt.y.0,
        price_bounds.0,
        price_bounds.1,
        layout.plot_top,
        layout.plot_height,
    );
    (logical.is_finite() && price.is_finite()).then_some((logical, price))
}

fn shifted_price(old: f64, delta: f64) -> f64 {
    let next = old + delta;
    if next.is_finite() && next > 0.0 {
        next
    } else {
        old
    }
}

fn shifted_time(old: i64, shift_ms: i64) -> i64 {
    old.saturating_add(shift_ms).max(1)
}

/// Move `part` of `drawing` by `delta_bars` (snapped to whole bars of `timeframe`) and
/// `delta_price`. Locked drawings are returned unchanged; prices never drop to `<= 0`.
pub fn move_drawing(
    drawing: &ChartDrawing,
    part: DrawingHitPart,
    delta_bars: f64,
    delta_price: f64,
    timeframe: Timeframe,
) -> ChartDrawing {
    let mut next = drawing.clone();
    if drawing.is_locked() || !delta_bars.is_finite() || !delta_price.is_finite() {
        return next;
    }
    let shift_ms = (delta_bars.round() as i64).saturating_mul(timeframe.millis().max(1));
    let move_start = matches!(part, DrawingHitPart::Body | DrawingHitPart::StartHandle);
    let move_end = matches!(part, DrawingHitPart::Body | DrawingHitPart::EndHandle);
    match &mut next {
        ChartDrawing::HorizontalLine { price, .. } => {
            *price = shifted_price(*price, delta_price);
        }
        ChartDrawing::TrendLine {
            start_time_ms,
            start_price,
            end_time_ms,
            end_price,
            ..
        }
        | ChartDrawing::MeasureRange {
            start_time_ms,
            start_price,
            end_time_ms,
            end_price,
            ..
        } => {
            if move_start {
                *start_time_ms = shifted_time(*start_time_ms, shift_ms);
                *start_price = shifted_price(*start_price, delta_price);
            }
            if move_end {
                *end_time_ms = shifted_time(*end_time_ms, shift_ms);
                *end_price = shifted_price(*end_price, delta_price);
            }
        }
    }
    next
}

/// Format a UTC millisecond timestamp for the exact-position editor (`YYYY-MM-DD HH:MM`).
pub fn format_utc_datetime_input(ms: i64) -> String {
    DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

/// Parse a UTC timestamp typed into the exact-position editor. Accepts `YYYY-MM-DD HH:MM`,
/// `YYYY-MM-DD HH:MM:SS` (also with a `T` separator) or RFC 3339; returns positive millis.
pub fn parse_utc_datetime_input(s: &str) -> Option<i64> {
    let raw = s.trim();
    if raw.is_empty() {
        return None;
    }
    let ms = if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        dt.timestamp_millis()
    } else {
        [
            "%Y-%m-%d %H:%M",
            "%Y-%m-%d %H:%M:%S",
            "%Y-%m-%dT%H:%M",
            "%Y-%m-%dT%H:%M:%S",
        ]
        .iter()
        .find_map(|fmt| NaiveDateTime::parse_from_str(raw, fmt).ok())?
        .and_utc()
        .timestamp_millis()
    };
    (ms > 0).then_some(ms)
}

/// Short Chinese label for a drawing kind (`水平线`, `趋势线`, `测距尺`).
pub fn drawing_kind_label(drawing: &ChartDrawing) -> &'static str {
    match drawing {
        ChartDrawing::HorizontalLine { .. } => DrawingTool::HorizontalLine.label(),
        ChartDrawing::TrendLine { .. } => DrawingTool::TrendLine.label(),
        ChartDrawing::MeasureRange { .. } => DrawingTool::MeasureRange.label(),
    }
}
