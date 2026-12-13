//! Deterministic headless NSH layout/geometry assertions and Direct2D offscreen PNG export
//! for DELTA's pure-Rust 3-zone OKX K-line Chart Pro, Dual-Pane Master-Detail Data Workbench,
//! standalone Settings window, and D-43 clean shell baseline.
//!
//! Runs with zero visible OS windows (`D-25`). Setting `DELTA_EXPORT_DOCS_SHOTS=1` writes
//! crisp dual-theme high-DPI screenshots (`1920x1200`, `1280x800 @ 1.5x`) to:
//! - `docs/assets/hero-shell-{light,dark}.png` (3-Zone K-Line Chart Pro)
//! - `docs/assets/data-workbench-{light,dark}.png` (Dual-Pane Data Workbench)

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use delta_app::market_data::{
    Candle, ChartDrawing, DatasetKey, DrawingLineStyle, DrawingStyle, ExchangeId, MarketDataStore,
    MarketType, Timeframe,
};
use delta_app::{apply_process_quiet_guards, count_visible_windows_for_current_process};
use delta_desktop::chart_page::indicators::IndicatorCache;
use delta_desktop::chart_page::{
    build_kline_painter_with_overlays, ChartOverlays, ChartViewport, KlineRenderTheme,
};
use delta_desktop::data_page::preview::build_preview_data;
use delta_desktop::settings::{
    ActivePage, CandleColorScheme, ChartDisplayPrefs, RightSidebarTool, ShellLayoutConfig,
    SubIndicator, ThemeMode,
};
use delta_desktop::settings_window::mount_settings_window_with_state;
use delta_desktop::state::{format_bytes, format_price, WorkspaceState};
use delta_desktop::workspace::mount_workspace_with_state;
use delta_desktop::{EmptyShellPage, ShellApp};
use nsh_core::color::rgba;
use nsh_core::geometry::{point, px, size};
use nsh_core::prelude::*;
use nsh_core::{Bounds, Hsla, NodeId, Points, ROOT_ID};
use nsh_engine::{ColorScheme, EngineConfig, Environment, Idiom, Os, Root};
use nsh_testing::{Headless, LayoutNode};

const DEFAULT_VIEWPORT: (f32, f32) = (1280.0, 800.0);
const MIN_VIEWPORT: (f32, f32) = (960.0, 600.0);
const WIDE_VIEWPORT: (f32, f32) = (1440.0, 900.0);
const SETTINGS_VIEWPORT: (f32, f32) = (760.0, 540.0);
const LAYOUT_EPSILON: f32 = 1.0;
const CENTER_EPSILON: f32 = 2.0;

#[derive(Debug, Clone)]
struct SurfaceThemeReport {
    viewport: (f32, f32),
    scheme: ColorScheme,
    root_bounds: Bounds<Points>,
    node_count: usize,
    bg_rgba: u32,
    fg_rgba: u32,
    bg_luminance: f32,
    fg_luminance: f32,
    contrast_ratio: f32,
}

#[derive(Clone)]
struct HeadlessSeed {
    data_dir: PathBuf,
    active_page: ActivePage,
    theme_mode: ThemeMode,
    right_sidebar_open: bool,
    right_sidebar_tool: RightSidebarTool,
}

static HEADLESS_SEED_LOCK: Mutex<()> = Mutex::new(());
static PENDING_SEED: Mutex<Option<HeadlessSeed>> = Mutex::new(None);

fn hsla_from_packed(packed_rgba: u32) -> Hsla {
    Hsla::from(rgba(packed_rgba))
}

fn hex_rgb(packed_rgba: u32) -> String {
    format!("#{:06x}", packed_rgba >> 8)
}

fn assert_finite_bounds(bounds: Bounds<Points>, label: &str) {
    let x = bounds.origin.x.0;
    let y = bounds.origin.y.0;
    let w = bounds.size.width.0;
    let h = bounds.size.height.0;
    assert!(
        x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite(),
        "{label}: non-finite bounds ({x}, {y}, {w}, {h})"
    );
    assert!(
        w >= 0.0 && h >= 0.0,
        "{label}: negative dimensions ({w}x{h})"
    );
}

fn assert_within_bounds(inner: Bounds<Points>, outer: Bounds<Points>, label: &str) {
    let in_l = inner.origin.x.0;
    let in_t = inner.origin.y.0;
    let in_r = in_l + inner.size.width.0;
    let in_b = in_t + inner.size.height.0;

    let out_l = outer.origin.x.0;
    let out_t = outer.origin.y.0;
    let out_r = out_l + outer.size.width.0;
    let out_b = out_t + outer.size.height.0;

    assert!(
        in_l >= out_l - LAYOUT_EPSILON
            && in_t >= out_t - LAYOUT_EPSILON
            && in_r <= out_r + LAYOUT_EPSILON
            && in_b <= out_b + LAYOUT_EPSILON,
        "{label}: inner [{in_l:.2}, {in_t:.2}, {in_r:.2}, {in_b:.2}] overflows outer [{out_l:.2}, {out_t:.2}, {out_r:.2}, {out_b:.2}]"
    );
}

fn bounds_strictly_overlap(a: Bounds<Points>, b: Bounds<Points>) -> bool {
    let a_l = a.origin.x.0;
    let a_t = a.origin.y.0;
    let a_r = a_l + a.size.width.0;
    let a_b = a_t + a.size.height.0;

    let b_l = b.origin.x.0;
    let b_t = b.origin.y.0;
    let b_r = b_l + b.size.width.0;
    let b_b = b_t + b.size.height.0;

    a_l + LAYOUT_EPSILON < b_r
        && b_l + LAYOUT_EPSILON < a_r
        && a_t + LAYOUT_EPSILON < b_b
        && b_t + LAYOUT_EPSILON < a_b
}

/// Deterministic realistic BTC-USDT 15m candle series (`count` bars ending at 2026-12-12 16:00 UTC)
/// with realistic bullish swing, consolidation, breakout, and pullback wave geometry.
fn sample_btc_candles(count: usize) -> Vec<Candle> {
    let step_ms = Timeframe::M15.millis();
    // 2026-12-12T16:00:00Z = 1797091200000 ms
    let end_ms: i64 = 1_797_091_200_000;
    let start_ms = end_ms - (count as i64) * step_ms;

    let mut candles = Vec::with_capacity(count);
    let mut price = 91_420.0_f64;

    for i in 0..count {
        let t = i as f64;
        // Multi-harmonic drift creating realistic swing lows, breakout trend, and consolidation.
        let trend = if i < 22 {
            (t - 10.0) * 14.0
        } else if i < 52 {
            160.0 + ((t - 22.0) * 0.14).sin() * 260.0
        } else if i < 74 {
            210.0 - (t - 52.0) * 8.0
        } else {
            135.0 + ((t - 74.0) * 0.25).cos() * 140.0
        };
        let wave = (t * 0.42).sin() * 240.0 + (t * 0.91).cos() * 145.0;
        let open = price;
        let delta = trend * 0.38 + wave * 0.62;
        let close = (open + delta).clamp(89_800.0, 99_400.0);
        let upper_wick = 70.0 + ((t * 1.37).sin().abs()) * 210.0;
        let lower_wick = 65.0 + ((t * 1.13).cos().abs()) * 195.0;
        let high = open.max(close) + upper_wick;
        let low = (open.min(close) - lower_wick).max(89_200.0);
        let body_ratio = (close - open).abs() / 180.0;
        let volume = 38.0 + body_ratio * 62.0 + ((t * 0.77).sin().abs()) * 48.0;
        let quote_volume = volume * ((open + close) * 0.5);

        candles.push(Candle {
            open_time_ms: start_ms + (i as i64) * step_ms,
            open: (open * 100.0).round() / 100.0,
            high: (high * 100.0).round() / 100.0,
            low: (low * 100.0).round() / 100.0,
            close: (close * 100.0).round() / 100.0,
            volume: (volume * 100.0).round() / 100.0,
            quote_volume: (quote_volume * 100.0).round() / 100.0,
        });
        price = close;
    }

    candles
}

fn sample_alt_candles(count: usize, base_price: f64, tf: Timeframe, drift: f64) -> Vec<Candle> {
    let step_ms = tf.millis();
    let end_ms: i64 = 1_797_091_200_000;
    let start_ms = end_ms - (count as i64) * step_ms;
    let mut candles = Vec::with_capacity(count);
    let mut price = base_price;
    for i in 0..count {
        let t = i as f64;
        let open = price;
        let close = (open + drift + (t * 0.55).sin() * (base_price * 0.006)).max(base_price * 0.75);
        let high = open.max(close) + base_price * 0.004;
        let low = (open.min(close) - base_price * 0.004).max(base_price * 0.7);
        let volume = 420.0 + ((t * 0.83).cos().abs()) * 310.0;
        candles.push(Candle {
            open_time_ms: start_ms + (i as i64) * step_ms,
            open: (open * 100.0).round() / 100.0,
            high: (high * 100.0).round() / 100.0,
            low: (low * 100.0).round() / 100.0,
            close: (close * 100.0).round() / 100.0,
            volume: (volume * 100.0).round() / 100.0,
            quote_volume: (volume * close * 100.0).round() / 100.0,
        });
        price = close;
    }
    candles
}

fn sample_btc_drawings(candles: &[Candle]) -> Vec<ChartDrawing> {
    let support_price = candles
        .iter()
        .skip(18)
        .take(28)
        .map(|c| c.low)
        .fold(f64::INFINITY, f64::min)
        + 120.0;
    let start_idx = 28usize.min(candles.len().saturating_sub(2));
    let end_idx = 66usize.min(candles.len().saturating_sub(1));
    let m_start = 46usize.min(candles.len().saturating_sub(2));
    let m_end = 68usize.min(candles.len().saturating_sub(1));

    vec![
        ChartDrawing::HorizontalLine {
            id: "draw-support-1".to_string(),
            price: (support_price * 10.0).round() / 10.0,
            label: Some("关键支撑".to_string()),
            style: DrawingStyle {
                color: "#3B82F6".to_string(),
                line_width: 1.5,
                line_style: DrawingLineStyle::Dashed,
                opacity_pct: 90,
                locked: false,
                sync_all_timeframes: true,
            },
        },
        ChartDrawing::TrendLine {
            id: "draw-trend-1".to_string(),
            start_time_ms: candles[start_idx].open_time_ms,
            start_price: candles[start_idx].low,
            end_time_ms: candles[end_idx].open_time_ms,
            end_price: candles[end_idx].high * 0.998,
            style: DrawingStyle {
                color: "#F97316".to_string(),
                line_width: 2.0,
                line_style: DrawingLineStyle::Solid,
                opacity_pct: 100,
                locked: false,
                sync_all_timeframes: true,
            },
        },
        ChartDrawing::MeasureRange {
            id: "draw-measure-1".to_string(),
            start_time_ms: candles[m_start].open_time_ms,
            start_price: candles[m_start].low,
            end_time_ms: candles[m_end].open_time_ms,
            end_price: candles[m_end].high,
            style: DrawingStyle {
                color: "#06B6D4".to_string(),
                line_width: 1.5,
                line_style: DrawingLineStyle::DashDot,
                opacity_pct: 85,
                locked: false,
                sync_all_timeframes: false,
            },
        },
    ]
}

fn create_seeded_data_dir(tag: &str) -> PathBuf {
    let dir = std::env::var_os("DELTA_TEST_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!(
            "delta_uishots_seed_{tag}_{}",
            uuid::Uuid::new_v4().simple()
        ));
    fs::create_dir_all(&dir).expect("create temp seeded data dir");
    let store = MarketDataStore::new(&dir);

    let btc_key = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .expect("valid BTC key");
    let eth_key = DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "ETH-USDT", Timeframe::H1)
        .expect("valid ETH key");
    let sol_key = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Swap,
        "SOL-USDT",
        Timeframe::M15,
    )
    .expect("valid SOL key");

    let btc_candles = sample_btc_candles(90);
    let eth_candles = sample_alt_candles(64, 3_320.0, Timeframe::H1, 1.8);
    let sol_candles = sample_alt_candles(64, 218.5, Timeframe::M15, -0.06);

    store
        .merge_and_save(&sol_key, &sol_candles, "fixture://okx/swap/sol-usdt/15m")
        .expect("save SOL candles");
    store
        .merge_and_save(&eth_key, &eth_candles, "fixture://okx/spot/eth-usdt/1h")
        .expect("save ETH candles");
    store
        .merge_and_save(&btc_key, &btc_candles, "fixture://okx/spot/btc-usdt/15m")
        .expect("save BTC candles");
    store
        .save_effective_drawings(&btc_key, &sample_btc_drawings(&btc_candles))
        .expect("save BTC drawings");

    dir
}

