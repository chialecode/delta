//! Interactive pure-Rust K-line candlestick chart page (`ChartPage`) and page-scoped
//! right-sidebar tools (`ChartRightTool`: `ChartOverview` & `ChartDisplay`).

pub mod drawings;
pub mod header;
pub mod indicators;
pub mod renderer;
pub mod viewport;
pub mod watchlist;

#[cfg(test)]
mod tests;

use delta_app::market_data::{Candle, ChartDrawing, DatasetKey, Timeframe};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, separator, switch,
    theme::{semantic, theme},
    BadgeVariant, ButtonVariant, PressEvent as LbPressEvent, Size as UiSize,
};

use crate::chart_page::drawings::{
    handle_drawing_click, load_dataset_drawings, save_dataset_drawings, screen_point_to_anchor,
    DrawingAnchor, DrawingClickOutcome, DrawingPreview, DrawingTool,
};
use crate::chart_page::header::{
    apply_sub_indicator, chart_empty_state, chart_indicator_readout,
    chart_missing_timeframe_banner, chart_ohlcv_bar, chart_sub_indicator_bar, chart_toolbar,
    chart_tools_row, chart_update_status_banner, market_type_zh_label, timeframe_zh_label,
};
use crate::chart_page::indicators::{IndicatorCache, IndicatorReadout};
pub use crate::chart_page::renderer::{
    build_kline_painter, build_kline_painter_with_overlays, ChartOverlays, KlineRenderTheme,
};
pub use crate::chart_page::viewport::{
    nice_price_ticks, price_to_y, time_ticks, visible_high_low, y_to_price, ChartLayout,
    ChartViewport, Y_AXIS_WIDTH,
};
use crate::chart_page::watchlist::{chart_watchlist, WatchlistMarketFilter};
use crate::settings::{
    ActivePage, CandleColorScheme, RightSidebarTool, ShellLayoutConfig, SubIndicator,
};
use crate::state::{
    format_bytes, format_price, format_utc_timestamp, format_volume, ChartReadoutSnapshot,
    DownloadOutcome, WorkspaceState,
};

const DEFAULT_CANVAS_WIDTH: f32 = 960.0;
const DEFAULT_CANVAS_HEIGHT: f32 = 520.0;

/// Props for [`ChartRightTool`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct ChartRightToolProps {
    #[prop(default)]
    pub tool: Prop<RightSidebarTool>,
}

/// Bar index whose values feed the live readouts: the hovered bar, else the latest bar.
fn readout_bar_index(
    candles: &[Candle],
    viewport: &ChartViewport,
    hover_pos: Option<Point<Points>>,
    canvas_size: Size<Points>,
    sub_indicator: SubIndicator,
) -> Option<usize> {
    if candles.is_empty() {
        return None;
    }
    let hovered = hover_pos.and_then(|pt| {
        let lay = ChartLayout::compute_for_sub_indicator(canvas_size, sub_indicator)?;
        if lay.contains_chart_point(pt.x.0, pt.y.0) {
            viewport.x_to_bar_index(pt.x.0, lay.plot_width, candles.len())
        } else {
            None
        }
    });
    Some(hovered.unwrap_or(candles.len() - 1))
}

fn compute_readout_snapshot(
    key: &DatasetKey,
    candles: &[Candle],
    viewport: &ChartViewport,
    hover_pos: Option<Point<Points>>,
    canvas_size: Size<Points>,
    sub_indicator: SubIndicator,
) -> Option<ChartReadoutSnapshot> {
    if candles.is_empty() {
        return None;
    }

    let layout = ChartLayout::compute_for_sub_indicator(canvas_size, sub_indicator);
    let hovered_idx = hover_pos.and_then(|pt| {
        let lay = layout?;
        if lay.contains_chart_point(pt.x.0, pt.y.0) {
            viewport.x_to_bar_index(pt.x.0, lay.plot_width, candles.len())
        } else {
            None
        }
    });

    let (idx, is_hovered) = match hovered_idx {
        Some(i) => (i, true),
        None => (candles.len() - 1, false),
    };
    let candle = candles[idx];
    let visible = viewport.visible_slice(candles.len());
    let visible_count = visible.len();
    let (_, period_high, _, period_low) =
        visible_high_low(candles, visible).unwrap_or((idx, candle.high, idx, candle.low));

    let change_pct = if candle.open > 0.0 && candle.open.is_finite() {
        ((candle.close - candle.open) / candle.open) * 100.0
    } else {
        0.0
    };
    let amplitude_pct = if candle.open > 0.0 && candle.open.is_finite() {
        ((candle.high - candle.low) / candle.open) * 100.0
    } else {
        0.0
    };

    Some(ChartReadoutSnapshot {
        key: key.clone(),
        open: candle.open,
        high: candle.high,
        low: candle.low,
        close: candle.close,
        volume: candle.volume,
        change_pct,
        amplitude_pct,
        period_high,
        period_low,
        visible_count,
        total_count: candles.len(),
        time_ms: candle.open_time_ms,
        is_hovered,
    })
}

