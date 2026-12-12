//! Comprehensive pure math, pure `Painter`, and `nsh-testing::Headless` integration tests
//! for the interactive K-line candlestick chart page (D-25 quiet, 0 visible windows).

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use delta_app::count_visible_windows_for_current_process;
use delta_app::market_data::{
    Candle, ChartDrawing, DatasetKey, DrawingStyle, ExchangeId, MarketDataStore, MarketType,
    Timeframe,
};
use nsh_core::platform::{ColorScheme, Os};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_longbridge::{provide_theme_scope_with, theme::ScopeTokens};
use nsh_testing::{DragOptions, Headless};

use crate::chart_page::drawings::{
    compute_measure_stats, format_duration_zh, format_measure_label, handle_drawing_click,
    screen_point_to_anchor, time_ms_to_logical_index, DrawingAnchor, DrawingClickOutcome,
    DrawingPreview, DrawingTool,
};
use crate::chart_page::header::{
    build_symbol_items, parse_symbol_group_key, resolve_symbol_switch, symbol_group_key,
    timeframe_zh_label,
};
use crate::chart_page::indicators::{
    compute_boll, compute_ema, compute_macd, compute_rsi, compute_sma, format_indicator_price,
    IndicatorCache,
};
use crate::chart_page::renderer::{
    build_kline_painter, build_kline_painter_with_overlays, ChartOverlays, KlineRenderTheme,
};
use crate::chart_page::viewport::{
    nice_price_ticks, price_to_y, time_ticks, visible_high_low, y_to_price, ChartLayout,
    ChartViewport, MAX_VISIBLE_BARS, MIN_VISIBLE_BARS,
};
use crate::chart_page::watchlist::{
    filter_watchlist_datasets, watchlist_row_test_id, WatchlistMarketFilter,
};
use crate::chart_page::{chart_page, chart_right_tool};
use crate::settings::{
    load_or_default_layout, ActivePage, CandleColorScheme, ChartDisplayPrefs,
    ChartIndicatorsConfig, MaLineConfig, RightSidebarTool, ShellLayoutConfig, SubIndicator,
};
use crate::state::WorkspaceState;

static TEST_HARNESS_LOCK: Mutex<()> = Mutex::new(());
static TEST_HARNESS_CONFIG: Mutex<Option<HarnessConfig>> = Mutex::new(None);
static TEST_OBSERVED_STATE: Mutex<Option<ObservedSnapshot>> = Mutex::new(None);
static TEST_HARNESS_BASE_URL: Mutex<Option<String>> = Mutex::new(None);

#[derive(Clone)]
struct HarnessConfig {
    data_dir: Option<PathBuf>,
    show_right_tool: Option<RightSidebarTool>,
}

#[derive(Debug, Clone, PartialEq)]
struct ObservedSnapshot {
    active_page: ActivePage,
    selected: Option<DatasetKey>,
    chart_display: ChartDisplayPrefs,
    has_readout: bool,
    readout_hovered: bool,
    readout_visible_count: usize,
    readout_total_count: usize,
    readout_period_high: f64,
    readout_period_low: f64,
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::var_os("DELTA_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!(
            "delta_chart_page_{tag}_{}",
            uuid::Uuid::new_v4().simple()
        ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_candles(count: usize, start_ms: i64, tf: Timeframe, base_price: f64) -> Vec<Candle> {
    let step = tf.millis();
    (0..count)
        .map(|i| {
            let wave = (i as f64 * 0.25).sin() * 180.0 + (i as f64 * 1.5);
            let open = base_price + wave;
            let delta = if i % 3 == 0 { -45.0 } else { 52.0 };
            let close = (open + delta).max(1.0);
            let high = open.max(close) + 38.0 + (i % 5) as f64 * 8.0;
            let low = (open.min(close) - 34.0 - (i % 4) as f64 * 7.0).max(0.5);
            let volume = 120.0 + (i % 17) as f64 * 25.0;
            Candle {
                open_time_ms: start_ms + (i as i64) * step,
                open,
                high,
                low,
                close,
                volume,
                quote_volume: volume * close,
            }
        })
        .collect()
}

fn flat_candles(count: usize, start_ms: i64, tf: Timeframe, price: f64) -> Vec<Candle> {
    let step = tf.millis();
    (0..count)
        .map(|i| Candle {
            open_time_ms: start_ms + (i as i64) * step,
            open: price,
            high: price,
            low: price,
            close: price,
            volume: 10.0,
            quote_volume: 10.0 * price,
        })
        .collect()
}

#[component]
fn ChartTestHarness() -> impl IntoElement {
    let cfg = TEST_HARNESS_CONFIG
        .lock()
        .unwrap()
        .clone()
        .unwrap_or(HarnessConfig {
            data_dir: None,
            show_right_tool: None,
        });
    let state = WorkspaceState::new("DELTA", cfg.data_dir, ShellLayoutConfig::default());
    state.install_workspace_download_poller();
    state
        .okx_base_url_override
        .set(TEST_HARNESS_BASE_URL.lock().unwrap().clone());
    provide_context(state);
    let _t = provide_theme_scope_with(ScopeTokens::new(), move || state.theme_appearance());

    effect(move || {
        let readout = state.chart_readout.get();
        let snap = ObservedSnapshot {
            active_page: state.active_page.get(),
            selected: state.selected_dataset.get(),
            chart_display: state.chart_display.get(),
            has_readout: readout.is_some(),
            readout_hovered: readout.as_ref().is_some_and(|r| r.is_hovered),
            readout_visible_count: readout.as_ref().map_or(0, |r| r.visible_count),
            readout_total_count: readout.as_ref().map_or(0, |r| r.total_count),
            readout_period_high: readout.as_ref().map_or(0.0, |r| r.period_high),
            readout_period_low: readout.as_ref().map_or(0.0, |r| r.period_low),
        };
        *TEST_OBSERVED_STATE.lock().unwrap() = Some(snap);
    });

    let mut root = view()
        .test_id("chart-test-harness")
        .flex()
        .flex_row()
        .w_full()
        .h_full()
        .child(
            view()
                .flex()
                .flex_col()
                .flex_1()
                .h_full()
                .child(chart_page()),
        );

    if let Some(tool) = cfg.show_right_tool {
        root = root.child(
            view()
                .w(px(280.0))
                .h_full()
                .flex_shrink_0()
                .child(chart_right_tool().tool(tool)),
        );
    }

    root
}

fn start_desktop_headless(cfg: HarnessConfig) -> Headless {
    *TEST_HARNESS_CONFIG.lock().unwrap() = Some(cfg);
    *TEST_OBSERVED_STATE.lock().unwrap() = None;
    let mut app = Headless::start(EngineConfig::new(Root::of::<ChartTestHarness>()))
        .expect("headless NSH engine starts");
    app.set_environment("desktop-windows", |env| {
        env.os = Os::Windows;
    })
    .expect("desktop environment configures");
    app.set_viewport(size(px(1280.0), px(800.0)))
        .expect("viewport sets");
    app
}

fn observed() -> ObservedSnapshot {
    TEST_OBSERVED_STATE
        .lock()
        .unwrap()
        .clone()
        .expect("harness recorded state snapshot")
}

// =========================================================================
// 1. Pure viewport math tests (`viewport.rs`)
// =========================================================================

#[test]
fn viewport_slicing_and_pan_clamping_keep_bars_on_screen() {
    let total = 200usize;
    let mut vp = ChartViewport::fit_latest(total);
    assert!((vp.visible_bars - 110.0).abs() < 1e-6);
    assert!((vp.start_idx - (200.0 + 4.0 - 110.0)).abs() < 1e-6);

    let initial_slice = vp.visible_slice(total);
    assert_eq!(initial_slice.end, total);
    assert!(initial_slice.start < total);

    // Drag right (positive dx) reveals older bars; extreme drag clamps cleanly at 0.0.
    vp.pan_by_pixels(200.0, 800.0, total);
    assert!(vp.start_idx < 94.0);
    vp.pan_by_pixels(100_000.0, 800.0, total);
    assert!((vp.start_idx - 0.0).abs() < 1e-6);
    assert_eq!(vp.visible_slice(total).start, 0);

    // Drag left (negative dx) moves forward toward latest; extreme drag clamps cleanly at right edge.
    vp.pan_by_pixels(-100_000.0, 800.0, total);
    let max_start = total as f64 + vp.right_margin_bars - vp.visible_bars;
    assert!((vp.start_idx - max_start).abs() < 1e-6);
    assert_eq!(vp.visible_slice(total).end, total);

    // Tiny series (1 bar and 5 bars) remain visible and clamped.
    for tiny in [1usize, 5usize] {
        let mut small_vp = ChartViewport::fit_latest(tiny);
        small_vp.pan_by_pixels(5000.0, 800.0, tiny);
        assert_eq!(small_vp.visible_slice(tiny), 0..tiny);
        small_vp.pan_by_pixels(-5000.0, 800.0, tiny);
        assert_eq!(small_vp.visible_slice(tiny), 0..tiny);
    }
}

#[test]
fn viewport_cursor_anchored_zoom_preserves_anchor_and_clamps_span() {
    let total = 500usize;
    let plot_w = 800.0_f32;
    let mut vp = ChartViewport {
        start_idx: 200.0,
        visible_bars: 100.0,
        right_margin_bars: 4.0,
    };

    let cursor_x = 320.0_f32; // 40% across plot -> logical bar 240.0
    let before_bar = vp.start_idx + (cursor_x as f64 / plot_w as f64) * vp.visible_bars;
    vp.zoom_at_x(0.5, cursor_x, plot_w, total);
    assert!((vp.visible_bars - 50.0).abs() < 1e-6);
    let after_bar = vp.start_idx + (cursor_x as f64 / plot_w as f64) * vp.visible_bars;
    assert!(
        (before_bar - after_bar).abs() < 1e-6,
        "cursor anchor drifted: before={before_bar}, after={after_bar}"
    );

    // Extreme zoom in clamps at MIN_VISIBLE_BARS.
    for _ in 0..10 {
        vp.zoom_at_x(0.5, cursor_x, plot_w, total);
    }
    assert!((vp.visible_bars - MIN_VISIBLE_BARS).abs() < 1e-6);

    // Extreme zoom out clamps at MAX_VISIBLE_BARS.
    for _ in 0..10 {
        vp.zoom_at_x(2.0, cursor_x, plot_w, total);
    }
    assert!((vp.visible_bars - MAX_VISIBLE_BARS).abs() < 1e-6);
}

#[test]
fn price_bounds_ticks_high_low_and_coordinate_roundtrips() {
    let candles = sample_candles(120, 1_736_121_600_000, Timeframe::M15, 46_700.0);
    let vp = ChartViewport::fit_latest(candles.len());
    let slice = vp.visible_slice(candles.len());

    let (min_p, max_p) = vp.price_bounds(&candles);
    assert!(max_p > min_p);
    let (hi_idx, hi_val, lo_idx, lo_val) = visible_high_low(&candles, slice.clone()).unwrap();
    assert!(slice.contains(&hi_idx));
    assert!(slice.contains(&lo_idx));
    assert!(hi_val > lo_val);
    assert!(min_p < lo_val && max_p > hi_val);

    // Coordinate roundtrip: price <-> Y
    let plot_top = 8.0_f32;
    let plot_h = 400.0_f32;
    let mid_price = (min_p + max_p) * 0.5;
    let y = price_to_y(mid_price, min_p, max_p, plot_top, plot_h);
    let roundtrip = y_to_price(y, min_p, max_p, plot_top, plot_h);
    assert!((roundtrip - mid_price).abs() < 1e-3);

    // Coordinate roundtrip: bar index <-> X
    let plot_w = 900.0_f32;
    for idx in [slice.start, (slice.start + slice.end) / 2, slice.end - 1] {
        let cx = vp.bar_center_x(idx, plot_w);
        assert_eq!(vp.x_to_bar_index(cx, plot_w, candles.len()), Some(idx));
    }

    // Flat-price safety
    let flat = flat_candles(30, 1_736_121_600_000, Timeframe::H1, 100.0);
    let flat_vp = ChartViewport::fit_latest(flat.len());
    let (f_min, f_max) = flat_vp.price_bounds(&flat);
    assert!(f_min < 100.0 && f_max > 100.0);

    // Nice ticks strictly increasing and within bounds
    let ticks = nice_price_ticks(min_p, max_p, 6);
    assert!(ticks.len() >= 3);
    for pair in ticks.windows(2) {
        assert!(pair[1] > pair[0]);
    }
    assert!(ticks.iter().all(|&v| v >= min_p && v <= max_p));
}

#[test]
fn time_ticks_are_ordered_non_overlapping_and_format_day_boundaries() {
    // 200 x 15m candles = ~50 hours spanning multiple UTC days
    let candles = sample_candles(200, 1_736_121_600_000, Timeframe::M15, 46_700.0);
    let plot_w = 840.0_f32;
    let ticks = time_ticks(&candles, 0..200, plot_w, Timeframe::M15);
    assert!(ticks.len() >= 2 && ticks.len() <= 12);

    let vp = ChartViewport {
        start_idx: 0.0,
        visible_bars: 200.0,
        right_margin_bars: 4.0,
    };
    for pair in ticks.windows(2) {
        assert!(pair[1].0 > pair[0].0);
        let x0 = vp.bar_center_x(pair[0].0, plot_w);
        let x1 = vp.bar_center_x(pair[1].0, plot_w);
        assert!(
            (x1 - x0) >= 60.0,
            "time labels too close: {} at {x0}, {} at {x1}",
            pair[0].1,
            pair[1].1
        );
    }

    // Daily and weekly formatting
    let daily = sample_candles(40, 1_735_689_600_000, Timeframe::D1, 90_000.0);
    let d_ticks = time_ticks(&daily, 0..40, 760.0, Timeframe::D1);
    assert!(!d_ticks.is_empty());
    let weekly = sample_candles(20, 1_736_121_600_000, Timeframe::W1, 90_000.0);
    let w_ticks = time_ticks(&weekly, 0..20, 760.0, Timeframe::W1);
    assert!(!w_ticks.is_empty());
    assert!(w_ticks[0].1.len() == 10); // YYYY-MM-DD
}

#[test]
fn header_symbol_grouping_and_timeframe_resolution_work_cleanly() {
    let store_dir = temp_dir("header_helpers");
    let store = MarketDataStore::new(&store_dir);
    let btc_15m = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();
    let btc_1h =
        DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", Timeframe::H1).unwrap();
    let eth_1h = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Swap,
        "ETH-USDT-SWAP",
        Timeframe::H1,
    )
    .unwrap();

    for key in [&btc_15m, &btc_1h, &eth_1h] {
        let data = sample_candles(5, 1_736_121_600_000, key.timeframe, 1000.0);
        store
            .merge_and_save(key, &data, "https://www.okx.com")
            .unwrap();
    }
    let datasets = store.list_datasets().unwrap();
    assert_eq!(datasets.len(), 3);

    // Unique symbols deduplicated across timeframes.
    let items = build_symbol_items(&datasets);
    assert_eq!(items.len(), 2);

    let encoded = symbol_group_key(ExchangeId::Okx, MarketType::Spot, "BTC-USDT");
    assert_eq!(
        parse_symbol_group_key(&encoded),
        Some((ExchangeId::Okx, MarketType::Spot, "BTC-USDT".to_string()))
    );

    // Prefers requested timeframe if downloaded, else falls back to first downloaded timeframe.
    assert_eq!(
        resolve_symbol_switch(
            &datasets,
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Some(Timeframe::H1)
        ),
        Some(btc_1h.clone())
    );
    assert_eq!(
        resolve_symbol_switch(
            &datasets,
            ExchangeId::Okx,
            MarketType::Swap,
            "ETH-USDT-SWAP",
            Some(Timeframe::M15)
        ),
        Some(eth_1h)
    );
    assert_eq!(timeframe_zh_label(Timeframe::M15), "15分");
    assert_eq!(timeframe_zh_label(Timeframe::D1), "1日");

    fs::remove_dir_all(&store_dir).unwrap();
}

// =========================================================================
// 2. Pure `Painter` renderer tests (`renderer.rs`)
// =========================================================================

#[test]
fn pure_painter_renders_cleanly_across_themes_schemes_toggles_and_edge_cases() {
    let sz = size(px(1000.0), px(560.0));
    let candles_100 = sample_candles(100, 1_736_121_600_000, Timeframe::M15, 46_700.0);
    let vp_100 = ChartViewport::fit_latest(candles_100.len());

    // Light & Dark x both CandleColorSchemes x crosshair on/off
    for is_dark in [false, true] {
        for scheme in CandleColorScheme::ALL {
            let theme = if is_dark {
                KlineRenderTheme::dark(scheme)
            } else {
                KlineRenderTheme::light(scheme)
            };
            let prefs = ChartDisplayPrefs {
                candle_colors: scheme,
                show_grid: true,
                show_volume: true,
                show_high_low_markers: true,
                show_last_price_line: true,
                ..ChartDisplayPrefs::default()
            };
            let drawing_no_hover = build_kline_painter(
                sz,
                &candles_100,
                Timeframe::M15,
                &vp_100,
                None,
                &prefs,
                &theme,
                "BTC-USDT 现货",
            )
            .finish();
            let drawing_with_hover = build_kline_painter(
                sz,
                &candles_100,
                Timeframe::M15,
                &vp_100,
                Some(point(px(420.0), px(220.0))),
                &prefs,
                &theme,
                "BTC-USDT 现货",
            )
            .finish();

            assert!(drawing_no_hover.ops.len() > 200);
            assert!(
                drawing_with_hover.ops.len() > drawing_no_hover.ops.len(),
                "crosshair hover should emit extra guide lines and axis pill badges"
            );
            assert_eq!(drawing_with_hover.nodes.len(), 1);
            assert_eq!(
                drawing_with_hover.nodes[0].test_id.as_deref(),
                Some("kline-canvas-node")
            );
            assert!(drawing_with_hover.nodes[0].label.contains("BTC-USDT 现货"));
        }
    }

    // Toggling grid/volume/high-low/last-price off reduces emitted ops cleanly.
    let minimal_prefs = ChartDisplayPrefs {
        candle_colors: CandleColorScheme::GreenUpRedDown,
        show_grid: false,
        show_volume: false,
        show_high_low_markers: false,
        show_last_price_line: false,
        ..ChartDisplayPrefs::default()
    };
    let full_ops = build_kline_painter(
        sz,
        &candles_100,
        Timeframe::M15,
        &vp_100,
        None,
        &ChartDisplayPrefs::default(),
        &KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown),
        "BTC-USDT 现货",
    )
    .finish()
    .ops
    .len();
    let minimal_ops = build_kline_painter(
        sz,
        &candles_100,
        Timeframe::M15,
        &vp_100,
        None,
        &minimal_prefs,
        &KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown),
        "BTC-USDT 现货",
    )
    .finish()
    .ops
    .len();
    assert!(minimal_ops > 50 && minimal_ops < full_ops);

    // Edge cases: 1 candle, flat candles, 1,000 candles, tiny canvas.
    let one_candle = sample_candles(1, 1_736_121_600_000, Timeframe::M15, 50_000.0);
    let one_drawing = build_kline_painter(
        sz,
        &one_candle,
        Timeframe::M15,
        &ChartViewport::fit_latest(1),
        Some(point(px(620.0), px(240.0))),
        &ChartDisplayPrefs::default(),
        &KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown),
        "BTC-USDT 现货",
    )
    .finish();
    assert!(!one_drawing.ops.is_empty());

    let flat = flat_candles(40, 1_736_121_600_000, Timeframe::M15, 100.0);
    let flat_drawing = build_kline_painter(
        sz,
        &flat,
        Timeframe::M15,
        &ChartViewport::fit_latest(flat.len()),
        None,
        &ChartDisplayPrefs::default(),
        &KlineRenderTheme::dark(CandleColorScheme::RedUpGreenDown),
        "FLAT-USDT 现货",
    )
    .finish();
    assert!(!flat_drawing.ops.is_empty());

    let thousand = sample_candles(1_000, 1_736_121_600_000, Timeframe::M15, 45_000.0);
    let thousand_drawing = build_kline_painter(
        sz,
        &thousand,
        Timeframe::M15,
        &ChartViewport::fit_latest(thousand.len()),
        Some(point(px(500.0), px(250.0))),
        &ChartDisplayPrefs::default(),
        &KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown),
        "BTC-USDT 现货",
    )
    .finish();
    assert!(thousand_drawing.ops.len() > 300);

    // Tiny layout gracefully degrades without panicking.
    assert!(ChartLayout::compute(size(px(40.0), px(40.0)), true).is_none());
    let tiny_drawing = build_kline_painter(
        size(px(40.0), px(40.0)),
        &candles_100,
        Timeframe::M15,
        &vp_100,
        None,
        &ChartDisplayPrefs::default(),
        &KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown),
        "BTC-USDT 现货",
    )
    .finish();
    assert_eq!(tiny_drawing.nodes.len(), 1);
}

