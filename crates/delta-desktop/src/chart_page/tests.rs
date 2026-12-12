//! Comprehensive pure math, pure `Painter`, and `nsh-testing::Headless` integration tests
//! for the interactive K-line candlestick chart page (D-25 quiet, 0 visible windows).

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use delta_app::count_visible_windows_for_current_process;
use delta_app::market_data::{
    Candle, DatasetKey, ExchangeId, MarketDataStore, MarketType, Timeframe,
};
use nsh_core::platform::{ColorScheme, Os};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_longbridge::{provide_theme_scope_with, theme::ScopeTokens};
use nsh_testing::{DragOptions, Headless};

use crate::chart_page::header::{
    build_symbol_items, parse_symbol_group_key, resolve_symbol_switch, symbol_group_key,
    timeframe_zh_label,
};
use crate::chart_page::renderer::{build_kline_painter, KlineRenderTheme};
use crate::chart_page::viewport::{
    nice_price_ticks, price_to_y, time_ticks, visible_high_low, y_to_price, ChartLayout,
    ChartViewport, MAX_VISIBLE_BARS, MIN_VISIBLE_BARS,
};
use crate::chart_page::{chart_page, chart_right_tool};
use crate::settings::{
    ActivePage, CandleColorScheme, ChartDisplayPrefs, RightSidebarTool, ShellLayoutConfig,
};
use crate::state::WorkspaceState;

static TEST_HARNESS_LOCK: Mutex<()> = Mutex::new(());
static TEST_HARNESS_CONFIG: Mutex<Option<HarnessConfig>> = Mutex::new(None);
static TEST_OBSERVED_STATE: Mutex<Option<ObservedSnapshot>> = Mutex::new(None);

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

    // ChartRightTool(ChartDisplay) toggles update `WorkspaceState::chart_display`.
    assert_eq!(
        observed().chart_display.candle_colors,
        CandleColorScheme::GreenUpRedDown
    );
    app.press("id:chart-color-red-up")
        .expect("switch to red-up color scheme");
    assert_eq!(
        observed().chart_display.candle_colors,
        CandleColorScheme::RedUpGreenDown
    );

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
