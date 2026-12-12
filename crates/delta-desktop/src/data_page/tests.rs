//! Unit and D-25 quiet Headless UI integration tests for the Data page and its right-sidebar
//! tools. Zero visible windows, zero external network access (loopback mock HTTP server only).

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::{TimeZone, Utc};
use delta_app::count_visible_windows_for_current_process;
use delta_app::market_data::{
    DatasetKey, DatasetSummary, ExchangeId, InstrumentInfo, MarketDataStore, MarketType, Timeframe,
};
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use nsh_longbridge::{provide_theme_scope_with, theme::ScopeTokens};
use nsh_testing::Headless;

use crate::data_page::datasets::matches_dataset_search;
use crate::data_page::filters::{
    build_kline_query, convert_symbol_for_market, format_count_with_commas,
    format_download_summary, parse_custom_date_range, quick_pick_symbols, DateRangeKind,
};
use crate::data_page::{compute_storage_breakdown, data_page, data_right_tool};
use crate::settings::{ActivePage, RightSidebarTool, ShellLayoutConfig};
use crate::state::WorkspaceState;

/// RAII temp directory rooted under `DELTA_TEST_ROOT` (fallback `std::env::temp_dir()`) so tests
/// never leave residual directories even when an assertion fails.
struct TempTestDir {
    path: PathBuf,
}

