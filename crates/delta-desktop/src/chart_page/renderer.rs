//! Pure `Painter` K-line candlestick chart renderer for live `canvas(...)` views and
//! Direct2D offscreen `Painter::render(...)` visual verification.

use std::ops::Range;

use delta_app::market_data::{
    Candle, ChartDrawing, DrawingLineStyle, DrawingStyle, Timeframe, DEFAULT_DRAWING_COLOR,
};
use nsh_core::canvas::{CanvasNode, CanvasTextAlign, CanvasTextBaseline};
use nsh_core::prelude::*;
use nsh_core::FontVariant;
use nsh_longbridge::theme::{semantic, Theme};

use crate::chart_page::drawings::{
    compute_measure_stats, drawing_screen_shape, format_measure_label, time_ms_to_screen_x,
    DrawingPreview, DrawingScreenShape, DrawingTool, MeasureStats,
};
use crate::chart_page::indicators::{
    format_macd_value, BollSeries, IndicatorCache, IndicatorPalette, MacdSeries,
};
use crate::chart_page::viewport::{
    format_crosshair_timestamp, nice_price_ticks, price_to_y, time_ticks, visible_high_low,
    y_to_price, ChartLayout, ChartViewport,
};
use crate::settings::{parse_hex_color_rgb, IndicatorLineStyle, MacdConfig, RsiConfig};
use crate::settings::{CandleColorScheme, ChartDisplayPrefs, SubIndicator};
use crate::state::format_price;

/// Concrete theme colors used to paint the K-line canvas cleanly in Light or Dark mode.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KlineRenderTheme {
    pub background: Hsla,
    pub grid_line: Hsla,
    pub axis_border: Hsla,
    pub axis_text: Hsla,
    pub marker_text: Hsla,
    pub up_color: Hsla,
    pub down_color: Hsla,
    pub up_volume: Hsla,
    pub down_volume: Hsla,
    pub crosshair_line: Hsla,
    pub crosshair_badge_bg: Hsla,
    pub crosshair_badge_text: Hsla,
    pub badge_text_on_accent: Hsla,
}

impl KlineRenderTheme {
    /// Resolve rising/falling candle colors for the chosen market convention.
    pub fn candle_colors(scheme: CandleColorScheme) -> (Hsla, Hsla) {
        let green: Hsla = rgb(0x16A34A).into();
        let red: Hsla = rgb(0xEF4444).into();
        match scheme {
            CandleColorScheme::GreenUpRedDown => (green, red),
            CandleColorScheme::RedUpGreenDown => (red, green),
        }
    }

    /// Crisp institutional Light-mode palette inspired by clean white desktop candlestick charts.
    pub fn light(scheme: CandleColorScheme) -> Self {
        let (up_color, down_color) = Self::candle_colors(scheme);
        Self {
            background: rgb(0xFFFFFF).into(),
            grid_line: rgb(0xEEF2F6).into(),
            axis_border: rgb(0xE2E8F0).into(),
            axis_text: rgb(0x64748B).into(),
            marker_text: rgb(0x334155).into(),
            up_color,
            down_color,
            up_volume: up_color.alpha(0.32),
            down_volume: down_color.alpha(0.32),
            crosshair_line: rgb(0x94A3B8).into(),
            crosshair_badge_bg: rgb(0x1E293B).into(),
            crosshair_badge_text: rgb(0xFFFFFF).into(),
            badge_text_on_accent: rgb(0xFFFFFF).into(),
        }
    }

    /// Crisp Dark-mode palette with calm deep-slate canvas and soft gridlines.
    pub fn dark(scheme: CandleColorScheme) -> Self {
        let (up_color, down_color) = Self::candle_colors(scheme);
        Self {
            background: rgb(0x0F141B).into(),
            grid_line: rgb(0x1E2633).into(),
            axis_border: rgb(0x283241).into(),
            axis_text: rgb(0x94A3B8).into(),
            marker_text: rgb(0xE2E8F0).into(),
            up_color,
            down_color,
            up_volume: up_color.alpha(0.36),
            down_volume: down_color.alpha(0.36),
            crosshair_line: rgb(0x64748B).into(),
            crosshair_badge_bg: rgb(0xE2E8F0).into(),
            crosshair_badge_text: rgb(0x0F172A).into(),
            badge_text_on_accent: rgb(0xFFFFFF).into(),
        }
    }

    /// Resolve concrete canvas colors reactively from the active `nsh-longbridge` [`Theme`].
    pub fn resolve(t: &Theme, prefs: &ChartDisplayPrefs) -> Self {
        let bg = color(t.color(semantic::BACKGROUND));
        let border = color(t.color(semantic::BORDER));
        let fg = color(t.color(semantic::FOREGROUND));
        let muted_fg = color(t.color(semantic::MUTED_FOREGROUND));
        let is_dark = bg.l < 0.5;
        let base = if is_dark {
            Self::dark(prefs.candle_colors)
        } else {
            Self::light(prefs.candle_colors)
        };
        let grid_line = if is_dark {
            border.alpha(0.55)
        } else {
            border.alpha(0.65)
        };
        Self {
            background: bg,
            grid_line,
            axis_border: border,
            axis_text: muted_fg,
            marker_text: fg,
            ..base
        }
    }
}

/// Convert a `#RGB` / `#RRGGBB` hex string into [`Hsla`], or `fallback` when malformed.
pub fn hex_to_hsla(hex: &str, fallback: Hsla) -> Hsla {
    match parse_hex_color_rgb(hex) {
        Some((r, g, b)) => rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)).into(),
        None => fallback,
    }
}

fn default_drawing_color() -> Hsla {
    rgb(0x3B82F6).into()
}

/// Stroke color of a drawing from its persisted style, scaled by `opacity_pct`.
pub fn drawing_stroke_color(style: &DrawingStyle) -> Hsla {
    hex_to_hsla(&style.color, default_drawing_color()).opacity(style.opacity_alpha())
}

/// Canvas dash pattern for a drawing line style.
pub fn line_dash_pattern(style: DrawingLineStyle) -> &'static [Points] {
    const SOLID: [Points; 0] = [];
    const DASHED: [Points; 2] = [Points(7.0), Points(4.0)];
    const DOTTED: [Points; 2] = [Points(3.0), Points(3.0)];
    const DASH_DOT: [Points; 4] = [Points(7.0), Points(3.0), Points(2.0), Points(3.0)];
    const DASH_DOT_DOT: [Points; 6] = [
        Points(7.0),
        Points(3.0),
        Points(2.0),
        Points(2.0),
        Points(2.0),
        Points(3.0),
    ];
    match style {
        DrawingLineStyle::Solid => &SOLID,
        DrawingLineStyle::Dashed => &DASHED,
        DrawingLineStyle::Dotted => &DOTTED,
        DrawingLineStyle::DashDot => &DASH_DOT,
        DrawingLineStyle::DashDotDot => &DASH_DOT_DOT,
    }
}