// =========================================================================
// 3. `nsh-testing::Headless` integration tests (0 visible windows)
// =========================================================================

#[test]
fn headless_empty_state_jumps_to_data_page_with_zero_visible_windows() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("empty_state");

    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: Some(RightSidebarTool::ChartOverview),
    });

    app.wait_for("id:delta-chart-page")
        .expect("chart page mounts");
    app.wait_for("id:chart-empty-state")
        .expect("empty state renders");
    app.wait_for("id:chart-right-overview")
        .expect("chart overview sidebar renders");
    assert_eq!(observed().active_page, ActivePage::Chart);

    app.press("id:chart-empty-goto-data")
        .expect("click empty-state goto data button");
    assert_eq!(observed().active_page, ActivePage::Data);
    assert_eq!(count_visible_windows_for_current_process(), 0);

    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn headless_seeded_chart_supports_hover_drag_wheel_toolbar_timeframe_and_display_toggles() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("seeded_interactions");
    let store = MarketDataStore::new(&dir);

    let key_15m = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();
    let key_1h =
        DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", Timeframe::H1).unwrap();

    // Seed 180 15m candles (latest) and 80 1h candles.
    let candles_1h = sample_candles(80, 1_736_121_600_000, Timeframe::H1, 46_000.0);
    store
        .merge_and_save(&key_1h, &candles_1h, "https://www.okx.com")
        .unwrap();
    let candles_15m = sample_candles(180, 1_736_121_600_000, Timeframe::M15, 46_700.0);
    store
        .merge_and_save(&key_15m, &candles_15m, "https://www.okx.com")
        .unwrap();

    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: Some(RightSidebarTool::ChartDisplay),
    });

    app.wait_for("id:delta-chart-page")
        .expect("chart page mounts");
    app.wait_for("id:chart-toolbar").expect("toolbar renders");
    app.wait_for("id:chart-ohlcv-bar")
        .expect("OHLCV readout strip renders");
    app.wait_for("id:kline-canvas-node")
        .expect("K-line canvas node renders");
    app.wait_for("id:chart-right-display")
        .expect("ChartDisplay right sidebar renders");

    assert!(observed().has_readout);
    assert!(!observed().readout_hovered);
    assert!(app.screen().shows("BTC-USDT 现货"));

    // Hover triggers crosshair & marks readout as hovered.
    app.hover("id:chart-canvas-container")
        .expect("hover on chart canvas");
    assert!(
        observed().readout_hovered,
        "hovering chart canvas should activate crosshair readout"
    );

    // Verify CanvasNode virtual label carries the initial latest-aligned range `74..180`.
    assert!(
        app.screen()
            .matches("label:/K线图 BTC-USDT 现货/")
            .expect("match canvas node label"),
        "CanvasNode label should identify active BTC-USDT 现货 dataset"
    );
    assert!(
        app.screen()
            .matches("label:/区间 74\\.\\.180/")
            .expect("match initial visible range in CanvasNode"),
        "initial latest-aligned range for 180 candles should be 74..180"
    );
    let initial_visible = observed().readout_visible_count;
    let initial_period_high = observed().readout_period_high;
    assert_eq!(initial_visible, 106);

    // Drag right to pan backward into older history -> visible slice shifts left.
    app.drag(
        "id:chart-canvas-container",
        point(px(220.0), px(0.0)),
        DragOptions::default(),
    )
    .expect("drag pan on chart canvas");
    assert!(
        !app.screen()
            .matches("label:/区间 74\\.\\.180/")
            .expect("check shifted visible range"),
        "dragging chart canvas right should shift visible bar range earlier"
    );
    assert!(
        observed().readout_period_high < initial_period_high,
        "panning into older lower-priced bars should update visible period high"
    );

    // Wheel zoom in changes visible bar span.
    app.wheel("id:chart-canvas-container", point(px(0.0), px(-120.0)))
        .expect("wheel zoom on chart canvas");
    assert!(
        observed().readout_visible_count < initial_visible,
        "wheel up should zoom in (fewer visible bars)"
    );

    // Zoom-in, zoom-out, and reset buttons execute cleanly and reset returns to initial range.
    app.press("id:chart-zoom-in").expect("press zoom in");
    let zoomed_in_visible = observed().readout_visible_count;
    app.press("id:chart-zoom-out").expect("press zoom out");
    assert!(observed().readout_visible_count >= zoomed_in_visible);
    app.press("id:chart-reset-view").expect("press reset view");
    assert!(
        app.screen()
            .matches("label:/区间 74\\.\\.180/")
            .expect("check reset visible range"),
        "reset view should restore initial latest-aligned bar range"
    );
    assert_eq!(observed().readout_visible_count, initial_visible);

    // Clicking a downloaded timeframe switches dataset immediately.
    let current_tf = observed().selected.as_ref().unwrap().timeframe;
    let other_tf = if current_tf == Timeframe::M15 {
        Timeframe::H1
    } else {
        Timeframe::M15
    };
    app.press(&format!("id:chart-tf-{}", other_tf.as_str()))
        .expect("switch to downloaded timeframe");
    assert_eq!(
        observed().selected.as_ref().map(|k| k.timeframe),
        Some(other_tf)
    );

    // Clicking an un-downloaded timeframe (`1d`) shows gentle inline notice with 1-click jump.
    app.press("id:chart-tf-1d")
        .expect("click undownloaded timeframe");
    app.wait_for("id:chart-missing-tf-notice")
        .expect("missing timeframe notice appears");
    app.press("id:chart-missing-tf-dismiss")
        .expect("dismiss missing timeframe notice");

    // Candle color scheme lives only in the standalone Settings window now: the ChartDisplay
    // right sidebar no longer offers 绿涨红跌 / 红涨绿跌.
    assert_eq!(
        observed().chart_display.candle_colors,
        CandleColorScheme::GreenUpRedDown
    );
    assert_eq!(app.screen().count("id:chart-color-red-up").unwrap(), 0);
    assert_eq!(app.screen().count("id:chart-color-green-up").unwrap(), 0);
    assert!(!app.screen().shows("绿涨红跌"));
    assert!(!app.screen().shows("红涨绿跌"));

    assert!(observed().chart_display.show_grid);
    app.press("id:chart-toggle-grid")
        .expect("toggle grid switch");
    assert!(!observed().chart_display.show_grid);

    assert!(observed().chart_display.show_volume);
    app.press("id:chart-toggle-volume")
        .expect("toggle volume switch");
    assert!(!observed().chart_display.show_volume);

    assert!(observed().chart_display.show_high_low_markers);
    app.press("id:chart-toggle-high-low")
        .expect("toggle high-low markers switch");
    assert!(!observed().chart_display.show_high_low_markers);

    assert!(observed().chart_display.show_last_price_line);
    app.press("id:chart-toggle-last-price")
        .expect("toggle last price line switch");
    assert!(!observed().chart_display.show_last_price_line);

    // Dark theme switch runs cleanly headless.
    app.set_environment("dark-mode", |env| env.color_scheme = ColorScheme::Dark)
        .expect("switch headless dark mode");

    // Quick "数据管理" button switches to Data page.
    app.press("id:chart-goto-data")
        .expect("click toolbar goto data");
    assert_eq!(observed().active_page, ActivePage::Data);
    assert_eq!(count_visible_windows_for_current_process(), 0);

    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn headless_chart_overview_sidebar_and_missing_timeframe_jump_work_cleanly() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("overview_and_keys");
    let store = MarketDataStore::new(&dir);

    let key = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Swap,
        "ETH-USDT-SWAP",
        Timeframe::M15,
    )
    .unwrap();
    let candles = sample_candles(160, 1_736_121_600_000, Timeframe::M15, 3_200.0);
    store
        .merge_and_save(&key, &candles, "https://www.okx.com")
        .unwrap();

    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: Some(RightSidebarTool::ChartOverview),
    });

    app.wait_for("id:chart-right-overview")
        .expect("ChartOverview sidebar renders");
    app.wait_for("id:kline-canvas-node")
        .expect("K-line canvas mounts");

    assert!(app.screen().shows("ETH-USDT-SWAP"));
    assert!(app.screen().shows("永续"));
    assert!(app.screen().shows("160 根"));
    assert!(app.screen().shows("行情快照"));
    assert!(observed().readout_period_high > observed().readout_period_low);

    // Clicking un-downloaded 4h timeframe shows notice with 1-click "去数据页下载" jump.
    app.press("id:chart-tf-4h")
        .expect("click undownloaded 4h timeframe");
    app.wait_for("id:chart-missing-tf-notice")
        .expect("missing timeframe notice shows");
    app.press("id:chart-missing-tf-goto-data")
        .expect("click 1-click goto data button");
    assert_eq!(observed().active_page, ActivePage::Data);
    assert_eq!(count_visible_windows_for_current_process(), 0);

    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

