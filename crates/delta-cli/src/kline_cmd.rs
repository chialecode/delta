//! Thin CLI subcommand (`delta-cli kline ...`) backed by `delta_app::market_data::MarketDataService`.

use chrono::{DateTime, NaiveDate, Utc};
use delta_app::market_data::{
    DatasetKey, DateRangePreset, ExchangeId, KlineQuery, MarketDataService, MarketType, Timeframe,
};
use delta_app::{resolve_app_paths, BuildChannel, ErrorEnvelope};
use serde_json::Value;
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use crate::cli_args::{ensure_no_extra_args, print_json, FlagSpec, ParsedFlags};

pub(crate) fn run_kline_command(
    sub_args: &[String],
    channel_override: Option<BuildChannel>,
    cli_data_dir: Option<&Path>,
) -> Result<ExitCode, ErrorEnvelope> {
    let payload = execute_kline_command(sub_args, channel_override, cli_data_dir)?;
    print_json(&payload);
    Ok(ExitCode::SUCCESS)
}

pub(crate) fn execute_kline_command(
    sub_args: &[String],
    channel_override: Option<BuildChannel>,
    cli_data_dir: Option<&Path>,
) -> Result<Value, ErrorEnvelope> {
    let action = sub_args.first().map(String::as_str).unwrap_or("");
    let tail = if sub_args.len() > 1 {
        &sub_args[1..]
    } else {
        &[]
    };
    let paths = resolve_app_paths(channel_override, cli_data_dir)
        .map_err(|e| ErrorEnvelope::new("path_error", e.to_string(), false))?;
    let service = MarketDataService::new(&paths.data_dir);

    match action {
        "download" => cmd_download(&service, tail),
        "update" => cmd_update(&service, tail),
        "list" => cmd_list(&service, tail),
        "read" => cmd_read(&service, tail),
        "delete" => cmd_delete(&service, tail),
        "symbols" => cmd_symbols(&service, tail),
        _ => Err(ErrorEnvelope::new(
            "invalid_subcommand",
            "expected 'kline download|update|list|read|delete|symbols'",
            false,
        )),
    }
}

fn parse_exchange(raw: Option<&str>) -> Result<ExchangeId, ErrorEnvelope> {
    let value = raw.unwrap_or("okx");
    ExchangeId::parse(value).ok_or_else(|| {
        ErrorEnvelope::new(
            "invalid_exchange",
            format!("unsupported exchange '{value}' (expected: okx)"),
            false,
        )
    })
}

fn parse_market(raw: Option<&str>) -> Result<MarketType, ErrorEnvelope> {
    let value = raw.unwrap_or("spot");
    MarketType::parse(value).ok_or_else(|| {
        ErrorEnvelope::new(
            "invalid_market",
            format!("unsupported market '{value}' (expected: spot, swap)"),
            false,
        )
    })
}

fn parse_timeframe(raw: Option<&str>) -> Result<Timeframe, ErrorEnvelope> {
    let value = raw.unwrap_or("15m");
    Timeframe::parse(value).ok_or_else(|| {
        ErrorEnvelope::new(
            "invalid_timeframe",
            format!("unsupported timeframe '{value}' (expected: 1m, 5m, 15m, 30m, 1h, 4h, 1d, 1w)"),
            false,
        )
    })
}

fn parse_timestamp_ms(flag: &str, raw: &str) -> Result<i64, ErrorEnvelope> {
    let trimmed = raw.trim();
    if let Ok(ms) = trimmed.parse::<i64>() {
        if ms > 0 {
            return Ok(ms);
        }
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Ok(dt.with_timezone(&Utc).timestamp_millis());
    }
    if let Ok(date) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        if let Some(dt) = date.and_hms_opt(0, 0, 0) {
            return Ok(dt.and_utc().timestamp_millis());
        }
    }
    Err(ErrorEnvelope::new(
        "invalid_timestamp",
        format!("invalid {flag} value '{trimmed}' (expected epoch ms, RFC3339, or YYYY-MM-DD)"),
        false,
    ))
}