fn style_color(style: &IndicatorLineStyle) -> Hsla {
    hex_to_hsla(&style.color, default_drawing_color())
}

/// Optional overlays (technical indicators, persisted drawings, selection, and live drawing
/// preview) layered on top of the base candlestick chart.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChartOverlays<'a> {
    pub indicators: Option<&'a IndicatorCache>,
    pub drawings: &'a [ChartDrawing],
    pub preview: Option<DrawingPreview>,
    /// Id of the drawing currently selected in the floating toolbar (draws anchor handles).
    pub selected_drawing_id: Option<&'a str>,
}

/// Whether `prefs` enable any overlay or sub-pane that requires an [`IndicatorCache`].
pub fn needs_indicator_cache(prefs: &ChartDisplayPrefs) -> bool {
    prefs.show_ma
        || prefs.show_ema
        || prefs.show_boll
        || matches!(
            prefs.effective_sub_indicator(),
            SubIndicator::Macd | SubIndicator::Rsi
        )
}

/// Build a pure [`Painter`] drawing the full interactive K-line candlestick chart.
///
/// Works identically in live `canvas(move || ...)` closures and Direct2D offscreen
/// `Painter::render(...)` tests. Indicators enabled in `prefs` are computed on the fly; live
/// views should prefer [`build_kline_painter_with_overlays`] with a cached [`IndicatorCache`].
#[allow(clippy::too_many_arguments)]
pub fn build_kline_painter(
    canvas_size: Size<Points>,
    candles: &[Candle],
    timeframe: Timeframe,
    viewport: &ChartViewport,
    hover_pos: Option<Point<Points>>,
    prefs: &ChartDisplayPrefs,
    theme: &KlineRenderTheme,
    dataset_label: &str,
) -> Painter {
    let cache =
        needs_indicator_cache(prefs).then(|| IndicatorCache::compute(candles, &prefs.indicators));
    let overlays = ChartOverlays {
        indicators: cache.as_ref(),
        ..ChartOverlays::default()
    };
    build_kline_painter_with_overlays(
        canvas_size,
        candles,
        timeframe,
        viewport,
        hover_pos,
        prefs,
        theme,
        dataset_label,
        &overlays,
    )
}