// =========================================================================
// 4. Direction A Pro tests: indicators, drawings, watchlist, overlays, update
// =========================================================================

fn candles_from_closes(closes: &[f64], start_ms: i64, tf: Timeframe) -> Vec<Candle> {
    let step = tf.millis();
    closes
        .iter()
        .enumerate()
        .map(|(i, &c)| Candle {
            open_time_ms: start_ms + (i as i64) * step,
            open: c,
            high: c + 1.0,
            low: (c - 1.0).max(0.01),
            close: c,
            volume: 100.0 + i as f64,
            quote_volume: (100.0 + i as f64) * c,
        })
        .collect()
}

#[test]
fn indicators_sma_ema_boll_macd_rsi_math_and_edge_cases() {
    // Empty and short series yield safe `None` slots without panicking.
    assert!(compute_sma(&[], 7).is_empty());
    assert!(compute_ema(&[], 12).is_empty());
    assert!(compute_rsi(&[], 14).is_empty());
    let empty_macd = compute_macd(&[], 12, 26, 9);
    assert!(empty_macd.dif.is_empty() && empty_macd.dea.is_empty() && empty_macd.hist.is_empty());

    let short = candles_from_closes(&[10.0, 20.0, 30.0], 1_736_121_600_000, Timeframe::M15);
    assert_eq!(compute_sma(&short, 5), vec![None, None, None]);
    assert_eq!(compute_ema(&short, 5), vec![None, None, None]);
    assert_eq!(compute_boll(&short, 5, 2.0).middle, vec![None, None, None]);
    assert_eq!(compute_rsi(&short, 14), vec![None, None, None]);
    assert_eq!(format_indicator_price(None), "-");

    // Exact SMA & EMA verification on linear closes [10, 20, 30, 40, 50].
    let seq = candles_from_closes(
        &[10.0, 20.0, 30.0, 40.0, 50.0],
        1_736_121_600_000,
        Timeframe::M15,
    );
    let sma3 = compute_sma(&seq, 3);
    assert_eq!(sma3[0], None);
    assert_eq!(sma3[1], None);
    assert!((sma3[2].unwrap() - 20.0).abs() < 1e-9);
    assert!((sma3[3].unwrap() - 30.0).abs() < 1e-9);
    assert!((sma3[4].unwrap() - 40.0).abs() < 1e-9);

    let ema3 = compute_ema(&seq, 3);
    assert_eq!(ema3[0], None);
    assert_eq!(ema3[1], None);
    assert!((ema3[2].unwrap() - 20.0).abs() < 1e-9); // seeded by SMA(3)
    assert!((ema3[3].unwrap() - 30.0).abs() < 1e-9); // k = 2/(3+1) = 0.5 -> 40*0.5 + 20*0.5
    assert!((ema3[4].unwrap() - 40.0).abs() < 1e-9);

    // Exact BOLL(4, 2.0) population stddev on [10, 20, 30, 40]: mean=25, var=125, std=sqrt(125).
    let boll4 = compute_boll(&seq, 4, 2.0);
    let expected_std = 125.0_f64.sqrt();
    assert!(boll4.middle[2].is_none());
    assert!((boll4.middle[3].unwrap() - 25.0).abs() < 1e-9);
    assert!((boll4.upper[3].unwrap() - (25.0 + 2.0 * expected_std)).abs() < 1e-9);
    assert!((boll4.lower[3].unwrap() - (25.0 - 2.0 * expected_std)).abs() < 1e-9);

    // Flat series: BOLL upper == mid == lower, RSI == 50.0.
    let flat = flat_candles(30, 1_736_121_600_000, Timeframe::M15, 100.0);
    let flat_boll = compute_boll(&flat, 20, 2.0);
    assert!((flat_boll.upper[29].unwrap() - 100.0).abs() < 1e-9);
    assert!((flat_boll.lower[29].unwrap() - 100.0).abs() < 1e-9);
    let flat_rsi = compute_rsi(&flat, 14);
    assert!(flat_rsi[13].is_none());
    assert!((flat_rsi[14].unwrap() - 50.0).abs() < 1e-9);
    assert!((flat_rsi[29].unwrap() - 50.0).abs() < 1e-9);

    // Monotonic rising -> RSI == 100.0; monotonic falling -> RSI == 0.0.
    let rising_closes: Vec<f64> = (1..=30).map(|i| 100.0 + i as f64).collect();
    let falling_closes: Vec<f64> = (1..=30).map(|i| 200.0 - i as f64).collect();
    let rising_rsi = compute_rsi(
        &candles_from_closes(&rising_closes, 1_736_121_600_000, Timeframe::M15),
        14,
    );
    let falling_rsi = compute_rsi(
        &candles_from_closes(&falling_closes, 1_736_121_600_000, Timeframe::M15),
        14,
    );
    assert!((rising_rsi[29].unwrap() - 100.0).abs() < 1e-9);
    assert!((falling_rsi[29].unwrap() - 0.0).abs() < 1e-9);

    // MACD(12, 26, 9) and IndicatorCache on 140 realistic candles (default config).
    let data = sample_candles(140, 1_736_121_600_000, Timeframe::M15, 45_000.0);
    let cache = IndicatorCache::compute(&data, &ChartIndicatorsConfig::default());
    assert_eq!(
        cache.ma_lines.iter().map(|l| l.period).collect::<Vec<_>>(),
        vec![7, 25, 99]
    );
    let ma = |i: usize| &cache.ma_lines[i].values;
    assert!(ma(0)[6].is_some() && ma(0)[5].is_none());
    assert!(ma(1)[24].is_some() && ma(1)[23].is_none());
    assert!(ma(2)[98].is_some() && ma(2)[97].is_none());
    assert!(cache.ema_lines[0].values[11].is_some() && cache.ema_lines[1].values[25].is_some());
    assert!(cache.macd.dif[25].is_some() && cache.macd.dea[33].is_some());
    for i in 33..data.len() {
        let dif = cache.macd.dif[i].unwrap();
        let dea = cache.macd.dea[i].unwrap();
        let hist = cache.macd.hist[i].unwrap();
        assert!((hist - (dif - dea)).abs() < 1e-9);
        let rsi = cache.rsi[i].unwrap();
        assert!((0.0..=100.0).contains(&rsi));
    }
    let readout = cache.readout_at(&data, data.len() - 1);
    assert_eq!(readout.ma.len(), 3);
    assert_eq!(readout.ma[0].label, "MA7");
    assert!(readout.ma.iter().all(|l| l.value.is_some()));
    assert!(readout.boll_upper.unwrap() >= readout.boll_lower.unwrap());
    assert!(readout.macd_hist.is_some() && readout.rsi.is_some());
}