impl TempTestDir {
    fn new(tag: &str) -> Self {
        let path = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_data_page_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct MockHttpResponse {
    status: &'static str,
    body: String,
}

impl MockHttpResponse {
    fn ok_json(body: String) -> Self {
        Self {
            status: "200 OK",
            body,
        }
    }

    fn server_error(body: &str) -> Self {
        Self {
            status: "500 Internal Server Error",
            body: body.to_string(),
        }
    }
}

struct LoopbackOkxMock {
    base_url: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl LoopbackOkxMock {
    fn start<F>(handler: F) -> Self
    where
        F: Fn(&str, usize) -> MockHttpResponse + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback mock server");
        listener
            .set_nonblocking(true)
            .expect("set nonblocking listener");
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let req_count = Arc::new(AtomicUsize::new(0));
        let thread = std::thread::spawn(move || {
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
                        let req_text = String::from_utf8_lossy(&buf[..n]);
                        let target = req_text
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or_default()
                            .to_string();
                        let idx = req_count.fetch_add(1, Ordering::SeqCst);
                        let resp = handler(&target, idx);
                        let wire = format!(
                            "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            resp.status,
                            resp.body.len(),
                            resp.body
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
        Self {
            base_url,
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for LoopbackOkxMock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn parse_query_params(target: &str) -> BTreeMap<String, String> {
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

fn okx_candle_row(ts_ms: i64, open: f64) -> String {
    format!(
        r#"["{ts_ms}","{open}","{}","{}","{}","12.5","12.5","1187500","1"]"#,
        open + 80.0,
        open - 40.0,
        open + 35.0
    )
}

#[derive(Clone)]
struct HarnessConfig {
    data_dir: PathBuf,
    base_url: Option<String>,
    observed: Arc<Mutex<ObservedWorkspace>>,
}

#[derive(Default, Debug, Clone)]
struct ObservedWorkspace {
    active_page: Option<ActivePage>,
    selected_dataset: Option<DatasetKey>,
    dataset_count: usize,
    activity_count: usize,
}

fn render_harness(cfg: HarnessConfig) -> impl IntoElement {
    let layout = ShellLayoutConfig {
        active_page: ActivePage::Data,
        ..ShellLayoutConfig::default()
    };
    let state = WorkspaceState::new("DELTA", Some(cfg.data_dir), layout);
    state.okx_base_url_override.set(cfg.base_url);
    provide_context(state);
    let _t = provide_theme_scope_with(ScopeTokens::new(), move || state.theme_appearance());

    let observed = Arc::clone(&cfg.observed);
    effect(move || {
        let mut slot = observed.lock().unwrap();
        slot.active_page = Some(state.active_page.get());
        slot.selected_dataset = state.selected_dataset.get();
        slot.dataset_count = state.datasets.get().len();
        slot.activity_count = state.download_activities.get().len();
    });

    view()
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
                .child(data_page()),
        )
        .child(
            view()
                .w(px(280.0))
                .h_full()
                .flex()
                .flex_col()
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(data_right_tool().tool(RightSidebarTool::DataActivity)),
                )
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.0))
                        .child(data_right_tool().tool(RightSidebarTool::DataStorage)),
                ),
        )
}

// Serialize data_page Headless tests so they never contend with each other on fontdb/engine
// startup when `cargo test -p delta-desktop --locked` runs all crate tests in parallel.
static DATA_PAGE_HEADLESS_LOCK: Mutex<()> = Mutex::new(());
static E2E_CFG: Mutex<Option<HarnessConfig>> = Mutex::new(None);
static ERR_CFG: Mutex<Option<HarnessConfig>> = Mutex::new(None);
static CUSTOM_CFG: Mutex<Option<HarnessConfig>> = Mutex::new(None);
static CANCEL_CFG: Mutex<Option<HarnessConfig>> = Mutex::new(None);

#[component]
fn DataPageE2ERoot() -> impl IntoElement {
    let cfg = E2E_CFG.lock().unwrap().clone().expect("e2e harness config");
    render_harness(cfg)
}

#[component]
fn DataPageErrorRoot() -> impl IntoElement {
    let cfg = ERR_CFG.lock().unwrap().clone().expect("err harness config");
    render_harness(cfg)
}

#[component]
fn DataPageCustomDateRoot() -> impl IntoElement {
    let cfg = CUSTOM_CFG
        .lock()
        .unwrap()
        .clone()
        .expect("custom date harness config");
    render_harness(cfg)
}

#[component]
fn DataPageCancelRoot() -> impl IntoElement {
    let cfg = CANCEL_CFG
        .lock()
        .unwrap()
        .clone()
        .expect("cancel harness config");
    render_harness(cfg)
}

#[test]
fn custom_date_parsing_and_validation_rejects_malformed_and_inverted_ranges() {
    let (s, e) = parse_custom_date_range("2025-01-01", "2025-02-01").expect("valid range");
    assert_eq!(
        s,
        Utc.with_ymd_and_hms(2025, 1, 1, 0, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    assert_eq!(
        e,
        Utc.with_ymd_and_hms(2025, 2, 1, 0, 0, 0)
            .unwrap()
            .timestamp_millis()
    );
    assert!(s < e);

    // Equal and inverted ranges must fail.
    assert!(parse_custom_date_range("2025-02-01", "2025-02-01").is_err());
    assert!(parse_custom_date_range("2025-03-01", "2025-02-01").is_err());

    // Malformed strings and impossible calendar dates must fail.
    assert!(parse_custom_date_range("", "2025-02-01").is_err());
    assert!(parse_custom_date_range("2025/01/01", "2025-02-01").is_err());
    assert!(parse_custom_date_range("2025-02-30", "2025-03-01").is_err());
    assert!(parse_custom_date_range("1970-01-01", "1970-01-02").is_err());
}

#[test]
fn symbol_market_conversion_handles_spot_and_swap_roundtrips() {
    assert_eq!(
        convert_symbol_for_market("btc-usdt", MarketType::Swap),
        "BTC-USDT-SWAP"
    );
    assert_eq!(
        convert_symbol_for_market("BTC-USDT-SWAP", MarketType::Swap),
        "BTC-USDT-SWAP"
    );
    assert_eq!(
        convert_symbol_for_market("BTC-USDT-SWAP", MarketType::Spot),
        "BTC-USDT"
    );
    assert_eq!(
        convert_symbol_for_market("ETH-USDT", MarketType::Spot),
        "ETH-USDT"
    );
    assert_eq!(
        convert_symbol_for_market("   ", MarketType::Spot),
        "BTC-USDT"
    );
    assert_eq!(
        convert_symbol_for_market("", MarketType::Swap),
        "BTC-USDT-SWAP"
    );
}

#[test]
fn query_construction_covers_all_presets_and_summary_formatting() {
    let now_ms = Utc
        .with_ymd_and_hms(2025, 3, 15, 12, 0, 0)
        .unwrap()
        .timestamp_millis();

    let q7 = build_kline_query(
        ExchangeId::Okx,
        MarketType::Spot,
        "btc-usdt",
        Timeframe::M15,
        DateRangeKind::Days7,
        "",
        "",
        now_ms,
        None,
    )
    .expect("7d query");
    assert_eq!(q7.symbol, "BTC-USDT");
    assert_eq!(q7.estimated_candle_count(), 7 * 96);

    let q30 = build_kline_query(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
        DateRangeKind::Days30,
        "",
        "",
        now_ms,
        Some("http://127.0.0.1:9000".into()),
    )
    .expect("30d query");
    assert_eq!(q30.estimated_candle_count(), 2_880);
    assert_eq!(
        q30.base_url_override.as_deref(),
        Some("http://127.0.0.1:9000")
    );

    let q90 = build_kline_query(
        ExchangeId::Okx,
        MarketType::Swap,
        "ETH-USDT-SWAP",
        Timeframe::H1,
        DateRangeKind::Days90,
        "",
        "",
        now_ms,
        None,
    )
    .expect("90d query");
    assert_eq!(q90.estimated_candle_count(), 90 * 24);

    let q_custom = build_kline_query(
        ExchangeId::Okx,
        MarketType::Spot,
        "SOL-USDT",
        Timeframe::D1,
        DateRangeKind::Custom,
        "2025-01-01",
        "2025-01-11",
        now_ms,
        None,
    )
    .expect("custom query");
    assert_eq!(q_custom.estimated_candle_count(), 10);

    // Invalid symbol rejected.
    assert!(build_kline_query(
        ExchangeId::Okx,
        MarketType::Spot,
        "INVALID",
        Timeframe::M15,
        DateRangeKind::Days30,
        "",
        "",
        now_ms,
        None,
    )
    .is_err());

    let summary = format_download_summary(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
        DateRangeKind::Days30,
        "",
        "",
        now_ms,
    );
    assert!(summary.contains("OKX · 现货 · BTC-USDT · 15m · 近1个月"));
    assert!(summary.contains("2,880"));
    assert_eq!(format_count_with_commas(1_234_567), "1,234,567");
}

#[test]
fn dataset_search_filter_and_storage_stats_aggregate_cleanly() {
    let ds1 = DatasetSummary {
        key: DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap(),
        candle_count: 2880,
        first_open_time_ms: 1_735_689_600_000,
        last_open_time_ms: 1_738_281_600_000,
        updated_at_ms: 1_738_281_700_000,
        file_size_bytes: 120_000,
        source_endpoint: "https://www.okx.com".into(),
        latest_close: None,
        prev_close: None,
        change_pct: None,
    };
    let ds2 = DatasetSummary {
        key: DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Swap,
            "ETH-USDT-SWAP",
            Timeframe::H1,
        )
        .unwrap(),
        candle_count: 720,
        first_open_time_ms: 1_735_689_600_000,
        last_open_time_ms: 1_738_281_600_000,
        updated_at_ms: 1_738_281_800_000,
        file_size_bytes: 40_000,
        source_endpoint: "https://www.okx.com".into(),
        latest_close: None,
        prev_close: None,
        change_pct: None,
    };

    assert!(matches_dataset_search(&ds1, ""));
    assert!(matches_dataset_search(&ds1, "btc"));
    assert!(matches_dataset_search(&ds1, "15m"));
    assert!(matches_dataset_search(&ds1, "现货"));
    assert!(!matches_dataset_search(&ds1, "eth"));
    assert!(matches_dataset_search(&ds2, "永续"));
    assert!(matches_dataset_search(&ds2, "1H"));

    let stats = compute_storage_breakdown(&[ds1, ds2]);
    assert_eq!(stats.total_datasets, 2);
    assert_eq!(stats.total_candles, 3600);
    assert_eq!(stats.total_bytes, 160_000);
    assert_eq!(stats.spot_datasets, 1);
    assert_eq!(stats.spot_candles, 2880);
    assert_eq!(stats.swap_datasets, 1);
    assert_eq!(stats.swap_candles, 720);
    assert_eq!(
        stats.by_timeframe,
        vec![(Timeframe::M15, 1, 2880), (Timeframe::H1, 1, 720)]
    );
}

#[test]
fn data_page_end_to_end_download_activity_open_in_chart_and_delete_headless() {
    let _headless_guard = DATA_PAGE_HEADLESS_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = TempTestDir::new("e2e");
    let now_ms = Utc::now().timestamp_millis();
    let step = Timeframe::M15.millis();
    let latest_closed = Timeframe::M15.floor_ms(now_ms) - step;
    let bar_times = [
        latest_closed,
        latest_closed - step,
        latest_closed - 2 * step,
        latest_closed - 3 * step,
    ];

    let server = LoopbackOkxMock::start(move |target, _| {
        if target.starts_with("/api/v5/public/instruments?") {
            return MockHttpResponse::ok_json(
                r#"{"code":"0","msg":"","data":[
                    {"instId":"BTC-USDT","baseCcy":"BTC","quoteCcy":"USDT","state":"live"},
                    {"instId":"ETH-USDT","baseCcy":"ETH","quoteCcy":"USDT","state":"live"},
                    {"instId":"AVAX-USDT","baseCcy":"AVAX","quoteCcy":"USDT","state":"live"}
                ]}"#
                .to_string(),
            );
        }
        let params = parse_query_params(target);
        let after = params
            .get("after")
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(i64::MAX);
        // Serve all 4 confirmed candles on the first request (`after > bar_times[0]`), then empty
        // so pagination finishes quickly and deterministically!
        if after > bar_times[0] {
            let rows: Vec<String> = bar_times
                .iter()
                .enumerate()
                .map(|(i, &ts)| okx_candle_row(ts, 95_000.0 - (i as f64) * 50.0))
                .collect();
            MockHttpResponse::ok_json(format!(
                r#"{{"code":"0","msg":"","data":[{}]}}"#,
                rows.join(",")
            ))
        } else {
            MockHttpResponse::ok_json(r#"{"code":"0","msg":"","data":[]}"#.to_string())
        }
    });

    let observed = Arc::new(Mutex::new(ObservedWorkspace::default()));
    *E2E_CFG.lock().unwrap() = Some(HarnessConfig {
        data_dir: dir.path.clone(),
        base_url: Some(server.base_url.clone()),
        observed: Arc::clone(&observed),
    });

    let mut app = Headless::start(EngineConfig::new(Root::of::<DataPageE2ERoot>()))
        .expect("headless NSH engine starts");
    app.set_viewport(size(px(1280.0), px(800.0)))
        .expect("set viewport 1280x800");

    app.wait_for("id:delta-data-page")
        .expect("data page mounts");
    app.wait_for("id:data-filter-panel")
        .expect("filter panel mounts");
    app.wait_for("id:data-datasets-empty")
        .expect("empty datasets state visible initially");
    app.wait_for("id:data-right-activity")
        .expect("right activity panel mounts");
    app.wait_for("id:data-right-storage")
        .expect("right storage panel mounts");

    // Verify default values: BTC-USDT, 15m, 近1个月.
    assert_eq!(
        app.screen()
            .input_text("id:data-symbol-input")
            .expect("symbol input text"),
        Some("BTC-USDT")
    );
    assert!(app
        .screen()
        .selected("id:data-tf-15m")
        .expect("15m selected state"));
    assert!(app
        .screen()
        .selected("id:data-range-30d")
        .expect("30d selected state"));

    // Verify Spot <-> Swap symbol conversion.
    app.press("id:data-market-swap")
        .expect("switch to swap market");
    assert_eq!(
        app.screen()
            .input_text("id:data-symbol-input")
            .expect("swap symbol input text"),
        Some("BTC-USDT-SWAP")
    );
    app.press("id:data-market-spot")
        .expect("switch back to spot market");
    assert_eq!(
        app.screen()
            .input_text("id:data-symbol-input")
            .expect("spot symbol input text"),
        Some("BTC-USDT")
    );

    // Load online instruments via loopback mock without blocking UI.
    app.press("id:data-load-instruments-btn")
        .expect("press load online instruments");
    app.wait_for("id:data-instruments-status")
        .expect("online instruments count displayed");
    assert!(app
        .screen()
        .texts()
        .iter()
        .any(|t| t.contains("已加载 3 个在线可交易标的")));

    // Trigger live K-line download and wait for completion banner.
    app.press("id:data-download-btn")
        .expect("press download k-line button");
    app.wait_for("id:data-download-success")
        .expect("download completes and renders success banner");
    app.wait_for("id:data-open-downloaded-btn")
        .expect("open in chart CTA visible in success banner");

    let expected_key = DatasetKey::new(
        ExchangeId::Okx,
        MarketType::Spot,
        "BTC-USDT",
        Timeframe::M15,
    )
    .unwrap();
    let expected_id = expected_key.id();

    // Dataset appears in local datasets list & workspace state.
    let open_sel = format!("id:dataset-open-{expected_id}");
    let refresh_sel = format!("id:dataset-refresh-{expected_id}");
    let delete_sel = format!("id:dataset-delete-{expected_id}");
    app.wait_for(&open_sel)
        .expect("downloaded dataset row appears with open button");
    {
        let obs = observed.lock().unwrap();
        assert_eq!(obs.dataset_count, 1);
        assert!(obs.activity_count >= 1);
    }

    // Right sidebar DataActivity shows completed download, and DataStorage shows 1 dataset.
    assert!(app.screen().shows("已完成"));
    assert!(app.screen().shows("1 个"));

    // Search filter narrows dataset list and clears cleanly.
    app.type_text("id:data-datasets-search", "NONEXISTENT")
        .expect("type non-matching search query");
    app.wait_for("id:data-datasets-no-match")
        .expect("no-match placeholder shown");
    app.press("id:data-datasets-clear-search")
        .expect("clear dataset search");
    app.wait_for(&open_sel)
        .expect("dataset row visible again after clearing search");

    // Clicking "更新" pre-fills filter and re-runs download cleanly.
    app.press(&refresh_sel)
        .expect("press refresh dataset button");
    app.wait_for("id:data-download-success")
        .expect("refresh download completes cleanly");
    assert!(observed.lock().unwrap().activity_count >= 2);

    // Clicking "查看图表" selects the dataset and switches ActivePage to Chart.
    app.press(&open_sel).expect("press open in chart button");
    {
        let obs = observed.lock().unwrap();
        assert_eq!(obs.active_page, Some(ActivePage::Chart));
        assert_eq!(obs.selected_dataset, Some(expected_key.clone()));
    }

    // Clicking "删除" removes the dataset from disk, clears stale success CTA, and restores empty state.
    app.press(&delete_sel).expect("press delete dataset button");
    app.wait_for("id:data-datasets-empty")
        .expect("empty datasets state returns after delete");
    assert_eq!(
        app.screen().count("id:data-download-success"),
        Ok(0),
        "deleting a dataset must clear stale download success banner pointing to it"
    );
    {
        let obs = observed.lock().unwrap();
        assert_eq!(obs.dataset_count, 0);
    }
    let store = MarketDataStore::new(&dir.path);
    assert!(store.list_datasets().unwrap().is_empty());

    assert_eq!(count_visible_windows_for_current_process(), 0);
    *E2E_CFG.lock().unwrap() = None;
}

#[test]
fn data_page_http_error_shows_error_banner_and_saves_nothing_headless() {
    let _headless_guard = DATA_PAGE_HEADLESS_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = TempTestDir::new("http_err");
    let server =
        LoopbackOkxMock::start(|_, _| MockHttpResponse::server_error("upstream gateway exploded"));

    let observed = Arc::new(Mutex::new(ObservedWorkspace::default()));
    *ERR_CFG.lock().unwrap() = Some(HarnessConfig {
        data_dir: dir.path.clone(),
        base_url: Some(server.base_url.clone()),
        observed: Arc::clone(&observed),
    });

    let mut app = Headless::start(EngineConfig::new(Root::of::<DataPageErrorRoot>()))
        .expect("headless NSH engine starts");
    app.set_viewport(size(px(1280.0), px(800.0)))
        .expect("set viewport");

    app.wait_for("id:data-download-btn")
        .expect("download button ready");
    app.press("id:data-download-btn")
        .expect("trigger failing download");
    app.wait_for("id:data-download-error")
        .expect("error banner shown on HTTP 500");

    assert_eq!(app.screen().count("id:data-download-success"), Ok(0));
    assert!(app.screen().shows("失败"));
    assert_eq!(observed.lock().unwrap().dataset_count, 0);
    let store = MarketDataStore::new(&dir.path);
    assert!(store.list_datasets().unwrap().is_empty());

    assert_eq!(count_visible_windows_for_current_process(), 0);
    *ERR_CFG.lock().unwrap() = None;
}

#[test]
fn data_page_custom_date_validation_and_compact_viewport_headless() {
    let _headless_guard = DATA_PAGE_HEADLESS_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = TempTestDir::new("custom_dates");
    let observed = Arc::new(Mutex::new(ObservedWorkspace::default()));
    *CUSTOM_CFG.lock().unwrap() = Some(HarnessConfig {
        data_dir: dir.path.clone(),
        base_url: None,
        observed: Arc::clone(&observed),
    });

    let mut app = Headless::start(EngineConfig::new(Root::of::<DataPageCustomDateRoot>()))
        .expect("headless NSH engine starts");
    // Exercise the 960x600 minimum window size responsiveness.
    app.set_viewport(size(px(960.0), px(600.0)))
        .expect("set compact 960x600 viewport");

    app.wait_for("id:data-range-custom")
        .expect("custom range pill mounts");
    app.press("id:data-range-custom")
        .expect("activate custom date range");
    app.wait_for("id:data-start-date-input")
        .expect("start date input appears");
    app.wait_for("id:data-end-date-input")
        .expect("end date input appears");

    // Enter inverted dates (`start >= end`) -> inline validation error & download disabled.
    app.clear("id:data-start-date-input")
        .expect("clear start date");
    app.type_text("id:data-start-date-input", "2025-02-10")
        .expect("type start date");
    app.clear("id:data-end-date-input").expect("clear end date");
    app.type_text("id:data-end-date-input", "2025-02-05")
        .expect("type end date");

    app.wait_for("id:data-date-range-error")
        .expect("inline validation error shown for inverted dates");
    assert!(!app
        .screen()
        .enabled("id:data-download-btn")
        .expect("download btn enabled state"));

    // Fix end date -> error clears and download button becomes enabled.
    app.clear("id:data-end-date-input").expect("clear end date");
    app.type_text("id:data-end-date-input", "2025-02-20")
        .expect("type valid end date");
    app.wait_for_gone("id:data-date-range-error", Duration::from_secs(2))
        .expect("validation error disappears");
    assert!(app
        .screen()
        .enabled("id:data-download-btn")
        .expect("download btn re-enabled"));

    assert_eq!(count_visible_windows_for_current_process(), 0);
    *CUSTOM_CFG.lock().unwrap() = None;
}

#[test]
fn data_page_cancel_in_flight_download_aborts_cleanly_headless() {
    let _headless_guard = DATA_PAGE_HEADLESS_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = TempTestDir::new("cancel_dl");
    let release = Arc::new(AtomicBool::new(false));
    let release_c = Arc::clone(&release);

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind cancel mock listener");
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let server_thread = std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            while !release_c.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    });

    let observed = Arc::new(Mutex::new(ObservedWorkspace::default()));
    *CANCEL_CFG.lock().unwrap() = Some(HarnessConfig {
        data_dir: dir.path.clone(),
        base_url: Some(base_url),
        observed: Arc::clone(&observed),
    });

    let mut app = Headless::start(EngineConfig::new(Root::of::<DataPageCancelRoot>()))
        .expect("headless NSH engine starts");
    app.set_viewport(size(px(1280.0), px(800.0)))
        .expect("set viewport");

    app.wait_for("id:data-download-btn")
        .expect("download button ready");
    app.press("id:data-download-btn")
        .expect("start slow download");
    app.wait_for("id:data-download-progress")
        .expect("progress card visible while downloading");
    app.wait_for("id:data-cancel-btn")
        .expect("cancel button visible while downloading");

    app.press("id:data-cancel-btn")
        .expect("press cancel button");
    app.wait_for("id:data-download-error")
        .expect("cancelled banner appears");
    assert!(app.screen().shows("下载已取消"));
    assert_eq!(observed.lock().unwrap().dataset_count, 0);
    assert!(MarketDataStore::new(&dir.path)
        .list_datasets()
        .unwrap()
        .is_empty());

    release.store(true, Ordering::SeqCst);
    let _ = server_thread.join();
    assert_eq!(count_visible_windows_for_current_process(), 0);
    *CANCEL_CFG.lock().unwrap() = None;
}

#[test]
fn quick_pick_symbols_filters_partial_input_while_keeping_curated_on_exact_match() {
    let online = vec![
        InstrumentInfo {
            exchange: ExchangeId::Okx,
            market_type: MarketType::Spot,
            symbol: "BTC-USDT".into(),
            base_ccy: "BTC".into(),
            quote_ccy: "USDT".into(),
        },
        InstrumentInfo {
            exchange: ExchangeId::Okx,
            market_type: MarketType::Spot,
            symbol: "AVAX-USDT".into(),
            base_ccy: "AVAX".into(),
            quote_ccy: "USDT".into(),
        },
        InstrumentInfo {
            exchange: ExchangeId::Okx,
            market_type: MarketType::Spot,
            symbol: "PEPE-USDT".into(),
            base_ccy: "PEPE".into(),
            quote_ccy: "USDT".into(),
        },
    ];

    // Prefilled curated exact match ("BTC-USDT") preserves full curated list plus online extras.
    let prefilled =
        quick_pick_symbols(ExchangeId::Okx, MarketType::Spot, Some(&online), "BTC-USDT");
    assert!(prefilled.contains(&"BTC-USDT".to_string()));
    assert!(prefilled.contains(&"ETH-USDT".to_string()));
    assert!(prefilled.contains(&"AVAX-USDT".to_string()));

    // Typing a partial filter narrows quick-pick chips to matching curated & online symbols.
    let avax = quick_pick_symbols(ExchangeId::Okx, MarketType::Spot, Some(&online), "avax");
    assert_eq!(avax, vec!["AVAX-USDT".to_string()]);

    let eth = quick_pick_symbols(ExchangeId::Okx, MarketType::Spot, Some(&online), "eth");
    assert_eq!(eth, vec!["ETH-USDT".to_string()]);

    let none = quick_pick_symbols(ExchangeId::Okx, MarketType::Spot, Some(&online), "zzzz");
    assert!(none.is_empty());
}