/// Build the K-line chart [`Painter`] with precomputed indicators, persisted drawings, and an
/// optional live rubber-band drawing preview.
#[allow(clippy::too_many_arguments)]
pub fn build_kline_painter_with_overlays(
    canvas_size: Size<Points>,
    candles: &[Candle],
    timeframe: Timeframe,
    viewport: &ChartViewport,
    hover_pos: Option<Point<Points>>,
    prefs: &ChartDisplayPrefs,
    theme: &KlineRenderTheme,
    dataset_label: &str,
    overlays: &ChartOverlays<'_>,
) -> Painter {
    let width = canvas_size.width.0.max(0.0);
    let height = canvas_size.height.0.max(0.0);
    let mut p = Painter::new();

    if width <= 0.0 || height <= 0.0 {
        return p;
    }

    // 1. Crisp canvas background.
    p = p
        .fill_color(theme.background)
        .fill_rect(0.0_f32, 0.0_f32, width, height);

    let Some(layout) =
        ChartLayout::compute_for_sub_indicator(canvas_size, prefs.effective_sub_indicator())
    else {
        let label = format!("K线图 {dataset_label} · 视图过小");
        return p.node(
            CanvasNode::new(
                bounds(point(px(0.0), px(0.0)), canvas_size),
                AccessibilityRole::Image,
                label,
            )
            .test_id("kline-canvas-node"),
        );
    };

    if candles.is_empty() {
        let label = format!("K线图 {dataset_label} · 暂无数据");
        return p.node(
            CanvasNode::new(
                bounds(point(px(0.0), px(0.0)), canvas_size),
                AccessibilityRole::Image,
                label,
            )
            .test_id("kline-canvas-node"),
        );
    }

    let visible_range = viewport.visible_slice(candles.len());
    let (min_price, max_price) =
        viewport.effective_price_bounds(candles, prefs, overlays.indicators);
    let target_y_ticks = ((layout.plot_height / 64.0).round() as usize).clamp(3, 8);
    let price_ticks = nice_price_ticks(min_price, max_price, target_y_ticks);
    let x_ticks = time_ticks(candles, visible_range.clone(), layout.plot_width, timeframe);

    // 2. Subtle horizontal & vertical gridlines.
    if prefs.show_grid {
        p = p.stroke_color(theme.grid_line).line_width(1.0_f32);
        for &price in &price_ticks {
            let y = price_to_y(
                price,
                min_price,
                max_price,
                layout.plot_top,
                layout.plot_height,
            )
            .round()
                + 0.5;
            if y >= layout.plot_top && y <= layout.plot_bottom() {
                p = p
                    .begin_path()
                    .move_to(layout.plot_left, y)
                    .line_to(layout.y_axis_left, y)
                    .stroke();
            }
        }
        for &(bar_idx, _) in &x_ticks {
            let cx = viewport.bar_center_x(bar_idx, layout.plot_width).round() + 0.5;
            if cx >= layout.plot_left && cx <= layout.y_axis_left {
                p = p
                    .begin_path()
                    .move_to(cx, layout.plot_top)
                    .line_to(cx, layout.x_axis_top)
                    .stroke();
            }
        }
    }

    let pitch = viewport.bar_pitch(layout.plot_width);
    let body_width = (pitch * 0.68).clamp(1.5, 22.0);

    // 3. Volume sub-strip (semi-transparent bars matching candle direction).
    if layout.sub_indicator == SubIndicator::Volume && layout.has_sub_pane() {
        let sep_y = (layout.volume_top - 1.0).round() + 0.5;
        p = p
            .stroke_color(theme.axis_border)
            .line_width(1.0_f32)
            .begin_path()
            .move_to(layout.plot_left, sep_y)
            .line_to(layout.y_axis_left, sep_y)
            .stroke();

        let max_vol = candles[visible_range.clone()]
            .iter()
            .map(|c| c.volume)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .fold(0.0_f64, f64::max);

        if max_vol > 0.0 {
            let vol_bottom = layout.volume_top + layout.volume_height;
            let usable_h = (layout.volume_height - 6.0).max(2.0);
            p = p
                .save()
                .begin_path()
                .rect(bounds(
                    point(px(layout.plot_left), px(layout.volume_top)),
                    size(px(layout.plot_width), px(layout.volume_height)),
                ))
                .clip();

            for idx in visible_range.clone() {
                let candle = candles[idx];
                let cx = viewport.bar_center_x(idx, layout.plot_width);
                if cx + body_width < layout.plot_left || cx - body_width > layout.y_axis_left {
                    continue;
                }
                let ratio = (candle.volume / max_vol).clamp(0.0, 1.0) as f32;
                let bar_h = (ratio * usable_h).max(1.0);
                let vol_color = if candle.close >= candle.open {
                    theme.up_volume
                } else {
                    theme.down_volume
                };
                p = p.fill_color(vol_color).fill_rect(
                    cx - body_width * 0.5,
                    vol_bottom - bar_h,
                    body_width,
                    bar_h,
                );
            }

            p = p.restore();
        }
    }

    let palette = IndicatorPalette::for_mode(theme.background.l < 0.5);

    // 3b. MACD / RSI oscillator sub-pane.
    if layout.has_sub_pane() {
        if let Some(cache) = overlays.indicators {
            match layout.sub_indicator {
                SubIndicator::Macd => {
                    p = draw_macd_pane(
                        p,
                        &cache.macd,
                        &cache.config.macd,
                        visible_range.clone(),
                        viewport,
                        &layout,
                        body_width,
                        theme,
                    );
                }
                SubIndicator::Rsi => {
                    p = draw_rsi_pane(
                        p,
                        &cache.rsi,
                        &cache.config.rsi,
                        visible_range.clone(),
                        viewport,
                        &layout,
                        theme,
                        &palette,
                    );
                }
                SubIndicator::Volume | SubIndicator::None => {}
            }
        }
    }

    let price_map = YMap {
        min: min_price,
        max: max_price,
        top: layout.plot_top,
        height: layout.plot_height,
    };

    // 4. Candlesticks (sharp 1px wicks + crisp OHLC bodies, clipped to price pane).
    p = p
        .save()
        .begin_path()
        .rect(bounds(
            point(px(layout.plot_left), px(layout.plot_top)),
            size(px(layout.plot_width), px(layout.plot_height)),
        ))
        .clip();

    // 4a. Bollinger band translucent envelope beneath candles.
    if prefs.show_boll {
        if let Some(cache) = overlays.indicators {
            let edge = &cache.config.boll.upper;
            p = draw_band_fill(
                p,
                &cache.boll,
                visible_range.clone(),
                viewport,
                layout.plot_width,
                price_map,
                style_color(edge).alpha(palette.boll_fill_alpha),
            );
        }
    }

    for idx in visible_range.clone() {
        let candle = candles[idx];
        let cx = viewport.bar_center_x(idx, layout.plot_width);
        if cx + body_width < layout.plot_left || cx - body_width > layout.y_axis_left {
            continue;
        }
        let bar_color = if candle.close >= candle.open {
            theme.up_color
        } else {
            theme.down_color
        };
        let y_high = price_to_y(
            candle.high,
            min_price,
            max_price,
            layout.plot_top,
            layout.plot_height,
        );
        let y_low = price_to_y(
            candle.low,
            min_price,
            max_price,
            layout.plot_top,
            layout.plot_height,
        );
        let y_open = price_to_y(
            candle.open,
            min_price,
            max_price,
            layout.plot_top,
            layout.plot_height,
        );
        let y_close = price_to_y(
            candle.close,
            min_price,
            max_price,
            layout.plot_top,
            layout.plot_height,
        );

        let wick_x = (cx - 0.5).round();
        let wick_h = (y_low - y_high).max(1.0);
        let body_top = y_open.min(y_close);
        let body_h = (y_open - y_close).abs().max(1.0);

        p = p
            .fill_color(bar_color)
            .fill_rect(wick_x, y_high, 1.0_f32, wick_h)
            .fill_rect(cx - body_width * 0.5, body_top, body_width, body_h);
    }

    // 4b. Moving-average / EMA / Bollinger overlay lines.
    if let Some(cache) = overlays.indicators {
        let pw = layout.plot_width;
        let mut lines: Vec<(&[Option<f64>], Hsla, f32)> = Vec::new();
        if prefs.show_boll {
            let boll_cfg = &cache.config.boll;
            for (series, style) in [
                (&cache.boll.upper, &boll_cfg.upper),
                (&cache.boll.middle, &boll_cfg.middle),
                (&cache.boll.lower, &boll_cfg.lower),
            ] {
                if style.enabled {
                    lines.push((series, style_color(style), style.width_px()));
                }
            }
        }
        let fallback = default_drawing_color();
        if prefs.show_ma {
            for line in cache.ma_lines.iter().filter(|l| l.enabled) {
                lines.push((
                    &line.values,
                    hex_to_hsla(&line.color, fallback),
                    line.width_px,
                ));
            }
        }
        if prefs.show_ema {
            for line in cache.ema_lines.iter().filter(|l| l.enabled) {
                lines.push((
                    &line.values,
                    hex_to_hsla(&line.color, fallback),
                    line.width_px,
                ));
            }
        }
        for (series, stroke, line_w) in lines {
            p = draw_series_line(
                p,
                series,
                visible_range.clone(),
                viewport,
                pw,
                price_map,
                stroke,
                line_w,
            );
        }
    }

    // 4c. Persisted drawings and live placement preview.
    p = draw_chart_drawings(
        p,
        overlays.drawings,
        overlays.selected_drawing_id,
        candles,
        timeframe,
        viewport,
        &layout,
        price_map,
        theme,
    );
    if let Some(preview) = overlays.preview {
        p = draw_drawing_preview(
            p, &preview, candles, timeframe, viewport, &layout, price_map, theme,
        );
    }

    // 5. Visible High & Low price callout arrows + tabular price labels.
    if prefs.show_high_low_markers {
        if let Some((hi_idx, hi_price, lo_idx, lo_price)) =
            visible_high_low(candles, visible_range.clone())
        {
            p = draw_extreme_marker(
                p,
                viewport.bar_center_x(hi_idx, layout.plot_width),
                price_to_y(
                    hi_price,
                    min_price,
                    max_price,
                    layout.plot_top,
                    layout.plot_height,
                ),
                hi_price,
                &layout,
                theme,
            );
            if lo_idx != hi_idx || (hi_price - lo_price).abs() > f64::EPSILON {
                p = draw_extreme_marker(
                    p,
                    viewport.bar_center_x(lo_idx, layout.plot_width),
                    price_to_y(
                        lo_price,
                        min_price,
                        max_price,
                        layout.plot_top,
                        layout.plot_height,
                    ),
                    lo_price,
                    &layout,
                    theme,
                );
            }
        }
    }

    p = p.restore();

    // 6. Clean axis gutters + hairline borders + tabular tick labels.
    p = p
        .fill_color(theme.background)
        .fill_rect(layout.y_axis_left, 0.0_f32, layout.y_axis_width, height)
        .fill_rect(0.0_f32, layout.x_axis_top, width, layout.x_axis_height);

    let y_border_x = layout.y_axis_left.round() + 0.5;
    let x_border_y = layout.x_axis_top.round() + 0.5;
    p = p
        .stroke_color(theme.axis_border)
        .line_width(1.0_f32)
        .begin_path()
        .move_to(y_border_x, 0.0_f32)
        .line_to(y_border_x, height)
        .move_to(0.0_f32, x_border_y)
        .line_to(width, x_border_y)
        .stroke();

    p = p
        .fill_color(theme.axis_text)
        .font("400 11px Segoe UI")
        .font_variant_numeric(FontVariant(FontVariant::TABULAR_NUMS))
        .text_align(CanvasTextAlign::Right)
        .text_baseline(CanvasTextBaseline::Middle);

    for &price in &price_ticks {
        let y = price_to_y(
            price,
            min_price,
            max_price,
            layout.plot_top,
            layout.plot_height,
        );
        if y >= layout.plot_top + 8.0 && y <= layout.plot_bottom() - 6.0 {
            let label = format_price(price);
            p = p.fill_text(&label, width - 8.0, y);
        }
    }

    p = p
        .text_align(CanvasTextAlign::Center)
        .text_baseline(CanvasTextBaseline::Middle);
    let x_label_y = layout.x_axis_top + layout.x_axis_height * 0.5 + 0.5;
    for &(bar_idx, ref label) in &x_ticks {
        let cx = viewport.bar_center_x(bar_idx, layout.plot_width);
        if cx >= layout.plot_left + 30.0 && cx <= layout.y_axis_left - 30.0 {
            p = p.fill_text(label, cx, x_label_y);
        }
    }

    // 7. Latest-price horizontal dashed line + solid accent price badge on right Y-axis.
    if prefs.show_last_price_line {
        if let Some(last) = candles.last() {
            let last_color = if last.close >= last.open {
                theme.up_color
            } else {
                theme.down_color
            };
            let raw_y = price_to_y(
                last.close,
                min_price,
                max_price,
                layout.plot_top,
                layout.plot_height,
            );
            if raw_y >= layout.plot_top && raw_y <= layout.plot_bottom() {
                let line_y = raw_y.round() + 0.5;
                p = p
                    .save()
                    .stroke_color(last_color)
                    .line_width(1.0_f32)
                    .line_dash(&[px(4.0), px(3.0)])
                    .begin_path()
                    .move_to(layout.plot_left, line_y)
                    .line_to(layout.y_axis_left, line_y)
                    .stroke()
                    .restore();
            }

            let badge_y = raw_y.clamp(layout.plot_top + 10.0, layout.plot_bottom() - 10.0);
            let badge_text = format_price(last.close);
            p = draw_y_axis_badge(
                p,
                &layout,
                badge_y,
                &badge_text,
                last_color,
                theme.badge_text_on_accent,
            );
        }
    }

    // 7b. Sub-pane axis labels and horizontal-line price tags on the right Y-axis.
    if layout.has_sub_pane() {
        if let Some(cache) = overlays.indicators {
            p = draw_sub_pane_axis_labels(p, cache, visible_range.clone(), &layout, theme);
        }
    }
    p = draw_hline_price_tags(p, overlays.drawings, &layout, price_map, theme);

    // 8. Interactive Crosshair (dashed lines snapped to hovered bar + contrasting axis pills).
    let mut hovered_desc = String::new();
    if let Some(cursor) = hover_pos {
        let cx_raw = cursor.x.0;
        let cy_raw = cursor.y.0;
        if layout.contains_chart_point(cx_raw, cy_raw) {
            let hovered_idx = viewport.x_to_bar_index(cx_raw, layout.plot_width, candles.len());
            let snap_x = hovered_idx
                .map(|idx| viewport.bar_center_x(idx, layout.plot_width))
                .unwrap_or(cx_raw)
                .clamp(layout.plot_left, layout.y_axis_left);
            let line_x = snap_x.round() + 0.5;
            let line_y = cy_raw.round() + 0.5;

            p = p
                .save()
                .stroke_color(theme.crosshair_line)
                .line_width(1.0_f32)
                .line_dash(&[px(4.0), px(4.0)])
                .begin_path()
                .move_to(line_x, layout.plot_top)
                .line_to(line_x, layout.x_axis_top);
            if cy_raw <= layout.plot_bottom() {
                p = p
                    .move_to(layout.plot_left, line_y)
                    .line_to(layout.y_axis_left, line_y);
            }
            p = p.stroke().restore();

            if cy_raw <= layout.plot_bottom() {
                let cursor_price = y_to_price(
                    cy_raw,
                    min_price,
                    max_price,
                    layout.plot_top,
                    layout.plot_height,
                );
                let price_label = format_price(cursor_price);
                p = draw_y_axis_badge(
                    p,
                    &layout,
                    cy_raw.clamp(layout.plot_top + 10.0, layout.plot_bottom() - 10.0),
                    &price_label,
                    theme.crosshair_badge_bg,
                    theme.crosshair_badge_text,
                );
            }

            if let Some(idx) = hovered_idx {
                let ts_label = format_crosshair_timestamp(candles[idx].open_time_ms, timeframe);
                p = draw_x_axis_badge(
                    p,
                    &layout,
                    snap_x,
                    &ts_label,
                    theme.crosshair_badge_bg,
                    theme.crosshair_badge_text,
                );
                hovered_desc = format!(" · 悬停 #{idx}");
            }
        }
    }

    // 9. Virtual accessibility & Headless test node carrying visible range metadata.
    let mut overlay_desc = String::new();
    if overlays.indicators.is_some() {
        let enabled: Vec<&str> = [
            (prefs.show_ma, "MA"),
            (prefs.show_ema, "EMA"),
            (prefs.show_boll, "BOLL"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, name)| *name)
        .collect();
        if !enabled.is_empty() {
            overlay_desc.push_str(&format!(" · 指标 {}", enabled.join("/")));
        }
    }
    overlay_desc.push_str(&format!(" · 副图 {}", layout.sub_indicator.label()));
    if !overlays.drawings.is_empty() {
        overlay_desc.push_str(&format!(" · 画线 {}", overlays.drawings.len()));
    }
    if let Some(selected) = overlays
        .selected_drawing_id
        .and_then(|id| overlays.drawings.iter().find(|d| d.id() == id))
    {
        overlay_desc.push_str(" · 选中画线");
        if selected.is_locked() {
            overlay_desc.push_str(" · 已锁定");
        }
    }
    if overlays.preview.is_some() {
        overlay_desc.push_str(" · 绘制中");
    }
    let node_label = format!(
        "K线图 {dataset_label} · {} · 区间 {}..{} · 共 {} 根{overlay_desc}{hovered_desc}",
        timeframe.display_label(),
        visible_range.start,
        visible_range.end,
        candles.len()
    );
    p.node(
        CanvasNode::new(
            bounds(point(px(0.0), px(0.0)), canvas_size),
            AccessibilityRole::Image,
            node_label,
        )
        .test_id("kline-canvas-node"),
    )
}

