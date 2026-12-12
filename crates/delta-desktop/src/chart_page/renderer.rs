//! Pure `Painter` K-line candlestick chart renderer for live `canvas(...)` views and
//! Direct2D offscreen `Painter::render(...)` visual verification.

use delta_app::market_data::{Candle, Timeframe};
use nsh_core::canvas::{CanvasNode, CanvasTextAlign, CanvasTextBaseline};
use nsh_core::prelude::*;
use nsh_core::FontVariant;
use nsh_longbridge::theme::{semantic, Theme};

use crate::chart_page::viewport::{
    format_crosshair_timestamp, nice_price_ticks, price_to_y, time_ticks, visible_high_low,
    y_to_price, ChartLayout, ChartViewport,
};
use crate::settings::{CandleColorScheme, ChartDisplayPrefs};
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

/// Build a pure [`Painter`] drawing the full interactive K-line candlestick chart.
///
/// Works identically in live `canvas(move || ...)` closures and Direct2D offscreen
/// `Painter::render(...)` tests.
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

    let Some(layout) = ChartLayout::compute(canvas_size, prefs.show_volume) else {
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
    let (min_price, max_price) = viewport.price_bounds(candles);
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
    if prefs.show_volume && layout.volume_height > 4.0 {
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

    // 4. Candlesticks (sharp 1px wicks + crisp OHLC bodies, clipped to price pane).
    p = p
        .save()
        .begin_path()
        .rect(bounds(
            point(px(layout.plot_left), px(layout.plot_top)),
            size(px(layout.plot_width), px(layout.plot_height)),
        ))
        .clip();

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
    let node_label = format!(
        "K线图 {dataset_label} · {} · 区间 {}..{} · 共 {} 根{hovered_desc}",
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