fn cmd_download(service: &MarketDataService, args: &[String]) -> Result<Value, ErrorEnvelope> {
    let flags = ParsedFlags::parse(
        "kline download",
        args,
        FlagSpec {
            value_flags: &[
                "--symbol",
                "--market",
                "--timeframe",
                "--range",
                "--start",
                "--end",
                "--exchange",
                "--base-url",
            ],
            switches: &["--include-unconfirmed"],
            ..Default::default()
        },
    )?;

    let symbol = flags.required("kline download", "--symbol")?;
    let exchange = parse_exchange(flags.one("--exchange"))?;
    let market_type = parse_market(flags.one("--market"))?;
    let timeframe = parse_timeframe(flags.one("--timeframe"))?;

    let has_range = flags.one("--range").is_some();
    let has_start = flags.one("--start").is_some();
    let has_end = flags.one("--end").is_some();
    if has_range && (has_start || has_end) {
        return Err(ErrorEnvelope::new(
            "invalid_arg",
            "cannot combine --range with --start/--end",
            false,
        ));
    }
    if has_end && !has_start {
        return Err(ErrorEnvelope::new(
            "invalid_arg",
            "--end requires --start",
            false,
        ));
    }

    let now_ms = Utc::now().timestamp_millis();
    let (start_ms, end_ms) = if let Some(raw_start) = flags.one("--start") {
        let s = parse_timestamp_ms("--start", raw_start)?;
        let e = match flags.one("--end") {
            Some(raw_end) => parse_timestamp_ms("--end", raw_end)?,
            None => now_ms,
        };
        (s, e)
    } else {
        let range_raw = flags.one("--range").unwrap_or("30d");
        let preset = DateRangePreset::parse_preset(range_raw).ok_or_else(|| {
            ErrorEnvelope::new(
                "invalid_range",
                format!("unsupported --range '{range_raw}' (expected: 7d, 30d, 90d)"),
                false,
            )
        })?;
        preset.resolve_utc(now_ms).map_err(ErrorEnvelope::from)?
    };

    let query = KlineQuery {
        exchange,
        market_type,
        symbol,
        timeframe,
        start_ms,
        end_ms,
        include_unconfirmed: flags.has("--include-unconfirmed"),
        base_url_override: flags.one("--base-url").map(str::to_string),
    };

    let cancel = AtomicBool::new(false);
    let summary = service
        .download_blocking(&query, &cancel, |_| {})
        .map_err(ErrorEnvelope::from)?;

    Ok(serde_json::json!({
        "status": "downloaded",
        "summary": summary,
    }))
}

fn cmd_update(service: &MarketDataService, args: &[String]) -> Result<Value, ErrorEnvelope> {
    let flags = ParsedFlags::parse(
        "kline update",
        args,
        FlagSpec {
            value_flags: &[
                "--symbol",
                "--market",
                "--timeframe",
                "--exchange",
                "--base-url",
            ],
            ..Default::default()
        },
    )?;

    let symbol = flags.required("kline update", "--symbol")?;
    let exchange = parse_exchange(flags.one("--exchange"))?;
    let market_type = parse_market(flags.one("--market"))?;
    let timeframe = parse_timeframe(flags.one("--timeframe"))?;
    let key =
        DatasetKey::new(exchange, market_type, symbol, timeframe).map_err(ErrorEnvelope::from)?;
    let now_ms = Utc::now().timestamp_millis();
    let cancel = AtomicBool::new(false);
    let summary = service
        .update_incremental_blocking(
            &key,
            now_ms,
            flags.one("--base-url").map(str::to_string),
            &cancel,
            |_| {},
        )
        .map_err(ErrorEnvelope::from)?;

    Ok(serde_json::json!({
        "status": "updated",
        "summary": summary,
    }))
}

fn cmd_list(service: &MarketDataService, args: &[String]) -> Result<Value, ErrorEnvelope> {
    ensure_no_extra_args("kline list", args)?;
    let datasets = service
        .store()
        .list_datasets()
        .map_err(ErrorEnvelope::from)?;
    Ok(serde_json::json!({
        "count": datasets.len(),
        "datasets": datasets,
    }))
}

fn cmd_read(service: &MarketDataService, args: &[String]) -> Result<Value, ErrorEnvelope> {
    let flags = ParsedFlags::parse(
        "kline read",
        args,
        FlagSpec {
            value_flags: &[
                "--symbol",
                "--market",
                "--timeframe",
                "--exchange",
                "--start",
                "--end",
                "--limit",
            ],
            ..Default::default()
        },
    )?;

    let symbol = flags.required("kline read", "--symbol")?;
    let exchange = parse_exchange(flags.one("--exchange"))?;
    let market_type = parse_market(flags.one("--market"))?;
    let timeframe = parse_timeframe(flags.one("--timeframe"))?;
    let start_ms = flags
        .one("--start")
        .map(|s| parse_timestamp_ms("--start", s))
        .transpose()?;
    let end_ms = flags
        .one("--end")
        .map(|s| parse_timestamp_ms("--end", s))
        .transpose()?;
    let limit = flags.opt_parsed::<usize>("--limit", "invalid_integer")?;

    let key =
        DatasetKey::new(exchange, market_type, symbol, timeframe).map_err(ErrorEnvelope::from)?;
    let summary = service
        .store()
        .get_summary(&key)
        .map_err(ErrorEnvelope::from)?;
    let mut candles = service
        .store()
        .load_candles(&key, start_ms, end_ms)
        .map_err(ErrorEnvelope::from)?;
    let total_matched = candles.len();
    if let Some(lim) = limit {
        if candles.len() > lim {
            let drop_count = candles.len() - lim;
            candles.drain(..drop_count);
        }
    }

    Ok(serde_json::json!({
        "key": key,
        "summary": summary,
        "total_matched": total_matched,
        "returned": candles.len(),
        "candles": candles,
    }))
}