fn draw_extreme_marker(
    mut p: Painter,
    bar_x: f32,
    raw_y: f32,
    price: f64,
    layout: &ChartLayout,
    theme: &KlineRenderTheme,
) -> Painter {
    let y = raw_y.clamp(layout.plot_top + 10.0, layout.plot_bottom() - 10.0);
    let price_str = format_price(price);
    let near_right = bar_x > layout.y_axis_left - 96.0;
    let label = if near_right {
        format!("{price_str} →")
    } else {
        format!("← {price_str}")
    };
    let (align, text_x) = if near_right {
        (
            CanvasTextAlign::Right,
            (bar_x - 4.0).max(layout.plot_left + 4.0),
        )
    } else {
        (
            CanvasTextAlign::Left,
            (bar_x + 4.0).min(layout.y_axis_left - 4.0),
        )
    };
    p = p
        .fill_color(theme.marker_text)
        .font("500 11px Segoe UI")
        .font_variant_numeric(FontVariant(FontVariant::TABULAR_NUMS))
        .text_align(align)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_text(&label, text_x, y);
    p
}

fn draw_y_axis_badge(
    p: Painter,
    layout: &ChartLayout,
    center_y: f32,
    label: &str,
    bg: Hsla,
    fg: Hsla,
) -> Painter {
    let badge_h = 20.0_f32;
    let badge_x = layout.y_axis_left + 2.0;
    let badge_w = (layout.y_axis_width - 5.0).max(24.0);
    let badge_y = center_y - badge_h * 0.5;
    p.fill_color(bg)
        .begin_path()
        .round_rect(
            bounds(
                point(px(badge_x), px(badge_y)),
                size(px(badge_w), px(badge_h)),
            ),
            px(3.0),
        )
        .fill()
        .fill_color(fg)
        .font("600 11px Segoe UI")
        .font_variant_numeric(FontVariant(FontVariant::TABULAR_NUMS))
        .text_align(CanvasTextAlign::Right)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_text(label, layout.total_size.width.0 - 7.0, center_y + 0.5)
}