#[component]
fn SeededWorkspaceHarness() -> impl IntoElement {
    let seed = PENDING_SEED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .expect("headless seed must be set before mounting SeededWorkspaceHarness");
    let mut layout = ShellLayoutConfig {
        active_page: seed.active_page,
        theme_mode: seed.theme_mode,
        right_sidebar_open: seed.right_sidebar_open,
        right_sidebar_tool: seed.right_sidebar_tool,
        ..Default::default()
    };
    layout.chart_display.show_ma = true;
    layout.chart_display.show_boll = true;
    layout.chart_display.sub_indicator = SubIndicator::Macd;
    let state = WorkspaceState::new("DELTA", Some(seed.data_dir), layout);
    mount_workspace_with_state(state)
}

#[component]
fn SeededSettingsHarness() -> impl IntoElement {
    let seed = PENDING_SEED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .expect("headless seed must be set before mounting SeededSettingsHarness");
    let layout = ShellLayoutConfig {
        theme_mode: seed.theme_mode,
        ..Default::default()
    };
    let state = WorkspaceState::new("DELTA", Some(seed.data_dir), layout);
    mount_settings_window_with_state(state)
}

fn assert_clean_empty_tree(nodes: &[LayoutNode], viewport: (f32, f32), label: &str) {
    assert!(
        nodes.len() >= 3,
        "{label}: expected at least 3 laid-out shell nodes, got {}",
        nodes.len()
    );
    let viewport_bounds = Bounds::new(
        point(px(0.0), px(0.0)),
        size(px(viewport.0), px(viewport.1)),
    );
    let by_id: HashMap<NodeId, &LayoutNode> = nodes.iter().map(|n| (n.id, n)).collect();
    let mut siblings_by_parent: HashMap<NodeId, Vec<&LayoutNode>> = HashMap::new();

    for node in nodes {
        assert_finite_bounds(node.bounds, &format!("{label}/node#{}", node.id));
        assert!(
            !node.hidden,
            "{label}/node#{}: unexpected hidden node in clean shell",
            node.id
        );
        assert_within_bounds(
            node.bounds,
            viewport_bounds,
            &format!("{label}/node#{} vs viewport", node.id),
        );
        if node.parent != ROOT_ID {
            if let Some(parent) = by_id.get(&node.parent) {
                if parent.scroll.is_none() {
                    assert_within_bounds(
                        node.bounds,
                        parent.bounds,
                        &format!("{label}/node#{} inside parent#{}", node.id, parent.id),
                    );
                }
            }
        }
        siblings_by_parent
            .entry(node.parent)
            .or_default()
            .push(node);
    }

    for (parent_id, siblings) in siblings_by_parent {
        for i in 0..siblings.len() {
            for j in (i + 1)..siblings.len() {
                assert!(
                    !bounds_strictly_overlap(siblings[i].bounds, siblings[j].bounds),
                    "{label}/parent#{parent_id}: sibling nodes #{} and #{} overlap",
                    siblings[i].id,
                    siblings[j].id
                );
            }
        }
    }
}

fn assert_theme_surface(
    bg_rgba: u32,
    fg_rgba: u32,
    scheme: ColorScheme,
    scenario: &str,
) -> (f32, f32, f32) {
    let bg_hsla = hsla_from_packed(bg_rgba);
    let fg_hsla = hsla_from_packed(fg_rgba);
    let bg_lum = bg_hsla.luminance();
    let fg_lum = fg_hsla.luminance();
    let contrast = bg_hsla.contrast_ratio(fg_hsla);

    match scheme {
        ColorScheme::Light => {
            assert!(
                bg_lum > 0.85,
                "{scenario}: light background luminance expected > 0.85, got {bg_lum:.4} ({})",
                hex_rgb(bg_rgba)
            );
            assert!(
                fg_lum < 0.15,
                "{scenario}: light foreground luminance expected < 0.15, got {fg_lum:.4} ({})",
                hex_rgb(fg_rgba)
            );
        }
        ColorScheme::Dark => {
            assert!(
                bg_lum < 0.15,
                "{scenario}: dark background luminance expected < 0.15, got {bg_lum:.4} ({})",
                hex_rgb(bg_rgba)
            );
            assert!(
                fg_lum > 0.85,
                "{scenario}: dark foreground luminance expected > 0.85, got {fg_lum:.4} ({})",
                hex_rgb(fg_rgba)
            );
        }
    }
    assert!(
        contrast >= 7.0,
        "{scenario}: WCAG AAA contrast ratio (>= 7.0) required, got {contrast:.2}"
    );
    (bg_lum, fg_lum, contrast)
}

fn assert_theme_pair_separation(
    light: &SurfaceThemeReport,
    dark: &SurfaceThemeReport,
    label: &str,
) {
    assert_eq!(light.viewport, dark.viewport);
    assert_eq!(light.scheme, ColorScheme::Light);
    assert_eq!(dark.scheme, ColorScheme::Dark);
    assert_eq!(light.root_bounds, dark.root_bounds);
    assert!(light.node_count > 0 && dark.node_count > 0);
    assert!(light.contrast_ratio >= 7.0 && dark.contrast_ratio >= 7.0);
    assert_ne!(
        light.bg_rgba, dark.bg_rgba,
        "{label}: light and dark backgrounds must differ"
    );
    assert_ne!(
        light.fg_rgba, dark.fg_rgba,
        "{label}: light and dark foregrounds must differ"
    );
    let delta_lum = light.bg_luminance - dark.bg_luminance;
    assert!(
        delta_lum >= 0.75,
        "{label}: light vs dark surface luminance gap expected >= 0.75, got {delta_lum:.4}"
    );
    assert!(
        dark.fg_luminance - light.fg_luminance >= 0.75,
        "{label}: dark vs light foreground luminance gap expected >= 0.75"
    );
}

fn inspect_empty_shell(
    viewport: (f32, f32),
    scheme: ColorScheme,
    scenario: &str,
) -> SurfaceThemeReport {
    let mut config = EngineConfig::new(Root::of::<EmptyShellPage>());
    config.viewport = size(px(viewport.0), px(viewport.1));
    config.environment = Environment {
        color_scheme: scheme,
        ..Default::default()
    };

    let mut app = Headless::start(config).expect("headless NSH engine starts cleanly");
    app.wait_for("id:delta-empty-shell")
        .expect("root empty shell mounts");
    app.wait_for("DELTA").expect("DELTA shell title mounts");

    assert_eq!(
        count_visible_windows_for_current_process(),
        0,
        "D-25 violation in {scenario}: headless test must create 0 visible OS windows"
    );

    let screen = app.screen();
    let root_layout = screen
        .layout("id:delta-empty-shell")
        .expect("root layout query succeeds")
        .expect("root shell layout exists");
    assert_finite_bounds(root_layout.bounds, &format!("{scenario}/root"));
    assert!(
        (root_layout.bounds.size.width.0 - viewport.0).abs() <= LAYOUT_EPSILON
            && (root_layout.bounds.size.height.0 - viewport.1).abs() <= LAYOUT_EPSILON,
        "{scenario}: root shell size must match viewport"
    );

    let nodes = screen.layout_nodes();
    assert_clean_empty_tree(&nodes, viewport, scenario);

    let title_layout = screen
        .layout("DELTA")
        .expect("title layout query succeeds")
        .expect("title layout exists");
    let cx = title_layout.bounds.origin.x.0 + title_layout.bounds.size.width.0 * 0.5;
    let cy = title_layout.bounds.origin.y.0 + title_layout.bounds.size.height.0 * 0.5;
    assert!(
        (cx - viewport.0 * 0.5).abs() <= CENTER_EPSILON
            && (cy - viewport.1 * 0.5).abs() <= CENTER_EPSILON,
        "{scenario}: EmptyShellPage title must stay centered"
    );

    let root_style = screen
        .view_style("id:delta-empty-shell")
        .expect("root style query succeeds")
        .expect("root style exists");
    let bg_rgba = root_style
        .background_color
        .expect("root shell must carry opaque semantic::BACKGROUND color");
    let fg_rgba = screen
        .span_style("DELTA")
        .expect("title span style query succeeds")
        .color
        .0;
    let (bg_luminance, fg_luminance, contrast_ratio) =
        assert_theme_surface(bg_rgba, fg_rgba, scheme, scenario);

    SurfaceThemeReport {
        viewport,
        scheme,
        root_bounds: root_layout.bounds,
        node_count: nodes.len(),
        bg_rgba,
        fg_rgba,
        bg_luminance,
        fg_luminance,
        contrast_ratio,
    }
}