#[test]
fn drawings_projection_measure_stats_watchlist_filter_and_store_roundtrip() {
    let start_ms = 1_736_121_600_000_i64;
    let candles = sample_candles(100, start_ms, Timeframe::M15, 50_000.0);
    let vp = ChartViewport::fit_latest(candles.len());
    let layout =
        ChartLayout::compute_for_sub_indicator(size(px(900.0), px(520.0)), SubIndicator::Macd)
            .expect("MACD layout");
    assert_eq!(layout.sub_indicator, SubIndicator::Macd);
    assert!(layout.has_sub_pane());
    assert!(!ChartLayout::compute_for_sub_indicator(
        size(px(900.0), px(520.0)),
        SubIndicator::None
    )
    .unwrap()
    .has_sub_pane());

    // Exact, interpolated, and extrapolated timestamp-to-logical-index mapping.
    let step = Timeframe::M15.millis();
    assert_eq!(
        time_ms_to_logical_index(&candles, Timeframe::M15, candles[20].open_time_ms),
        Some(20.0)
    );
    let half = time_ms_to_logical_index(
        &candles,
        Timeframe::M15,
        candles[20].open_time_ms + step / 2,
    )
    .unwrap();
    assert!((half - 20.5).abs() < 1e-6);
    let future = time_ms_to_logical_index(
        &candles,
        Timeframe::M15,
        candles[99].open_time_ms + 2 * step,
    )
    .unwrap();
    assert!((future - 101.0).abs() < 1e-6);

    // Pointer-to-anchor conversion inside vs outside price pane.
    let (lo, hi) = vp.price_bounds(&candles);
    let inside = screen_point_to_anchor(
        point(px(300.0), px(140.0)),
        &candles,
        Timeframe::M15,
        &vp,
        &layout,
        lo,
        hi,
    )
    .expect("inside price pane yields anchor");
    assert!(inside.time_ms > 0 && inside.price > lo && inside.price < hi);
    assert!(screen_point_to_anchor(
        point(px(layout.y_axis_left + 10.0), px(140.0)),
        &candles,
        Timeframe::M15,
        &vp,
        &layout,
        lo,
        hi,
    )
    .is_none());

    // Placement state machine for Cursor, HorizontalLine, TrendLine, MeasureRange.
    let a1 = DrawingAnchor {
        time_ms: candles[10].open_time_ms,
        price: 50_000.0,
    };
    let a2 = DrawingAnchor {
        time_ms: candles[20].open_time_ms,
        price: 52_500.0,
    };
    assert_eq!(
        handle_drawing_click(DrawingTool::Cursor, None, a1),
        DrawingClickOutcome::Noop
    );
    let hline = match handle_drawing_click(DrawingTool::HorizontalLine, None, a1) {
        DrawingClickOutcome::DrawingAdded(d) => d,
        other => panic!("expected HorizontalLine, got {other:?}"),
    };
    assert_eq!(
        handle_drawing_click(DrawingTool::TrendLine, None, a1),
        DrawingClickOutcome::AnchorStarted(a1)
    );
    let trend = match handle_drawing_click(DrawingTool::TrendLine, Some(a1), a2) {
        DrawingClickOutcome::DrawingAdded(d) => d,
        other => panic!("expected TrendLine, got {other:?}"),
    };
    let measure = match handle_drawing_click(DrawingTool::MeasureRange, Some(a1), a2) {
        DrawingClickOutcome::DrawingAdded(d) => d,
        other => panic!("expected MeasureRange, got {other:?}"),
    };

    // Measure stats and formatting.
    let stats = compute_measure_stats(
        &candles,
        Timeframe::M15,
        a1.time_ms,
        a1.price,
        a2.time_ms,
        a2.price,
    );
    assert!((stats.price_delta - 2_500.0).abs() < 1e-6);
    assert!((stats.pct_change - 5.0).abs() < 1e-6);
    assert_eq!(stats.bar_count, 10);
    assert!(stats.is_positive);
    assert_eq!(format_duration_zh(10 * step), "2时30分");
    let label = format_measure_label(&stats);
    assert!(label.contains("+5.00%") && label.contains("10根") && label.contains("2时30分"));

    // MarketDataStore drawings persistence + watchlist filtering.
    let dir = temp_dir("drawings_watchlist_unit");
    let store = MarketDataStore::new(&dir);
    let btc_spot = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();
    let eth_swap = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Swap,
        "ETH-USDT-SWAP",
        Timeframe::H1,
    )
    .unwrap();
    store
        .merge_and_save(&btc_spot, &candles, "https://www.okx.com")
        .unwrap();
    store
        .merge_and_save(
            &eth_swap,
            &sample_candles(40, start_ms, Timeframe::H1, 3_200.0),
            "https://www.okx.com",
        )
        .unwrap();

    let saved = vec![hline, trend, measure];
    store.save_drawings(&btc_spot, &saved).unwrap();
    assert_eq!(store.load_drawings(&btc_spot).unwrap(), saved);

    let all_ds = store.list_datasets().unwrap();
    assert_eq!(
        filter_watchlist_datasets(&all_ds, "", WatchlistMarketFilter::All).len(),
        2
    );
    assert_eq!(
        filter_watchlist_datasets(&all_ds, "", WatchlistMarketFilter::Spot).len(),
        1
    );
    assert_eq!(
        filter_watchlist_datasets(&all_ds, "eth", WatchlistMarketFilter::Swap).len(),
        1
    );
    assert_eq!(
        watchlist_row_test_id(&eth_swap),
        "chart-watchlist-row-okx-swap-eth-usdt-swap-1h"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn renderer_draws_indicators_subpanes_drawings_and_preview_in_light_and_dark() {
    let sz = size(px(1000.0), px(580.0));
    let candles = sample_candles(140, 1_736_121_600_000, Timeframe::M15, 46_000.0);
    let vp = ChartViewport::fit_latest(candles.len());
    let cache = IndicatorCache::compute(&candles, &ChartIndicatorsConfig::default());
    let drawings = vec![
        ChartDrawing::HorizontalLine {
            id: "hline-1".to_string(),
            price: candles[120].close,
            label: None,
            style: DrawingStyle::default(),
        },
        ChartDrawing::TrendLine {
            id: "trend-1".to_string(),
            start_time_ms: candles[90].open_time_ms,
            start_price: candles[90].low,
            end_time_ms: candles[130].open_time_ms,
            end_price: candles[130].high,
            style: DrawingStyle::default(),
        },
        ChartDrawing::MeasureRange {
            id: "measure-1".to_string(),
            start_time_ms: candles[100].open_time_ms,
            start_price: candles[100].open,
            end_time_ms: candles[125].open_time_ms,
            end_price: candles[125].close,
            style: DrawingStyle::default(),
        },
    ];
    let preview = DrawingPreview {
        tool: DrawingTool::MeasureRange,
        start: DrawingAnchor {
            time_ms: candles[110].open_time_ms,
            price: candles[110].low,
        },
        current: DrawingAnchor {
            time_ms: candles[135].open_time_ms,
            price: candles[135].high,
        },
    };

    for is_dark in [false, true] {
        let theme = if is_dark {
            KlineRenderTheme::dark(CandleColorScheme::GreenUpRedDown)
        } else {
            KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown)
        };
        let base_prefs = ChartDisplayPrefs {
            show_ma: false,
            show_ema: false,
            show_boll: false,
            sub_indicator: SubIndicator::None,
            show_volume: false,
            ..ChartDisplayPrefs::default()
        };
        let base_ops = build_kline_painter_with_overlays(
            sz,
            &candles,
            Timeframe::M15,
            &vp,
            None,
            &base_prefs,
            &theme,
            "BTC-USDT 现货",
            &ChartOverlays::default(),
        )
        .finish()
        .ops
        .len();

        for sub in [SubIndicator::Macd, SubIndicator::Rsi] {
            let full_prefs = ChartDisplayPrefs {
                show_ma: true,
                show_ema: true,
                show_boll: true,
                sub_indicator: sub,
                show_volume: false,
                ..ChartDisplayPrefs::default()
            };
            let overlays = ChartOverlays {
                indicators: Some(&cache),
                drawings: &drawings,
                preview: Some(preview),
                selected_drawing_id: Some("trend-1"),
            };
            let painted = build_kline_painter_with_overlays(
                sz,
                &candles,
                Timeframe::M15,
                &vp,
                Some(point(px(450.0), px(200.0))),
                &full_prefs,
                &theme,
                "BTC-USDT 现货",
                &overlays,
            )
            .finish();
            assert!(
                painted.ops.len() > base_ops + 30,
                "indicators, {sub:?} sub-pane, drawings, and preview should add drawing ops"
            );
            let label = &painted.nodes[0].label;
            assert!(label.contains("指标 MA/EMA/BOLL"), "label={label}");
            assert!(
                label.contains(&format!("副图 {}", sub.label())),
                "label={label}"
            );
            assert!(label.contains("画线 3"), "label={label}");
            assert!(label.contains("绘制中"), "label={label}");
            assert!(label.contains("选中画线"), "label={label}");
        }
    }
}