fn draw_x_axis_badge(
    p: Painter,
    layout: &ChartLayout,
    center_x: f32,
    label: &str,
    bg: Hsla,
    fg: Hsla,
) -> Painter {
    let badge_w = ((label.len() as f32) * 6.8 + 14.0).clamp(64.0, 136.0);
    let badge_h = (layout.x_axis_height - 4.0).clamp(16.0, 22.0);
    let max_left = (layout.y_axis_left - badge_w - 2.0).max(2.0);
    let badge_x = (center_x - badge_w * 0.5).clamp(2.0, max_left);
    let badge_y = layout.x_axis_top + (layout.x_axis_height - badge_h) * 0.5;
    p.fill_color(bg)
        .begin_path()
        .round_rect(
            bounds(
                point(px(badge_x), px(badge_y)),
                size(px(badge_w), px(badge_h)),
            ),
            px(3.0),
        )
        .fill()
        .fill_color(fg)
        .font("600 11px Segoe UI")
        .font_variant_numeric(FontVariant(FontVariant::TABULAR_NUMS))
        .text_align(CanvasTextAlign::Center)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_text(
            label,
            badge_x + badge_w * 0.5,
            badge_y + badge_h * 0.5 + 0.5,
        )
}

/// Linear value-to-canvas-Y mapping for a chart pane (`max` at `top`, `min` at bottom).
#[derive(Debug, Clone, Copy, PartialEq)]
struct YMap {
    min: f64,
    max: f64,
    top: f32,
    height: f32,
}

impl YMap {
    fn y(&self, value: f64) -> f32 {
        price_to_y(value, self.min, self.max, self.top, self.height)
    }

    fn bottom(&self) -> f32 {
        self.top + self.height
    }
}

/// Extend a visible bar range by one bar on each side so overlay lines enter/exit the plot edges.
fn padded_range(range: &Range<usize>, len: usize) -> Range<usize> {
    let start = range.start.saturating_sub(1).min(len);
    let end = range.end.saturating_add(1).min(len).max(start);
    start..end
}

#[allow(clippy::too_many_arguments)]
fn draw_series_line(
    mut p: Painter,
    series: &[Option<f64>],
    range: Range<usize>,
    viewport: &ChartViewport,
    plot_width: f32,
    map: YMap,
    stroke: Hsla,
    line_w: f32,
) -> Painter {
    let span = padded_range(&range, series.len());
    if span.is_empty() {
        return p;
    }
    p = p.stroke_color(stroke).line_width(line_w).begin_path();
    let mut pen_down = false;
    let mut any = false;
    for (idx, value) in series.iter().enumerate().take(span.end).skip(span.start) {
        match value.filter(|v| v.is_finite()) {
            Some(v) => {
                let x = viewport.bar_center_x(idx, plot_width);
                let y = map.y(v);
                p = if pen_down {
                    p.line_to(x, y)
                } else {
                    p.move_to(x, y)
                };
                pen_down = true;
                any = true;
            }
            None => pen_down = false,
        }
    }
    if any {
        p = p.stroke();
    }
    p
}

fn fill_band_segment(p: Painter, segment: &[(f32, f32, f32)], fill: Hsla) -> Painter {
    if segment.len() < 2 {
        return p;
    }
    let mut p = p
        .fill_color(fill)
        .begin_path()
        .move_to(segment[0].0, segment[0].1);
    for &(x, upper_y, _) in &segment[1..] {
        p = p.line_to(x, upper_y);
    }
    for &(x, _, lower_y) in segment.iter().rev() {
        p = p.line_to(x, lower_y);
    }
    p.close_path().fill()
}

fn draw_band_fill(
    mut p: Painter,
    boll: &BollSeries,
    range: Range<usize>,
    viewport: &ChartViewport,
    plot_width: f32,
    map: YMap,
    fill: Hsla,
) -> Painter {
    let len = boll.upper.len().min(boll.lower.len());
    let span = padded_range(&range, len);
    let mut segment: Vec<(f32, f32, f32)> = Vec::new();
    for (idx, (upper, lower)) in boll
        .upper
        .iter()
        .zip(boll.lower.iter())
        .enumerate()
        .take(span.end)
        .skip(span.start)
    {
        match (upper, lower) {
            (Some(up), Some(lo)) if up.is_finite() && lo.is_finite() => {
                segment.push((
                    viewport.bar_center_x(idx, plot_width),
                    map.y(*up),
                    map.y(*lo),
                ));
            }
            _ => {
                p = fill_band_segment(p, &segment, fill);
                segment.clear();
            }
        }
    }
    fill_band_segment(p, &segment, fill)
}