fn inspect_workspace_root(
    data_dir: &Path,
    active_page: ActivePage,
    right_sidebar_open: bool,
    right_sidebar_tool: RightSidebarTool,
    viewport: (f32, f32),
    scheme: ColorScheme,
    scenario: &str,
) -> SurfaceThemeReport {
    let _guard = HEADLESS_SEED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let theme_mode = match scheme {
        ColorScheme::Light => ThemeMode::Light,
        ColorScheme::Dark => ThemeMode::Dark,
    };
    *PENDING_SEED.lock().unwrap_or_else(|e| e.into_inner()) = Some(HeadlessSeed {
        data_dir: data_dir.to_path_buf(),
        active_page,
        theme_mode,
        right_sidebar_open,
        right_sidebar_tool,
    });

    let mut config = EngineConfig::new(Root::of::<SeededWorkspaceHarness>());
    config.viewport = size(px(viewport.0), px(viewport.1));
    config.environment = Environment {
        color_scheme: scheme,
        ..Default::default()
    };

    let mut app = Headless::start(config).expect("headless NSH workspace starts cleanly");
    app.wait_for("id:delta-workspace-root")
        .expect("workspace root mounts");
    app.wait_for("id:main-titlebar")
        .expect("immersive titlebar mounts");
    app.wait_for("id:left-icon-rail")
        .expect("left icon rail mounts");
    app.wait_for("id:workspace-main-panel")
        .expect("central main panel mounts");
    app.wait_for("id:right-icon-rail")
        .expect("right icon rail mounts");

    match active_page {
        ActivePage::Chart => {
            app.wait_for("id:chart-toggle-watchlist")
                .expect("chart watchlist toggle mounts");
            app.wait_for("id:chart-watchlist-count")
                .expect("chart watchlist count mounts");
        }
        ActivePage::Data => {
            app.wait_for("id:data-filter-market-all")
                .expect("data workbench market filter mounts");
        }
    }
    if right_sidebar_open {
        app.wait_for("id:right-sidebar-drawer")
            .expect("right sidebar drawer mounts");
    }

    assert_eq!(
        count_visible_windows_for_current_process(),
        0,
        "D-25 violation in {scenario}: headless workspace test must create 0 visible OS windows"
    );

    let screen = app.screen();
    let viewport_bounds = Bounds::new(
        point(px(0.0), px(0.0)),
        size(px(viewport.0), px(viewport.1)),
    );

    let root_layout = screen
        .layout("id:delta-workspace-root")
        .expect("workspace root layout query")
        .expect("workspace root layout exists");
    assert_finite_bounds(root_layout.bounds, &format!("{scenario}/root"));
    assert!(
        (root_layout.bounds.size.width.0 - viewport.0).abs() <= LAYOUT_EPSILON
            && (root_layout.bounds.size.height.0 - viewport.1).abs() <= LAYOUT_EPSILON,
        "{scenario}: workspace root must fill viewport ({}x{}), got ({}x{})",
        viewport.0,
        viewport.1,
        root_layout.bounds.size.width.0,
        root_layout.bounds.size.height.0
    );

    let titlebar = screen
        .layout("id:main-titlebar")
        .expect("titlebar layout query")
        .expect("titlebar layout exists");
    let left_rail = screen
        .layout("id:left-icon-rail")
        .expect("left rail layout query")
        .expect("left rail layout exists");
    let main_panel = screen
        .layout("id:workspace-main-panel")
        .expect("main panel layout query")
        .expect("main panel layout exists");
    let right_rail = screen
        .layout("id:right-icon-rail")
        .expect("right rail layout query")
        .expect("right rail layout exists");

    for (name, bounds) in [
        ("titlebar", titlebar.bounds),
        ("left_rail", left_rail.bounds),
        ("main_panel", main_panel.bounds),
        ("right_rail", right_rail.bounds),
    ] {
        assert_finite_bounds(bounds, &format!("{scenario}/{name}"));
        assert!(
            bounds.size.width.0 > 0.0 && bounds.size.height.0 > 0.0,
            "{scenario}/{name}: expected non-zero dimensions"
        );
        assert_within_bounds(bounds, viewport_bounds, &format!("{scenario}/{name}"));
    }

    assert!(
        titlebar.bounds.size.height.0 >= 39.5,
        "{scenario}: immersive titlebar height should be >= 40pt, got {}",
        titlebar.bounds.size.height.0
    );
    assert!(
        !bounds_strictly_overlap(titlebar.bounds, left_rail.bounds)
            && !bounds_strictly_overlap(titlebar.bounds, main_panel.bounds)
            && !bounds_strictly_overlap(left_rail.bounds, main_panel.bounds)
            && !bounds_strictly_overlap(main_panel.bounds, right_rail.bounds),
        "{scenario}: 3-zone workspace regions must not overlap"
    );

    if right_sidebar_open {
        let drawer = screen
            .layout("id:right-sidebar-drawer")
            .expect("drawer layout query")
            .expect("drawer layout exists");
        assert_finite_bounds(drawer.bounds, &format!("{scenario}/drawer"));
        assert_within_bounds(
            drawer.bounds,
            viewport_bounds,
            &format!("{scenario}/drawer"),
        );
        assert!(
            !bounds_strictly_overlap(main_panel.bounds, drawer.bounds)
                && !bounds_strictly_overlap(drawer.bounds, right_rail.bounds),
            "{scenario}: right sidebar drawer must sit cleanly between main panel and right rail"
        );
    }

    let nodes = screen.layout_nodes();
    for node in &nodes {
        assert_finite_bounds(node.bounds, &format!("{scenario}/node#{}", node.id));
    }

    let root_style = screen
        .view_style("id:delta-workspace-root")
        .expect("workspace root style")
        .expect("workspace root style exists");
    let bg_rgba = root_style
        .background_color
        .expect("workspace root must carry semantic::BACKGROUND");
    let fg_rgba = screen
        .span_style("DELTA")
        .expect("titlebar DELTA span style")
        .color
        .0;
    let (bg_luminance, fg_luminance, contrast_ratio) =
        assert_theme_surface(bg_rgba, fg_rgba, scheme, scenario);

    SurfaceThemeReport {
        viewport,
        scheme,
        root_bounds: root_layout.bounds,
        node_count: nodes.len(),
        bg_rgba,
        fg_rgba,
        bg_luminance,
        fg_luminance,
        contrast_ratio,
    }
}

fn inspect_settings_window(
    data_dir: &Path,
    scheme: ColorScheme,
    scenario: &str,
) -> SurfaceThemeReport {
    let _guard = HEADLESS_SEED_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let theme_mode = match scheme {
        ColorScheme::Light => ThemeMode::Light,
        ColorScheme::Dark => ThemeMode::Dark,
    };
    *PENDING_SEED.lock().unwrap_or_else(|e| e.into_inner()) = Some(HeadlessSeed {
        data_dir: data_dir.to_path_buf(),
        active_page: ActivePage::Chart,
        theme_mode,
        right_sidebar_open: false,
        right_sidebar_tool: RightSidebarTool::ChartOverview,
    });

    let mut config = EngineConfig::new(Root::of::<SeededSettingsHarness>());
    config.viewport = size(px(SETTINGS_VIEWPORT.0), px(SETTINGS_VIEWPORT.1));
    config.environment = Environment {
        color_scheme: scheme,
        ..Default::default()
    };

    let mut app = Headless::start(config).expect("headless SettingsWindow starts cleanly");
    app.wait_for("id:delta-settings-window")
        .expect("settings window mounts");
    app.wait_for("id:settings-titlebar")
        .expect("settings titlebar mounts");
    app.wait_for("id:settings-category-sidebar")
        .expect("settings category sidebar mounts");
    app.wait_for("id:settings-detail-pane")
        .expect("settings detail pane mounts");
    for cat_id in [
        "id:settings-cat-appearance",
        "id:settings-cat-window",
        "id:settings-cat-chart",
        "id:settings-cat-about",
    ] {
        app.wait_for(cat_id)
            .unwrap_or_else(|_| panic!("{scenario}: missing {cat_id}"));
    }

    assert_eq!(
        count_visible_windows_for_current_process(),
        0,
        "D-25 violation in {scenario}: headless settings test must create 0 visible OS windows"
    );

    let screen = app.screen();
    let viewport_bounds = Bounds::new(
        point(px(0.0), px(0.0)),
        size(px(SETTINGS_VIEWPORT.0), px(SETTINGS_VIEWPORT.1)),
    );
    let root_layout = screen
        .layout("id:delta-settings-window")
        .expect("settings root layout")
        .expect("settings root exists");
    let sidebar = screen
        .layout("id:settings-category-sidebar")
        .expect("settings sidebar layout")
        .expect("settings sidebar exists");
    let detail = screen
        .layout("id:settings-detail-pane")
        .expect("settings detail layout")
        .expect("settings detail exists");

    assert_within_bounds(
        sidebar.bounds,
        viewport_bounds,
        &format!("{scenario}/sidebar"),
    );
    assert_within_bounds(
        detail.bounds,
        viewport_bounds,
        &format!("{scenario}/detail"),
    );
    assert!(
        !bounds_strictly_overlap(sidebar.bounds, detail.bounds),
        "{scenario}: settings sidebar and detail pane must not overlap"
    );

    let root_style = screen
        .view_style("id:delta-settings-window")
        .expect("settings root style")
        .expect("settings root style exists");
    let bg_rgba = root_style
        .background_color
        .expect("settings window must carry semantic::BACKGROUND");
    let fg_rgba = screen
        .span_style("红涨绿跌")
        .expect("settings candle color choice span style")
        .color
        .0;
    let (bg_luminance, fg_luminance, contrast_ratio) =
        assert_theme_surface(bg_rgba, fg_rgba, scheme, scenario);

    SurfaceThemeReport {
        viewport: SETTINGS_VIEWPORT,
        scheme,
        root_bounds: root_layout.bounds,
        node_count: screen.layout_nodes().len(),
        bg_rgba,
        fg_rgba,
        bg_luminance,
        fg_luminance,
        contrast_ratio,
    }
}

#[test]
fn empty_shell_page_passes_layout_geometry_and_theme_assertions_across_viewports() {
    apply_process_quiet_guards();

    for (name, viewport) in [
        ("desktop-default", DEFAULT_VIEWPORT),
        ("desktop-min", MIN_VIEWPORT),
        ("desktop-wide", WIDE_VIEWPORT),
    ] {
        let light = inspect_empty_shell(
            viewport,
            ColorScheme::Light,
            &format!("EmptyShellPage/{name}/light"),
        );
        let dark = inspect_empty_shell(
            viewport,
            ColorScheme::Dark,
            &format!("EmptyShellPage/{name}/dark"),
        );
        assert_theme_pair_separation(&light, &dark, &format!("EmptyShellPage/{name}"));
    }
}

#[test]
fn workspace_chart_pro_passes_layout_geometry_and_theme_assertions_across_viewports() {
    apply_process_quiet_guards();
    let data_dir = create_seeded_data_dir("chart_pro");

    for (name, viewport) in [
        ("desktop-default", DEFAULT_VIEWPORT),
        ("desktop-min", MIN_VIEWPORT),
        ("desktop-wide", WIDE_VIEWPORT),
    ] {
        let light = inspect_workspace_root(
            &data_dir,
            ActivePage::Chart,
            true,
            RightSidebarTool::ChartDisplay,
            viewport,
            ColorScheme::Light,
            &format!("ChartPro/{name}/light"),
        );
        let dark = inspect_workspace_root(
            &data_dir,
            ActivePage::Chart,
            true,
            RightSidebarTool::ChartDisplay,
            viewport,
            ColorScheme::Dark,
            &format!("ChartPro/{name}/dark"),
        );
        assert_theme_pair_separation(&light, &dark, &format!("ChartPro/{name}"));
    }

    let _ = fs::remove_dir_all(&data_dir);
}

#[test]
fn workspace_data_workbench_and_settings_window_pass_headless_geometry_assertions() {
    apply_process_quiet_guards();
    let data_dir = create_seeded_data_dir("data_and_settings");

    for (name, viewport) in [
        ("desktop-default", DEFAULT_VIEWPORT),
        ("desktop-min", MIN_VIEWPORT),
    ] {
        let light = inspect_workspace_root(
            &data_dir,
            ActivePage::Data,
            false,
            RightSidebarTool::DataActivity,
            viewport,
            ColorScheme::Light,
            &format!("DataWorkbench/{name}/light"),
        );
        let dark = inspect_workspace_root(
            &data_dir,
            ActivePage::Data,
            false,
            RightSidebarTool::DataActivity,
            viewport,
            ColorScheme::Dark,
            &format!("DataWorkbench/{name}/dark"),
        );
        assert_theme_pair_separation(&light, &dark, &format!("DataWorkbench/{name}"));
    }

    let settings_light =
        inspect_settings_window(&data_dir, ColorScheme::Light, "SettingsWindow/light");
    let settings_dark =
        inspect_settings_window(&data_dir, ColorScheme::Dark, "SettingsWindow/dark");
    assert_theme_pair_separation(&settings_light, &settings_dark, "SettingsWindow");

    let _ = fs::remove_dir_all(&data_dir);
}

#[test]
fn shell_app_desktop_window_mounts_workspace_for_light_and_dark() {
    apply_process_quiet_guards();

    for (label, scheme) in [("light", ColorScheme::Light), ("dark", ColorScheme::Dark)] {
        let mut config = EngineConfig::new(Root::of::<ShellApp>());
        config.viewport = size(px(DEFAULT_VIEWPORT.0), px(DEFAULT_VIEWPORT.1));
        config.environment = Environment {
            color_scheme: scheme,
            os: Os::Windows,
            idiom: Idiom::Desktop,
            ..Default::default()
        };

        let mut app = Headless::start(config).expect("headless ShellApp starts cleanly");
        app.wait_for("id:delta-workspace-root")
            .unwrap_or_else(|_| panic!("ShellApp/{label}: workspace root mounts"));
        app.wait_for("id:main-titlebar")
            .unwrap_or_else(|_| panic!("ShellApp/{label}: main titlebar mounts"));
        assert_eq!(
            count_visible_windows_for_current_process(),
            0,
            "D-25 violation in ShellApp/{label}: must create 0 visible OS windows"
        );
    }
}

#[cfg(windows)]
mod offscreen_capture {
    use super::*;
    use std::time::{Duration, Instant};

    use chrono::{TimeZone, Utc};
    use nsh_core::canvas::{
        render::ImageFormat, render::RenderOptions, svg_path, CanvasTextAlign, CanvasTextBaseline,
        FillRule,
    };
    use nsh_core::color::rgb;
    use nsh_core::desktop::QuitMode;
    use nsh_core::element::desktop::set_quit_mode;
    use nsh_longbridge::{
        provide_theme_scope,
        theme::{semantic, ScopeTokens},
    };
    use nsh_platform_windows::windows::Win32::{
        System::Ole::{OleInitialize, OleUninitialize},
        UI::WindowsAndMessaging::DestroyWindow,
    };
    use nsh_platform_windows::{App, AppOptions, AppView, Appearance};