/// Main Chart page: top toolbar, OHLCV live readout strip, and interactive pure-Rust K-line canvas.
#[component]
pub fn ChartPage() -> impl IntoElement {
    let state = use_context::<WorkspaceState>().unwrap_or_else(|| {
        let fallback = WorkspaceState::new("DELTA", None, ShellLayoutConfig::default());
        provide_context(fallback);
        fallback
    });
    let t = theme();

    let candles: Signal<Vec<Candle>> = signal(Vec::new());
    let loaded_key: Signal<Option<DatasetKey>> = signal(None);
    let load_error: Signal<Option<String>> = signal(None);
    let viewport: Signal<ChartViewport> = signal(ChartViewport::default());
    let canvas_size: Signal<Size<Points>> =
        signal(size(px(DEFAULT_CANVAS_WIDTH), px(DEFAULT_CANVAS_HEIGHT)));
    let hover_pos: Signal<Option<Point<Points>>> = signal(None);
    let drag_start_idx: Signal<Option<f64>> = signal(None);
    let missing_tf_notice: Signal<Option<Timeframe>> = signal(None);
    let indicator_cache: Signal<IndicatorCache> = signal(IndicatorCache::default());
    let indicator_readout: Signal<Option<IndicatorReadout>> = signal(None);
    let drawings: Signal<Vec<ChartDrawing>> = signal(Vec::new());
    let active_tool: Signal<DrawingTool> = signal(DrawingTool::Cursor);
    let pending_anchor: Signal<Option<DrawingAnchor>> = signal(None);
    let pending_update: Signal<Option<DatasetKey>> = signal(None);
    let update_status: Signal<Option<Result<String, String>>> = signal(None);
    let watchlist_query: Signal<String> = signal(String::new());
    let watchlist_filter: Signal<WatchlistMarketFilter> = signal(WatchlistMarketFilter::All);
    let gesture_active: Signal<bool> = signal(false);
    let gesture_placed: Signal<bool> = signal(false);

    on_key("escape", move |_| {
        if pending_anchor.get_untracked().is_some() {
            pending_anchor.set(None);
        } else if active_tool.get_untracked() != DrawingTool::Cursor {
            active_tool.set(DrawingTool::Cursor);
        } else if state.right_sidebar_open.get_untracked() {
            state.close_right_sidebar();
        }
    });

    // Reload candles, indicators, and drawings from local `MarketDataStore` whenever dataset
    // selection or disk revision changes.
    effect(move || {
        let key = state.selected_dataset.get();
        let _rev = state.datasets_revision.get();
        let prev_key = loaded_key.get_untracked();
        let switched_dataset = prev_key != key;

        let reset_empty = move |next_key: Option<DatasetKey>, error: Option<String>| {
            candles.set(Vec::new());
            indicator_cache.set(IndicatorCache::default());
            load_error.set(error);
            loaded_key.set(next_key);
            viewport.set(ChartViewport::fit_latest(0));
            hover_pos.set(None);
        };

        if switched_dataset {
            pending_anchor.set(None);
            if pending_update.get_untracked().is_none() {
                update_status.set(None);
            }
            let loaded_drawings = match key {
                Some(ref k) => load_dataset_drawings(state, k).unwrap_or_else(|err| {
                    update_status.set(Some(Err(format!("读取画线失败：{err}"))));
                    Vec::new()
                }),
                None => Vec::new(),
            };
            drawings.set(loaded_drawings);
        }

        match key {
            Some(ref k) => {
                let Some(svc) = state.market_service() else {
                    reset_empty(Some(k.clone()), None);
                    return;
                };
                match svc.store().load_candles(k, None, None) {
                    Ok(loaded) => {
                        let prev_count = candles.with_untracked(|list| list.len());
                        let count = loaded.len();
                        indicator_cache.set(IndicatorCache::compute(&loaded));
                        candles.set(loaded);
                        load_error.set(None);
                        loaded_key.set(Some(k.clone()));
                        if switched_dataset || prev_count == 0 {
                            viewport.set(ChartViewport::fit_latest(count));
                            hover_pos.set(None);
                            missing_tf_notice.set(None);
                        } else {
                            viewport.update(|vp| vp.clamp(count));
                        }
                    }
                    Err(err) => {
                        reset_empty(Some(k.clone()), Some(format!("读取本地 K 线失败: {err}")));
                    }
                }
            }
            None => {
                reset_empty(None, None);
                missing_tf_notice.set(None);
            }
        }
    });

    // Surface terminal outcomes for incremental updates initiated from ChartPage so the banner
    // transitions cleanly out of "正在增量更新…" on completion, cancellation, or failure.
    effect(move || {
        let outcome = state.last_download_outcome.get();
        let expected_key = pending_update.get();
        let (Some(expected_key), Some(outcome)) = (expected_key, outcome) else {
            return;
        };
        match outcome {
            DownloadOutcome::Success { summary, .. } if summary.key == expected_key => {
                update_status.set(Some(Ok(format!(
                    "已增量更新 {} {}（当前共 {} 根 K 线）",
                    summary.key.symbol,
                    summary.key.timeframe.as_str(),
                    summary.candle_count
                ))));
                pending_update.set(None);
            }
            DownloadOutcome::Failed {
                key, code, message, ..
            } if key == expected_key => {
                update_status.set(Some(Err(format!("增量更新失败（{code}）：{message}"))));
                pending_update.set(None);
            }
            DownloadOutcome::Cancelled { key, .. } if key == expected_key => {
                update_status.set(Some(Err(format!(
                    "已取消增量更新 {} {}",
                    key.symbol,
                    key.timeframe.as_str()
                ))));
                pending_update.set(None);
            }
            _ => {}
        }
    });

    // Keep shared `WorkspaceState::chart_readout` and the indicator readout line synchronized.
    effect(move || {
        let key = loaded_key.get();
        let vp = viewport.get();
        let hover = hover_pos.get();
        let sz = canvas_size.get();
        let sub = state.chart_display.get().effective_sub_indicator();
        let next = candles.with(|list| {
            key.as_ref()
                .and_then(|k| compute_readout_snapshot(k, list, &vp, hover, sz, sub))
        });
        if state.chart_readout.get_untracked() != next {
            state.chart_readout.set(next);
        }
        let next_indicators = candles.with(|list| {
            let idx = readout_bar_index(list, &vp, hover, sz, sub)?;
            Some(indicator_cache.with(|cache| cache.readout_at(list, idx)))
        });
        if indicator_readout.get_untracked() != next_indicators {
            indicator_readout.set(next_indicators);
        }
    });

    let plot_width_now = move || -> f32 {
        let sz = canvas_size.get_untracked();
        let sub = state
            .chart_display
            .get_untracked()
            .effective_sub_indicator();
        ChartLayout::compute_for_sub_indicator(sz, sub)
            .map(|l| l.plot_width)
            .unwrap_or_else(|| (sz.width.0 - Y_AXIS_WIDTH).max(1.0))
    };

    let on_zoom_in = move || {
        let total = candles.with_untracked(|list| list.len());
        if total == 0 {
            return;
        }
        let pw = plot_width_now();
        viewport.update(|vp| vp.zoom_at_x(0.80, pw * 0.5, pw, total));
    };

    let on_zoom_out = move || {
        let total = candles.with_untracked(|list| list.len());
        if total == 0 {
            return;
        }
        let pw = plot_width_now();
        viewport.update(|vp| vp.zoom_at_x(1.25, pw * 0.5, pw, total));
    };

    let on_reset_view = move || {
        let total = candles.with_untracked(|list| list.len());
        viewport.set(ChartViewport::fit_latest(total));
        hover_pos.set(None);
    };

    let on_incremental_update = move || {
        let Some(key) = state.selected_dataset.get_untracked() else {
            return;
        };
        match state.start_incremental_update(key.clone()) {
            Ok(()) => {
                update_status.set(Some(Ok(format!(
                    "正在增量更新 {} {} 至最新 K 线…",
                    key.symbol,
                    key.timeframe.display_label()
                ))));
                pending_update.set(Some(key));
            }
            Err(msg) => update_status.set(Some(Err(format!("增量更新失败：{msg}")))),
        }
    };

    let persist_drawings = move || {
        let Some(key) = loaded_key.get_untracked() else {
            return;
        };
        let result = drawings.with_untracked(|list| save_dataset_drawings(state, &key, list));
        if let Err(err) = result {
            update_status.set(Some(Err(format!("保存画线失败：{err}"))));
        }
    };

    let on_undo_drawing = move || {
        if pending_anchor.get_untracked().is_some() {
            pending_anchor.set(None);
            return;
        }
        let mut changed = false;
        drawings.update(|list| changed = list.pop().is_some());
        if changed {
            persist_drawings();
        }
    };

    let on_clear_drawings = move || {
        pending_anchor.set(None);
        if drawings.with_untracked(|list| list.is_empty()) {
            return;
        }
        drawings.set(Vec::new());
        persist_drawings();
    };

    // Convert a canvas-local pointer into a data-space anchor using the exact Y scaling the
    // renderer uses (including Bollinger-expanded bounds).
    let anchor_at = move |pt: Point<Points>| -> Option<DrawingAnchor> {
        let prefs = state.chart_display.get_untracked();
        let layout = ChartLayout::compute_for_sub_indicator(
            canvas_size.get_untracked(),
            prefs.effective_sub_indicator(),
        )?;
        let vp = viewport.get_untracked();
        let tf = loaded_key.get_untracked()?.timeframe;
        candles.with_untracked(|list| {
            indicator_cache.with_untracked(|cache| {
                let (lo, hi) = vp.effective_price_bounds(list, &prefs, Some(cache));
                screen_point_to_anchor(pt, list, tf, &vp, &layout, lo, hi)
            })
        })
    };

    let place_drawing_at = move |pt: Point<Points>| {
        let tool = active_tool.get_untracked();
        if tool == DrawingTool::Cursor {
            return;
        }
        let Some(anchor) = anchor_at(pt) else {
            return;
        };
        match handle_drawing_click(tool, pending_anchor.get_untracked(), anchor) {
            DrawingClickOutcome::Noop => {}
            DrawingClickOutcome::AnchorStarted(start) => pending_anchor.set(Some(start)),
            DrawingClickOutcome::DrawingAdded(drawing) => {
                pending_anchor.set(None);
                drawings.update(|list| list.push(drawing));
                persist_drawings();
            }
        }
    };

    let toolbar = chart_toolbar(
        state,
        missing_tf_notice,
        on_zoom_in,
        on_zoom_out,
        on_reset_view,
        on_incremental_update,
    );
    let missing_banner = chart_missing_timeframe_banner(state, missing_tf_notice);
    let ohlcv_bar = chart_ohlcv_bar(state);

    let canvas_area = dynamic(move || {
        let has_data = candles.with(|list| !list.is_empty());
        if !has_data {
            return chart_empty_state(state, load_error).into_element();
        }

        let kline_canvas = canvas(move || {
            let sz = canvas_size.get();
            let vp = viewport.get();
            let hover = hover_pos.get();
            let prefs = state.chart_display.get();
            let render_theme = KlineRenderTheme::resolve(&t, &prefs);
            let key = loaded_key.get();
            let (tf, label) = match key {
                Some(ref k) => (
                    k.timeframe,
                    format!("{} {}", k.symbol, market_type_zh_label(k.market_type)),
                ),
                None => (Timeframe::M15, "未选中".to_string()),
            };
            let tool = active_tool.get();
            let pending = pending_anchor.get();
            candles.with(|list| {
                indicator_cache.with(|cache| {
                    drawings.with(|drawing_list| {
                        let preview = live_drawing_preview(
                            tool, pending, hover, sz, list, tf, &vp, &prefs, cache,
                        );
                        let overlays = ChartOverlays {
                            indicators: Some(cache),
                            drawings: drawing_list,
                            preview,
                        };
                        build_kline_painter_with_overlays(
                            sz,
                            list,
                            tf,
                            &vp,
                            hover,
                            &prefs,
                            &render_theme,
                            &label,
                            &overlays,
                        )
                    })
                })
            })
        })
        .w_full()
        .h_full();

        view()
            .test_id("chart-canvas-container")
            .flex()
            .flex_1()
            .w_full()
            .h_full()
            .min_h(px(160.0))
            .relative()
            .cursor(Cursor::Crosshair)
            .select_none()
            .focusable(true)
            .capture_keys(KeyCapture::All)
            .on_layout(move |bounds: &Bounds<Points>| {
                if bounds.size.width.0 > 0.0 && bounds.size.height.0 > 0.0 {
                    canvas_size.set(bounds.size);
                }
            })
            .on_mouse_move(move |e: &MouseEvent| {
                if drag_start_idx.get_untracked().is_none() {
                    hover_pos.set(Some(e.position));
                }
            })
            .on_mouse_leave(move |_e: &MouseEvent| {
                hover_pos.set(None);
            })
            .on_press(move |e: &nsh_core::PressEvent| {
                if active_tool.get_untracked() == DrawingTool::Cursor {
                    return;
                }
                // Place at most once per pointer gesture, whichever of press / responder
                // release the platform delivers first.
                if gesture_active.get_untracked() {
                    if !gesture_placed.get_untracked() {
                        gesture_placed.set(true);
                        place_drawing_at(e.position);
                    }
                } else if gesture_placed.get_untracked() {
                    gesture_placed.set(false);
                } else {
                    place_drawing_at(e.position);
                }
            })
            .claim_touches(TouchClaim::on_start())
            .on_responder_grant(move |_e: &ResponderEvent| {
                gesture_active.set(true);
                gesture_placed.set(false);
                if active_tool.get_untracked() != DrawingTool::Cursor {
                    return;
                }
                drag_start_idx.set(Some(viewport.get_untracked().start_idx));
                hover_pos.set(None);
            })
            .on_responder_move(move |e: &ResponderEvent| {
                let Some(origin_start) = drag_start_idx.get_untracked() else {
                    return;
                };
                let total = candles.with_untracked(|list| list.len());
                if total == 0 {
                    return;
                }
                let pw = plot_width_now();
                viewport.update(|vp| {
                    vp.start_idx = origin_start;
                    vp.pan_by_pixels(e.gesture.delta.x.0, pw, total);
                });
            })
            .on_responder_release(move |e: &ResponderEvent| {
                drag_start_idx.set(None);
                gesture_active.set(false);
                if active_tool.get_untracked() == DrawingTool::Cursor {
                    return;
                }
                if gesture_placed.get_untracked() {
                    gesture_placed.set(false);
                    return;
                }
                let delta = e.gesture.delta;
                if delta.x.0.abs() <= 4.0 && delta.y.0.abs() <= 4.0 {
                    gesture_placed.set(true);
                    place_drawing_at(e.location);
                }
            })
            .on_responder_terminate(move |_e: &ResponderEvent| {
                drag_start_idx.set(None);
                gesture_active.set(false);
            })
            .on_wheel(move |e: &WheelEvent| {
                let total = candles.with_untracked(|list| list.len());
                if total == 0 {
                    return;
                }
                let pw = plot_width_now();
                let (dx, dy) = match e.delta {
                    WheelDelta::Lines(p) => (p.x * 16.0, p.y * 16.0),
                    WheelDelta::Points(p) => (p.x.0, p.y.0),
                };
                if dx.abs() > dy.abs() && dx.abs() > 0.01 {
                    viewport.update(|vp| vp.pan_by_pixels(-dx, pw, total));
                } else if dy.abs() > 0.01 {
                    let factor = 1.0025_f64.powf(dy as f64).clamp(0.68, 1.45);
                    viewport.update(|vp| vp.zoom_at_x(factor, e.position.x.0, pw, total));
                }
            })
            .on_key_down(move |e: &KeyEvent| {
                let total = candles.with_untracked(|list| list.len());
                if total == 0 {
                    return;
                }
                let pw = plot_width_now();
                match e.key.as_str() {
                    "ArrowLeft" => {
                        viewport.update(|vp| {
                            let step = (vp.visible_bars * 0.12).max(2.0);
                            vp.start_idx -= step;
                            vp.clamp(total);
                        });
                    }
                    "ArrowRight" => {
                        viewport.update(|vp| {
                            let step = (vp.visible_bars * 0.12).max(2.0);
                            vp.start_idx += step;
                            vp.clamp(total);
                        });
                    }
                    "+" | "=" => {
                        viewport.update(|vp| vp.zoom_at_x(0.82, pw * 0.5, pw, total));
                    }
                    "-" | "_" => {
                        viewport.update(|vp| vp.zoom_at_x(1.22, pw * 0.5, pw, total));
                    }
                    "0" | "Home" => {
                        viewport.set(ChartViewport::fit_latest(total));
                    }
                    _ => {}
                }
            })
            .child(kline_canvas)
            .into_element()
    });

    let tools_row = chart_tools_row(
        state,
        active_tool,
        pending_anchor,
        drawings,
        on_undo_drawing,
        on_clear_drawings,
    );
    let update_banner = chart_update_status_banner(update_status);
    let readout_line = chart_indicator_readout(state, indicator_readout);
    let sub_bar = chart_sub_indicator_bar(state);

    let main_column = view()
        .test_id("chart-main-column")
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(toolbar)
        .child(missing_banner)
        .child(update_banner)
        .child(tools_row)
        .child(ohlcv_bar)
        .child(readout_line)
        .child(canvas_area)
        .child(sub_bar);

    view()
        .test_id("delta-chart-page")
        .flex()
        .flex_row()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .child(when(
            move || state.chart_display.get().show_watchlist,
            move || {
                chart_watchlist(
                    state,
                    watchlist_query,
                    watchlist_filter,
                    on_incremental_update,
                )
            },
        ))
        .child(main_column)
}

