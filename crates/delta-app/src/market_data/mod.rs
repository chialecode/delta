//! Pure-Rust K-line download and local persistence service shared across UI, CLI, and future AI.

pub mod okx;
pub mod service;
pub mod store;
pub mod types;

pub use okx::{validate_base_url, OKX_DEFAULT_BASE_URL};
pub use service::{DownloadHandle, MarketDataService};
pub use store::{
    MarketDataStore, DATASET_CANDLES_FILE, DATASET_DRAWINGS_FILE, DATASET_META_FILE,
    DATASET_SCHEMA_VERSION, DRAWINGS_SCHEMA_VERSION, MARKET_DATA_DIR_NAME,
    SYMBOL_SYNCED_DRAWINGS_FILE,
};
pub use types::{
    normalize_and_validate_symbol, validate_time_range, Candle, ChartDrawing, DatasetKey,
    DatasetSummary, DateRangePreset, DownloadProgress, DownloadState, DrawingLineStyle,
    DrawingStyle, ExchangeId, InstrumentInfo, KlineQuery, MarketDataError, MarketType, Timeframe,
    DEFAULT_DRAWING_COLOR, DEFAULT_DRAWING_LINE_WIDTH, DEFAULT_DRAWING_OPACITY_PCT,
    MAX_DRAWING_OPACITY_PCT, MIN_DRAWING_OPACITY_PCT,
};

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone, Utc};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    fn temp_data_dir(tag: &str) -> PathBuf {
        let dir = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_market_data_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct MockHttpResponse {
        status: &'static str,
        headers: Vec<(&'static str, String)>,
        body: String,
    }

    impl MockHttpResponse {
        fn ok_json(body: String) -> Self {
            Self {
                status: "200 OK",
                headers: vec![("Content-Type", "application/json".into())],
                body,
            }
        }
    }

    struct LoopbackMockServer {
        base_url: String,
        stop: Arc<AtomicBool>,
        requests: Arc<Mutex<Vec<String>>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl LoopbackMockServer {
        fn start<F>(handler: F) -> Self
        where
            F: Fn(&str, usize) -> MockHttpResponse + Send + Sync + 'static,
        {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
            listener.set_nonblocking(true).unwrap();
            let base_url = format!("http://{}", listener.local_addr().unwrap());
            let stop = Arc::new(AtomicBool::new(false));
            let requests = Arc::new(Mutex::new(Vec::new()));
            let stop_c = Arc::clone(&stop);
            let reqs_c = Arc::clone(&requests);
            let count = Arc::new(AtomicUsize::new(0));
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
                            let first_line = req_text.lines().next().unwrap_or_default();
                            let target = first_line
                                .split_whitespace()
                                .nth(1)
                                .unwrap_or_default()
                                .to_string();
                            reqs_c.lock().unwrap().push(target.clone());
                            let idx = count.fetch_add(1, Ordering::SeqCst);
                            let resp = handler(&target, idx);
                            let mut wire = format!(
                                "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                                resp.status,
                                resp.body.len()
                            );
                            for (k, v) in resp.headers {
                                wire.push_str(&format!("{k}: {v}\r\n"));
                            }
                            wire.push_str("\r\n");
                            wire.push_str(&resp.body);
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
                requests,
                thread: Some(thread),
            }
        }

        fn requests(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl Drop for LoopbackMockServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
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

    fn okx_row(
        ts_ms: i64,
        open: f64,
        vol: &str,
        vol_ccy: &str,
        vol_quote: &str,
        confirm: &str,
    ) -> String {
        format!(
            r#"["{ts_ms}","{open}","{}","{}","{}","{vol}","{vol_ccy}","{vol_quote}","{confirm}"]"#,
            open + 10.0,
            open - 5.0,
            open + 4.0
        )
    }

    #[test]
    fn timeframe_alignment_and_okx_utc_bar_mapping() {
        assert_eq!(Timeframe::D1.okx_bar(), "1Dutc");
        assert_eq!(Timeframe::W1.okx_bar(), "1Wutc");
        assert_eq!(Timeframe::M15.okx_bar(), "15m");
        assert_eq!(Timeframe::H4.okx_bar(), "4H");

        // Monday 2025-01-06 00:00:00 UTC
        let mon = Utc.with_ymd_and_hms(2025, 1, 6, 0, 0, 0).unwrap();
        assert_eq!(mon.weekday(), chrono::Weekday::Mon);
        let mon_ms = mon.timestamp_millis();
        assert!(Timeframe::W1.is_aligned(mon_ms));
        assert_eq!(Timeframe::W1.floor_ms(mon_ms), mon_ms);

        // Thursday 2025-01-09 12:30:00 UTC floors to Monday 2025-01-06 00:00:00 UTC
        let thu = Utc.with_ymd_and_hms(2025, 1, 9, 12, 30, 0).unwrap();
        let thu_ms = thu.timestamp_millis();
        assert!(!Timeframe::W1.is_aligned(thu_ms));
        assert_eq!(Timeframe::W1.floor_ms(thu_ms), mon_ms);

        // Epoch Thursday 1970-01-01 is NOT weekly-aligned (floors to Monday 1969-12-29)
        assert!(!Timeframe::W1.is_aligned(0));
        assert!(Timeframe::D1.is_aligned(0));
    }

    #[test]
    fn okx_multipage_candles_to_history_handoff_and_unconfirmed_head() {
        let dir = temp_data_dir("okx_handoff");
        let service = MarketDataService::new(&dir);

        let now_ms = Utc::now().timestamp_millis();
        let step = Timeframe::M15.millis();
        let end_ms = Timeframe::M15.floor_ms(now_ms);
        let start_ms = end_ms - 5 * step;

        // 5 candles: newest (end - 1*step) is unconfirmed ("0") so it must be excluded without
        // stalling backward pagination! Older 4 candles span `candles` -> `history-candles`.
        let ts4 = end_ms - step;
        let ts3 = end_ms - 2 * step;
        let ts2 = end_ms - 3 * step;
        let ts1 = end_ms - 4 * step;
        let ts0 = end_ms - 5 * step;

        let server = LoopbackMockServer::start(move |target, _| {
            let params = parse_query_params(target);
            let after: i64 = params.get("after").and_then(|v| v.parse().ok()).unwrap();
            assert_eq!(params.get("instId").map(String::as_str), Some("BTC-USDT"));
            assert_eq!(params.get("bar").map(String::as_str), Some("15m"));

            if target.starts_with("/api/v5/market/candles?") {
                if after >= end_ms {
                    // Page 1 from `candles`: unconfirmed head + 1 confirmed bar.
                    let body = format!(
                        r#"{{"code":"0","msg":"","data":[{},{}]}}"#,
                        okx_row(ts4, 95000.0, "10.5", "997500", "997500", "0"),
                        okx_row(ts3, 94900.0, "12.0", "1138800", "1138800", "1"),
                    );
                    MockHttpResponse::ok_json(body)
                } else {
                    // Simulate `candles` retention edge: return empty so client switches to `history-candles`.
                    MockHttpResponse::ok_json(r#"{"code":"0","msg":"","data":[]}"#.into())
                }
            } else if target.starts_with("/api/v5/market/history-candles?") {
                if after == ts3 {
                    let body = format!(
                        r#"{{"code":"0","msg":"","data":[{},{}]}}"#,
                        okx_row(ts2, 94800.0, "8.0", "758400", "758400", "1"),
                        okx_row(ts1, 94700.0, "9.0", "852300", "852300", "1"),
                    );
                    MockHttpResponse::ok_json(body)
                } else if after == ts1 {
                    let body = format!(
                        r#"{{"code":"0","msg":"","data":[{}]}}"#,
                        okx_row(ts0, 94600.0, "7.0", "662200", "662200", "1"),
                    );
                    MockHttpResponse::ok_json(body)
                } else {
                    MockHttpResponse::ok_json(r#"{"code":"0","msg":"","data":[]}"#.into())
                }
            } else {
                MockHttpResponse {
                    status: "404 Not Found",
                    headers: vec![],
                    body: "not found".into(),
                }
            }
        });

        let query = KlineQuery {
            exchange: ExchangeId::Okx,
            market_type: MarketType::Spot,
            symbol: "btc-usdt".into(),
            timeframe: Timeframe::M15,
            start_ms,
            end_ms,
            include_unconfirmed: false,
            base_url_override: Some(server.base_url.clone()),
        };

        let updates = Arc::new(AtomicUsize::new(0));
        let updates_c = Arc::clone(&updates);
        let handle = service.start_download(
            query,
            Some(Arc::new(move || {
                updates_c.fetch_add(1, Ordering::SeqCst);
            })),
        );
        let summary = handle.wait().expect("download succeeds");

        assert_eq!(summary.candle_count, 4);
        assert_eq!(summary.first_open_time_ms, ts0);
        assert_eq!(summary.last_open_time_ms, ts3);
        assert!(updates.load(Ordering::SeqCst) >= 3);

        let reqs = server.requests();
        assert!(reqs
            .iter()
            .any(|r| r.starts_with("/api/v5/market/candles?")));
        assert!(reqs
            .iter()
            .any(|r| r.starts_with("/api/v5/market/history-candles?")));

        // Verify ascending order & inclusive range load.
        let all = service
            .store()
            .load_candles(&summary.key, None, None)
            .unwrap();
        assert_eq!(all.len(), 4);
        assert_eq!(
            all.iter().map(|c| c.open_time_ms).collect::<Vec<_>>(),
            vec![ts0, ts1, ts2, ts3]
        );
        assert_eq!(all[3].volume, 12.0);
        assert_eq!(all[3].quote_volume, 1_138_800.0);

        let slice = service
            .store()
            .load_candles(&summary.key, Some(ts1), Some(ts2))
            .unwrap();
        assert_eq!(slice.len(), 2);
        assert_eq!(slice[0].open_time_ms, ts1);
        assert_eq!(slice[1].open_time_ms, ts2);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn okx_swap_volume_mapping_utc_daily_bar_and_retries_429_and_50011() {
        let dir = temp_data_dir("okx_retry_swap");
        let service = MarketDataService::new(&dir);

        let d0 = Utc
            .with_ymd_and_hms(2025, 1, 1, 0, 0, 0)
            .unwrap()
            .timestamp_millis();
        let d1 = Utc
            .with_ymd_and_hms(2025, 1, 2, 0, 0, 0)
            .unwrap()
            .timestamp_millis();
        let end_ms = Utc
            .with_ymd_and_hms(2025, 1, 3, 0, 0, 0)
            .unwrap()
            .timestamp_millis();

        let server = LoopbackMockServer::start(move |target, idx| {
            let params = parse_query_params(target);
            assert_eq!(
                params.get("instId").map(String::as_str),
                Some("BTC-USDT-SWAP")
            );
            assert_eq!(params.get("bar").map(String::as_str), Some("1Dutc"));
            // Historical range (>1400 bars old or past cutoff) goes straight to history-candles.
            match idx {
                0 => MockHttpResponse {
                    status: "429 Too Many Requests",
                    headers: vec![("Retry-After", "1".into())],
                    body: "rate limited".into(),
                },
                1 => MockHttpResponse::ok_json(
                    r#"{"code":"50011","msg":"Rate limit reached","data":[]}"#.into(),
                ),
                _ => {
                    // For SWAP: row[5]=contracts("1000"), row[6]=base volCcy("10.25"), row[7]=quote("970000")
                    let body = format!(
                        r#"{{"code":"0","msg":"","data":[{},{}]}}"#,
                        okx_row(d1, 95000.0, "1000", "10.25", "970000", "1"),
                        okx_row(d0, 94000.0, "800", "8.5", "799000", "1"),
                    );
                    MockHttpResponse::ok_json(body)
                }
            }
        });

        let query = KlineQuery {
            exchange: ExchangeId::Okx,
            market_type: MarketType::Swap,
            symbol: "BTC-USDT-SWAP".into(),
            timeframe: Timeframe::D1,
            start_ms: d0,
            end_ms,
            include_unconfirmed: false,
            base_url_override: Some(server.base_url.clone()),
        };

        let cancel = AtomicBool::new(false);
        let summary = service
            .download_blocking(&query, &cancel, |_| {})
            .expect("retries succeed");
        assert_eq!(summary.candle_count, 2);
        assert!(server.requests().len() >= 3);

        let candles = service
            .store()
            .load_candles(&summary.key, None, None)
            .unwrap();
        assert_eq!(candles[0].volume, 8.5);
        assert_eq!(candles[0].quote_volume, 799_000.0);
        assert_eq!(candles[1].volume, 10.25);
        assert_eq!(candles[1].quote_volume, 970_000.0);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mid_download_cancellation_aborts_promptly_and_writes_nothing() {
        let dir = temp_data_dir("okx_cancel");
        let service = MarketDataService::new(&dir);

        let step = Timeframe::H1.millis();
        let d0 = Utc
            .with_ymd_and_hms(2025, 2, 1, 0, 0, 0)
            .unwrap()
            .timestamp_millis();
        let end_ms = d0 + 4 * step;
        let release = Arc::new(AtomicBool::new(false));
        let release_c = Arc::clone(&release);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let server_thread = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                // Hold the socket open without responding until test releases it.
                while !release_c.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(10));
                }
            }
        });

        let query = KlineQuery {
            exchange: ExchangeId::Okx,
            market_type: MarketType::Spot,
            symbol: "ETH-USDT".into(),
            timeframe: Timeframe::H1,
            start_ms: d0,
            end_ms,
            include_unconfirmed: false,
            base_url_override: Some(base_url),
        };

        let handle = service.start_download(query, None);
        std::thread::sleep(Duration::from_millis(40));
        handle.cancel();
        let err = handle.wait().unwrap_err();
        assert_eq!(err, MarketDataError::Cancelled);
        assert_eq!(handle.snapshot().state, DownloadState::Cancelled);
        assert!(service.store().list_datasets().unwrap().is_empty());

        release.store(true, Ordering::SeqCst);
        let _ = server_thread.join();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn incremental_merge_dedup_list_delete_and_security_guards() {
        let dir = temp_data_dir("store_ops");
        let store = MarketDataStore::new(&dir);
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "SOL-USDT",
            Timeframe::M15,
        )
        .unwrap();
        let step = Timeframe::M15.millis();
        let t0 = 1_735_689_600_000i64;

        let batch1 = vec![
            Candle {
                open_time_ms: t0 + step,
                open: 190.0,
                high: 195.0,
                low: 189.0,
                close: 192.0,
                volume: 50.0,
                quote_volume: 9600.0,
            },
            Candle {
                open_time_ms: t0,
                open: 188.0,
                high: 191.0,
                low: 187.0,
                close: 190.0,
                volume: 40.0,
                quote_volume: 7600.0,
            },
        ];
        let s1 = store
            .merge_and_save(&key, &batch1, "https://www.okx.com")
            .unwrap();
        assert_eq!(s1.candle_count, 2);
        assert_eq!(s1.first_open_time_ms, t0);
        assert_eq!(s1.last_open_time_ms, t0 + step);

        // Incremental merge overlaps `t0 + step` with updated close and adds `t0 + 2*step`.
        let batch2 = vec![
            Candle {
                open_time_ms: t0 + step,
                open: 190.0,
                high: 196.0,
                low: 189.0,
                close: 194.5,
                volume: 55.0,
                quote_volume: 10697.5,
            },
            Candle {
                open_time_ms: t0 + 2 * step,
                open: 194.5,
                high: 198.0,
                low: 193.0,
                close: 197.0,
                volume: 60.0,
                quote_volume: 11820.0,
            },
        ];
        let s2 = store
            .merge_and_save(&key, &batch2, "https://www.okx.com")
            .unwrap();
        assert_eq!(s2.candle_count, 3);
        assert_eq!(s2.last_open_time_ms, t0 + 2 * step);

        let loaded = store.load_candles(&key, None, None).unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[1].close, 194.5);

        let listed = store.list_datasets().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].key, key);
        assert_eq!(store.get_summary(&key).unwrap().unwrap().candle_count, 3);

        // No temporary files left behind.
        let leaf = store.dataset_dir(&key).unwrap();
        let tmps: Vec<_> = fs::read_dir(&leaf)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(tmps.is_empty());

        // Delete dataset cleans up files and returns false on second delete.
        assert!(store.delete_dataset(&key).unwrap());
        assert!(!store.delete_dataset(&key).unwrap());
        assert!(store.list_datasets().unwrap().is_empty());
        assert!(store.load_candles(&key, None, None).unwrap().is_empty());

        // Invalid symbols (path traversal, ADS, missing hyphen, reserved names) rejected.
        for bad in ["../BTC-USDT", "BTC:USDT", "BTCUSDT", "CON", "BTC--USDT", ""] {
            assert!(
                normalize_and_validate_symbol(bad).is_err(),
                "expected reject for '{bad}'"
            );
        }

        // Channel isolation rejects release `%LOCALAPPDATA%/delta` from source/dev builds.
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let release_store = MarketDataStore::new(PathBuf::from(local).join("delta"));
            let err = release_store
                .merge_and_save(&key, &batch1, "https://www.okx.com")
                .unwrap_err();
            assert!(matches!(err, MarketDataError::ChannelIsolation(_)));
        }

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn okx_instruments_fetch_and_curated_defaults() {
        let dir = temp_data_dir("okx_instruments");
        let service = MarketDataService::new(&dir);

        let curated_spot =
            MarketDataService::curated_instruments(ExchangeId::Okx, MarketType::Spot);
        assert!(curated_spot.iter().any(|i| i.symbol == "BTC-USDT"));
        let curated_swap =
            MarketDataService::curated_instruments(ExchangeId::Okx, MarketType::Swap);
        assert!(curated_swap.iter().any(|i| i.symbol == "BTC-USDT-SWAP"));

        let server = LoopbackMockServer::start(|target, _| {
            assert!(target.starts_with("/api/v5/public/instruments?instType=SWAP"));
            MockHttpResponse::ok_json(
                r#"{"code":"0","msg":"","data":[
                    {"instId":"DOGE-USDT-SWAP","baseCcy":"","quoteCcy":"","uly":"DOGE-USDT","state":"live"},
                    {"instId":"BTC-USDT-SWAP","baseCcy":"","quoteCcy":"","uly":"BTC-USDT","state":"live"},
                    {"instId":"OLD-USDT-SWAP","baseCcy":"","quoteCcy":"","uly":"OLD-USDT","state":"suspend"}
                ]}"#
                .into(),
            )
        });

        let instruments = service
            .fetch_instruments_blocking(ExchangeId::Okx, MarketType::Swap, Some(&server.base_url))
            .unwrap();
        assert_eq!(instruments.len(), 2);
        assert_eq!(instruments[0].symbol, "BTC-USDT-SWAP");
        assert_eq!(instruments[0].base_ccy, "BTC");
        assert_eq!(instruments[0].quote_ccy, "USDT");
        assert_eq!(instruments[1].symbol, "DOGE-USDT-SWAP");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn okx_weekly_utc_bar_stall_guard_and_error_sanitization() {
        let dir = temp_data_dir("okx_edge");
        let service = MarketDataService::new(&dir);

        // Weekly Monday 2025-01-06 00:00:00 UTC -> verifies `bar=1Wutc` and stall guard.
        let mon0 = Utc
            .with_ymd_and_hms(2025, 1, 6, 0, 0, 0)
            .unwrap()
            .timestamp_millis();
        let mon1 = mon0 + Timeframe::W1.millis();
        let mon2 = mon1 + Timeframe::W1.millis();

        // Server returns a candle with timestamp >= after (stalled cursor).
        let stalled_server = LoopbackMockServer::start(move |target, _| {
            let params = parse_query_params(target);
            assert_eq!(params.get("bar").map(String::as_str), Some("1Wutc"));
            let body = format!(
                r#"{{"code":"0","msg":"","data":[{}]}}"#,
                okx_row(mon2, 95000.0, "5.0", "475000", "475000", "1"),
            );
            MockHttpResponse::ok_json(body)
        });

        let query = KlineQuery {
            exchange: ExchangeId::Okx,
            market_type: MarketType::Spot,
            symbol: "BTC-USDT".into(),
            timeframe: Timeframe::W1,
            start_ms: mon0,
            end_ms: mon2,
            include_unconfirmed: false,
            base_url_override: Some(stalled_server.base_url.clone()),
        };
        let cancel = AtomicBool::new(false);
        let err = service
            .download_blocking(&query, &cancel, |_| {})
            .unwrap_err();
        assert!(matches!(err, MarketDataError::PaginationStalled(_)));

        // Control characters in OKX API errors must be stripped (D-25).
        let err_server = LoopbackMockServer::start(|_, _| {
            MockHttpResponse::ok_json(
                r#"{"code":"51000","msg":"bad\u001b[31mparam\u0007","data":[]}"#.into(),
            )
        });
        let query_err = KlineQuery {
            base_url_override: Some(err_server.base_url.clone()),
            ..query
        };
        let api_err = service
            .download_blocking(&query_err, &cancel, |_| {})
            .unwrap_err();
        assert!(!api_err.to_string().contains('\x1b'));
        assert!(!api_err.to_string().contains('\x07'));

        // Remote plain HTTP base URL must be rejected.
        assert!(validate_base_url("http://www.okx.com").is_err());
        assert!(validate_base_url("https://www.okx.com").is_ok());

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dataset_summary_price_snapshot_and_legacy_meta_backfill() {
        let dir = temp_data_dir("price_snapshot");
        let store = MarketDataStore::new(&dir);
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        let step = Timeframe::M15.millis();
        let t0 = 1_735_689_600_000i64;

        // Single bar: change_pct uses (close - open) / open * 100.0; prev_close is None.
        let single = store
            .merge_and_save(
                &key,
                &[Candle {
                    open_time_ms: t0,
                    open: 100.0,
                    high: 105.0,
                    low: 99.0,
                    close: 102.5,
                    volume: 10.0,
                    quote_volume: 1025.0,
                }],
                "https://www.okx.com",
            )
            .unwrap();
        assert_eq!(single.latest_close, Some(102.5));
        assert_eq!(single.prev_close, None);
        assert!((single.change_pct.unwrap() - 2.5).abs() < 1e-9);

        // Two bars: change_pct uses (last.close - prev.close) / prev.close * 100.0.
        let multi = store
            .merge_and_save(
                &key,
                &[Candle {
                    open_time_ms: t0 + step,
                    open: 102.5,
                    high: 110.0,
                    low: 102.0,
                    close: 107.625,
                    volume: 12.0,
                    quote_volume: 1291.5,
                }],
                "https://www.okx.com",
            )
            .unwrap();
        assert_eq!(multi.latest_close, Some(107.625));
        assert_eq!(multi.prev_close, Some(102.5));
        assert!((multi.change_pct.unwrap() - 5.0).abs() < 1e-9);

        // Overwrite meta.json with a legacy file lacking latest_close/prev_close/change_pct.
        let leaf = store.dataset_dir(&key).unwrap();
        let meta_path = leaf.join(DATASET_META_FILE);
        let legacy_json = serde_json::json!({
            "schema_version": DATASET_SCHEMA_VERSION,
            "key": key,
            "candle_count": 2,
            "first_open_time_ms": t0,
            "last_open_time_ms": t0 + step,
            "updated_at_ms": multi.updated_at_ms,
            "file_size_bytes": multi.file_size_bytes,
            "source_endpoint": "https://www.okx.com"
        });
        let legacy_bytes = serde_json::to_vec_pretty(&legacy_json).unwrap();
        fs::write(&meta_path, &legacy_bytes).unwrap();

        // Both get_summary() and list_datasets() backfill without mutating meta.json on disk.
        let fetched = store.get_summary(&key).unwrap().unwrap();
        assert_eq!(fetched.latest_close, Some(107.625));
        assert_eq!(fetched.prev_close, Some(102.5));
        assert!((fetched.change_pct.unwrap() - 5.0).abs() < 1e-9);

        let listed = store.list_datasets().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].latest_close, Some(107.625));
        assert_eq!(listed[0].prev_close, Some(102.5));
        assert!((listed[0].change_pct.unwrap() - 5.0).abs() < 1e-9);

        // Disk file remained untouched.
        assert_eq!(fs::read(&meta_path).unwrap(), legacy_bytes);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn incremental_query_and_catchup_update_preserve_history_and_merge_new_bars() {
        let dir = temp_data_dir("incremental_update");
        let service = MarketDataService::new(&dir);
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "ETH-USDT",
            Timeframe::M15,
        )
        .unwrap();

        let step = Timeframe::M15.millis();
        let now_ms = Timeframe::M15.floor_ms(Utc::now().timestamp_millis());
        let t0 = now_ms - 6 * step;
        let t1 = now_ms - 5 * step;
        let t2 = now_ms - 4 * step;
        let t3 = now_ms - 3 * step;
        let t4 = now_ms - 2 * step;
        let t5 = now_ms - step;

        // Missing dataset must fail cleanly before spawning any request.
        let missing_err = service
            .start_incremental_update(&key, now_ms, None, None)
            .err()
            .expect("missing dataset rejected");
        assert!(matches!(missing_err, MarketDataError::InvalidInput(_)));

        // Seed initial 4 bars [t0, t1, t2, t3].
        let initial = service
            .store()
            .merge_and_save(
                &key,
                &[
                    Candle {
                        open_time_ms: t0,
                        open: 3000.0,
                        high: 3010.0,
                        low: 2990.0,
                        close: 3005.0,
                        volume: 10.0,
                        quote_volume: 30050.0,
                    },
                    Candle {
                        open_time_ms: t1,
                        open: 3005.0,
                        high: 3020.0,
                        low: 3000.0,
                        close: 3015.0,
                        volume: 11.0,
                        quote_volume: 33165.0,
                    },
                    Candle {
                        open_time_ms: t2,
                        open: 3015.0,
                        high: 3030.0,
                        low: 3010.0,
                        close: 3020.0,
                        volume: 12.0,
                        quote_volume: 36240.0,
                    },
                    Candle {
                        open_time_ms: t3,
                        open: 3020.0,
                        high: 3035.0,
                        low: 3015.0,
                        close: 3025.0,
                        volume: 13.0,
                        quote_volume: 39325.0,
                    },
                ],
                "https://www.okx.com",
            )
            .unwrap();

        let query = KlineQuery::incremental_from(&initial, now_ms, None).unwrap();
        assert_eq!(query.start_ms, t3 - 2 * step);
        assert_eq!(query.start_ms, t1);
        assert_eq!(query.end_ms, now_ms);
        assert!(!query.include_unconfirmed);

        // Mock server serves [t5, t4, t3 (revised), t2, t1] in one page (stops at oldest <= t1).
        let server = LoopbackMockServer::start(move |target, _| {
            let params = parse_query_params(target);
            let after: i64 = params.get("after").and_then(|v| v.parse().ok()).unwrap();
            assert_eq!(after, now_ms);
            let body = format!(
                r#"{{"code":"0","msg":"","data":[{},{},{},{},{}]}}"#,
                okx_row(t5, 3050.0, "20.0", "61000", "61000", "1"),
                okx_row(t4, 3040.0, "18.0", "54720", "54720", "1"),
                okx_row(t3, 3020.0, "14.0", "42336", "42336", "1"),
                okx_row(t2, 3015.0, "12.0", "36240", "36240", "1"),
                okx_row(t1, 3005.0, "11.0", "33165", "33165", "1"),
            );
            MockHttpResponse::ok_json(body)
        });

        let handle = service
            .start_incremental_update(&key, now_ms, Some(server.base_url.clone()), None)
            .expect("start incremental update");
        let updated = handle.wait().expect("incremental update succeeds");
        assert_eq!(server.requests().len(), 1);
        assert_eq!(updated.candle_count, 6);
        assert_eq!(updated.first_open_time_ms, t0);
        assert_eq!(updated.last_open_time_ms, t5);
        assert_eq!(updated.latest_close, Some(3054.0));
        assert_eq!(updated.prev_close, Some(3044.0));

        // Older bar t0 preserved untouched; overlap bar t3 updated; new bars t4, t5 appended.
        let all = service.store().load_candles(&key, None, None).unwrap();
        assert_eq!(all.len(), 6);
        assert_eq!(all[0].open_time_ms, t0);
        assert_eq!(all[0].close, 3005.0);
        assert_eq!(all[3].close, 3024.0);
        assert_eq!(all[5].open_time_ms, t5);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn chart_drawings_roundtrip_validation_and_cleanup_on_delete() {
        let dir = temp_data_dir("drawings");
        let store = MarketDataStore::new(&dir);
        let key =
            DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", Timeframe::H1).unwrap();
        let t0 = 1_735_689_600_000i64;
        let t1 = t0 + Timeframe::H1.millis() * 4;

        // Missing file returns empty vec cleanly.
        assert!(store.load_drawings(&key).unwrap().is_empty());

        let drawings = vec![
            ChartDrawing::HorizontalLine {
                id: "hl-1".into(),
                price: 95_000.5,
                label: Some("阻力位".into()),
                style: DrawingStyle::default(),
            },
            ChartDrawing::TrendLine {
                id: "tl-1".into(),
                start_time_ms: t0,
                start_price: 93_000.0,
                end_time_ms: t1,
                end_price: 96_500.0,
                style: DrawingStyle::default(),
            },
            ChartDrawing::MeasureRange {
                id: "mr-1".into(),
                start_time_ms: t0,
                start_price: 92_000.0,
                end_time_ms: t1,
                end_price: 95_000.0,
                style: DrawingStyle::default(),
            },
        ];
        assert_eq!(drawings[0].id(), "hl-1");
        assert_eq!(drawings[1].id(), "tl-1");
        assert_eq!(drawings[2].id(), "mr-1");

        store.save_drawings(&key, &drawings).unwrap();
        let loaded = store.load_drawings(&key).unwrap();
        assert_eq!(loaded, drawings);

        // Validation rejects empty id, non-positive price, NaN price, non-positive timestamp,
        // and invalid drawing styles.
        let invalid_cases = [
            ChartDrawing::HorizontalLine {
                id: "  ".into(),
                price: 100.0,
                label: None,
                style: DrawingStyle::default(),
            },
            ChartDrawing::HorizontalLine {
                id: "bad-zero".into(),
                price: 0.0,
                label: None,
                style: DrawingStyle::default(),
            },
            ChartDrawing::HorizontalLine {
                id: "bad-nan".into(),
                price: f64::NAN,
                label: None,
                style: DrawingStyle::default(),
            },
            ChartDrawing::TrendLine {
                id: "bad-ts".into(),
                start_time_ms: 0,
                start_price: 100.0,
                end_time_ms: t1,
                end_price: 105.0,
                style: DrawingStyle::default(),
            },
            ChartDrawing::MeasureRange {
                id: "bad-neg".into(),
                start_time_ms: t0,
                start_price: 100.0,
                end_time_ms: t1,
                end_price: -5.0,
                style: DrawingStyle::default(),
            },
            ChartDrawing::HorizontalLine {
                id: "bad-color".into(),
                price: 100.0,
                label: None,
                style: DrawingStyle {
                    color: "not-a-color".into(),
                    ..DrawingStyle::default()
                },
            },
            ChartDrawing::HorizontalLine {
                id: "bad-width".into(),
                price: 100.0,
                label: None,
                style: DrawingStyle {
                    line_width: 9.0,
                    ..DrawingStyle::default()
                },
            },
        ];
        for bad in invalid_cases {
            assert!(bad.validate().is_err());
            assert!(store.save_drawings(&key, &[bad]).is_err());
        }

        // Seed candles + keep drawings, then verify delete_dataset removes drawings.json & dir.
        store
            .merge_and_save(
                &key,
                &[Candle {
                    open_time_ms: t0,
                    open: 94_000.0,
                    high: 95_000.0,
                    low: 93_500.0,
                    close: 94_800.0,
                    volume: 10.0,
                    quote_volume: 948_000.0,
                }],
                "https://www.okx.com",
            )
            .unwrap();
        let leaf = store.dataset_dir(&key).unwrap();
        assert!(leaf.join(DATASET_DRAWINGS_FILE).exists());

        assert!(store.delete_dataset(&key).unwrap());
        assert!(!leaf.join(DATASET_DRAWINGS_FILE).exists());
        assert!(!leaf.exists());
        assert!(store.load_drawings(&key).unwrap().is_empty());

        // Saving empty slice deletes existing drawings.json cleanly.
        store.save_drawings(&key, &drawings).unwrap();
        assert!(leaf.join(DATASET_DRAWINGS_FILE).exists());
        store.save_drawings(&key, &[]).unwrap();
        assert!(!leaf.join(DATASET_DRAWINGS_FILE).exists());
        assert!(store.load_drawings(&key).unwrap().is_empty());

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn legacy_drawings_json_without_style_deserializes_with_defaults() {
        let dir = temp_data_dir("legacy_drawings");
        let store = MarketDataStore::new(&dir);
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        let leaf = store.dataset_dir(&key).unwrap();
        fs::create_dir_all(&leaf).unwrap();

        let t0 = 1_735_689_600_000i64;
        let t1 = t0 + Timeframe::M15.millis() * 4;
        let legacy_json = format!(
            r#"{{
                "schema_version": {DRAWINGS_SCHEMA_VERSION},
                "drawings": [
                    {{"kind": "horizontal_line", "id": "legacy-hl", "price": 95000.0, "label": "支撑"}},
                    {{"kind": "trend_line", "id": "legacy-tl", "start_time_ms": {t0}, "start_price": 94000.0, "end_time_ms": {t1}, "end_price": 96000.0}},
                    {{"kind": "measure_range", "id": "legacy-mr", "start_time_ms": {t0}, "start_price": 93000.0, "end_time_ms": {t1}, "end_price": 95500.0}}
                ]
            }}"#
        );
        fs::write(leaf.join(DATASET_DRAWINGS_FILE), legacy_json).unwrap();

        let loaded = store.load_drawings(&key).unwrap();
        assert_eq!(loaded.len(), 3);
        for d in &loaded {
            assert_eq!(d.style(), &DrawingStyle::default());
            assert_eq!(d.style().color, DEFAULT_DRAWING_COLOR);
            assert_eq!(d.style().line_width, DEFAULT_DRAWING_LINE_WIDTH);
            assert_eq!(d.style().line_style, DrawingLineStyle::Solid);
            assert_eq!(d.style().opacity_pct, DEFAULT_DRAWING_OPACITY_PCT);
            assert!((d.style().opacity_alpha() - 1.0).abs() < 1e-6);
            assert!(!d.is_locked());
            assert!(!d.is_synced());
        }

        // Legacy DrawingStyle JSON without `opacity_pct` defaults cleanly to 100.
        let legacy_style: DrawingStyle = serde_json::from_str(
            r##"{"color":"#EF4444","line_width":2.0,"line_style":"dashed","locked":true}"##,
        )
        .unwrap();
        assert_eq!(legacy_style.color, "#EF4444");
        assert_eq!(legacy_style.line_width, 2.0);
        assert_eq!(legacy_style.line_style, DrawingLineStyle::Dashed);
        assert_eq!(legacy_style.opacity_pct, 100);
        assert!((legacy_style.opacity_alpha() - 1.0).abs() < 1e-6);
        assert!(legacy_style.locked);
        assert!(!legacy_style.sync_all_timeframes);

        let effective = store.load_effective_drawings(&key).unwrap();
        assert_eq!(effective, loaded);

        // Verify all 5 DrawingLineStyle variants, serde roundtrip, and DrawingStyle validation bounds.
        assert_eq!(DrawingLineStyle::ALL.len(), 5);
        assert_eq!(DrawingLineStyle::Solid.as_str(), "solid");
        assert_eq!(DrawingLineStyle::Dashed.as_str(), "dashed");
        assert_eq!(DrawingLineStyle::Dotted.as_str(), "dotted");
        assert_eq!(DrawingLineStyle::DashDot.as_str(), "dash_dot");
        assert_eq!(DrawingLineStyle::DashDotDot.as_str(), "dash_dot_dot");
        assert_eq!(DrawingLineStyle::Solid.label(), "实线");
        assert_eq!(DrawingLineStyle::Dashed.label(), "虚线");
        assert_eq!(DrawingLineStyle::Dotted.label(), "点线");
        assert_eq!(DrawingLineStyle::DashDot.label(), "点划线");
        assert_eq!(DrawingLineStyle::DashDotDot.label(), "双点划线");
        for style in DrawingLineStyle::ALL {
            let encoded = serde_json::to_string(&style).unwrap();
            assert_eq!(encoded, format!("\"{}\"", style.as_str()));
            let decoded: DrawingLineStyle = serde_json::from_str(&encoded).unwrap();
            assert_eq!(decoded, style);
        }

        let short_hex = DrawingStyle {
            color: "#f0a".into(),
            line_width: 0.5,
            line_style: DrawingLineStyle::DashDotDot,
            opacity_pct: 50,
            locked: true,
            sync_all_timeframes: true,
        };
        assert!(short_hex.validate().is_ok());
        assert!((short_hex.opacity_alpha() - 0.5).abs() < 1e-6);
        assert!(DrawingStyle {
            opacity_pct: 10,
            ..DrawingStyle::default()
        }
        .validate()
        .is_ok());
        assert!(DrawingStyle {
            opacity_pct: 100,
            ..DrawingStyle::default()
        }
        .validate()
        .is_ok());

        for bad_style in [
            DrawingStyle {
                color: "3B82F6".into(),
                ..DrawingStyle::default()
            },
            DrawingStyle {
                color: "#12345".into(),
                ..DrawingStyle::default()
            },
            DrawingStyle {
                color: "#GGGGGG".into(),
                ..DrawingStyle::default()
            },
            DrawingStyle {
                line_width: 0.4,
                ..DrawingStyle::default()
            },
            DrawingStyle {
                line_width: 8.1,
                ..DrawingStyle::default()
            },
            DrawingStyle {
                line_width: f32::NAN,
                ..DrawingStyle::default()
            },
            DrawingStyle {
                opacity_pct: 0,
                ..DrawingStyle::default()
            },
            DrawingStyle {
                opacity_pct: 9,
                ..DrawingStyle::default()
            },
            DrawingStyle {
                opacity_pct: 101,
                ..DrawingStyle::default()
            },
        ] {
            assert!(bad_style.validate().is_err());
        }

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cross_timeframe_synced_drawings_visibility_toggle_delete_and_isolation() {
        let dir = temp_data_dir("synced_drawings");
        let store = MarketDataStore::new(&dir);
        let btc_15m = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        let btc_1h =
            DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", Timeframe::H1).unwrap();
        let btc_4h =
            DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "BTC-USDT", Timeframe::H4).unwrap();
        let eth_1h =
            DatasetKey::new(ExchangeId::Okx, MarketType::Spot, "ETH-USDT", Timeframe::H1).unwrap();
        let btc_swap_1h =
            DatasetKey::new(ExchangeId::Okx, MarketType::Swap, "BTC-USDT", Timeframe::H1).unwrap();

        let t0 = 1_735_689_600_000i64;
        let t1 = t0 + Timeframe::H1.millis() * 3;

        let local_15m = ChartDrawing::HorizontalLine {
            id: "local-15m".into(),
            price: 94_000.0,
            label: Some("15m only".into()),
            style: DrawingStyle::default(),
        };
        let synced_trend = ChartDrawing::TrendLine {
            id: "sync-tl-1".into(),
            start_time_ms: t0,
            start_price: 93_500.0,
            end_time_ms: t1,
            end_price: 96_800.0,
            style: DrawingStyle {
                color: "#EF4444".into(),
                line_width: 2.5,
                line_style: DrawingLineStyle::Dashed,
                opacity_pct: 80,
                locked: true,
                sync_all_timeframes: true,
            },
        };

        store
            .save_effective_drawings(&btc_15m, &[local_15m.clone(), synced_trend.clone()])
            .unwrap();

        let synced_path = store
            .symbol_synced_drawings_path(ExchangeId::Okx, MarketType::Spot, "btc-usdt")
            .unwrap();
        assert!(synced_path.exists());
        assert!(synced_path.ends_with(SYMBOL_SYNCED_DRAWINGS_FILE));

        // 15m sees both local and synced; 1h & 4h see only the synced drawing.
        let eff_15m = store.load_effective_drawings(&btc_15m).unwrap();
        assert_eq!(eff_15m, vec![local_15m.clone(), synced_trend.clone()]);

        let eff_1h = store.load_effective_drawings(&btc_1h).unwrap();
        assert_eq!(eff_1h, vec![synced_trend.clone()]);
        assert!(eff_1h[0].is_synced());
        assert!(eff_1h[0].is_locked());

        let eff_4h = store.load_effective_drawings(&btc_4h).unwrap();
        assert_eq!(eff_4h, vec![synced_trend.clone()]);

        // Different symbol or market type does NOT see BTC-USDT Spot synced drawings.
        assert!(store.load_effective_drawings(&eth_1h).unwrap().is_empty());
        assert!(store
            .load_effective_drawings(&btc_swap_1h)
            .unwrap()
            .is_empty());

        // Stale duplicate id in local drawings.json is deduplicated in favor of synced entry.
        let stale_dup = ChartDrawing::HorizontalLine {
            id: "sync-tl-1".into(),
            price: 90_000.0,
            label: None,
            style: DrawingStyle::default(),
        };
        store.save_drawings(&btc_1h, &[stale_dup]).unwrap();
        let deduped_1h = store.load_effective_drawings(&btc_1h).unwrap();
        assert_eq!(deduped_1h, vec![synced_trend.clone()]);
        store.save_drawings(&btc_1h, &[]).unwrap();

        // Toggling sync_all_timeframes = false on 15m removes the drawing from 1h & 4h
        // while keeping it locally on 15m.
        let mut unsynced = synced_trend.clone();
        unsynced.style_mut().sync_all_timeframes = false;
        store
            .save_effective_drawings(&btc_15m, &[local_15m.clone(), unsynced.clone()])
            .unwrap();
        assert!(!synced_path.exists());
        assert_eq!(
            store.load_effective_drawings(&btc_15m).unwrap(),
            vec![local_15m.clone(), unsynced]
        );
        assert!(store.load_effective_drawings(&btc_1h).unwrap().is_empty());
        assert!(store.load_effective_drawings(&btc_4h).unwrap().is_empty());

        // Re-sync on 15m, then delete from 1h -> removed from 15m & 4h too (15m local stays).
        store
            .save_effective_drawings(&btc_15m, &[local_15m.clone(), synced_trend.clone()])
            .unwrap();
        assert_eq!(store.load_effective_drawings(&btc_4h).unwrap().len(), 1);
        store.save_effective_drawings(&btc_1h, &[]).unwrap();
        assert!(!synced_path.exists());
        assert_eq!(
            store.load_effective_drawings(&btc_15m).unwrap(),
            vec![local_15m]
        );
        assert!(store.load_effective_drawings(&btc_1h).unwrap().is_empty());
        assert!(store.load_effective_drawings(&btc_4h).unwrap().is_empty());

        // Security guards: invalid symbols and channel isolation (D-26).
        assert!(store
            .symbol_synced_drawings_path(ExchangeId::Okx, MarketType::Spot, "../BTC-USDT")
            .is_err());
        assert!(store
            .symbol_synced_drawings_path(ExchangeId::Okx, MarketType::Spot, "CON")
            .is_err());
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let release_store = MarketDataStore::new(PathBuf::from(local).join("delta"));
            let err = release_store
                .save_effective_drawings(&btc_15m, &[synced_trend])
                .unwrap_err();
            assert!(matches!(err, MarketDataError::ChannelIsolation(_)));
        }

        fs::remove_dir_all(&dir).unwrap();
    }
}