    /// Exact path from `crates/delta-desktop/assets/icon.svg`.
    const DELTA_ICON_D_PATH: &str = "M320 250H467A265 265 0 0 1 467 780H320A28 28 0 0 1 292 752V278A28 28 0 0 1 320 250ZM402 360V670H467A155 155 0 0 0 467 360Z";
    const SHOT_WIDTH: f32 = 1280.0;
    const SHOT_HEIGHT: f32 = 800.0;
    const SHOT_SCALE: f32 = 1.5;

    #[derive(Debug, Clone, Copy)]
    enum ShotKind {
        ChartPro,
        DataWorkbench,
    }

    #[derive(Clone)]
    struct RenderRequestState {
        kind: ShotKind,
        dark: bool,
    }

    static RENDER_SERIAL: Mutex<()> = Mutex::new(());
    static PENDING_REQUEST: Mutex<Option<RenderRequestState>> = Mutex::new(None);
    static RENDER_OUTPUT: Mutex<Option<Result<Vec<u8>, String>>> = Mutex::new(None);

    #[derive(Clone, Copy)]
    struct UiPalette {
        dark: bool,
        bg: Hsla,
        sidebar: Hsla,
        card: Hsla,
        muted: Hsla,
        fg: Hsla,
        muted_fg: Hsla,
        border: Hsla,
        primary: Hsla,
        primary_fg: Hsla,
        up: Hsla,
        down: Hsla,
        accent_orange: Hsla,
        accent_blue: Hsla,
    }

    fn pick(color: AdaptiveColor, dark: bool) -> Hsla {
        if dark {
            color.dark
        } else {
            color.light
        }
    }