/// Live rubber-band preview for the active drawing tool under the hovered pointer.
#[allow(clippy::too_many_arguments)]
fn live_drawing_preview(
    tool: DrawingTool,
    pending: Option<DrawingAnchor>,
    hover: Option<Point<Points>>,
    canvas_size: Size<Points>,
    candles: &[Candle],
    timeframe: Timeframe,
    viewport: &ChartViewport,
    prefs: &crate::settings::ChartDisplayPrefs,
    cache: &IndicatorCache,
) -> Option<DrawingPreview> {
    if tool == DrawingTool::Cursor {
        return None;
    }
    let pt = hover?;
    let layout =
        ChartLayout::compute_for_sub_indicator(canvas_size, prefs.effective_sub_indicator())?;
    let (lo, hi) = viewport.effective_price_bounds(candles, prefs, Some(cache));
    let current = screen_point_to_anchor(pt, candles, timeframe, viewport, &layout, lo, hi)?;
    match (tool, pending) {
        (DrawingTool::HorizontalLine, _) => Some(DrawingPreview {
            tool,
            start: current,
            current,
        }),
        (DrawingTool::TrendLine | DrawingTool::MeasureRange, Some(start)) => Some(DrawingPreview {
            tool,
            start,
            current,
        }),
        _ => None,
    }
}