fn draw_sub_pane_separator(p: Painter, layout: &ChartLayout, theme: &KlineRenderTheme) -> Painter {
    let sep_y = (layout.sub_pane_top() - 1.0).round() + 0.5;
    p.stroke_color(theme.axis_border)
        .line_width(1.0_f32)
        .begin_path()
        .move_to(layout.plot_left, sep_y)
        .line_to(layout.y_axis_left, sep_y)
        .stroke()
}

fn clip_sub_pane(p: Painter, layout: &ChartLayout) -> Painter {
    p.save()
        .begin_path()
        .rect(bounds(
            point(px(layout.plot_left), px(layout.sub_pane_top())),
            size(px(layout.plot_width), px(layout.sub_pane_height())),
        ))
        .clip()
}

fn sub_pane_map(layout: &ChartLayout, min: f64, max: f64) -> YMap {
    YMap {
        min,
        max,
        top: layout.sub_pane_top() + 6.0,
        height: (layout.sub_pane_height() - 10.0).max(4.0),
    }
}

fn draw_sub_pane_title(
    p: Painter,
    layout: &ChartLayout,
    title: &str,
    theme: &KlineRenderTheme,
) -> Painter {
    p.fill_color(theme.axis_text)
        .font("500 10px Segoe UI")
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_text(title, layout.plot_left + 6.0, layout.sub_pane_top() + 9.0)
}

/// Symmetric-padded `(min, max)` value bounds for MACD DIF/DEA/histogram across `range`
/// (always including the zero line).
fn macd_bounds(macd: &MacdSeries, range: Range<usize>) -> Option<(f64, f64)> {
    let mut lo = 0.0_f64;
    let mut hi = 0.0_f64;
    let mut any = false;
    for idx in range {
        for v in [macd.dif.get(idx), macd.dea.get(idx), macd.hist.get(idx)]
            .into_iter()
            .flatten()
            .copied()
            .flatten()
        {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
                any = true;
            }
        }
    }
    if !any {
        return None;
    }
    let pad = (hi - lo).max(1e-12) * 0.1;
    Some((lo - pad, hi + pad))
}

#[allow(clippy::too_many_arguments)]
fn draw_macd_pane(
    mut p: Painter,
    macd: &MacdSeries,
    cfg: &MacdConfig,
    range: Range<usize>,
    viewport: &ChartViewport,
    layout: &ChartLayout,
    body_width: f32,
    theme: &KlineRenderTheme,
) -> Painter {
    p = draw_sub_pane_separator(p, layout, theme);
    p = clip_sub_pane(p, layout);
    if let Some((lo, hi)) = macd_bounds(macd, range.clone()) {
        let map = sub_pane_map(layout, lo, hi);
        let zero_y = map.y(0.0).round() + 0.5;
        p = p
            .stroke_color(theme.grid_line)
            .line_width(1.0_f32)
            .begin_path()
            .move_to(layout.plot_left, zero_y)
            .line_to(layout.y_axis_left, zero_y)
            .stroke();

        if cfg.hist.enabled {
            let hist_color = style_color(&cfg.hist);
            let bar_w = (body_width * 0.72 * cfg.hist.width_px().clamp(0.5, 3.0)).max(1.0);
            for (idx, value) in macd
                .hist
                .iter()
                .enumerate()
                .take(range.end)
                .skip(range.start)
            {
                let Some(h) = value.filter(|v| v.is_finite()) else {
                    continue;
                };
                let cx = viewport.bar_center_x(idx, layout.plot_width);
                let y = map.y(h);
                let (bar_top, bar_h) = if y < zero_y {
                    (y, zero_y - y)
                } else {
                    (zero_y, y - zero_y)
                };
                let bar_color = if h >= 0.0 {
                    hist_color.alpha(0.75)
                } else {
                    hist_color.alpha(0.35)
                };
                p = p.fill_color(bar_color).fill_rect(
                    cx - bar_w * 0.5,
                    bar_top,
                    bar_w,
                    bar_h.max(1.0),
                );
            }
        }
        for (series, style) in [(&macd.dif, &cfg.dif), (&macd.dea, &cfg.dea)] {
            if style.enabled {
                p = draw_series_line(
                    p,
                    series,
                    range.clone(),
                    viewport,
                    layout.plot_width,
                    map,
                    style_color(style),
                    style.width_px(),
                );
            }
        }
    }
    let (fast, slow, signal) = cfg.clamped_periods();
    p = draw_sub_pane_title(p, layout, &format!("MACD({fast},{slow},{signal})"), theme);
    p.restore()
}

#[allow(clippy::too_many_arguments)]
fn draw_rsi_pane(
    mut p: Painter,
    rsi: &[Option<f64>],
    cfg: &RsiConfig,
    range: Range<usize>,
    viewport: &ChartViewport,
    layout: &ChartLayout,
    theme: &KlineRenderTheme,
    palette: &IndicatorPalette,
) -> Painter {
    p = draw_sub_pane_separator(p, layout, theme);
    p = clip_sub_pane(p, layout);
    let (oversold, overbought) = cfg.clamped_bounds();
    let line_color = style_color(&cfg.line);
    let map = sub_pane_map(layout, 0.0, 100.0);
    let y_ob = map.y(f64::from(overbought));
    let y_os = map.y(f64::from(oversold));
    let guide_ob = y_ob.round() + 0.5;
    let guide_os = y_os.round() + 0.5;
    p = p
        .fill_color(line_color.alpha(palette.rsi_band_alpha))
        .fill_rect(
            layout.plot_left,
            y_ob,
            layout.plot_width,
            (y_os - y_ob).max(0.0),
        );
    p = p
        .save()
        .stroke_color(palette.rsi_guide)
        .line_width(1.0_f32)
        .line_dash(&[px(4.0), px(3.0)])
        .begin_path()
        .move_to(layout.plot_left, guide_ob)
        .line_to(layout.y_axis_left, guide_ob)
        .move_to(layout.plot_left, guide_os)
        .line_to(layout.y_axis_left, guide_os)
        .stroke()
        .restore();
    if cfg.line.enabled {
        p = draw_series_line(
            p,
            rsi,
            range,
            viewport,
            layout.plot_width,
            map,
            line_color,
            cfg.line.width_px(),
        );
    }
    p = draw_sub_pane_title(p, layout, &format!("RSI({})", cfg.clamped_period()), theme);
    p.restore()
}