#[test]
fn headless_watchlist_indicators_subpanes_and_right_display_sync() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("watchlist_indicators");
    let store = MarketDataStore::new(&dir);

    let btc_spot = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();
    let eth_swap = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Swap,
        "ETH-USDT-SWAP",
        Timeframe::H1,
    )
    .unwrap();
    store
        .merge_and_save(
            &btc_spot,
            &sample_candles(120, 1_736_121_600_000, Timeframe::M15, 46_500.0),
            "https://www.okx.com",
        )
        .unwrap();
    store
        .merge_and_save(
            &eth_swap,
            &sample_candles(120, 1_736_121_600_000, Timeframe::H1, 3_200.0),
            "https://www.okx.com",
        )
        .unwrap();

    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: Some(RightSidebarTool::ChartDisplay),
    });

    app.wait_for("id:chart-watchlist")
        .expect("watchlist visible by default");
    app.wait_for("id:chart-indicator-readout")
        .expect("indicator readout visible");
    app.wait_for("id:chart-sub-indicator-bar")
        .expect("sub-indicator strip visible");

    let eth_row_sel = format!("id:{}", watchlist_row_test_id(&eth_swap));
    let btc_row_sel = format!("id:{}", watchlist_row_test_id(&btc_spot));
    app.wait_for(&eth_row_sel).expect("ETH row renders");
    app.wait_for(&btc_row_sel).expect("BTC row renders");

    // Market filter pills narrow the watchlist cleanly.
    app.press("id:chart-watchlist-filter-swap")
        .expect("filter swap");
    app.wait_for(&eth_row_sel).expect("ETH swap row remains");
    assert!(
        app.screen().layout(&btc_row_sel).unwrap().is_none(),
        "spot row should be filtered out under swap pill"
    );
    app.press("id:chart-watchlist-filter-all")
        .expect("restore all filter");
    app.wait_for(&btc_row_sel).expect("BTC row returns");

    // Search filters to ETH and clicking switches active dataset immediately.
    app.type_text("id:chart-watchlist-search", "ETH")
        .expect("search watchlist");
    app.wait_for(&eth_row_sel).expect("ETH matches search");
    app.press(&eth_row_sel).expect("click ETH watchlist row");
    assert_eq!(observed().selected, Some(eth_swap.clone()));

    // Collapse & restore watchlist via button and toolbar toggle, persisted to layout.json.
    app.press("id:chart-watchlist-collapse")
        .expect("collapse watchlist");
    assert!(!observed().chart_display.show_watchlist);
    assert!(!load_or_default_layout(&dir).0.chart_display.show_watchlist);
    app.press("id:chart-toggle-watchlist")
        .expect("reopen watchlist");
    app.wait_for("id:chart-watchlist")
        .expect("watchlist reappears");
    assert!(observed().chart_display.show_watchlist);

    // Indicator overlay pills & live readout.
    assert!(observed().chart_display.show_ma);
    app.press("id:chart-toggle-ema").expect("enable EMA");
    app.press("id:chart-toggle-boll").expect("enable BOLL");
    assert!(observed().chart_display.show_ema && observed().chart_display.show_boll);
    assert!(app.screen().matches("text:/EMA12/").unwrap());
    assert!(app.screen().matches("text:/BOLL/").unwrap());
    app.press("id:chart-toggle-ma").expect("disable MA");
    assert!(!observed().chart_display.show_ma);

    // Bottom sub-indicator tabs keep `sub_indicator` and `show_volume` synced.
    app.press("id:chart-sub-macd").expect("switch to MACD");
    assert_eq!(observed().chart_display.sub_indicator, SubIndicator::Macd);
    assert!(!observed().chart_display.show_volume);
    assert!(app.screen().matches("text:/DIF/").unwrap());

    app.press("id:chart-sub-rsi").expect("switch to RSI");
    assert_eq!(observed().chart_display.sub_indicator, SubIndicator::Rsi);
    assert!(app.screen().matches("text:/RSI14/").unwrap());

    app.press("id:chart-sub-none").expect("hide sub-pane");
    assert_eq!(observed().chart_display.sub_indicator, SubIndicator::None);

    app.press("id:chart-sub-volume").expect("back to volume");
    assert_eq!(observed().chart_display.sub_indicator, SubIndicator::Volume);
    assert!(observed().chart_display.show_volume);

    // Right sidebar ChartDisplay controls stay synced.
    app.press("id:chart-right-toggle-ma")
        .expect("toggle MA from right sidebar");
    assert!(observed().chart_display.show_ma);
    app.press("id:chart-right-sub-macd")
        .expect("select MACD from right sidebar");
    assert_eq!(observed().chart_display.sub_indicator, SubIndicator::Macd);
    assert_eq!(count_visible_windows_for_current_process(), 0);

    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn headless_drawing_tools_place_escape_undo_clear_and_persist_to_disk() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("drawing_tools");
    let store = MarketDataStore::new(&dir);
    let key = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();
    store
        .merge_and_save(
            &key,
            &sample_candles(120, 1_736_121_600_000, Timeframe::M15, 48_000.0),
            "https://www.okx.com",
        )
        .unwrap();

    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: None,
    });

    app.wait_for("id:chart-drawing-toolbar")
        .expect("drawing toolbar renders");
    app.wait_for("id:kline-canvas-node")
        .expect("canvas renders");

    let canvas_bounds = app
        .screen()
        .layout("id:chart-canvas-container")
        .unwrap()
        .expect("canvas layout")
        .bounds;
    let p1 = point(
        px(canvas_bounds.size.width.0 * 0.28),
        px(canvas_bounds.size.height.0 * 0.42),
    );
    let p2 = point(
        px(canvas_bounds.size.width.0 * 0.56),
        px(canvas_bounds.size.height.0 * 0.26),
    );

    // 1. Place HorizontalLine in 1 click -> persisted immediately to drawings.json.
    app.press("id:chart-tool-hline").expect("select hline tool");
    app.press_at("id:chart-canvas-container", p1)
        .expect("place horizontal line");
    let persisted = store.load_drawings(&key).unwrap();
    assert_eq!(persisted.len(), 1);
    assert!(matches!(persisted[0], ChartDrawing::HorizontalLine { .. }));
    assert!(app.screen().shows("画线 1"));

    // 2. TrendLine: 1st click starts anchor, Escape cancels it without adding; then 2 clicks place it.
    app.press("id:chart-tool-trendline")
        .expect("select trendline tool");
    app.press_at("id:chart-canvas-container", p1)
        .expect("start trendline anchor");
    assert!(app.screen().matches("text:/点击终点完成趋势线/").unwrap());
    app.press_key("escape")
        .expect("Escape cancels in-progress anchor");
    assert_eq!(store.load_drawings(&key).unwrap().len(), 1);
    assert!(app.screen().matches("text:/点击起点/").unwrap());

    app.press_at("id:chart-canvas-container", p1)
        .expect("trendline start");
    app.press_at("id:chart-canvas-container", p2)
        .expect("trendline end");
    let persisted = store.load_drawings(&key).unwrap();
    assert_eq!(persisted.len(), 2);
    assert!(matches!(persisted[1], ChartDrawing::TrendLine { .. }));

    // 3. MeasureRange: 2 clicks place shaded range and persist to disk.
    app.press("id:chart-tool-measure")
        .expect("select measure tool");
    app.press_at("id:chart-canvas-container", p1)
        .expect("measure start");
    app.press_at("id:chart-canvas-container", p2)
        .expect("measure end");
    let persisted = store.load_drawings(&key).unwrap();
    assert_eq!(persisted.len(), 3);
    assert!(matches!(persisted[2], ChartDrawing::MeasureRange { .. }));
    assert!(app.screen().shows("画线 3"));

    // Escape while idle returns to Cursor mode.
    app.press_key("escape").expect("Escape exits drawing tool");

    // 4. Undo pops the last drawing and updates drawings.json; Clear removes all drawings.
    app.press("id:chart-draw-undo").expect("undo last drawing");
    assert_eq!(store.load_drawings(&key).unwrap().len(), 2);
    assert!(app.screen().shows("画线 2"));

    app.press("id:chart-draw-clear").expect("clear drawings");
    assert!(store.load_drawings(&key).unwrap().is_empty());
    assert!(app.screen().shows("画线 0"));
    assert_eq!(count_visible_windows_for_current_process(), 0);

    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

fn parse_test_query(target: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some((_, qs)) = target.split_once('?') {
        for pair in qs.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                out.insert(k.to_string(), v.to_string());
            }
        }
    }
    out
}