/// Page-scoped right-sidebar tool content for the Chart page (`ChartOverview`, `ChartDisplay`).
#[component]
pub fn ChartRightTool(props: ChartRightToolProps) -> impl IntoElement {
    let state = use_context::<WorkspaceState>().unwrap_or_else(|| {
        let fallback = WorkspaceState::new("DELTA", None, ShellLayoutConfig::default());
        provide_context(fallback);
        fallback
    });
    let tool = props.tool;

    view()
        .test_id("delta-chart-right-tool")
        .flex()
        .flex_col()
        .w_full()
        .child(dynamic(move || match tool.get() {
            RightSidebarTool::ChartDisplay => chart_display_panel(state).into_element(),
            _ => chart_overview_panel(state).into_element(),
        }))
}

fn chart_overview_panel(state: WorkspaceState) -> impl IntoElement {
    let t = theme();

    view()
        .test_id("chart-right-overview")
        .flex()
        .flex_col()
        .w_full()
        .gap(px(12.0))
        .child(dynamic(move || {
            let selected = state.selected_dataset.get();
            let datasets = state.datasets.get();
            let summary = selected
                .as_ref()
                .and_then(|k| datasets.iter().find(|d| &d.key == k).cloned());

            match (selected, summary) {
                (Some(key), Some(ds)) => {
                    let tf_display = format!(
                        "{} ({})",
                        timeframe_zh_label(key.timeframe),
                        key.timeframe.display_label()
                    );
                    view()
                        .flex()
                        .flex_col()
                        .gap(px(8.0))
                        .child(section_heading("数据集信息"))
                        .child(kv_row("交易所", key.exchange.display_name().to_string()))
                        .child(kv_row(
                            "市场",
                            market_type_zh_label(key.market_type).to_string(),
                        ))
                        .child(kv_row("标的", key.symbol.clone()))
                        .child(kv_row("周期", tf_display))
                        .child(kv_row("总 K 线数", format!("{} 根", ds.candle_count)))
                        .child(kv_row(
                            "起始时间",
                            format_utc_timestamp(ds.first_open_time_ms),
                        ))
                        .child(kv_row(
                            "截止时间",
                            format_utc_timestamp(ds.last_open_time_ms),
                        ))
                        .child(kv_row("文件大小", format_bytes(ds.file_size_bytes)))
                        .into_element()
                }
                (Some(key), None) => view()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(section_heading("数据集信息"))
                    .child(kv_row("标的", key.symbol))
                    .child(kv_row(
                        "周期",
                        timeframe_zh_label(key.timeframe).to_string(),
                    ))
                    .child(
                        text("该标的暂无本地摘要记录。")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .into_element(),
                (None, _) => view()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(section_heading("数据集信息"))
                    .child(
                        text("暂无已选本地 K 线数据集，请先在数据页面下载。")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .into_element(),
            }
        }))
        .child(separator().orientation(Axis::Horizontal))
        .child(dynamic(move || match state.chart_readout.get() {
            Some(snap) => {
                let (up, down) =
                    KlineRenderTheme::candle_colors(state.chart_display.get().candle_colors);
                let accent = if snap.close >= snap.open { up } else { down };
                view()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(section_heading("行情快照"))
                            .child(badge().variant(BadgeVariant::Secondary).child(
                                if snap.is_hovered {
                                    "悬停 K 线"
                                } else {
                                    "最新 K 线"
                                },
                            )),
                    )
                    .child(kv_row("时间", format_utc_timestamp(snap.time_ms)))
                    .child(kv_row_colored("开盘", format_price(snap.open), accent))
                    .child(kv_row_colored("最高", format_price(snap.high), accent))
                    .child(kv_row_colored("最低", format_price(snap.low), accent))
                    .child(kv_row_colored("收盘", format_price(snap.close), accent))
                    .child(kv_row_colored(
                        "涨跌幅",
                        format!("{:+.2}%", snap.change_pct),
                        accent,
                    ))
                    .child(kv_row("振幅", format!("{:.2}%", snap.amplitude_pct)))
                    .child(kv_row("成交量", format_volume(snap.volume)))
                    .child(kv_row("视口最高", format_price(snap.period_high)))
                    .child(kv_row("视口最低", format_price(snap.period_low)))
                    .child(kv_row(
                        "可见范围",
                        format!("{} / {} 根", snap.visible_count, snap.total_count),
                    ))
                    .into_element()
            }
            None => view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("行情快照"))
                .child(
                    text("加载 K 线后，此处实时显示悬停或最新 K 线的 OHLCV 与视口极值。")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                )
                .into_element(),
        }))
        .child(separator().orientation(Axis::Horizontal))
        .child(
            button()
                .test_id("chart-overview-goto-data")
                .variant(ButtonVariant::Outline)
                .size(UiSize::Sm)
                .w_full()
                .on_press(move |_: &LbPressEvent| state.select_page(ActivePage::Data))
                .child("前往数据页更新"),
        )
}