fn draw_sub_pane_axis_labels(
    mut p: Painter,
    cache: &IndicatorCache,
    range: Range<usize>,
    layout: &ChartLayout,
    theme: &KlineRenderTheme,
) -> Painter {
    let label_x = layout.total_size.width.0 - 8.0;
    p = p
        .fill_color(theme.axis_text)
        .font("400 10px Segoe UI")
        .font_variant_numeric(FontVariant(FontVariant::TABULAR_NUMS))
        .text_align(CanvasTextAlign::Right)
        .text_baseline(CanvasTextBaseline::Middle);
    match layout.sub_indicator {
        SubIndicator::Macd => {
            if let Some((lo, hi)) = macd_bounds(&cache.macd, range) {
                let map = sub_pane_map(layout, lo, hi);
                p = p
                    .fill_text(&format_macd_value(Some(hi)), label_x, map.top + 4.0)
                    .fill_text(&format_macd_value(Some(lo)), label_x, map.bottom() - 4.0);
                let zero_y = map.y(0.0);
                if zero_y > map.top + 14.0 && zero_y < map.bottom() - 14.0 {
                    p = p.fill_text("0", label_x, zero_y);
                }
            }
        }
        SubIndicator::Rsi => {
            let (oversold, overbought) = cache.config.rsi.clamped_bounds();
            let map = sub_pane_map(layout, 0.0, 100.0);
            p = p
                .fill_text(
                    &overbought.to_string(),
                    label_x,
                    map.y(f64::from(overbought)),
                )
                .fill_text(&oversold.to_string(), label_x, map.y(f64::from(oversold)));
        }
        SubIndicator::Volume | SubIndicator::None => {}
    }
    p
}

fn stroke_with_style(
    p: Painter,
    stroke: Hsla,
    width: f32,
    dash: &[Points],
    path: impl FnOnce(Painter) -> Painter,
) -> Painter {
    let mut p = p.save().stroke_color(stroke).line_width(width.max(0.5));
    if !dash.is_empty() {
        p = p.line_dash(dash);
    }
    path(p.begin_path()).stroke().restore()
}

fn draw_trend_segment(
    p: Painter,
    start: (f32, f32),
    end: (f32, f32),
    stroke: Hsla,
    width: f32,
    dash: &[Points],
) -> Painter {
    stroke_with_style(p, stroke, width, dash, |p| {
        p.move_to(start.0, start.1).line_to(end.0, end.1)
    })
    .fill_color(stroke)
    .fill_rect(start.0 - 2.5, start.1 - 2.5, 5.0_f32, 5.0_f32)
    .fill_rect(end.0 - 2.5, end.1 - 2.5, 5.0_f32, 5.0_f32)
}

#[allow(clippy::too_many_arguments)]
fn draw_measure_box(
    p: Painter,
    start: (f32, f32),
    end: (f32, f32),
    stats: &MeasureStats,
    layout: &ChartLayout,
    theme: &KlineRenderTheme,
    stroke: Option<(Hsla, f32, &[Points])>,
    dashed_preview: bool,
) -> Painter {
    let accent = if stats.is_positive {
        theme.up_color
    } else {
        theme.down_color
    };
    let (edge, edge_w, dash): (Hsla, f32, &[Points]) = match stroke {
        Some(s) => s,
        None => (
            accent.alpha(0.75),
            1.0,
            if dashed_preview {
                &[Points(4.0), Points(3.0)]
            } else {
                &[]
            },
        ),
    };
    let left = start.0.min(end.0);
    let right = start.0.max(end.0).max(left + 1.0);
    let top = start.1.min(end.1);
    let bottom = start.1.max(end.1).max(top + 1.0);
    let mid_x = (left + right) * 0.5;

    let opacity = if stroke.is_some() { edge.a } else { 1.0 };
    let mut p = p
        .fill_color(edge.opacity(0.12))
        .fill_rect(left, top, right - left, bottom - top);
    p = stroke_with_style(p, edge, edge_w, dash, |p| {
        p.rect(bounds(
            point(px(left), px(top)),
            size(px(right - left), px(bottom - top)),
        ))
        .move_to(mid_x, start.1)
        .line_to(mid_x, end.1)
    });

    // Arrow head pointing from start price toward end price.
    let dir = if end.1 < start.1 { -1.0_f32 } else { 1.0_f32 };
    p = p
        .fill_color(accent.opacity(opacity))
        .begin_path()
        .move_to(mid_x, end.1)
        .line_to(mid_x - 4.0, end.1 - dir * 6.0)
        .line_to(mid_x + 4.0, end.1 - dir * 6.0)
        .close_path()
        .fill();

    // Floating callout pill: price delta, % change, bar count, and elapsed duration.
    let label = format_measure_label(stats);
    let pill_w = (label.chars().count() as f32 * 6.4 + 16.0).max(40.0);
    let pill_h = 20.0_f32;
    let min_left = layout.plot_left + 2.0;
    let max_left = (layout.y_axis_left - pill_w - 2.0).max(min_left);
    let pill_x = (mid_x - pill_w * 0.5).clamp(min_left, max_left);
    let preferred_y = if stats.is_positive {
        top - pill_h - 4.0
    } else {
        bottom + 4.0
    };
    let min_top = layout.plot_top + 2.0;
    let max_top = (layout.plot_bottom() - pill_h - 2.0).max(min_top);
    let pill_y = preferred_y.clamp(min_top, max_top);
    p.fill_color(accent.opacity(opacity))
        .begin_path()
        .round_rect(
            bounds(point(px(pill_x), px(pill_y)), size(px(pill_w), px(pill_h))),
            px(4.0),
        )
        .fill()
        .fill_color(theme.badge_text_on_accent)
        .font("600 11px Segoe UI")
        .font_variant_numeric(FontVariant(FontVariant::TABULAR_NUMS))
        .text_align(CanvasTextAlign::Center)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_text(&label, pill_x + pill_w * 0.5, pill_y + pill_h * 0.5 + 0.5)
}

/// Crisp circular selection anchor handle (canvas background fill + accent ring).
fn draw_anchor_handle(
    p: Painter,
    at: (f32, f32),
    accent: Hsla,
    theme: &KlineRenderTheme,
) -> Painter {
    let r = 5.0_f32;
    p.fill_color(theme.background)
        .begin_path()
        .round_rect(
            bounds(
                point(px(at.0 - r), px(at.1 - r)),
                size(px(r * 2.0), px(r * 2.0)),
            ),
            px(r),
        )
        .fill()
        .save()
        .stroke_color(accent)
        .line_width(2.0_f32)
        .begin_path()
        .round_rect(
            bounds(
                point(px(at.0 - r), px(at.1 - r)),
                size(px(r * 2.0), px(r * 2.0)),
            ),
            px(r),
        )
        .stroke()
        .restore()
}