fn cmd_delete(service: &MarketDataService, args: &[String]) -> Result<Value, ErrorEnvelope> {
    let flags = ParsedFlags::parse(
        "kline delete",
        args,
        FlagSpec {
            value_flags: &["--symbol", "--market", "--timeframe", "--exchange"],
            ..Default::default()
        },
    )?;

    let symbol = flags.required("kline delete", "--symbol")?;
    let exchange = parse_exchange(flags.one("--exchange"))?;
    let market_type = parse_market(flags.one("--market"))?;
    let timeframe = parse_timeframe(flags.one("--timeframe"))?;
    let key =
        DatasetKey::new(exchange, market_type, symbol, timeframe).map_err(ErrorEnvelope::from)?;
    let deleted = service
        .store()
        .delete_dataset(&key)
        .map_err(ErrorEnvelope::from)?;

    Ok(serde_json::json!({
        "deleted": deleted,
        "key": key,
    }))
}

fn cmd_symbols(service: &MarketDataService, args: &[String]) -> Result<Value, ErrorEnvelope> {
    let flags = ParsedFlags::parse(
        "kline symbols",
        args,
        FlagSpec {
            value_flags: &["--exchange", "--market", "--base-url"],
            switches: &["--online"],
            ..Default::default()
        },
    )?;

    let exchange = parse_exchange(flags.one("--exchange"))?;
    let market_type = parse_market(flags.one("--market"))?;
    let (source, instruments) = if flags.has("--online") {
        let list = service
            .fetch_instruments_blocking(exchange, market_type, flags.one("--base-url"))
            .map_err(ErrorEnvelope::from)?;
        ("online", list)
    } else {
        (
            "curated",
            MarketDataService::curated_instruments(exchange, market_type),
        )
    };

    Ok(serde_json::json!({
        "source": source,
        "count": instruments.len(),
        "instruments": instruments,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::Duration;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_cli_kline_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|v| (*v).to_string()).collect()
    }

    fn start_okx_mock(body: String) -> (String, Arc<AtomicBool>, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let handle = std::thread::spawn(move || {
            while !stop_c.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut buf = [0u8; 4096];
                        let _ = stream.read(&mut buf);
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
        (base_url, stop, handle)
    }

    #[test]
    fn kline_cli_download_list_read_delete_and_symbols_roundtrip() {
        let dir = temp_dir("roundtrip");
        // Two confirmed 15m candles in 2025-01-01 UTC
        let t0 = 1_735_689_600_000i64;
        let t1 = t0 + Timeframe::M15.millis();
        let end_ms = t0 + 2 * Timeframe::M15.millis();
        let body = format!(
            r#"{{"code":"0","msg":"","data":[["{t1}","94100","94200","94050","94180","12.5","1177250","1177250","1"],["{t0}","94000","94150","93950","94100","10.0","941000","941000","1"]]}}"#
        );
        let (base_url, stop, server) = start_okx_mock(body);

        let downloaded = execute_kline_command(
            &s(&[
                "download",
                "--symbol",
                "BTC-USDT",
                "--market",
                "spot",
                "--timeframe",
                "15m",
                "--start",
                &t0.to_string(),
                "--end",
                &end_ms.to_string(),
                "--base-url",
                &base_url,
            ]),
            None,
            Some(&dir),
        )
        .unwrap();
        assert_eq!(downloaded["status"], "downloaded");
        assert_eq!(downloaded["summary"]["candle_count"], 2);

        let listed = execute_kline_command(&s(&["list"]), None, Some(&dir)).unwrap();
        assert_eq!(listed["count"], 1);
        assert_eq!(listed["datasets"][0]["key"]["symbol"], "BTC-USDT");

        let read = execute_kline_command(
            &s(&[
                "read",
                "--symbol",
                "BTC-USDT",
                "--timeframe",
                "15m",
                "--limit",
                "1",
            ]),
            None,
            Some(&dir),
        )
        .unwrap();
        assert_eq!(read["total_matched"], 2);
        assert_eq!(read["returned"], 1);
        assert_eq!(read["candles"][0]["open_time_ms"], t1);

        let deleted = execute_kline_command(
            &s(&["delete", "--symbol", "BTC-USDT", "--timeframe", "15m"]),
            None,
            Some(&dir),
        )
        .unwrap();
        assert_eq!(deleted["deleted"], true);

        let curated =
            execute_kline_command(&s(&["symbols", "--market", "swap"]), None, Some(&dir)).unwrap();
        assert_eq!(curated["source"], "curated");
        assert!(curated["count"].as_u64().unwrap() >= 5);

        // Conflicting --range and --start rejected strictly.
        let err = execute_kline_command(
            &s(&[
                "download",
                "--symbol",
                "BTC-USDT",
                "--range",
                "7d",
                "--start",
                "2025-01-01",
            ]),
            None,
            Some(&dir),
        )
        .unwrap_err();
        assert_eq!(err.code, "invalid_arg");

        stop.store(true, Ordering::SeqCst);
        let _ = server.join();
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn kline_cli_incremental_update_roundtrip_and_missing_dataset_error() {
        let dir = temp_dir("update_roundtrip");
        let step = Timeframe::M15.millis();
        let now_floor = Timeframe::M15.floor_ms(Utc::now().timestamp_millis());
        let t0 = now_floor - 5 * step;
        let t1 = now_floor - 4 * step;
        let t2 = now_floor - 3 * step;
        let t3 = now_floor - 2 * step;
        let t4 = now_floor - step;

        // Updating a dataset that does not exist locally must return MARKET_DATA_INVALID_INPUT.
        let missing_err = execute_kline_command(
            &s(&["update", "--symbol", "BTC-USDT", "--timeframe", "15m"]),
            None,
            Some(&dir),
        )
        .unwrap_err();
        assert_eq!(missing_err.code, "MARKET_DATA_INVALID_INPUT");

        // Initial download of [t0, t1, t2].
        let init_end = t2 + step;
        let init_body = format!(
            r#"{{"code":"0","msg":"","data":[["{t2}","94200","94300","94150","94250","12.0","1131000","1131000","1"],["{t1}","94100","94220","94050","94200","11.0","1036200","1036200","1"],["{t0}","94000","94120","93950","94100","10.0","941000","941000","1"]]}}"#
        );
        let (init_url, init_stop, init_server) = start_okx_mock(init_body);
        let downloaded = execute_kline_command(
            &s(&[
                "download",
                "--symbol",
                "BTC-USDT",
                "--market",
                "spot",
                "--timeframe",
                "15m",
                "--start",
                &t0.to_string(),
                "--end",
                &init_end.to_string(),
                "--base-url",
                &init_url,
            ]),
            None,
            Some(&dir),
        )
        .unwrap();
        assert_eq!(downloaded["summary"]["candle_count"], 3);
        init_stop.store(true, Ordering::SeqCst);
        let _ = init_server.join();

        // Incremental update fetches overlap [t0..=t2] + new [t3, t4].
        let update_body = format!(
            r#"{{"code":"0","msg":"","data":[["{t4}","94400","94550","94380","94500","15.0","1417500","1417500","1"],["{t3}","94250","94420","94220","94400","14.0","1321600","1321600","1"],["{t2}","94200","94300","94150","94250","12.0","1131000","1131000","1"],["{t1}","94100","94220","94050","94200","11.0","1036200","1036200","1"],["{t0}","94000","94120","93950","94100","10.0","941000","941000","1"]]}}"#
        );
        let (upd_url, upd_stop, upd_server) = start_okx_mock(update_body);
        let updated = execute_kline_command(
            &s(&[
                "update",
                "--symbol",
                "BTC-USDT",
                "--market",
                "spot",
                "--timeframe",
                "15m",
                "--exchange",
                "okx",
                "--base-url",
                &upd_url,
            ]),
            None,
            Some(&dir),
        )
        .unwrap();
        assert_eq!(updated["status"], "updated");
        assert_eq!(updated["summary"]["candle_count"], 5);
        assert_eq!(updated["summary"]["first_open_time_ms"], t0);
        assert_eq!(updated["summary"]["last_open_time_ms"], t4);
        assert_eq!(updated["summary"]["latest_close"], 94500.0);
        assert_eq!(updated["summary"]["prev_close"], 94400.0);

        upd_stop.store(true, Ordering::SeqCst);
        let _ = upd_server.join();
        fs::remove_dir_all(&dir).unwrap();
    }
}