fn chart_display_panel(state: WorkspaceState) -> impl IntoElement {
    let t = theme();

    let green_up_btn = button()
        .test_id("chart-color-green-up")
        .size(UiSize::Sm)
        .flex_1()
        .variant(move || {
            if state.chart_display.get().candle_colors == CandleColorScheme::GreenUpRedDown {
                ButtonVariant::Default
            } else {
                ButtonVariant::Outline
            }
        })
        .selected(move || {
            state.chart_display.get().candle_colors == CandleColorScheme::GreenUpRedDown
        })
        .on_press(move |_: &LbPressEvent| {
            state.update_chart_display(|prefs| {
                prefs.candle_colors = CandleColorScheme::GreenUpRedDown;
            });
        })
        .child(CandleColorScheme::GreenUpRedDown.label());

    let red_up_btn = button()
        .test_id("chart-color-red-up")
        .size(UiSize::Sm)
        .flex_1()
        .variant(move || {
            if state.chart_display.get().candle_colors == CandleColorScheme::RedUpGreenDown {
                ButtonVariant::Default
            } else {
                ButtonVariant::Outline
            }
        })
        .selected(move || {
            state.chart_display.get().candle_colors == CandleColorScheme::RedUpGreenDown
        })
        .on_press(move |_: &LbPressEvent| {
            state.update_chart_display(|prefs| {
                prefs.candle_colors = CandleColorScheme::RedUpGreenDown;
            });
        })
        .child(CandleColorScheme::RedUpGreenDown.label());

    view()
        .test_id("chart-right-display")
        .flex()
        .flex_col()
        .w_full()
        .gap(px(14.0))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(section_heading("涨跌配色"))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .gap(px(6.0))
                        .child(green_up_btn)
                        .child(red_up_btn),
                ),
        )
        .child(separator().orientation(Axis::Horizontal))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .child(section_heading("图表图层"))
                .child(toggle_row(
                    "网格线",
                    "显示背景价格与时间辅助线",
                    "chart-toggle-grid",
                    move || state.chart_display.get().show_grid,
                    move |checked| {
                        state.update_chart_display(|prefs| prefs.show_grid = checked);
                    },
                ))
                .child(toggle_row(
                    "成交量副图",
                    "在主图下方显示成交量柱状图",
                    "chart-toggle-volume",
                    move || state.chart_display.get().effective_sub_indicator() == SubIndicator::Volume,
                    move |checked| {
                        state.update_chart_display(|prefs| {
                            let next = if checked {
                                SubIndicator::Volume
                            } else {
                                SubIndicator::None
                            };
                            apply_sub_indicator(prefs, next);
                        });
                    },
                ))
                .child(toggle_row(
                    "高低点标注",
                    "标出当前视口最高价与最低价",
                    "chart-toggle-high-low",
                    move || state.chart_display.get().show_high_low_markers,
                    move |checked| {
                        state.update_chart_display(|prefs| {
                            prefs.show_high_low_markers = checked;
                        });
                    },
                ))
                .child(toggle_row(
                    "最新价虚线",
                    "横跨主图的最新收盘价参考线与标签",
                    "chart-toggle-last-price",
                    move || state.chart_display.get().show_last_price_line,
                    move |checked| {
                        state.update_chart_display(|prefs| {
                            prefs.show_last_price_line = checked;
                        });
                    },
                )),
        )
        .child(separator().orientation(Axis::Horizontal))
        .child(chart_indicator_settings(state))
        .child(separator().orientation(Axis::Horizontal))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("交互提示"))
                .child(
                    text("指针模式下拖拽画布平移历史，滚轮按指针位置缩放；支持 ←/→ 平移、+/- 缩放、0 重置视图。选择水平线、趋势线或测距尺后点击画布放置，Esc 取消。")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                ),
        )
}