/// Subtle lock badge drawn beside a selected locked drawing.
fn draw_lock_badge(p: Painter, at: (f32, f32), accent: Hsla, theme: &KlineRenderTheme) -> Painter {
    let (w, h) = (34.0_f32, 16.0_f32);
    p.fill_color(accent.alpha(0.9))
        .begin_path()
        .round_rect(
            bounds(point(px(at.0), px(at.1 - h - 4.0)), size(px(w), px(h))),
            px(3.0),
        )
        .fill()
        .fill_color(theme.badge_text_on_accent)
        .font("600 10px Segoe UI")
        .text_align(CanvasTextAlign::Center)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_text("已锁", at.0 + w * 0.5, at.1 - h * 0.5 - 3.5)
}

#[allow(clippy::too_many_arguments)]
fn draw_chart_drawings(
    mut p: Painter,
    drawings: &[ChartDrawing],
    selected_id: Option<&str>,
    candles: &[Candle],
    timeframe: Timeframe,
    viewport: &ChartViewport,
    layout: &ChartLayout,
    map: YMap,
    theme: &KlineRenderTheme,
) -> Painter {
    let bounds_pair = (map.min, map.max);
    for drawing in drawings {
        let style = drawing.style();
        let stroke = drawing_stroke_color(style);
        let width = style.line_width;
        let dash = line_dash_pattern(style.line_style);
        let selected = selected_id == Some(drawing.id());
        let Some(shape) =
            drawing_screen_shape(drawing, candles, timeframe, layout, viewport, bounds_pair)
        else {
            continue;
        };
        match (drawing, shape) {
            (ChartDrawing::HorizontalLine { label, .. }, DrawingScreenShape::Horizontal { y }) => {
                if y < layout.plot_top || y > layout.plot_bottom() {
                    continue;
                }
                let line_y = y.round() + 0.5;
                p = stroke_with_style(p, stroke, width, dash, |p| {
                    p.move_to(layout.plot_left, line_y)
                        .line_to(layout.y_axis_left, line_y)
                });
                if let Some(text) = label.as_deref().filter(|s| !s.trim().is_empty()) {
                    p = p
                        .fill_color(stroke)
                        .font("500 11px Segoe UI")
                        .text_align(CanvasTextAlign::Left)
                        .text_baseline(CanvasTextBaseline::Bottom)
                        .fill_text(text, layout.plot_left + 6.0, line_y - 3.0);
                }
                if selected {
                    let mid = layout.plot_left + layout.plot_width * 0.5;
                    p = draw_anchor_handle(p, (layout.plot_left + 12.0, line_y), stroke, theme);
                    p = draw_anchor_handle(p, (mid, line_y), stroke, theme);
                    if style.locked {
                        p = draw_lock_badge(p, (mid + 10.0, line_y), stroke, theme);
                    }
                }
            }
            (ChartDrawing::TrendLine { .. }, DrawingScreenShape::Segment { start, end }) => {
                p = draw_trend_segment(p, start, end, stroke, width, dash);
                if selected {
                    p = draw_anchor_handle(p, start, stroke, theme);
                    p = draw_anchor_handle(p, end, stroke, theme);
                    if style.locked {
                        p = draw_lock_badge(p, (end.0 + 8.0, end.1), stroke, theme);
                    }
                }
            }
            (
                ChartDrawing::MeasureRange {
                    start_time_ms,
                    start_price,
                    end_time_ms,
                    end_price,
                    ..
                },
                DrawingScreenShape::Box { start, end },
            ) => {
                let stats = compute_measure_stats(
                    candles,
                    timeframe,
                    *start_time_ms,
                    *start_price,
                    *end_time_ms,
                    *end_price,
                );
                p = draw_measure_box(
                    p,
                    start,
                    end,
                    &stats,
                    layout,
                    theme,
                    Some((stroke, width, dash)),
                    false,
                );
                if selected {
                    p = draw_anchor_handle(p, start, stroke, theme);
                    p = draw_anchor_handle(p, end, stroke, theme);
                    if style.locked {
                        p = draw_lock_badge(p, (end.0 + 8.0, end.1), stroke, theme);
                    }
                }
            }
            _ => {}
        }
    }
    p
}

#[allow(clippy::too_many_arguments)]
fn draw_drawing_preview(
    p: Painter,
    preview: &DrawingPreview,
    candles: &[Candle],
    timeframe: Timeframe,
    viewport: &ChartViewport,
    layout: &ChartLayout,
    map: YMap,
    theme: &KlineRenderTheme,
) -> Painter {
    let pw = layout.plot_width;
    let (Some(x1), Some(x2)) = (
        time_ms_to_screen_x(candles, timeframe, preview.start.time_ms, viewport, pw),
        time_ms_to_screen_x(candles, timeframe, preview.current.time_ms, viewport, pw),
    ) else {
        return p;
    };
    let accent = hex_to_hsla(DEFAULT_DRAWING_COLOR, default_drawing_color());
    let start = (x1, map.y(preview.start.price));
    let end = (x2, map.y(preview.current.price));
    let preview_dash = [px(5.0), px(4.0)];
    match preview.tool {
        DrawingTool::TrendLine => draw_trend_segment(p, start, end, accent, 1.5, &preview_dash),
        DrawingTool::MeasureRange => {
            let stats = compute_measure_stats(
                candles,
                timeframe,
                preview.start.time_ms,
                preview.start.price,
                preview.current.time_ms,
                preview.current.price,
            );
            draw_measure_box(p, start, end, &stats, layout, theme, None, true)
        }
        DrawingTool::HorizontalLine => {
            let line_y = end.1.round() + 0.5;
            stroke_with_style(p, accent, 1.0, &preview_dash, |p| {
                p.move_to(layout.plot_left, line_y)
                    .line_to(layout.y_axis_left, line_y)
            })
        }
        DrawingTool::Cursor => p,
    }
}

fn draw_hline_price_tags(
    mut p: Painter,
    drawings: &[ChartDrawing],
    layout: &ChartLayout,
    map: YMap,
    theme: &KlineRenderTheme,
) -> Painter {
    for drawing in drawings {
        let ChartDrawing::HorizontalLine { price, style, .. } = drawing else {
            continue;
        };
        if !price.is_finite() {
            continue;
        }
        let y = map.y(*price);
        if y < layout.plot_top || y > layout.plot_bottom() {
            continue;
        }
        p = draw_y_axis_badge(
            p,
            layout,
            y.clamp(layout.plot_top + 10.0, layout.plot_bottom() - 10.0),
            &format_price(*price),
            drawing_stroke_color(style),
            theme.badge_text_on_accent,
        );
    }
    p
}