    fn draw_delta_icon(painter: Painter, x: f32, y: f32, icon_size: f32) -> Painter {
        let scale = icon_size / 1024.0;
        let d_path = svg_path(DELTA_ICON_D_PATH);
        painter
            .save()
            .translate(x, y)
            .scale(scale, scale)
            .begin_path()
            .round_rect(
                Bounds::new(point(px(48.0), px(48.0)), size(px(928.0), px(928.0))),
                px(200.0),
            )
            .fill_color(rgb(0x3C4043))
            .fill()
            .fill_color(rgb(0xFFFFFF))
            .fill_path(&d_path, FillRule::EvenOdd)
            .restore()
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_rounded_box(
        painter: Painter,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        fill: Hsla,
        stroke: Option<Hsla>,
    ) -> Painter {
        let mut p = painter
            .begin_path()
            .round_rect(Bounds::new(point(px(x), px(y)), size(px(w), px(h))), px(r))
            .fill_color(fill)
            .fill();
        if let Some(border) = stroke {
            p = p.stroke_color(border).line_width(1.0).stroke();
        }
        p
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pill_label(
        painter: Painter,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        label: &str,
        fill: Hsla,
        border: Option<Hsla>,
        text_color: Hsla,
        font: &str,
    ) -> Painter {
        draw_rounded_box(painter, x, y, w, h, r, fill, border)
            .fill_color(text_color)
            .font(font)
            .text_align(CanvasTextAlign::Center)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text(label, x + w * 0.5, y + h * 0.5 + 0.5)
    }

    fn draw_hline(painter: Painter, x1: f32, x2: f32, y: f32, color: Hsla) -> Painter {
        painter
            .stroke_color(color)
            .line_width(1.0)
            .begin_path()
            .move_to(x1, y + 0.5)
            .line_to(x2, y + 0.5)
            .stroke()
    }

    fn draw_vline(painter: Painter, x: f32, y1: f32, y2: f32, color: Hsla) -> Painter {
        painter
            .stroke_color(color)
            .line_width(1.0)
            .begin_path()
            .move_to(x + 0.5, y1)
            .line_to(x + 0.5, y2)
            .stroke()
    }

    fn draw_toggle_switch(painter: Painter, x: f32, y: f32, on: bool, pal: &UiPalette) -> Painter {
        let w = 30.0;
        let h = 16.0;
        let track = if on { pal.primary } else { pal.border };
        let knob_x = if on { x + w - 13.0 } else { x + 3.0 };
        let knob_color = if on { pal.primary_fg } else { pal.card };
        let p = draw_rounded_box(painter, x, y, w, h, 8.0, track, None);
        draw_rounded_box(p, knob_x, y + 3.0, 10.0, 10.0, 5.0, knob_color, None)
    }

    /// Composite a child `Painter` (such as the real production `build_kline_painter_with_overlays`)
    /// cleanly inside `(x, y, w, h)` with transform isolation and rectangular clipping.
    fn composite_painter(
        mut dst: Painter,
        src: Painter,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> Painter {
        let drawing = src.finish();
        dst = dst
            .save()
            .translate(x, y)
            .begin_path()
            .rect(Bounds::new(point(px(0.0), px(0.0)), size(px(w), px(h))))
            .clip();
        for op in drawing.ops {
            dst = dst.op(op);
        }
        dst.restore()
    }

    fn draw_immersive_titlebar(
        mut p: Painter,
        pal: &UiPalette,
        page_label: &str,
        right_drawer_open: bool,
    ) -> Painter {
        let title_h = 40.0;
        p = p
            .fill_color(pal.sidebar)
            .fill_rect(0.0, 0.0, SHOT_WIDTH, title_h);
        p = draw_hline(p, 0.0, SHOT_WIDTH, title_h - 1.0, pal.border);

        // Brand mark + DELTA + active page label
        p = draw_delta_icon(p, 14.0, 10.0, 20.0)
            .fill_color(pal.fg)
            .font("600 12.5px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text("DELTA", 42.0, 20.5)
            .fill_color(pal.muted_fg)
            .font("400 12px Segoe UI, Microsoft YaHei UI, system-ui")
            .fill_text(&format!("· {page_label}"), 88.0, 20.5);

        // Right-sidebar toggle icon button (reserving Win11 native caption buttons space)
        let toggle_x = SHOT_WIDTH - 168.0;
        let toggle_fill = if right_drawer_open {
            pal.muted
        } else {
            pal.sidebar
        };
        let toggle_stroke = if right_drawer_open {
            Some(pal.border)
        } else {
            None
        };
        p = draw_rounded_box(
            p,
            toggle_x,
            7.0,
            26.0,
            26.0,
            6.0,
            toggle_fill,
            toggle_stroke,
        );
        let icon_c = if right_drawer_open {
            pal.primary
        } else {
            pal.muted_fg
        };
        p = p
            .stroke_color(icon_c)
            .line_width(1.2)
            .stroke_rect(Bounds::new(
                point(px(toggle_x + 6.5), px(13.5)),
                size(px(13.0), px(13.0)),
            ))
            .begin_path()
            .move_to(toggle_x + 15.0, 13.5)
            .line_to(toggle_x + 15.0, 26.5)
            .stroke();

        // Native Win11 caption controls (minimize, maximize, close)
        p.stroke_color(pal.muted_fg)
            .line_width(1.1)
            .begin_path()
            .move_to(SHOT_WIDTH - 122.0, 20.0)
            .line_to(SHOT_WIDTH - 112.0, 20.0)
            .stroke()
            .stroke_rect(Bounds::new(
                point(px(SHOT_WIDTH - 76.0), px(15.0)),
                size(px(9.5), px(9.5)),
            ))
            .begin_path()
            .move_to(SHOT_WIDTH - 30.0, 15.0)
            .line_to(SHOT_WIDTH - 20.5, 24.5)
            .move_to(SHOT_WIDTH - 20.5, 15.0)
            .line_to(SHOT_WIDTH - 30.0, 24.5)
            .stroke()
    }

    fn draw_left_icon_rail(mut p: Painter, pal: &UiPalette, active_page: ActivePage) -> Painter {
        let rail_w = 52.0;
        let top_y = 40.0;
        let rail_h = SHOT_HEIGHT - top_y;
        p = p
            .fill_color(pal.sidebar)
            .fill_rect(0.0, top_y, rail_w, rail_h);
        p = draw_vline(p, rail_w - 1.0, top_y, SHOT_HEIGHT, pal.border);

        // Chart page button (y = 52)
        let chart_active = active_page == ActivePage::Chart;
        if chart_active {
            p = draw_rounded_box(p, 8.0, 52.0, 36.0, 36.0, 8.0, pal.muted, Some(pal.border));
        }
        let chart_col = if chart_active {
            pal.primary
        } else {
            pal.muted_fg
        };
        // Mini candlestick icon
        p = p
            .stroke_color(chart_col)
            .fill_color(chart_col)
            .line_width(1.4)
            .begin_path()
            .move_to(21.0, 61.0)
            .line_to(21.0, 79.0)
            .move_to(31.0, 63.0)
            .line_to(31.0, 78.0)
            .stroke()
            .fill_rect(18.5, 65.0, 5.0, 9.0)
            .fill_rect(28.5, 67.0, 5.0, 7.5);

        // Data page button (y = 96)
        let data_active = active_page == ActivePage::Data;
        if data_active {
            p = draw_rounded_box(p, 8.0, 96.0, 36.0, 36.0, 8.0, pal.muted, Some(pal.border));
        }
        let data_col = if data_active {
            pal.primary
        } else {
            pal.muted_fg
        };
        // Mini stacked database bars icon
        p = p
            .stroke_color(data_col)
            .line_width(1.3)
            .stroke_rect(Bounds::new(
                point(px(18.0), px(106.0)),
                size(px(16.0), px(5.0)),
            ))
            .stroke_rect(Bounds::new(
                point(px(18.0), px(112.0)),
                size(px(16.0), px(5.0)),
            ))
            .stroke_rect(Bounds::new(
                point(px(18.0), px(118.0)),
                size(px(16.0), px(5.0)),
            ));

        // Bottom divider + theme toggle + Settings window launcher
        p = draw_hline(p, 10.0, 42.0, SHOT_HEIGHT - 96.0, pal.border);

        // Sun / Moon theme indicator
        p = p
            .stroke_color(pal.muted_fg)
            .line_width(1.4)
            .begin_path()
            .arc(26.0, SHOT_HEIGHT - 70.0, 5.5, 0.0, std::f32::consts::TAU)
            .stroke();

        // Settings gear indicator
        p = p
            .stroke_color(pal.muted_fg)
            .line_width(1.4)
            .begin_path()
            .arc(26.0, SHOT_HEIGHT - 28.0, 6.0, 0.0, std::f32::consts::TAU)
            .stroke()
            .begin_path()
            .arc(26.0, SHOT_HEIGHT - 28.0, 2.2, 0.0, std::f32::consts::TAU)
            .stroke();

        p
    }

    fn draw_right_icon_rail(
        mut p: Painter,
        pal: &UiPalette,
        active_page: ActivePage,
        drawer_open: bool,
    ) -> Painter {
        let rail_w = 46.0;
        let rail_x = SHOT_WIDTH - rail_w;
        let top_y = 40.0;
        p = p
            .fill_color(pal.sidebar)
            .fill_rect(rail_x, top_y, rail_w, SHOT_HEIGHT - top_y);
        p = draw_vline(p, rail_x, top_y, SHOT_HEIGHT, pal.border);

        // Top tool 1 (ChartOverview / DataActivity)
        let cx = rail_x + rail_w * 0.5;
        p = p
            .stroke_color(pal.muted_fg)
            .line_width(1.3)
            .stroke_rect(Bounds::new(
                point(px(cx - 6.5), px(58.0)),
                size(px(13.0), px(13.0)),
            ));

        // Top tool 2 (ChartDisplay active on Chart Pro / DataStorage on Data)
        if drawer_open && active_page == ActivePage::Chart {
            p = draw_rounded_box(
                p,
                rail_x + 6.0,
                92.0,
                34.0,
                34.0,
                8.0,
                pal.muted,
                Some(pal.border),
            );
        }
        let tool2_col = if drawer_open && active_page == ActivePage::Chart {
            pal.primary
        } else {
            pal.muted_fg
        };
        p = p
            .stroke_color(tool2_col)
            .line_width(1.3)
            .begin_path()
            .move_to(cx - 7.0, 104.0)
            .line_to(cx + 7.0, 104.0)
            .move_to(cx - 7.0, 110.0)
            .line_to(cx + 7.0, 110.0)
            .move_to(cx - 7.0, 116.0)
            .line_to(cx + 7.0, 116.0)
            .stroke();

        // Divider + Global local datasets icon
        p = draw_hline(p, rail_x + 9.0, SHOT_WIDTH - 9.0, 138.0, pal.border);
        p = p
            .stroke_color(pal.muted_fg)
            .line_width(1.3)
            .stroke_rect(Bounds::new(
                point(px(cx - 6.5), px(152.0)),
                size(px(13.0), px(4.5)),
            ))
            .stroke_rect(Bounds::new(
                point(px(cx - 6.5), px(158.5)),
                size(px(13.0), px(4.5)),
            ));
        p
    }

    fn build_chart_pro_painter(pal: &UiPalette) -> Painter {
        let candles = sample_btc_candles(90);
        let drawings = sample_btc_drawings(&candles);
        let prefs = ChartDisplayPrefs {
            candle_colors: CandleColorScheme::GreenUpRedDown,
            show_ma: true,
            show_ema: false,
            show_boll: true,
            show_grid: true,
            show_high_low_markers: true,
            show_last_price_line: true,
            sub_indicator: SubIndicator::Macd,
            ..Default::default()
        };

        let indicator_cache = IndicatorCache::compute(&candles, &prefs.indicators);
        let viewport = ChartViewport::fit_latest(candles.len());
        let last = candles.last().copied().expect("non-empty sample candles");
        let prev = candles[candles.len() - 2];
        let btc_chg = (last.close - prev.close) / prev.close * 100.0;

        let mut p = Painter::new()
            .fill_color(pal.bg)
            .fill_rect(0.0, 0.0, SHOT_WIDTH, SHOT_HEIGHT);

        // 1. Immersive 40pt titlebar + far-left & far-right icon rails
        p = draw_immersive_titlebar(p, pal, "图表", true);
        p = draw_left_icon_rail(p, pal, ActivePage::Chart);
        p = draw_right_icon_rail(p, pal, ActivePage::Chart, true);

        let top_y = 40.0;
        let left_rail_w = 52.0;
        let watchlist_w = 204.0;
        let right_rail_w = 46.0;
        let drawer_w = 256.0;

        // 2. Collapsible Local Watchlist sidebar (left_rail_w .. left_rail_w + watchlist_w)
        let wl_x = left_rail_w;
        p = p
            .fill_color(pal.sidebar)
            .fill_rect(wl_x, top_y, watchlist_w, SHOT_HEIGHT - top_y);
        p = draw_vline(p, wl_x + watchlist_w - 1.0, top_y, SHOT_HEIGHT, pal.border);

        // Watchlist header
        p = p
            .fill_color(pal.fg)
            .font("600 12px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text("本地标的", wl_x + 12.0, top_y + 20.0);
        p = draw_pill_label(
            p,
            wl_x + 70.0,
            top_y + 11.0,
            22.0,
            18.0,
            9.0,
            "3",
            pal.muted,
            Some(pal.border),
            pal.fg,
            "600 10.5px Segoe UI, system-ui",
        );
        p = draw_hline(p, wl_x, wl_x + watchlist_w, top_y + 39.0, pal.border);

        // Search box
        p = draw_rounded_box(
            p,
            wl_x + 10.0,
            top_y + 48.0,
            watchlist_w - 20.0,
            28.0,
            6.0,
            pal.bg,
            Some(pal.border),
        )
        .fill_color(pal.muted_fg)
        .font("400 11.5px Segoe UI, Microsoft YaHei UI, system-ui")
        .text_align(CanvasTextAlign::Left)
        .text_baseline(CanvasTextBaseline::Middle)
        .fill_text("搜索标的 / 周期...", wl_x + 20.0, top_y + 62.5);

        // Filter pills: 全部 | 现货 | 永续
        let pill_w = (watchlist_w - 28.0) / 3.0;
        for (idx, (label, active)) in [("全部", true), ("现货", false), ("永续", false)]
            .into_iter()
            .enumerate()
        {
            let px_x = wl_x + 10.0 + (idx as f32) * (pill_w + 4.0);
            let fill = if active { pal.primary } else { pal.muted };
            let txt = if active { pal.primary_fg } else { pal.muted_fg };
            p = draw_pill_label(
                p,
                px_x,
                top_y + 84.0,
                pill_w,
                22.0,
                6.0,
                label,
                fill,
                None,
                txt,
                "500 11px Segoe UI, Microsoft YaHei UI, system-ui",
            );
        }

        // Watchlist rows
        let rows = [
            (
                "BTC-USDT",
                "OKX · 现货 · 15m",
                format_price(last.close),
                format!("{btc_chg:+.2}%"),
                btc_chg >= 0.0,
                true,
            ),
            (
                "ETH-USDT",
                "OKX · 现货 · 1h",
                "3435.20".to_string(),
                "+1.85%".to_string(),
                true,
                false,
            ),
            (
                "SOL-USDT",
                "OKX · 永续 · 15m",
                "214.66".to_string(),
                "-0.92%".to_string(),
                false,
                false,
            ),
        ];
        for (idx, (sym, meta, price_str, chg_str, is_up, selected)) in rows.into_iter().enumerate()
        {
            let row_y = top_y + 116.0 + (idx as f32) * 58.0;
            let row_bg = if selected { pal.muted } else { pal.sidebar };
            let row_border = if selected { Some(pal.border) } else { None };
            p = draw_rounded_box(
                p,
                wl_x + 8.0,
                row_y,
                watchlist_w - 16.0,
                52.0,
                8.0,
                row_bg,
                row_border,
            );
            if selected {
                p = draw_rounded_box(
                    p,
                    wl_x + 8.0,
                    row_y + 10.0,
                    3.0,
                    32.0,
                    1.5,
                    pal.primary,
                    None,
                );
            }
            let trend_col = if is_up { pal.up } else { pal.down };
            p = p
                .fill_color(pal.fg)
                .font("600 12px Segoe UI, system-ui")
                .text_align(CanvasTextAlign::Left)
                .text_baseline(CanvasTextBaseline::Middle)
                .fill_text(sym, wl_x + 18.0, row_y + 18.0)
                .fill_color(pal.muted_fg)
                .font("400 10.5px Segoe UI, Microsoft YaHei UI, system-ui")
                .fill_text(meta, wl_x + 18.0, row_y + 36.0)
                .fill_color(pal.fg)
                .font("600 12px Consolas, Segoe UI, system-ui")
                .text_align(CanvasTextAlign::Right)
                .fill_text(&price_str, wl_x + watchlist_w - 16.0, row_y + 18.0);
            p = draw_pill_label(
                p,
                wl_x + watchlist_w - 68.0,
                row_y + 27.0,
                52.0,
                18.0,
                4.0,
                &chg_str,
                trend_col.alpha(if pal.dark { 0.22 } else { 0.14 }),
                None,
                trend_col,
                "600 10px Consolas, Segoe UI, system-ui",
            );
        }

        // 3. Central Chart Pro Column
        let center_x = left_rail_w + watchlist_w;
        let drawer_x = SHOT_WIDTH - right_rail_w - drawer_w;
        let center_w = drawer_x - center_x;

        // 3a. Top Chart Toolbar (40px)
        let tb_y = top_y;
        p = p
            .fill_color(pal.bg)
            .fill_rect(center_x, tb_y, center_w, 40.0);
        p = draw_hline(p, center_x, center_x + center_w, tb_y + 39.0, pal.border);

        p = draw_pill_label(
            p,
            center_x + 12.0,
            tb_y + 7.0,
            126.0,
            26.0,
            6.0,
            "BTC-USDT · 现货",
            pal.muted,
            Some(pal.border),
            pal.fg,
            "600 11.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );

        let tfs = [
            ("1分", false),
            ("5分", false),
            ("15分", true),
            ("30分", false),
            ("1时", false),
            ("4时", false),
            ("1日", false),
            ("1周", false),
        ];
        let mut tf_x = center_x + 148.0;
        for (label, active) in tfs {
            let w = 36.0;
            let fill = if active { pal.primary } else { pal.bg };
            let txt = if active { pal.primary_fg } else { pal.muted_fg };
            p = draw_pill_label(
                p,
                tf_x,
                tb_y + 8.0,
                w,
                24.0,
                5.0,
                label,
                fill,
                None,
                txt,
                "500 11px Segoe UI, Microsoft YaHei UI, system-ui",
            );
            tf_x += w + 3.0;
        }

        p = draw_pill_label(
            p,
            center_x + center_w - 156.0,
            tb_y + 8.0,
            64.0,
            24.0,
            6.0,
            "重置视图",
            pal.muted,
            Some(pal.border),
            pal.fg,
            "500 11px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_pill_label(
            p,
            center_x + center_w - 84.0,
            tb_y + 8.0,
            72.0,
            24.0,
            6.0,
            "增量更新",
            pal.primary,
            None,
            pal.primary_fg,
            "500 11px Segoe UI, Microsoft YaHei UI, system-ui",
        );

        // 3b. Drawing tools & OHLCV / Indicator readout bar (56px: two tidy 28px rows)
        let tools_y = tb_y + 40.0;
        p = p
            .fill_color(pal.sidebar.mix(pal.bg, 0.5))
            .fill_rect(center_x, tools_y, center_w, 56.0);
        p = draw_hline(p, center_x, center_x + center_w, tools_y + 27.0, pal.border);
        p = draw_hline(p, center_x, center_x + center_w, tools_y + 55.0, pal.border);

        // Row 1: Drawing tool selectors + Overlay chips
        let mut tx = center_x + 12.0;
        for (lbl, active, w) in [
            ("指针", false, 44.0),
            ("水平线", false, 52.0),
            ("趋势线", true, 52.0),
            ("测距", false, 44.0),
        ] {
            let fill = if active {
                pal.accent_orange.alpha(0.18)
            } else {
                pal.bg
            };
            let border = Some(if active {
                pal.accent_orange
            } else {
                pal.border
            });
            let txt = if active { pal.accent_orange } else { pal.fg };
            p = draw_pill_label(
                p,
                tx,
                tools_y + 4.0,
                w,
                20.0,
                5.0,
                lbl,
                fill,
                border,
                txt,
                "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
            );
            tx += w + 5.0;
        }
        p = draw_vline(p, tx + 3.0, tools_y + 5.0, tools_y + 23.0, pal.border);
        tx += 12.0;
        for (lbl, active, w) in [
            ("MA", true, 36.0),
            ("EMA", false, 40.0),
            ("BOLL", true, 46.0),
            ("MACD", true, 48.0),
        ] {
            let fill = if active { pal.muted } else { pal.bg };
            let txt = if active { pal.fg } else { pal.muted_fg };
            p = draw_pill_label(
                p,
                tx,
                tools_y + 4.0,
                w,
                20.0,
                5.0,
                lbl,
                fill,
                Some(pal.border),
                txt,
                "600 10.5px Segoe UI, system-ui",
            );
            tx += w + 5.0;
        }

        // Row 2: Live OHLCV + MA/BOLL readout strip
        let hover_idx = 68usize.min(candles.len() - 1);
        let hbar = candles[hover_idx];
        let ohlcv_line = format!(
            "O {}   H {}   L {}   C {}   V {:.1}   ·   MA5 {}  MA10 {}  MA20 {}  BOLL(20,2)",
            format_price(hbar.open),
            format_price(hbar.high),
            format_price(hbar.low),
            format_price(hbar.close),
            hbar.volume,
            format_price(hbar.close - 85.0),
            format_price(hbar.close - 190.0),
            format_price(hbar.close - 340.0),
        );
        p = p
            .fill_color(pal.muted_fg)
            .font("400 11px Consolas, Segoe UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text(&ohlcv_line, center_x + 12.0, tools_y + 42.0);

        // 3c. REAL PRODUCTION K-LINE CHART CANVAS (via `build_kline_painter_with_overlays`!)
        let chart_y = tools_y + 56.0;
        let chart_h = SHOT_HEIGHT - chart_y;
        let chart_size = size(px(center_w), px(chart_h));
        let kline_theme = if pal.dark {
            KlineRenderTheme::dark(CandleColorScheme::GreenUpRedDown)
        } else {
            KlineRenderTheme::light(CandleColorScheme::GreenUpRedDown)
        };
        let overlays = ChartOverlays {
            indicators: Some(&indicator_cache),
            drawings: &drawings,
            preview: None,
            selected_drawing_id: Some("draw-trend-1"),
        };
        let hover_x = ((hover_idx as f64 + 0.5 - viewport.start_idx) / viewport.visible_bars)
            as f32
            * (center_w - 76.0);
        let hover_pos = Some(point(
            px(hover_x.clamp(80.0, center_w - 110.0)),
            px(chart_h * 0.34),
        ));

        let chart_painter = build_kline_painter_with_overlays(
            chart_size,
            &candles,
            Timeframe::M15,
            &viewport,
            hover_pos,
            &prefs,
            &kline_theme,
            "BTC-USDT · 现货 · 15m",
            &overlays,
        );
        p = composite_painter(p, chart_painter, center_x, chart_y, center_w, chart_h);

        // 3d. Draggable Floating Drawing Toolbar overlaid cleanly at top-center of chart canvas
        let ft_w = 320.0;
        let ft_h = 34.0;
        let ft_x = center_x + (center_w - 76.0 - ft_w) * 0.5;
        let ft_y = chart_y + 12.0;
        let shadow_col: Hsla = if pal.dark {
            Hsla::from(rgb(0x000000)).alpha(0.45)
        } else {
            Hsla::from(rgb(0x0F172A)).alpha(0.10)
        };
        p = draw_rounded_box(p, ft_x + 1.0, ft_y + 3.0, ft_w, ft_h, 9.0, shadow_col, None);
        p = draw_rounded_box(p, ft_x, ft_y, ft_w, ft_h, 9.0, pal.card, Some(pal.border));

        // Grip dots
        for gy in [ft_y + 11.0, ft_y + 16.0, ft_y + 21.0] {
            p = p
                .fill_color(pal.muted_fg)
                .fill_rect(ft_x + 10.0, gy, 2.0, 2.0)
                .fill_rect(ft_x + 14.0, gy, 2.0, 2.0);
        }
        // Color swatch (#F97316) + Width pill + Style pill + Sync pill + Lock + Settings + Delete
        p = draw_rounded_box(
            p,
            ft_x + 26.0,
            ft_y + 8.0,
            18.0,
            18.0,
            4.0,
            pal.accent_orange,
            Some(pal.border),
        );
        p = draw_pill_label(
            p,
            ft_x + 52.0,
            ft_y + 6.0,
            44.0,
            22.0,
            5.0,
            "2px",
            pal.muted,
            Some(pal.border),
            pal.fg,
            "500 10.5px Consolas, Segoe UI, system-ui",
        );
        p = draw_pill_label(
            p,
            ft_x + 102.0,
            ft_y + 6.0,
            48.0,
            22.0,
            5.0,
            "实线",
            pal.muted,
            Some(pal.border),
            pal.fg,
            "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_pill_label(
            p,
            ft_x + 156.0,
            ft_y + 6.0,
            66.0,
            22.0,
            5.0,
            "跨周期同步",
            pal.accent_orange.alpha(0.18),
            Some(pal.accent_orange),
            pal.accent_orange,
            "500 10px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_pill_label(
            p,
            ft_x + 228.0,
            ft_y + 6.0,
            38.0,
            22.0,
            5.0,
            "坐标",
            pal.muted,
            Some(pal.border),
            pal.fg,
            "500 10px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_pill_label(
            p,
            ft_x + 272.0,
            ft_y + 6.0,
            38.0,
            22.0,
            5.0,
            "删除",
            pal.down.alpha(0.14),
            None,
            pal.down,
            "500 10px Segoe UI, Microsoft YaHei UI, system-ui",
        );

        // 4. Right Sidebar Drawer: ChartDisplay (指标与图层配置面板)
        p = p
            .fill_color(pal.sidebar)
            .fill_rect(drawer_x, top_y, drawer_w, SHOT_HEIGHT - top_y);
        p = draw_vline(p, drawer_x, top_y, SHOT_HEIGHT, pal.border);

        // Drawer header
        p = p
            .fill_color(pal.fg)
            .font("600 12.5px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text("图表设置", drawer_x + 14.0, top_y + 20.0);
        p = draw_pill_label(
            p,
            drawer_x + 76.0,
            top_y + 11.0,
            54.0,
            18.0,
            9.0,
            "图表专属",
            pal.muted,
            Some(pal.border),
            pal.muted_fg,
            "500 9.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_hline(p, drawer_x, drawer_x + drawer_w, top_y + 39.0, pal.border);

        // Section 1: 主图叠加指标
        let mut dy = top_y + 58.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("主图叠加指标", drawer_x + 14.0, dy);
        dy += 18.0;

        for (title, sub, on) in [
            ("MA 均线", "5 / 10 / 20 · 自定义", true),
            ("EMA 指数均线", "12 / 26 · 自定义", false),
            ("BOLL 布林带", "周期 20 · 2.0σ", true),
        ] {
            p = draw_rounded_box(
                p,
                drawer_x + 12.0,
                dy,
                drawer_w - 24.0,
                44.0,
                8.0,
                pal.card,
                Some(pal.border),
            );
            p = p
                .fill_color(pal.fg)
                .font("600 11.5px Segoe UI, Microsoft YaHei UI, system-ui")
                .text_align(CanvasTextAlign::Left)
                .fill_text(title, drawer_x + 22.0, dy + 15.0)
                .fill_color(pal.muted_fg)
                .font("400 10px Segoe UI, Microsoft YaHei UI, system-ui")
                .fill_text(sub, drawer_x + 22.0, dy + 31.0);
            p = draw_toggle_switch(p, drawer_x + drawer_w - 50.0, dy + 14.0, on, pal);
            dy += 52.0;
        }

        // Section 2: 副图指标
        dy += 10.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("副图指标", drawer_x + 14.0, dy);
        dy += 16.0;
        let sub_w = (drawer_w - 36.0) / 4.0;
        for (idx, (lbl, active)) in [
            ("成交量", false),
            ("MACD", true),
            ("RSI", false),
            ("关闭", false),
        ]
        .into_iter()
        .enumerate()
        {
            let sx = drawer_x + 12.0 + (idx as f32) * (sub_w + 4.0);
            let fill = if active { pal.primary } else { pal.card };
            let txt = if active { pal.primary_fg } else { pal.fg };
            p = draw_pill_label(
                p,
                sx,
                dy,
                sub_w,
                26.0,
                6.0,
                lbl,
                fill,
                Some(if active { pal.primary } else { pal.border }),
                txt,
                "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
            );
        }

        // Section 3: MA 均线样式明细
        dy += 44.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("MA 均线参数与颜色", drawer_x + 14.0, dy);
        dy += 16.0;

        for (label, hex_col, width_txt) in [
            ("MA 5", rgb(0xF59E0B), "1.5px"),
            ("MA 10", rgb(0x3B82F6), "1.5px"),
            ("MA 20", rgb(0xA855F7), "1.5px"),
        ] {
            p = draw_rounded_box(
                p,
                drawer_x + 12.0,
                dy,
                drawer_w - 24.0,
                32.0,
                6.0,
                pal.card,
                Some(pal.border),
            );
            p = draw_rounded_box(
                p,
                drawer_x + 22.0,
                dy + 9.0,
                14.0,
                14.0,
                3.0,
                hex_col.into(),
                None,
            );
            p = p
                .fill_color(pal.fg)
                .font("600 11px Consolas, Segoe UI, system-ui")
                .text_align(CanvasTextAlign::Left)
                .fill_text(label, drawer_x + 44.0, dy + 16.5)
                .fill_color(pal.muted_fg)
                .font("400 10.5px Consolas, Segoe UI, system-ui")
                .text_align(CanvasTextAlign::Right)
                .fill_text(width_txt, drawer_x + drawer_w - 22.0, dy + 16.5);
            dy += 38.0;
        }

        // Section 4: 显示图层开关
        dy += 10.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("图表显示图层", drawer_x + 14.0, dy);
        dy += 18.0;
        for (lbl, on) in [
            ("价格网格线", true),
            ("区间高低点标注", true),
            ("最新价参考虚线", true),
            ("本地标的侧栏", true),
        ] {
            p = p
                .fill_color(pal.fg)
                .font("400 11.5px Segoe UI, Microsoft YaHei UI, system-ui")
                .text_align(CanvasTextAlign::Left)
                .fill_text(lbl, drawer_x + 16.0, dy + 8.0);
            p = draw_toggle_switch(p, drawer_x + drawer_w - 46.0, dy, on, pal);
            dy += 32.0;
        }

        // Outer crisp 1px window border
        p.stroke_color(pal.border)
            .line_width(1.0)
            .stroke_rect(Bounds::new(
                point(px(0.5), px(0.5)),
                size(px(SHOT_WIDTH - 1.0), px(SHOT_HEIGHT - 1.0)),
            ))
    }

    fn build_data_workbench_painter(pal: &UiPalette) -> Painter {
        let btc_candles = sample_btc_candles(90);
        let preview = build_preview_data(&btc_candles, 10);
        let last_btc = btc_candles.last().copied().expect("btc candles");
        let prev_btc = btc_candles[btc_candles.len() - 2];
        let btc_chg = (last_btc.close - prev_btc.close) / prev_btc.close * 100.0;

        let mut p = Painter::new()
            .fill_color(pal.bg)
            .fill_rect(0.0, 0.0, SHOT_WIDTH, SHOT_HEIGHT);

        // 1. Immersive titlebar + left & right icon rails
        p = draw_immersive_titlebar(p, pal, "数据", false);
        p = draw_left_icon_rail(p, pal, ActivePage::Data);
        p = draw_right_icon_rail(p, pal, ActivePage::Data, false);

        let top_y = 40.0;
        let left_rail_w = 52.0;
        let config_w = 296.0;
        let right_rail_w = 46.0;

        // 2. Collapsible Left Download Config Pane
        let cfg_x = left_rail_w;
        p = p
            .fill_color(pal.sidebar)
            .fill_rect(cfg_x, top_y, config_w, SHOT_HEIGHT - top_y);
        p = draw_vline(p, cfg_x + config_w - 1.0, top_y, SHOT_HEIGHT, pal.border);

        // Header
        p = p
            .fill_color(pal.fg)
            .font("600 13px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .text_baseline(CanvasTextBaseline::Middle)
            .fill_text("OKX 历史 K 线下载", cfg_x + 16.0, top_y + 22.0);
        p = draw_pill_label(
            p,
            cfg_x + config_w - 86.0,
            top_y + 12.0,
            70.0,
            20.0,
            10.0,
            "Public v5",
            pal.muted,
            Some(pal.border),
            pal.muted_fg,
            "500 10px Consolas, Segoe UI, system-ui",
        );
        p = draw_hline(p, cfg_x, cfg_x + config_w, top_y + 42.0, pal.border);

        // Market type segmented toggle
        let mut cy = top_y + 60.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("市场类型", cfg_x + 16.0, cy);
        cy += 16.0;
        let seg_w = (config_w - 38.0) * 0.5;
        p = draw_pill_label(
            p,
            cfg_x + 16.0,
            cy,
            seg_w,
            30.0,
            7.0,
            "现货 (Spot)",
            pal.primary,
            None,
            pal.primary_fg,
            "600 11.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_pill_label(
            p,
            cfg_x + 22.0 + seg_w,
            cy,
            seg_w,
            30.0,
            7.0,
            "永续 (Swap)",
            pal.card,
            Some(pal.border),
            pal.fg,
            "500 11.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );

        // Symbol selector + quick chips
        cy += 48.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("交易标的", cfg_x + 16.0, cy);
        cy += 16.0;
        p = draw_rounded_box(
            p,
            cfg_x + 16.0,
            cy,
            config_w - 32.0,
            32.0,
            7.0,
            pal.bg,
            Some(pal.border),
        )
        .fill_color(pal.fg)
        .font("600 12px Consolas, Segoe UI, system-ui")
        .text_align(CanvasTextAlign::Left)
        .fill_text("BTC-USDT", cfg_x + 28.0, cy + 16.5);

        cy += 40.0;
        let chip_w = (config_w - 44.0) / 3.0;
        for (idx, (sym, active)) in [("BTC-USDT", true), ("ETH-USDT", false), ("SOL-USDT", false)]
            .into_iter()
            .enumerate()
        {
            let cx = cfg_x + 16.0 + (idx as f32) * (chip_w + 6.0);
            let fill = if active { pal.muted } else { pal.card };
            let border = Some(if active { pal.primary } else { pal.border });
            p = draw_pill_label(
                p,
                cx,
                cy,
                chip_w,
                24.0,
                6.0,
                sym,
                fill,
                border,
                pal.fg,
                "500 10.5px Consolas, Segoe UI, system-ui",
            );
        }

        // 2x4 Timeframe grid
        cy += 44.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("K 线周期（2×4）", cfg_x + 16.0, cy);
        cy += 16.0;
        let tf_w = (config_w - 50.0) / 4.0;
        let tf_grid = [
            ("1m", false),
            ("5m", false),
            ("15m", true),
            ("30m", false),
            ("1h", false),
            ("4h", false),
            ("1d", false),
            ("1w", false),
        ];
        for (idx, (tf, active)) in tf_grid.into_iter().enumerate() {
            let col = (idx % 4) as f32;
            let row = (idx / 4) as f32;
            let tx = cfg_x + 16.0 + col * (tf_w + 6.0);
            let ty = cy + row * 34.0;
            let fill = if active { pal.primary } else { pal.card };
            let txt = if active { pal.primary_fg } else { pal.fg };
            p = draw_pill_label(
                p,
                tx,
                ty,
                tf_w,
                28.0,
                6.0,
                tf,
                fill,
                Some(if active { pal.primary } else { pal.border }),
                txt,
                "600 11px Consolas, Segoe UI, system-ui",
            );
        }

        // 2x2 Date Range Grid
        cy += 86.0;
        p = p
            .fill_color(pal.muted_fg)
            .font("600 11px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("时间范围（2×2）", cfg_x + 16.0, cy);
        cy += 16.0;
        let range_w = (config_w - 38.0) * 0.5;
        let ranges = [
            ("最近 7 天", false),
            ("最近 30 天", true),
            ("最近 90 天", false),
            ("自定义日期", false),
        ];
        for (idx, (lbl, active)) in ranges.into_iter().enumerate() {
            let col = (idx % 2) as f32;
            let row = (idx / 2) as f32;
            let rx = cfg_x + 16.0 + col * (range_w + 6.0);
            let ry = cy + row * 36.0;
            let fill = if active { pal.primary } else { pal.card };
            let txt = if active { pal.primary_fg } else { pal.fg };
            p = draw_pill_label(
                p,
                rx,
                ry,
                range_w,
                30.0,
                6.0,
                lbl,
                fill,
                Some(if active { pal.primary } else { pal.border }),
                txt,
                "500 11px Segoe UI, Microsoft YaHei UI, system-ui",
            );
        }

        // Completed download status card + sticky bottom download CTA
        let card_y = SHOT_HEIGHT - 144.0;
        p = draw_rounded_box(
            p,
            cfg_x + 16.0,
            card_y,
            config_w - 32.0,
            66.0,
            8.0,
            pal.up.alpha(if pal.dark { 0.14 } else { 0.10 }),
            Some(pal.up.alpha(0.35)),
        )
        .fill_color(pal.up)
        .font("600 11.5px Segoe UI, Microsoft YaHei UI, system-ui")
        .text_align(CanvasTextAlign::Left)
        .fill_text("最近任务已完成", cfg_x + 28.0, card_y + 21.0)
        .fill_color(pal.fg)
        .font("400 11px Consolas, Segoe UI, system-ui")
        .fill_text(
            "BTC-USDT 现货 15m · 2,880 根已去重入库",
            cfg_x + 28.0,
            card_y + 44.0,
        );

        p = draw_pill_label(
            p,
            cfg_x + 16.0,
            SHOT_HEIGHT - 58.0,
            config_w - 32.0,
            38.0,
            8.0,
            "下载历史 K 线",
            pal.primary,
            None,
            pal.primary_fg,
            "600 12.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );

        // 3. Right Main Pane: KPI Strip + Master Local Datasets Table + Detail OHLCV Preview
        let main_x = cfg_x + config_w;
        let main_w = SHOT_WIDTH - right_rail_w - main_x;

        // 3a. Top KPI & Filter Strip (64px)
        let kpi_y = top_y;
        p = p.fill_color(pal.bg).fill_rect(main_x, kpi_y, main_w, 64.0);
        p = draw_hline(p, main_x, main_x + main_w, kpi_y + 63.0, pal.border);

        let kpis = [
            ("本地数据集", "3"),
            ("累计 K 线", "6,480"),
            ("磁盘占用", &format_bytes(486_400)),
        ];
        for (idx, (k_lbl, k_val)) in kpis.into_iter().enumerate() {
            let kx = main_x + 18.0 + (idx as f32) * 144.0;
            p = draw_rounded_box(
                p,
                kx,
                kpi_y + 11.0,
                134.0,
                42.0,
                8.0,
                pal.card,
                Some(pal.border),
            )
            .fill_color(pal.muted_fg)
            .font("400 10px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text(k_lbl, kx + 12.0, kpi_y + 23.0)
            .fill_color(pal.fg)
            .font("700 13.5px Consolas, Segoe UI, system-ui")
            .fill_text(k_val, kx + 12.0, kpi_y + 41.0);
        }

        // Search input + market pills on right side of KPI strip
        let search_x = main_x + main_w - 348.0;
        p = draw_rounded_box(
            p,
            search_x,
            kpi_y + 17.0,
            180.0,
            30.0,
            6.0,
            pal.card,
            Some(pal.border),
        )
        .fill_color(pal.muted_fg)
        .font("400 11px Segoe UI, Microsoft YaHei UI, system-ui")
        .text_align(CanvasTextAlign::Left)
        .fill_text("按标的 / 周期筛选...", search_x + 12.0, kpi_y + 32.5);
        for (idx, (lbl, active)) in [("全部", true), ("现货", false), ("永续", false)]
            .into_iter()
            .enumerate()
        {
            let fx = search_x + 188.0 + (idx as f32) * 48.0;
            let fill = if active { pal.primary } else { pal.muted };
            let txt = if active { pal.primary_fg } else { pal.muted_fg };
            p = draw_pill_label(
                p,
                fx,
                kpi_y + 19.0,
                44.0,
                26.0,
                6.0,
                lbl,
                fill,
                None,
                txt,
                "500 11px Segoe UI, Microsoft YaHei UI, system-ui",
            );
        }

        // 3b. Master Local Datasets Table
        let master_y = kpi_y + 76.0;
        let master_h = 228.0;
        p = draw_rounded_box(
            p,
            main_x + 18.0,
            master_y,
            main_w - 36.0,
            master_h,
            10.0,
            pal.card,
            Some(pal.border),
        );
        p = p
            .fill_color(pal.fg)
            .font("600 12.5px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text("本地 K 线数据集（Master）", main_x + 34.0, master_y + 22.0);
        p = draw_hline(
            p,
            main_x + 18.0,
            main_x + main_w - 18.0,
            master_y + 42.0,
            pal.border,
        );

        // Column headers
        let col_sym = main_x + 34.0;
        let col_close = main_x + 258.0;
        let col_range = main_x + 382.0;
        let col_bars = main_x + 586.0;
        let col_act = main_x + main_w - 208.0;
        let hdr_y = master_y + 56.0;
        for (lbl, x) in [
            ("标的 / 市场 / 周期", col_sym),
            ("最新收盘 / 涨跌", col_close),
            ("本地时间覆盖 (UTC)", col_range),
            ("K 线数", col_bars),
            ("操作", col_act),
        ] {
            p = p
                .fill_color(pal.muted_fg)
                .font("600 10.5px Segoe UI, Microsoft YaHei UI, system-ui")
                .text_align(CanvasTextAlign::Left)
                .fill_text(lbl, x, hdr_y);
        }
        p = draw_hline(
            p,
            main_x + 18.0,
            main_x + main_w - 18.0,
            master_y + 70.0,
            pal.border,
        );

        let master_rows = [
            (
                "BTC-USDT",
                "OKX · 现货 · 15m",
                format_price(last_btc.close),
                format!("{btc_chg:+.2}%"),
                btc_chg >= 0.0,
                "11-12 16:00 ~ 12-12 16:00",
                "2,880",
                true,
            ),
            (
                "ETH-USDT",
                "OKX · 现货 · 1h",
                "3435.20".to_string(),
                "+1.85%".to_string(),
                true,
                "09-13 16:00 ~ 12-12 16:00",
                "2,160",
                false,
            ),
            (
                "SOL-USDT",
                "OKX · 永续 · 15m",
                "214.66".to_string(),
                "-0.92%".to_string(),
                false,
                "11-27 16:00 ~ 12-12 16:00",
                "1,440",
                false,
            ),
        ];

        for (idx, (sym, meta, price_s, chg_s, is_up, cov, count_s, selected)) in
            master_rows.into_iter().enumerate()
        {
            let ry = master_y + 74.0 + (idx as f32) * 50.0;
            if selected {
                p = draw_rounded_box(
                    p,
                    main_x + 24.0,
                    ry + 2.0,
                    main_w - 48.0,
                    44.0,
                    7.0,
                    pal.muted,
                    Some(pal.border),
                );
                p = draw_rounded_box(
                    p,
                    main_x + 24.0,
                    ry + 10.0,
                    3.0,
                    28.0,
                    1.5,
                    pal.primary,
                    None,
                );
            }
            let tcol = if is_up { pal.up } else { pal.down };
            p = p
                .fill_color(pal.fg)
                .font("600 12px Consolas, Segoe UI, system-ui")
                .text_align(CanvasTextAlign::Left)
                .fill_text(sym, col_sym, ry + 16.0)
                .fill_color(pal.muted_fg)
                .font("400 10px Segoe UI, Microsoft YaHei UI, system-ui")
                .fill_text(meta, col_sym, ry + 33.0)
                .fill_color(pal.fg)
                .font("600 12px Consolas, Segoe UI, system-ui")
                .fill_text(&price_s, col_close, ry + 16.0)
                .fill_color(tcol)
                .font("600 10.5px Consolas, Segoe UI, system-ui")
                .fill_text(&chg_s, col_close, ry + 33.0)
                .fill_color(pal.muted_fg)
                .font("400 11px Consolas, Segoe UI, system-ui")
                .fill_text(cov, col_range, ry + 24.0)
                .fill_color(pal.fg)
                .font("600 11.5px Consolas, Segoe UI, system-ui")
                .fill_text(count_s, col_bars, ry + 24.0);

            p = draw_pill_label(
                p,
                col_act,
                ry + 12.0,
                46.0,
                24.0,
                5.0,
                "增量",
                pal.bg,
                Some(pal.border),
                pal.fg,
                "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
            );
            p = draw_pill_label(
                p,
                col_act + 52.0,
                ry + 12.0,
                46.0,
                24.0,
                5.0,
                "图表",
                pal.primary,
                None,
                pal.primary_fg,
                "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
            );
            p = draw_pill_label(
                p,
                col_act + 104.0,
                ry + 12.0,
                46.0,
                24.0,
                5.0,
                "删除",
                pal.down.alpha(0.14),
                None,
                pal.down,
                "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
            );
        }

        // 3c. Detail OHLCV Preview Inspector (`candles.csv`)
        let detail_y = master_y + master_h + 14.0;
        let detail_h = SHOT_HEIGHT - detail_y - 16.0;
        p = draw_rounded_box(
            p,
            main_x + 18.0,
            detail_y,
            main_w - 36.0,
            detail_h,
            10.0,
            pal.card,
            Some(pal.border),
        );
        p = p
            .fill_color(pal.fg)
            .font("600 12.5px Segoe UI, Microsoft YaHei UI, system-ui")
            .text_align(CanvasTextAlign::Left)
            .fill_text(
                "OHLCV 明细预览（Detail · BTC-USDT 现货 15m · candles.csv）",
                main_x + 34.0,
                detail_y + 22.0,
            );
        p = draw_pill_label(
            p,
            main_x + main_w - 208.0,
            detail_y + 10.0,
            84.0,
            24.0,
            6.0,
            "最新 50 条",
            pal.primary,
            None,
            pal.primary_fg,
            "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_pill_label(
            p,
            main_x + main_w - 118.0,
            detail_y + 10.0,
            84.0,
            24.0,
            6.0,
            "最早 50 条",
            pal.muted,
            Some(pal.border),
            pal.muted_fg,
            "500 10.5px Segoe UI, Microsoft YaHei UI, system-ui",
        );
        p = draw_hline(
            p,
            main_x + 18.0,
            main_x + main_w - 18.0,
            detail_y + 42.0,
            pal.border,
        );

        // Detail table columns
        let d_cols = [
            ("开盘时间 (UTC)", main_x + 34.0, CanvasTextAlign::Left),
            ("开盘 (O)", main_x + 258.0, CanvasTextAlign::Right),
            ("最高 (H)", main_x + 362.0, CanvasTextAlign::Right),
            ("最低 (L)", main_x + 466.0, CanvasTextAlign::Right),
            ("收盘 (C)", main_x + 570.0, CanvasTextAlign::Right),
            ("涨跌幅", main_x + 676.0, CanvasTextAlign::Right),
            ("成交量", main_x + main_w - 38.0, CanvasTextAlign::Right),
        ];
        for (lbl, x, align) in d_cols {
            p = p
                .fill_color(pal.muted_fg)
                .font("600 10.5px Segoe UI, Microsoft YaHei UI, system-ui")
                .text_align(align)
                .fill_text(lbl, x, detail_y + 58.0);
        }
        p = draw_hline(
            p,
            main_x + 18.0,
            main_x + main_w - 18.0,
            detail_y + 72.0,
            pal.border,
        );

        // Render live rows from `build_preview_data(&btc_candles, 10)`
        for (idx, row) in preview.latest.iter().take(10).enumerate() {
            let ry = detail_y + 88.0 + (idx as f32) * 33.0;
            if idx % 2 == 1 {
                p = p.fill_color(pal.muted.alpha(0.35)).fill_rect(
                    main_x + 20.0,
                    ry - 15.0,
                    main_w - 40.0,
                    32.0,
                );
            }
            let ts = Utc
                .timestamp_millis_opt(row.candle.open_time_ms)
                .single()
                .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|| "-".to_string());
            let (chg_str, chg_col) = match row.change_pct {
                Some(v) if v >= 0.0 => (format!("{v:+.2}%"), pal.up),
                Some(v) => (format!("{v:+.2}%"), pal.down),
                None => ("-".to_string(), pal.muted_fg),
            };
            p = p
                .font("400 11px Consolas, Segoe UI, system-ui")
                .fill_color(pal.muted_fg)
                .text_align(CanvasTextAlign::Left)
                .fill_text(&ts, main_x + 34.0, ry)
                .fill_color(pal.fg)
                .text_align(CanvasTextAlign::Right)
                .fill_text(&format_price(row.candle.open), main_x + 258.0, ry)
                .fill_text(&format_price(row.candle.high), main_x + 362.0, ry)
                .fill_text(&format_price(row.candle.low), main_x + 466.0, ry)
                .font("600 11px Consolas, Segoe UI, system-ui")
                .fill_text(&format_price(row.candle.close), main_x + 570.0, ry)
                .fill_color(chg_col)
                .fill_text(&chg_str, main_x + 676.0, ry)
                .fill_color(pal.muted_fg)
                .font("400 11px Consolas, Segoe UI, system-ui")
                .fill_text(
                    &format!("{:.2} BTC", row.candle.volume),
                    main_x + main_w - 38.0,
                    ry,
                );
        }

        // Outer crisp 1px window border
        p.stroke_color(pal.border)
            .line_width(1.0)
            .stroke_rect(Bounds::new(
                point(px(0.5), px(0.5)),
                size(px(SHOT_WIDTH - 1.0), px(SHOT_HEIGHT - 1.0)),
            ))
    }

    #[component]
    fn OffscreenShotHost() -> impl IntoElement {
        set_quit_mode(QuitMode::Explicit);
        let t = provide_theme_scope(ScopeTokens::new());

        if let Some(req) = PENDING_REQUEST
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            let bg = pick(t.color(semantic::BACKGROUND), req.dark);
            let sidebar = pick(t.color(semantic::SIDEBAR), req.dark);
            let card = pick(t.color(semantic::CARD), req.dark);
            let muted = pick(t.color(semantic::MUTED), req.dark);
            let fg = pick(t.color(semantic::FOREGROUND), req.dark);
            let muted_fg = pick(t.color(semantic::MUTED_FOREGROUND), req.dark);
            let border = pick(t.color(semantic::BORDER), req.dark);
            let primary = pick(t.color(semantic::PRIMARY), req.dark);
            let primary_fg = pick(t.color(semantic::PRIMARY_FOREGROUND), req.dark);
            let (up, down) = KlineRenderTheme::candle_colors(CandleColorScheme::GreenUpRedDown);

            let pal = UiPalette {
                dark: req.dark,
                bg,
                sidebar,
                card,
                muted,
                fg,
                muted_fg,
                border,
                primary,
                primary_fg,
                up,
                down,
                accent_orange: rgb(0xF97316).into(),
                accent_blue: rgb(0x3B82F6).into(),
            };
            let _ = pal.accent_blue;

            let painter = match req.kind {
                ShotKind::ChartPro => build_chart_pro_painter(&pal),
                ShotKind::DataWorkbench => build_data_workbench_painter(&pal),
            };
            let mut render_opts = RenderOptions::default();
            render_opts.scale = Some(SHOT_SCALE);
            render_opts.format = ImageFormat::Png;
            let answer = painter.render(size(px(SHOT_WIDTH), px(SHOT_HEIGHT)), render_opts);
            spawn(async move {
                let res = answer.await.map_err(|e| format!("{e:?}"));
                *RENDER_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = Some(res);
            });
        }

        view()
            .flex_1()
            .w_full()
            .h_full()
            .bg(move || t.color(semantic::BACKGROUND))
    }

    fn pump_pending_win32_messages() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        };
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }

    fn render_offscreen_png(kind: ShotKind, dark: bool) -> Vec<u8> {
        let _serial = RENDER_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        *PENDING_REQUEST.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(RenderRequestState { kind, dark });
        *RENDER_OUTPUT.lock().unwrap_or_else(|e| e.into_inner()) = None;

        let tag = match (kind, dark) {
            (ShotKind::ChartPro, false) => "chart_light",
            (ShotKind::ChartPro, true) => "chart_dark",
            (ShotKind::DataWorkbench, false) => "data_light",
            (ShotKind::DataWorkbench, true) => "data_dark",
        };
        let temp_dir = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_uishot_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&temp_dir).expect("create temp uishot data dir");

        unsafe {
            let _ = OleInitialize(None);
        }

        let captured = (|| -> Result<Vec<u8>, String> {
            let view = AppView::new(
                None,
                AppOptions {
                    title: "DELTA".to_string(),
                    app_id: "DELTA.DELTA.UiShots".to_string(),
                    size: (SHOT_WIDTH as i32, SHOT_HEIGHT as i32),
                    skip_taskbar: true,
                    single_instance: false,
                    background: true,
                    appearance: if dark {
                        Appearance::Dark
                    } else {
                        Appearance::Light
                    },
                    data_dir: Some(temp_dir.clone()),
                    ..Default::default()
                },
            )
            .map_err(|e| format!("AppView::new failed: {e}"))?;

            let hwnd = view.hwnd();
            view.load(App::Rust(Root::of::<OffscreenShotHost>()));

            let deadline = Instant::now() + Duration::from_secs(20);
            let mut output: Option<Result<Vec<u8>, String>> = None;
            while Instant::now() < deadline {
                pump_pending_win32_messages();
                assert_eq!(
                    count_visible_windows_for_current_process(),
                    0,
                    "D-25 violation: offscreen PNG render created a visible OS window"
                );
                if let Some(done) = RENDER_OUTPUT
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                {
                    output = Some(done);
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }

            view.stop();
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            drop(view);

            output.ok_or_else(|| "offscreen Painter::render timed out after 20 s".to_string())?
        })();

        unsafe {
            OleUninitialize();
        }
        let _ = fs::remove_dir_all(&temp_dir);

        captured.expect("Direct2D offscreen Painter::render must produce valid PNG bytes")
    }

    fn parse_png_dimensions(bytes: &[u8]) -> (u32, u32) {
        assert!(
            bytes.len() >= 24 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" && &bytes[12..16] == b"IHDR",
            "rendered bytes are not a valid PNG with IHDR header"
        );
        let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        (width, height)
    }

    fn write_atomic_png(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create docs/assets directory");
        }
        let tmp = path.with_extension(format!("png.tmp-{}", uuid::Uuid::new_v4().simple()));
        fs::write(&tmp, bytes).expect("write temporary PNG");
        fs::rename(&tmp, path).expect("atomically replace exported PNG");
    }

    #[test]
    fn offscreen_nsh_painter_renders_and_optionally_exports_dual_theme_workbench_shots() {
        apply_process_quiet_guards();

        let chart_light = render_offscreen_png(ShotKind::ChartPro, false);
        let chart_dark = render_offscreen_png(ShotKind::ChartPro, true);
        let data_light = render_offscreen_png(ShotKind::DataWorkbench, false);
        let data_dark = render_offscreen_png(ShotKind::DataWorkbench, true);

        let expected_w = (SHOT_WIDTH * SHOT_SCALE).round() as u32;
        let expected_h = (SHOT_HEIGHT * SHOT_SCALE).round() as u32;

        for (label, png) in [
            ("hero-shell-light.png", &chart_light),
            ("hero-shell-dark.png", &chart_dark),
            ("data-workbench-light.png", &data_light),
            ("data-workbench-dark.png", &data_dark),
        ] {
            assert_eq!(
                parse_png_dimensions(png),
                (expected_w, expected_h),
                "{label}: unexpected dimensions"
            );
            assert!(
                png.len() > 8192,
                "{label}: rendered PNG unexpectedly small ({} bytes)",
                png.len()
            );
        }

        assert_ne!(
            chart_light, chart_dark,
            "chart light & dark PNGs must differ"
        );
        assert_ne!(
            data_light, data_dark,
            "data workbench light & dark PNGs must differ"
        );
        assert_ne!(
            chart_dark, data_dark,
            "chart & data workbench PNGs must differ"
        );
        assert_eq!(
            count_visible_windows_for_current_process(),
            0,
            "D-25 violation after offscreen shot render"
        );

        if std::env::var("DELTA_EXPORT_DOCS_SHOTS").as_deref() == Ok("1") {
            let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(|p| p.parent())
                .expect("workspace root")
                .to_path_buf();
            let assets_dir = repo_root.join("docs").join("assets");
            write_atomic_png(&assets_dir.join("hero-shell-light.png"), &chart_light);
            write_atomic_png(&assets_dir.join("hero-shell-dark.png"), &chart_dark);
            write_atomic_png(&assets_dir.join("data-workbench-light.png"), &data_light);
            write_atomic_png(&assets_dir.join("data-workbench-dark.png"), &data_dark);
        }
    }
}