fn chart_indicator_settings(state: WorkspaceState) -> impl IntoElement {
    let mut sub_buttons = view().flex().flex_row().flex_wrap().gap(px(4.0));
    for sub in SubIndicator::ALL {
        sub_buttons = sub_buttons.child(
            button()
                .test_id(&format!("chart-right-sub-{}", sub.as_str()))
                .size(UiSize::Xs)
                .variant(move || {
                    if state.chart_display.get().effective_sub_indicator() == sub {
                        ButtonVariant::Default
                    } else {
                        ButtonVariant::Outline
                    }
                })
                .selected(move || state.chart_display.get().effective_sub_indicator() == sub)
                .on_press(move |_: &LbPressEvent| {
                    state.update_chart_display(|prefs| apply_sub_indicator(prefs, sub));
                })
                .child(sub.label()),
        );
    }

    view()
        .test_id("chart-right-indicators")
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(section_heading("指标与面板"))
        .child(toggle_row(
            "本地标的列表",
            "在图表左侧显示已下载标的",
            "chart-right-toggle-watchlist",
            move || state.chart_display.get().show_watchlist,
            move |checked| state.update_chart_display(|prefs| prefs.show_watchlist = checked),
        ))
        .child(toggle_row(
            "MA 均线",
            "MA7 / MA25 / MA99 简单移动平均",
            "chart-right-toggle-ma",
            move || state.chart_display.get().show_ma,
            move |checked| state.update_chart_display(|prefs| prefs.show_ma = checked),
        ))
        .child(toggle_row(
            "EMA 均线",
            "EMA12 / EMA26 指数移动平均",
            "chart-right-toggle-ema",
            move || state.chart_display.get().show_ema,
            move |checked| state.update_chart_display(|prefs| prefs.show_ema = checked),
        ))
        .child(toggle_row(
            "BOLL 布林带",
            "BOLL(20, 2) 上中下轨与带内填充",
            "chart-right-toggle-boll",
            move || state.chart_display.get().show_boll,
            move |checked| state.update_chart_display(|prefs| prefs.show_boll = checked),
        ))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(text("副图指标").text_xs().font_weight(FontWeight::MEDIUM))
                .child(sub_buttons),
        )
}

fn section_heading(title: &'static str) -> impl IntoElement {
    let t = theme();
    text(title)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || t.color(semantic::MUTED_FOREGROUND))
}

fn kv_row(label: &'static str, value: String) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            text(label)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            text(value)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || t.color(semantic::FOREGROUND)),
        )
}

fn kv_row_colored(label: &'static str, value: String, value_color: Hsla) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            text(label)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            text(value)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(value_color),
        )
}

fn toggle_row(
    title: &'static str,
    subtitle: &'static str,
    test_id: &'static str,
    checked: impl Fn() -> bool + 'static,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            view()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(title)
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || t.color(semantic::FOREGROUND)),
                )
                .child(
                    text(subtitle)
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                ),
        )
        .child(
            switch()
                .test_id(test_id)
                .size(UiSize::Sm)
                .checked(checked)
                .accessibility_label(title)
                .on_change(move |v: &bool| on_toggle(*v)),
        )
}