#[test]
fn headless_incremental_update_fetches_and_merges_latest_candles() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("incremental_update");
    let store = MarketDataStore::new(&dir);
    let key = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();

    let key_1h =
        DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", Timeframe::H1).unwrap();

    let now_ms = Utc::now().timestamp_millis();
    let step = Timeframe::M15.millis();
    let latest_closed = Timeframe::M15.floor_ms(now_ms) - step;
    let seed_count = 40usize;
    let seed_start = latest_closed - (seed_count as i64 + 1) * step;
    let seeded_1h = sample_candles(20, seed_start, Timeframe::H1, 61_500.0);
    store
        .merge_and_save(&key_1h, &seeded_1h, "https://www.okx.com")
        .unwrap();
    let seeded = sample_candles(seed_count, seed_start, Timeframe::M15, 62_000.0);
    store
        .merge_and_save(&key, &seeded, "https://www.okx.com")
        .unwrap();

    let new_times = [latest_closed, latest_closed - step];
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock OKX server");
    listener.set_nonblocking(true).expect("set nonblocking");
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let server = std::thread::spawn(move || {
        while !stop_c.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let target = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or_default();
                    let after = parse_test_query(target)
                        .get("after")
                        .and_then(|v| v.parse::<i64>().ok())
                        .unwrap_or(i64::MAX);
                    let body = if after > new_times[0] {
                        let rows: Vec<String> = new_times
                            .iter()
                            .enumerate()
                            .map(|(i, &ts)| {
                                let open = 63_000.0 + (i as f64) * 20.0;
                                format!(
                                    r#"["{ts}","{open}","{}","{}","{}","25.0","25.0","1575000","1"]"#,
                                    open + 40.0,
                                    open - 30.0,
                                    open + 15.0
                                )
                            })
                            .collect();
                        format!(r#"{{"code":"0","msg":"","data":[{}]}}"#, rows.join(","))
                    } else {
                        r#"{"code":"0","msg":"","data":[]}"#.to_string()
                    };
                    let wire = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(wire.as_bytes());
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    *TEST_HARNESS_BASE_URL.lock().unwrap() = Some(base_url);
    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: None,
    });
    app.wait_for("id:chart-incremental-update")
        .expect("incremental update button mounts");
    if observed().selected.as_ref() != Some(&key) {
        app.press("id:chart-tf-15m")
            .expect("select 15m dataset before incremental update");
    }
    assert_eq!(observed().readout_total_count, 40);

    app.press("id:chart-incremental-update")
        .expect("trigger incremental update");
    app.wait_for("label:/共 42 根/")
        .expect("chart reloads with 2 newly merged candles");
    app.wait_for("text:/已增量更新 BTC-USDT 15m（当前共 42 根 K 线）/")
        .expect("update status banner transitions to completion message");
    assert_eq!(app.screen().count("id:chart-update-status"), Ok(1));
    assert!(
        !app.screen().shows("正在增量更新"),
        "status banner must not stay stuck on in-progress notice"
    );
    assert_eq!(observed().readout_total_count, 42);
    assert_eq!(store.load_candles(&key, None, None).unwrap().len(), 42);

    // Switching dataset clears the stale completed status banner cleanly.
    app.press("id:chart-tf-1h")
        .expect("switch to 1h dataset after update completes");
    app.wait_for_gone("id:chart-update-status", Duration::from_secs(2))
        .expect("stale update status banner clears on dataset switch");
    assert_eq!(count_visible_windows_for_current_process(), 0);

    stop.store(true, Ordering::SeqCst);
    let _ = server.join();
    *TEST_HARNESS_BASE_URL.lock().unwrap() = None;
    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn headless_incremental_update_http_error_surfaces_failure_banner() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("incremental_update_http_err");
    let store = MarketDataStore::new(&dir);
    let key = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();

    let now_ms = Utc::now().timestamp_millis();
    let step = Timeframe::M15.millis();
    let latest_closed = Timeframe::M15.floor_ms(now_ms) - step;
    let seed_count = 40usize;
    let seed_start = latest_closed - (seed_count as i64 + 1) * step;
    let seeded = sample_candles(seed_count, seed_start, Timeframe::M15, 62_000.0);
    store
        .merge_and_save(&key, &seeded, "https://www.okx.com")
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind failing mock OKX server");
    listener.set_nonblocking(true).expect("set nonblocking");
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let stop = Arc::new(AtomicBool::new(false));
    let stop_c = Arc::clone(&stop);
    let server = std::thread::spawn(move || {
        while !stop_c.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let body = "upstream gateway exploded";
                    let wire = format!(
                        "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(wire.as_bytes());
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    *TEST_HARNESS_BASE_URL.lock().unwrap() = Some(base_url);
    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: None,
    });
    app.wait_for("id:chart-incremental-update")
        .expect("incremental update button mounts");
    assert_eq!(observed().readout_total_count, 40);

    app.press("id:chart-incremental-update")
        .expect("trigger failing incremental update");
    app.wait_for("text:/增量更新失败（/")
        .expect("HTTP 500 surfaces failure message in chart-update-status");
    assert_eq!(app.screen().count("id:chart-update-status"), Ok(1));
    assert!(
        !app.screen().shows("正在增量更新"),
        "status banner must transition out of in-progress notice on HTTP 500"
    );
    assert_eq!(observed().readout_total_count, 40);
    assert_eq!(store.load_candles(&key, None, None).unwrap().len(), 40);

    app.press("id:chart-update-status-dismiss")
        .expect("dismiss error banner");
    app.wait_for_gone("id:chart-update-status", Duration::from_secs(2))
        .expect("error banner dismisses cleanly");
    assert_eq!(count_visible_windows_for_current_process(), 0);

    stop.store(true, Ordering::SeqCst);
    let _ = server.join();
    *TEST_HARNESS_BASE_URL.lock().unwrap() = None;
    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

// =========================================================================
// Customizable indicators, drawing selection, and floating toolbar
// =========================================================================

#[test]
fn indicator_cache_follows_custom_config_and_panel_helpers() {
    use crate::chart_page::indicator_panel::{
        cycle_width_tenths, indicator_summary, next_ma_line, parse_period, parse_std_dev_tenths,
        reset_indicator, IndicatorKind, MAX_MA_LINES,
    };

    let data = sample_candles(160, 1_736_121_600_000, Timeframe::M15, 45_000.0);
    let mut cfg = ChartIndicatorsConfig::default();
    cfg.ma.lines = vec![
        MaLineConfig::new(5, "#ef4444", 20),
        MaLineConfig::new(2000, "#10B981", 10),
        MaLineConfig::new(40, "not-a-color", 30),
    ];
    cfg.ma.lines[1].enabled = false;
    cfg.ema.lines = vec![MaLineConfig::new(9, "#0EA5E9", 15)];
    cfg.boll.period = 10;
    cfg.boll.std_dev_tenths = 15;
    cfg.macd.fast_period = 5;
    cfg.macd.slow_period = 13;
    cfg.macd.signal_period = 4;
    cfg.rsi.period = 7;

    let cache = IndicatorCache::compute(&data, &cfg);
    assert_eq!(cache.config, cfg);
    assert_eq!(cache.ma_lines.len(), 3);
    assert_eq!(cache.ma_lines[0].values, compute_sma(&data, 5));
    assert_eq!(cache.ma_lines[0].color, "#EF4444");
    assert!((cache.ma_lines[0].width_px - 2.0).abs() < 1e-6);
    assert!(cache.ma_lines[1].values.iter().all(Option::is_none));
    assert!(!cache.ma_lines[1].enabled);
    assert_eq!(
        cache.ma_lines[2].color, "#3B82F6",
        "malformed color falls back"
    );
    assert_eq!(cache.ema_lines.len(), 1);
    assert_eq!(cache.ema_lines[0].values, compute_ema(&data, 9));
    assert_eq!(cache.boll, compute_boll(&data, 10, 1.5));
    assert_eq!(cache.macd, compute_macd(&data, 5, 13, 4));
    assert_eq!(cache.rsi, compute_rsi(&data, 7));

    let readout = cache.readout_at(&data, data.len() - 1);
    let labels: Vec<&str> = readout.ma.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(labels, vec!["MA5", "MA40"], "disabled MA2000 is hidden");
    assert_eq!(readout.ema[0].label, "EMA9");

    // Panel helpers.
    let defaults = ChartIndicatorsConfig::default();
    let next = next_ma_line(&defaults.ma.lines).unwrap();
    assert_eq!(next.period, 5);
    let mut lines = defaults.ma.lines.clone();
    while let Some(line) = next_ma_line(&lines) {
        assert!(!lines.iter().any(|l| l.period == line.period));
        lines.push(line);
    }
    assert_eq!(lines.len(), MAX_MA_LINES);
    assert!(next_ma_line(&lines).is_none());

    let mut edited = cfg.clone();
    reset_indicator(&mut edited, IndicatorKind::Ma);
    assert_eq!(edited.ma, defaults.ma);
    assert_eq!(
        edited.boll, cfg.boll,
        "reset only touches the chosen indicator"
    );
    for kind in IndicatorKind::ALL {
        reset_indicator(&mut edited, kind);
    }
    assert_eq!(edited, defaults);

    assert_eq!(parse_period(" 14 ", 1, 2000), Some(14));
    assert_eq!(parse_period("0", 1, 2000), None);
    assert_eq!(parse_period("2001", 1, 2000), None);
    assert_eq!(parse_period("abc", 1, 2000), None);
    assert_eq!(parse_std_dev_tenths("2.0"), Some(20));
    assert_eq!(parse_std_dev_tenths("2.5"), Some(25));
    assert_eq!(parse_std_dev_tenths("9"), None);
    assert_eq!(cycle_width_tenths(10), 15);
    assert_eq!(cycle_width_tenths(30), 10);
    assert_eq!(cycle_width_tenths(42), 10);
    assert_eq!(
        indicator_summary(&defaults, IndicatorKind::Ma),
        "MA7 / MA25 / MA99"
    );
    assert_eq!(
        indicator_summary(&defaults, IndicatorKind::Macd),
        "MACD(12, 26, 9)"
    );
}

#[test]
fn drawing_hit_test_move_exact_position_and_toolbar_helpers() {
    use crate::chart_page::drawing_toolbar::{
        apply_exact_position, clamp_toolbar_pos, default_toolbar_pos, width_token,
        ExactPositionForm, DRAWING_COLOR_MATRIX, DRAWING_WIDTH_CHOICES, TOOLBAR_HEIGHT,
        TOOLBAR_WIDTH,
    };
    use crate::chart_page::drawings::{
        format_utc_datetime_input, hit_test_drawings, move_drawing, parse_utc_datetime_input,
        DrawingHitPart, BODY_HIT_TOLERANCE_PX,
    };
    use crate::chart_page::renderer::{drawing_stroke_color, hex_to_hsla, line_dash_pattern};
    use delta_app::market_data::DrawingLineStyle;

    let tf = Timeframe::M15;
    let candles = sample_candles(120, 1_736_121_600_000, tf, 46_000.0);
    let vp = ChartViewport::fit_latest(candles.len());
    let canvas = size(px(1000.0), px(600.0));
    let layout = ChartLayout::compute_for_sub_indicator(canvas, SubIndicator::None).unwrap();
    let bounds = vp.price_bounds(&candles);
    let y_of = |price: f64| {
        price_to_y(
            price,
            bounds.0,
            bounds.1,
            layout.plot_top,
            layout.plot_height,
        )
    };
    let x_of = |idx: usize| vp.bar_center_x(idx, layout.plot_width);
    let mid_price = (bounds.0 + bounds.1) * 0.5;

    let hline = ChartDrawing::HorizontalLine {
        id: "h".into(),
        price: mid_price,
        label: None,
        style: DrawingStyle::default(),
    };
    let trend = ChartDrawing::TrendLine {
        id: "t".into(),
        start_time_ms: candles[60].open_time_ms,
        start_price: bounds.0 + (bounds.1 - bounds.0) * 0.2,
        end_time_ms: candles[100].open_time_ms,
        end_price: bounds.0 + (bounds.1 - bounds.0) * 0.8,
        style: DrawingStyle::default(),
    };
    let drawings = vec![hline.clone(), trend.clone()];
    let hit = |x: f32, y: f32| {
        hit_test_drawings(
            point(px(x), px(y)),
            &drawings,
            &candles,
            tf,
            &layout,
            &vp,
            bounds,
            BODY_HIT_TOLERANCE_PX,
        )
    };

    // Handles beat bodies; newest-first ordering; misses return None.
    let start_y = y_of(bounds.0 + (bounds.1 - bounds.0) * 0.2);
    let h = hit(x_of(60) + 3.0, start_y - 2.0).unwrap();
    assert_eq!((h.id.as_str(), h.part), ("t", DrawingHitPart::StartHandle));
    let end_y = y_of(bounds.0 + (bounds.1 - bounds.0) * 0.8);
    assert_eq!(
        hit(x_of(100), end_y).unwrap().part,
        DrawingHitPart::EndHandle
    );
    let mid_x = (x_of(60) + x_of(100)) * 0.5;
    let mid_y = (start_y + end_y) * 0.5;
    let body = hit(mid_x, mid_y + 3.0).unwrap();
    assert_eq!((body.id.as_str(), body.part), ("t", DrawingHitPart::Body));
    let h_body = hit(x_of(20), y_of(mid_price) + 5.0).unwrap();
    assert_eq!(
        (h_body.id.as_str(), h_body.part),
        ("h", DrawingHitPart::Body)
    );
    assert!(hit(x_of(20), y_of(mid_price) + 40.0).is_none());
    assert!(hit(layout.y_axis_left + 10.0, y_of(mid_price)).is_none());

    // Moving: body shifts both points by whole bars; handles move one end; locked is a no-op.
    let moved = move_drawing(&trend, DrawingHitPart::Body, 2.4, 100.0, tf);
    let ChartDrawing::TrendLine {
        start_time_ms,
        end_time_ms,
        start_price,
        ..
    } = moved
    else {
        panic!("still a trend line");
    };
    assert_eq!(start_time_ms, candles[62].open_time_ms);
    assert_eq!(end_time_ms, candles[102].open_time_ms);
    assert!((start_price - (bounds.0 + (bounds.1 - bounds.0) * 0.2 + 100.0)).abs() < 1e-6);
    let end_only = move_drawing(&trend, DrawingHitPart::EndHandle, -3.0, 0.0, tf);
    if let ChartDrawing::TrendLine {
        start_time_ms,
        end_time_ms,
        ..
    } = end_only
    {
        assert_eq!(start_time_ms, candles[60].open_time_ms);
        assert_eq!(end_time_ms, candles[97].open_time_ms);
    }
    let clamped = move_drawing(&hline, DrawingHitPart::Body, 0.0, -1e12, tf);
    assert_eq!(clamped, hline, "prices never drop to <= 0");
    let mut locked = trend.clone();
    locked.style_mut().locked = true;
    assert_eq!(
        move_drawing(&locked, DrawingHitPart::Body, 5.0, 500.0, tf),
        locked
    );

    // UTC datetime formatting / parsing for the exact-position editor.
    let ts = 1_736_121_600_000_i64 + 15 * 60_000;
    assert_eq!(format_utc_datetime_input(ts), "2025-01-06 00:15");
    assert_eq!(parse_utc_datetime_input("2025-01-06 00:15"), Some(ts));
    assert_eq!(parse_utc_datetime_input("2025-01-06 00:15:00"), Some(ts));
    assert_eq!(
        parse_utc_datetime_input("2025-01-06T08:15:00+08:00"),
        Some(ts)
    );
    assert_eq!(parse_utc_datetime_input("yesterday"), None);

    let form = ExactPositionForm::from_drawing(&trend);
    assert_eq!(
        form.start_time,
        format_utc_datetime_input(candles[60].open_time_ms)
    );
    let edited = apply_exact_position(
        &trend,
        &ExactPositionForm {
            start_price: "45,000.5".into(),
            end_price: "47000".into(),
            end_time: "2025-01-06 00:15".into(),
            ..form.clone()
        },
    )
    .unwrap();
    if let ChartDrawing::TrendLine {
        start_price,
        end_price,
        end_time_ms,
        ..
    } = edited
    {
        assert!((start_price - 45_000.5).abs() < 1e-9);
        assert!((end_price - 47_000.0).abs() < 1e-9);
        assert_eq!(end_time_ms, ts);
    }
    assert!(apply_exact_position(
        &trend,
        &ExactPositionForm {
            end_time: "bad".into(),
            ..form
        }
    )
    .is_err());
    let hform = ExactPositionForm {
        price: "-1".into(),
        ..ExactPositionForm::from_drawing(&hline)
    };
    assert!(apply_exact_position(&hline, &hform).is_err());
    let labelled = apply_exact_position(
        &hline,
        &ExactPositionForm {
            price: "46800".into(),
            label: " 支撑 ".into(),
            ..ExactPositionForm::default()
        },
    )
    .unwrap();
    assert!(matches!(
        labelled,
        ChartDrawing::HorizontalLine { price, ref label, .. }
            if (price - 46_800.0).abs() < 1e-9 && label.as_deref() == Some("支撑")
    ));

    // Toolbar placement & widgets.
    let (dx, dy) = default_toolbar_pos(canvas);
    assert!((dx - (1000.0 - TOOLBAR_WIDTH) * 0.5).abs() < 1e-3 && dy > 0.0);
    assert_eq!(clamp_toolbar_pos((-50.0, -50.0), canvas), (0.0, 0.0));
    assert_eq!(
        clamp_toolbar_pos((5_000.0, 5_000.0), canvas),
        (1000.0 - TOOLBAR_WIDTH, 600.0 - TOOLBAR_HEIGHT)
    );
    assert_eq!(width_token(1.5), "1.5");
    assert_eq!(width_token(2.0), "2");
    assert_eq!(DRAWING_WIDTH_CHOICES, [1.0, 2.0, 3.0, 4.0]);
    assert_eq!(DRAWING_COLOR_MATRIX.len(), 80);
    assert_eq!(DRAWING_COLOR_MATRIX[0], "#FFFFFF");
    assert_eq!(DRAWING_COLOR_MATRIX[10], "#DC2626");
    assert_eq!(DRAWING_COLOR_MATRIX[16], "#3B82F6");
    for hex in DRAWING_COLOR_MATRIX {
        assert!(
            crate::settings::normalize_hex_color(hex).is_some(),
            "invalid matrix swatch {hex}"
        );
    }
    assert!(line_dash_pattern(DrawingLineStyle::Solid).is_empty());
    assert_eq!(
        line_dash_pattern(DrawingLineStyle::Dashed),
        &[Points(7.0), Points(4.0)]
    );
    assert_eq!(
        line_dash_pattern(DrawingLineStyle::Dotted),
        &[Points(3.0), Points(3.0)]
    );
    assert_eq!(
        line_dash_pattern(DrawingLineStyle::DashDot),
        &[Points(7.0), Points(3.0), Points(2.0), Points(3.0)]
    );
    assert_eq!(
        line_dash_pattern(DrawingLineStyle::DashDotDot),
        &[
            Points(7.0),
            Points(3.0),
            Points(2.0),
            Points(2.0),
            Points(2.0),
            Points(3.0),
        ]
    );
    let fallback: Hsla = rgb(0x000000).into();
    assert_ne!(hex_to_hsla("#EF4444", fallback), fallback);
    assert_eq!(hex_to_hsla("nope", fallback), fallback);

    // DrawingStyle opacity scales stroke alpha and legacy JSON without opacity_pct defaults to 100.
    let legacy_style: DrawingStyle =
        serde_json::from_str(r##"{"color":"#DC2626","line_width":2.0,"line_style":"dash_dot"}"##)
            .unwrap();
    assert_eq!(legacy_style.opacity_pct, 100);
    assert!((drawing_stroke_color(&legacy_style).a - 1.0).abs() < 1e-6);

    let translucent_style = DrawingStyle {
        color: "#DC2626".into(),
        line_width: 2.0,
        line_style: DrawingLineStyle::DashDotDot,
        opacity_pct: 40,
        locked: false,
        sync_all_timeframes: false,
    };
    assert!((drawing_stroke_color(&translucent_style).a - 0.4).abs() < 1e-6);

    // Pure Painter renders HorizontalLine, TrendLine, and MeasureRange cleanly across all 5 styles & opacity.
    let styled_drawings = vec![
        ChartDrawing::HorizontalLine {
            id: "hl-op".into(),
            price: mid_price,
            label: Some("40%".into()),
            style: translucent_style.clone(),
        },
        ChartDrawing::TrendLine {
            id: "tl-op".into(),
            start_time_ms: candles[60].open_time_ms,
            start_price: bounds.0 + (bounds.1 - bounds.0) * 0.2,
            end_time_ms: candles[100].open_time_ms,
            end_price: bounds.0 + (bounds.1 - bounds.0) * 0.8,
            style: DrawingStyle {
                line_style: DrawingLineStyle::DashDot,
                opacity_pct: 60,
                ..DrawingStyle::default()
            },
        },
        ChartDrawing::MeasureRange {
            id: "mr-op".into(),
            start_time_ms: candles[70].open_time_ms,
            start_price: bounds.0 + (bounds.1 - bounds.0) * 0.3,
            end_time_ms: candles[95].open_time_ms,
            end_price: bounds.0 + (bounds.1 - bounds.0) * 0.7,
            style: translucent_style,
        },
    ];
    let painted = build_kline_painter_with_overlays(
        canvas,
        &candles,
        tf,
        &vp,
        None,
        &ChartDisplayPrefs::default(),
        &KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown),
        "BTC-USDT 现货",
        &ChartOverlays {
            drawings: &styled_drawings,
            selected_drawing_id: Some("mr-op"),
            ..ChartOverlays::default()
        },
    )
    .finish();
    assert!(painted.ops.len() > 200);
}

fn seed_btc(dir: &std::path::Path, tfs: &[(Timeframe, usize)]) -> MarketDataStore {
    let store = MarketDataStore::new(dir);
    for &(tf, count) in tfs {
        let key = DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", tf).unwrap();
        store
            .merge_and_save(
                &key,
                &sample_candles(count, 1_736_121_600_000, tf, 46_500.0),
                "https://www.okx.com",
            )
            .unwrap();
    }
    store
}

fn clear_and_type(app: &mut Headless, selector: &str, value: &str) {
    app.clear(selector).expect("clear input");
    app.type_text(selector, value).expect("type into input");
}

#[test]
fn headless_indicator_panel_customizes_ma_ema_boll_macd_rsi_and_resets() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("indicator_panel");
    let _store = seed_btc(&dir, &[(Timeframe::M15, 160)]);

    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: Some(RightSidebarTool::ChartDisplay),
    });
    app.wait_for("id:chart-display-overview")
        .expect("ChartDisplay overview renders");
    app.wait_for("id:kline-canvas-node")
        .expect("canvas renders");
    assert_eq!(app.screen().count("id:chart-color-green-up").unwrap(), 0);
    assert_eq!(app.screen().count("id:chart-color-red-up").unwrap(), 0);
    assert!(app.screen().shows("MA7 / MA25 / MA99"));

    let ind = || observed().chart_display.indicators;

    // MA editor: add an entry, recolor, change width and period, delete one.
    app.press("id:chart-config-ma").expect("open MA editor");
    app.wait_for("id:ind-editor-ma").expect("MA editor renders");
    app.press("id:ind-ma-add").expect("add MA entry");
    assert_eq!(
        ind().ma.lines.iter().map(|l| l.period).collect::<Vec<_>>(),
        vec![7, 25, 99, 5]
    );
    app.wait_for("id:ind-ma-period-3")
        .expect("new period input");

    app.press("id:ind-ma-0-color").expect("open MA7 palette");
    app.wait_for("id:ind-ma-0-palette-swatch-5")
        .expect("palette swatches render");
    app.press("id:ind-ma-0-palette-swatch-5")
        .expect("pick palette color");
    assert_eq!(ind().ma.lines[0].color, "#EF4444");
    clear_and_type(&mut app, "id:ind-ma-0-palette-hex", "#123abc");
    assert_eq!(ind().ma.lines[0].color, "#123ABC");

    app.press("id:ind-ma-0-width").expect("cycle width");
    assert_eq!(ind().ma.lines[0].width_tenths, 15);

    clear_and_type(&mut app, "id:ind-ma-period-0", "14");
    assert_eq!(ind().ma.lines[0].period, 14);
    clear_and_type(&mut app, "id:ind-ma-period-0", "0");
    assert_eq!(
        ind().ma.lines[0].period,
        14,
        "out-of-range period is ignored"
    );
    clear_and_type(&mut app, "id:ind-ma-period-0", "14");

    app.press("id:ind-ma-1-enabled").expect("disable MA25");
    assert!(!ind().ma.lines[1].enabled);
    app.press("id:ind-ma-delete-1").expect("delete MA25");
    assert_eq!(
        ind().ma.lines.iter().map(|l| l.period).collect::<Vec<_>>(),
        vec![14, 99, 5]
    );
    assert!(app.screen().matches("text:/MA14 /").unwrap());
    let persisted = load_or_default_layout(&dir).0.chart_display.indicators;
    assert_eq!(persisted.ma, ind().ma, "MA edits persist to layout.json");

    app.press("id:ind-config-reset").expect("reset MA");
    assert_eq!(ind().ma, ChartIndicatorsConfig::default().ma);
    app.press("id:ind-config-back").expect("back to overview");
    app.wait_for("id:chart-display-overview")
        .expect("overview again");

    // EMA editor: add + delete.
    app.press("id:chart-config-ema").expect("open EMA editor");
    app.press("id:ind-ema-add").expect("add EMA entry");
    assert_eq!(ind().ema.lines.len(), 3);
    app.press("id:ind-ema-delete-0").expect("delete EMA12");
    assert_eq!(
        ind().ema.lines.iter().map(|l| l.period).collect::<Vec<_>>(),
        vec![26, 5]
    );
    app.press("id:ind-config-back").expect("back");

    // BOLL editor.
    app.press("id:chart-config-boll").expect("open BOLL editor");
    clear_and_type(&mut app, "id:ind-boll-period", "30");
    clear_and_type(&mut app, "id:ind-boll-stddev", "2.5");
    app.press("id:ind-boll-upper-enabled")
        .expect("hide upper band");
    app.press("id:ind-boll-middle-width")
        .expect("cycle mid width");
    assert_eq!(ind().boll.period, 30);
    assert_eq!(ind().boll.std_dev_tenths, 25);
    assert!(!ind().boll.upper.enabled);
    assert_eq!(ind().boll.middle.width_tenths, 15);
    app.press("id:ind-config-reset").expect("reset BOLL");
    assert_eq!(ind().boll, ChartIndicatorsConfig::default().boll);
    app.press("id:ind-config-back").expect("back");

    // MACD editor.
    app.press("id:chart-config-macd").expect("open MACD editor");
    clear_and_type(&mut app, "id:ind-macd-fast", "8");
    clear_and_type(&mut app, "id:ind-macd-slow", "21");
    clear_and_type(&mut app, "id:ind-macd-signal", "5");
    app.press("id:ind-macd-hist-color")
        .expect("open hist palette");
    app.press("id:ind-macd-hist-palette-swatch-2")
        .expect("pick hist color");
    let macd = ind().macd;
    assert_eq!(
        (macd.fast_period, macd.slow_period, macd.signal_period),
        (8, 21, 5)
    );
    assert_eq!(macd.hist.color, "#D946EF");
    app.press("id:chart-sub-macd").expect("show MACD sub-pane");
    assert!(app.screen().matches("label:/副图 MACD/").unwrap());
    app.press("id:ind-config-back").expect("back");

    // RSI editor with custom bounds, then reset.
    app.press("id:chart-config-rsi").expect("open RSI editor");
    clear_and_type(&mut app, "id:ind-rsi-period", "9");
    clear_and_type(&mut app, "id:ind-rsi-overbought", "80");
    clear_and_type(&mut app, "id:ind-rsi-oversold", "20");
    let rsi = ind().rsi;
    assert_eq!((rsi.period, rsi.overbought, rsi.oversold), (9, 80, 20));
    app.press("id:chart-sub-rsi").expect("show RSI sub-pane");
    assert!(app.screen().matches("text:/RSI9 /").unwrap());
    app.press("id:ind-config-reset").expect("reset RSI");
    assert_eq!(ind().rsi, ChartIndicatorsConfig::default().rsi);
    assert_eq!(
        load_or_default_layout(&dir).0.chart_display.indicators.macd,
        macd,
        "MACD edits survive other resets"
    );
    assert_eq!(count_visible_windows_for_current_process(), 0);

    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn headless_drawing_selection_floating_toolbar_sync_exact_edit_and_single_delete() {
    let _guard = TEST_HARNESS_LOCK.lock().unwrap();
    let dir = temp_dir("drawing_toolbar");
    let store = seed_btc(&dir, &[(Timeframe::H1, 100), (Timeframe::M15, 160)]);
    let key_15m = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();
    let key_1h =
        DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", Timeframe::H1).unwrap();

    let mut app = start_desktop_headless(HarnessConfig {
        data_dir: Some(dir.clone()),
        show_right_tool: None,
    });
    app.wait_for("id:kline-canvas-node")
        .expect("canvas renders");
    if observed().selected.as_ref() != Some(&key_15m) {
        app.press("id:chart-tf-15m").expect("switch to 15m");
    }
    assert_eq!(observed().selected.as_ref(), Some(&key_15m));

    let canvas = app
        .screen()
        .layout("id:chart-canvas-container")
        .unwrap()
        .expect("canvas layout")
        .bounds;
    let (w, h) = (canvas.size.width.0, canvas.size.height.0);
    let center = point(px(w * 0.5), px(h * 0.5));

    // Place a horizontal line at the canvas center, then return to Cursor mode.
    app.press("id:chart-tool-hline").expect("hline tool");
    app.press_at("id:chart-canvas-container", center)
        .expect("place hline");
    app.press_key("escape").expect("exit drawing tool");
    let local = store.load_drawings(&key_15m).unwrap();
    assert_eq!(local.len(), 1);
    let hline_id = local[0].id().to_string();
    let price_of = |list: &[ChartDrawing], id: &str| -> f64 {
        match list.iter().find(|d| d.id() == id) {
            Some(ChartDrawing::HorizontalLine { price, .. }) => *price,
            other => panic!("hline missing: {other:?}"),
        }
    };
    let original_price = price_of(&local, &hline_id);

    // Clicking the drawing selects it and shows the floating toolbar.
    assert_eq!(
        app.screen().count("id:drawing-floating-toolbar").unwrap(),
        0
    );
    app.press_at("id:chart-canvas-container", center)
        .expect("select hline");
    app.wait_for("id:drawing-floating-toolbar")
        .expect("floating toolbar appears");
    assert!(app.screen().matches("label:/选中画线/").unwrap());

    // Drag the toolbar by its grip; it moves and stays inside the canvas.
    let before = app
        .screen()
        .layout("id:drawing-floating-toolbar")
        .unwrap()
        .unwrap()
        .bounds;
    app.drag(
        "id:drawing-float-drag-handle",
        point(px(-120.0), px(80.0)),
        DragOptions::default(),
    )
    .expect("drag toolbar");
    let after = app
        .screen()
        .layout("id:drawing-floating-toolbar")
        .unwrap()
        .unwrap()
        .bounds;
    assert!(
        after.origin.x.0 < before.origin.x.0 - 40.0,
        "{before:?} -> {after:?}"
    );
    assert!(
        after.origin.y.0 > before.origin.y.0 + 30.0,
        "{before:?} -> {after:?}"
    );
    assert!(after.origin.x.0 >= canvas.origin.x.0 - 0.5);

    // Color (80-swatch matrix + opacity slider), visual width (1..=4px), and 5 line styles persist cleanly.
    app.press("id:drawing-float-color").expect("open color");
    app.wait_for("id:drawing-color-popover")
        .expect("color popover");
    app.wait_for("id:drawing-color-swatch-0")
        .expect("first grayscale swatch");
    app.wait_for("id:drawing-color-swatch-79")
        .expect("last dark shade swatch");
    app.wait_for("id:drawing-opacity-slider")
        .expect("opacity slider");
    app.wait_for("id:drawing-opacity-value")
        .expect("opacity value badge");
    assert!(app.screen().shows("100%"));
    app.press("id:drawing-color-swatch-10")
        .expect("pick vivid red from row 1");
    assert_eq!(
        store.load_drawings(&key_15m).unwrap()[0].style().color,
        "#DC2626"
    );
    app.press("id:drawing-color-swatch-79")
        .expect("pick dark pink shade from row 7");
    assert_eq!(
        store.load_drawings(&key_15m).unwrap()[0].style().color,
        "#831843"
    );
    clear_and_type(&mut app, "id:drawing-color-hex", "#ef4444");
    assert_eq!(
        store.load_drawings(&key_15m).unwrap()[0].style().color,
        "#EF4444"
    );
    app.drag(
        "label:透明度",
        point(px(-80.0), px(0.0)),
        DragOptions::default(),
    )
    .expect("drag opacity slider left");
    let dragged_opacity = store.load_drawings(&key_15m).unwrap()[0]
        .style()
        .opacity_pct;
    assert!(
        (10..100).contains(&dragged_opacity),
        "opacity should decrease within 10..100 after dragging left, got {dragged_opacity}"
    );
    assert!(app.screen().shows(&format!("{dragged_opacity}%")));

    app.press("id:drawing-float-width").expect("open width");
    app.wait_for("id:drawing-width-popover")
        .expect("width popover");
    app.press("id:drawing-width-2").expect("pick 2px");
    assert!((store.load_drawings(&key_15m).unwrap()[0].style().line_width - 2.0).abs() < 1e-6);
    app.press("id:drawing-float-width")
        .expect("open width again");
    app.press("id:drawing-width-3").expect("pick 3px");
    assert!((store.load_drawings(&key_15m).unwrap()[0].style().line_width - 3.0).abs() < 1e-6);

    app.press("id:drawing-float-style").expect("open style");
    app.wait_for("id:drawing-style-popover")
        .expect("style popover");
    app.press("id:drawing-style-dashed").expect("pick dashed");
    assert_eq!(
        store.load_drawings(&key_15m).unwrap()[0].style().line_style,
        delta_app::market_data::DrawingLineStyle::Dashed
    );
    app.press("id:drawing-float-style")
        .expect("open style for dash_dot");
    app.press("id:drawing-style-dash_dot")
        .expect("pick dash_dot");
    assert_eq!(
        store.load_drawings(&key_15m).unwrap()[0].style().line_style,
        delta_app::market_data::DrawingLineStyle::DashDot
    );
    app.press("id:drawing-float-style")
        .expect("open style for dash_dot_dot");
    app.press("id:drawing-style-dash_dot_dot")
        .expect("pick dash_dot_dot");
    assert_eq!(
        store.load_drawings(&key_15m).unwrap()[0].style().line_style,
        delta_app::market_data::DrawingLineStyle::DashDotDot
    );

    // Dragging the unlocked selected line moves it and persists on release.
    app.drag(
        "id:chart-canvas-container",
        point(px(0.0), px(40.0)),
        DragOptions::default(),
    )
    .expect("drag drawing");
    let moved_price = price_of(&store.load_drawings(&key_15m).unwrap(), &hline_id);
    assert!(
        moved_price < original_price,
        "dragging down lowers the price: {original_price} -> {moved_price}"
    );

    // Locked drawings do not move.
    app.press("id:drawing-float-lock").expect("lock");
    assert!(store.load_drawings(&key_15m).unwrap()[0].is_locked());
    assert!(app.screen().matches("label:/已锁定/").unwrap());
    let canvas_mid_on_line = moved_price;
    app.drag(
        "id:chart-canvas-container",
        point(px(0.0), px(40.0)),
        DragOptions::default(),
    )
    .expect("drag locked drawing");
    assert_eq!(
        price_of(&store.load_drawings(&key_15m).unwrap(), &hline_id),
        canvas_mid_on_line
    );

    // Sync across timeframes -> symbol-level synced file, visible on 1h.
    app.press("id:drawing-float-sync").expect("sync");
    assert!(store.load_drawings(&key_15m).unwrap().is_empty());
    let synced = store
        .load_symbol_synced_drawings(ExchangeId::Okx, MarketType::Spot, "BTC-USDT")
        .unwrap();
    assert_eq!(synced.len(), 1);
    assert!(synced[0].is_locked());
    app.press("id:chart-tf-1h").expect("switch to 1h");
    assert_eq!(observed().selected.as_ref(), Some(&key_1h));
    assert!(app.screen().shows("画线 1"));
    app.wait_for("id:drawing-floating-toolbar")
        .expect("synced drawing stays selected on 1h");

    // Escape closes an open popover first, then deselects.
    app.press("id:drawing-float-style").expect("open style");
    app.wait_for("id:drawing-style-popover")
        .expect("style popover");
    app.press_key("escape").expect("escape popover");
    assert_eq!(app.screen().count("id:drawing-style-popover").unwrap(), 0);
    assert_eq!(
        app.screen().count("id:drawing-floating-toolbar").unwrap(),
        1
    );

    // Exact numeric position editor with validation.
    app.press("id:drawing-float-settings")
        .expect("open settings");
    app.wait_for("id:drawing-settings-popover")
        .expect("settings popover");
    clear_and_type(&mut app, "id:drawing-pos-price", "abc");
    app.press("id:drawing-pos-apply").expect("apply invalid");
    app.wait_for("id:drawing-pos-error")
        .expect("validation error");
    clear_and_type(&mut app, "id:drawing-pos-price", "47000");
    clear_and_type(&mut app, "id:drawing-pos-label", "阻力");
    app.press("id:drawing-pos-apply")
        .expect("apply exact price");
    let effective = store.load_effective_drawings(&key_1h).unwrap();
    assert!((price_of(&effective, &hline_id) - 47_000.0).abs() < 1e-9);
    assert!(matches!(
        &effective[0],
        ChartDrawing::HorizontalLine { label: Some(l), .. } if l == "阻力"
    ));
    assert_eq!(store.load_effective_drawings(&key_15m).unwrap().len(), 1);

    app.press_key("escape").expect("deselect");
    assert_eq!(
        app.screen().count("id:drawing-floating-toolbar").unwrap(),
        0
    );

    // A local 1h trend line: select by its start handle, edit exactly, then single-delete it.
    let p1 = point(px(w * 0.30), px(h * 0.40));
    let p2 = point(px(w * 0.55), px(h * 0.25));
    app.press("id:chart-tool-trendline").expect("trend tool");
    app.press_at("id:chart-canvas-container", p1)
        .expect("start");
    app.press_at("id:chart-canvas-container", p2).expect("end");
    app.press_key("escape").expect("cursor mode");
    assert_eq!(store.load_drawings(&key_1h).unwrap().len(), 1);
    app.press_at("id:chart-canvas-container", p1)
        .expect("select trend by handle");
    app.wait_for("id:drawing-floating-toolbar")
        .expect("toolbar");
    app.press("id:drawing-float-settings").expect("settings");
    app.wait_for("id:drawing-pos-start-time")
        .expect("trend fields");
    clear_and_type(&mut app, "id:drawing-pos-end-price", "48000");
    clear_and_type(&mut app, "id:drawing-pos-end-time", "2025-01-08 12:00");
    app.press("id:drawing-pos-apply").expect("apply trend");
    let trend = store.load_drawings(&key_1h).unwrap()[0].clone();
    assert!(matches!(
        trend,
        ChartDrawing::TrendLine { end_price, end_time_ms, .. }
            if (end_price - 48_000.0).abs() < 1e-9
                && end_time_ms == parse_ms("2025-01-08T12:00:00Z")
    ));
    app.press("id:drawing-float-delete").expect("delete trend");
    assert!(store.load_drawings(&key_1h).unwrap().is_empty());
    assert_eq!(
        store.load_effective_drawings(&key_1h).unwrap().len(),
        1,
        "single delete keeps the synced horizontal line"
    );
    assert_eq!(
        app.screen().count("id:drawing-floating-toolbar").unwrap(),
        0
    );

    // Delete key removes only the selected drawing; empty clicks deselect.
    let p3 = point(px(w * 0.20), px(h * 0.30));
    app.press("id:chart-tool-hline").expect("hline tool");
    app.press_at("id:chart-canvas-container", p3)
        .expect("place");
    app.press_key("escape").expect("cursor");
    app.press_at("id:chart-canvas-container", p3)
        .expect("select");
    app.wait_for("id:drawing-floating-toolbar")
        .expect("toolbar");
    app.press_at(
        "id:chart-canvas-container",
        point(px(w * 0.20), px(h * 0.62)),
    )
    .expect("click empty space");
    assert_eq!(
        app.screen().count("id:drawing-floating-toolbar").unwrap(),
        0
    );
    app.press_at("id:chart-canvas-container", p3)
        .expect("reselect");
    app.press_key("delete").expect("Delete key");
    assert!(store.load_drawings(&key_1h).unwrap().is_empty());
    assert_eq!(store.load_effective_drawings(&key_1h).unwrap().len(), 1);
    assert_eq!(count_visible_windows_for_current_process(), 0);

    *TEST_HARNESS_CONFIG.lock().unwrap() = None;
    fs::remove_dir_all(&dir).unwrap();
}

fn parse_ms(rfc3339: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(rfc3339)
        .unwrap()
        .timestamp_millis()
}
