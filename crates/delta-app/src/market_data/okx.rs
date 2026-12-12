//! Pure-Rust OKX v5 public market-data client (`candles`, `history-candles`, `public/instruments`).

use chrono::Utc;
use reqwest::Client;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::types::{
    normalize_and_validate_symbol, Candle, ExchangeId, InstrumentInfo, KlineQuery, MarketDataError,
    MarketType, Timeframe,
};

pub const OKX_DEFAULT_BASE_URL: &str = "https://www.okx.com";

const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
const MAX_RETRIES: usize = 3;
const MAX_RETRY_AFTER_SECS: u64 = 5;
const LIVE_PAGE_DELAY_MS: u64 = 110;
const CANDLES_RECENT_WINDOW_BARS: i64 = 1_400;
const CANDLES_PAGE_LIMIT: usize = 300;
const HISTORY_PAGE_LIMIT: usize = 100;
const MAX_PAGES: usize = 10_000;
const REQUEST_TIMEOUT_SECS: u64 = 20;

const POPULAR_BASES: [&str; 8] = ["BTC", "ETH", "SOL", "OKB", "BNB", "XRP", "DOGE", "ADA"];

#[derive(Debug, Clone)]
pub struct OkxPageProgress {
    pub pages_fetched: usize,
    pub candles_fetched: usize,
    pub oldest_fetched_ms: Option<i64>,
    pub endpoint_path: &'static str,
}

#[derive(Debug, Clone)]
pub(crate) struct ParsedOkxPage {
    pub candles: Vec<Candle>,
    pub raw_row_count: usize,
    pub oldest_raw_ts_ms: Option<i64>,
}

/// Strip ASCII/Unicode control characters from untrusted exchange text so terminal output
/// and UI error labels cannot be injected (`D-25`).
pub(crate) fn sanitize_untrusted_text(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for ch in raw.chars() {
        if count >= max_chars {
            out.push_str("...");
            break;
        }
        if ch.is_control() {
            if matches!(ch, '\t' | '\n' | '\r') {
                out.push(' ');
                count += 1;
            }
        } else {
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// Validate an exchange base URL: HTTPS for remote hosts, plain HTTP allowed only for
/// local loopback (`127.0.0.1`, `localhost`, `[::1]`). Returns `(url, is_loopback)`.
pub fn validate_base_url(raw: &str) -> Result<(reqwest::Url, bool), MarketDataError> {
    let trimmed = raw.trim().trim_end_matches('/');
    let url = reqwest::Url::parse(trimmed)
        .map_err(|_| MarketDataError::InvalidBaseUrl("malformed URL".into()))?;
    let is_loopback = matches!(
        url.host_str(),
        Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
    );
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !(url.scheme() == "https" || (url.scheme() == "http" && is_loopback))
    {
        return Err(MarketDataError::InvalidBaseUrl(
            "base URL must use HTTPS (HTTP allowed only for loopback) without credentials, query, or fragment".into(),
        ));
    }
    Ok((url, is_loopback))
}

fn build_endpoint_url(
    base: &reqwest::Url,
    segments: &[&str],
    query: &[(&str, &str)],
) -> Result<String, MarketDataError> {
    let mut url = base.clone();
    {
        let mut segs = url.path_segments_mut().map_err(|_| {
            MarketDataError::InvalidBaseUrl("base URL cannot have path segments".into())
        })?;
        segs.pop_if_empty();
        for seg in segments {
            segs.push(seg);
        }
    }
    if !query.is_empty() {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in query {
            pairs.append_pair(k, v);
        }
    }
    Ok(url.to_string())
}

pub(crate) fn build_http_client(timeout: Duration) -> Result<Client, MarketDataError> {
    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("too many redirects");
        }
        if let Some(prev) = attempt.previous().last() {
            if prev.host_str() != attempt.url().host_str()
                || prev.port_or_known_default() != attempt.url().port_or_known_default()
            {
                return attempt.error("cross-host redirect blocked");
            }
        }
        attempt.follow()
    });
    Client::builder()
        .user_agent(concat!("delta-market-data/", env!("CARGO_PKG_VERSION")))
        .redirect(redirect_policy)
        .connect_timeout(timeout.min(Duration::from_secs(10)))
        .timeout(timeout)
        .build()
        .map_err(|e| MarketDataError::Http {
            status: None,
            message: e.to_string(),
            retryable: false,
        })
}

async fn await_cancellable<F, T>(cancel: &AtomicBool, future: F) -> Result<T, MarketDataError>
where
    F: Future<Output = T>,
{
    tokio::pin!(future);
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(MarketDataError::Cancelled);
        }
        tokio::select! {
            biased;
            res = &mut future => return Ok(res),
            _ = tokio::time::sleep(Duration::from_millis(20)) => {}
        }
    }
}

async fn sleep_cancellable(cancel: &AtomicBool, duration: Duration) -> Result<(), MarketDataError> {
    if duration.is_zero() {
        if cancel.load(Ordering::SeqCst) {
            return Err(MarketDataError::Cancelled);
        }
        return Ok(());
    }
    await_cancellable(cancel, tokio::time::sleep(duration)).await
}

fn backoff_delay(attempt: usize, is_loopback: bool) -> Duration {
    let base_ms: u64 = if is_loopback { 10 } else { 150 };
    let factor = 1u64 << attempt.min(5);
    Duration::from_millis(base_ms.saturating_mul(factor))
}

async fn get_bytes_with_retry(
    client: &Client,
    url: &str,
    cancel: &AtomicBool,
    is_loopback: bool,
) -> Result<Vec<u8>, MarketDataError> {
    let mut attempt = 0usize;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err(MarketDataError::Cancelled);
        }
        let send_res = await_cancellable(cancel, client.get(url).send()).await?;
        match send_res {
            Ok(mut resp) => {
                let status = resp.status();
                let code = status.as_u16();
                if status.is_success() {
                    let mut body = Vec::new();
                    let mut chunk_err = None;
                    loop {
                        match await_cancellable(cancel, resp.chunk()).await? {
                            Ok(Some(chunk)) => {
                                if body.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                                    return Err(MarketDataError::Parse(
                                        "exchange response exceeds 16 MiB cap".into(),
                                    ));
                                }
                                body.extend_from_slice(&chunk);
                            }
                            Ok(None) => break,
                            Err(err) => {
                                chunk_err = Some(err);
                                break;
                            }
                        }
                    }
                    if let Some(err) = chunk_err {
                        if attempt < MAX_RETRIES {
                            attempt += 1;
                            sleep_cancellable(cancel, backoff_delay(attempt, is_loopback)).await?;
                            continue;
                        }
                        return Err(MarketDataError::Http {
                            status: Some(code),
                            message: err.without_url().to_string(),
                            retryable: true,
                        });
                    }
                    return Ok(body);
                }

                if code == 429 || (500..600).contains(&code) {
                    if attempt < MAX_RETRIES {
                        let retry_after = if code == 429 {
                            resp.headers()
                                .get(reqwest::header::RETRY_AFTER)
                                .and_then(|v| v.to_str().ok())
                                .and_then(|s| s.trim().parse::<u64>().ok())
                                .map(|secs| {
                                    if is_loopback {
                                        Duration::from_millis(secs.min(50))
                                    } else {
                                        Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS))
                                    }
                                })
                        } else {
                            None
                        };
                        attempt += 1;
                        let delay =
                            retry_after.unwrap_or_else(|| backoff_delay(attempt, is_loopback));
                        sleep_cancellable(cancel, delay).await?;
                        continue;
                    }
                    if code == 429 {
                        return Err(MarketDataError::RateLimited {
                            exchange: "okx".into(),
                            detail: "HTTP 429 Too Many Requests".into(),
                        });
                    }
                }

                return Err(MarketDataError::Http {
                    status: Some(code),
                    message: format!("HTTP {code}"),
                    retryable: code == 429 || (500..600).contains(&code),
                });
            }
            Err(err) => {
                if attempt < MAX_RETRIES {
                    attempt += 1;
                    sleep_cancellable(cancel, backoff_delay(attempt, is_loopback)).await?;
                    continue;
                }
                return Err(MarketDataError::Http {
                    status: err.status().map(|s| s.as_u16()),
                    message: err.without_url().to_string(),
                    retryable: true,
                });
            }
        }
    }
}

fn parse_f64_field(raw: &str, name: &str) -> Result<f64, MarketDataError> {
    raw.trim().parse::<f64>().map_err(|_| {
        MarketDataError::Parse(format!(
            "invalid {name} '{}'",
            sanitize_untrusted_text(raw, 48)
        ))
    })
}

#[derive(Deserialize)]
struct OkxEnvelope<T> {
    code: String,
    #[serde(default)]
    msg: String,
    #[serde(default = "Vec::new")]
    data: Vec<T>,
}

/// Parse an OKX v5 `/api/v5/market/candles` or `/api/v5/market/history-candles` JSON payload.
///
/// OKX row layout: `[ts, o, h, l, c, vol, volCcy, volCcyQuote, confirm]`.
/// - `MarketType::Spot`: `row[5]` is base-currency volume; `row[7]` (`volCcyQuote`, fallback `row[6]`) is quote volume.
/// - `MarketType::Swap`: `row[6]` (`volCcy`) is base-currency volume (whereas `row[5]` is contract count); `row[7]` is quote volume.
/// - `oldest_raw_ts_ms` tracks the minimum timestamp across ALL rows (confirmed or unconfirmed) so an
///   in-progress candle (`confirm == "0"`) never stalls backward pagination.
pub(crate) fn parse_okx_candles_page(
    raw_bytes: &[u8],
    market_type: MarketType,
    timeframe: Timeframe,
    include_unconfirmed: bool,
) -> Result<ParsedOkxPage, MarketDataError> {
    let env: OkxEnvelope<Vec<String>> = serde_json::from_slice(raw_bytes)
        .map_err(|e| MarketDataError::Parse(format!("invalid OKX JSON: {e}")))?;

    if env.code == "50011" {
        return Err(MarketDataError::RateLimited {
            exchange: "okx".into(),
            detail: sanitize_untrusted_text(&env.msg, 160),
        });
    }
    if env.code != "0" {
        let code = sanitize_untrusted_text(&env.code, 32);
        let message = sanitize_untrusted_text(&env.msg, 200);
        let retryable = matches!(
            code.as_str(),
            "50001" | "50004" | "50011" | "50013" | "50026"
        );
        return Err(MarketDataError::ExchangeApi {
            code,
            message,
            retryable,
        });
    }

    let raw_row_count = env.data.len();
    let mut oldest_raw_ts_ms: Option<i64> = None;
    let mut candles = Vec::with_capacity(raw_row_count);

    for row in env.data {
        if row.len() < 9 {
            return Err(MarketDataError::Parse(
                "OKX candle row has fewer than 9 columns".into(),
            ));
        }
        let ts_ms: i64 = row[0].trim().parse().map_err(|_| {
            MarketDataError::Parse(format!(
                "invalid OKX timestamp '{}'",
                sanitize_untrusted_text(&row[0], 48)
            ))
        })?;
        oldest_raw_ts_ms = Some(match oldest_raw_ts_ms {
            Some(prev) => prev.min(ts_ms),
            None => ts_ms,
        });

        if !include_unconfirmed && row[8].trim() != "1" {
            continue;
        }
        if !timeframe.is_aligned(ts_ms) {
            continue;
        }

        let open = parse_f64_field(&row[1], "open")?;
        let high = parse_f64_field(&row[2], "high")?;
        let low = parse_f64_field(&row[3], "low")?;
        let close = parse_f64_field(&row[4], "close")?;
        let (volume, quote_volume) = match market_type {
            MarketType::Spot => {
                let vol = parse_f64_field(&row[5], "vol")?;
                let q_raw = if row[7].trim().is_empty() {
                    &row[6]
                } else {
                    &row[7]
                };
                let qvol = parse_f64_field(q_raw, "volCcyQuote")?;
                (vol, qvol)
            }
            MarketType::Swap => {
                let vol = parse_f64_field(&row[6], "volCcy")?;
                let qvol = parse_f64_field(&row[7], "volCcyQuote")?;
                (vol, qvol)
            }
        };

        let candle = Candle {
            open_time_ms: ts_ms,
            open,
            high,
            low,
            close,
            volume,
            quote_volume,
        };
        candle.validate()?;
        candles.push(candle);
    }

    Ok(ParsedOkxPage {
        candles,
        raw_row_count,
        oldest_raw_ts_ms,
    })
}

async fn fetch_candles_page_with_api_retry(
    client: &Client,
    url: &str,
    market_type: MarketType,
    timeframe: Timeframe,
    include_unconfirmed: bool,
    cancel: &AtomicBool,
    is_loopback: bool,
) -> Result<ParsedOkxPage, MarketDataError> {
    let mut attempt = 0usize;
    loop {
        let bytes = get_bytes_with_retry(client, url, cancel, is_loopback).await?;
        match parse_okx_candles_page(&bytes, market_type, timeframe, include_unconfirmed) {
            Ok(page) => return Ok(page),
            Err(err @ MarketDataError::RateLimited { .. })
            | Err(
                err @ MarketDataError::ExchangeApi {
                    retryable: true, ..
                },
            ) => {
                if attempt < MAX_RETRIES {
                    attempt += 1;
                    sleep_cancellable(cancel, backoff_delay(attempt, is_loopback)).await?;
                    continue;
                }
                return Err(err);
            }
            Err(err) => return Err(err),
        }
    }
}

/// Download OKX K-lines over `[query.start_ms, query.end_ms)` using monotonic two-endpoint
/// backward pagination (`/api/v5/market/candles` limit=300 -> `/api/v5/market/history-candles` limit=100).
pub(crate) async fn fetch_okx_klines<F>(
    query: &KlineQuery,
    cancel: &AtomicBool,
    mut on_page: F,
) -> Result<(Vec<Candle>, String), MarketDataError>
where
    F: FnMut(OkxPageProgress),
{
    let key = query.validate()?;
    let base_raw = query
        .base_url_override
        .as_deref()
        .unwrap_or(OKX_DEFAULT_BASE_URL);
    let (base_url, is_loopback) = validate_base_url(base_raw)?;
    let client = build_http_client(Duration::from_secs(REQUEST_TIMEOUT_SECS))?;

    let now_ms = Utc::now().timestamp_millis();
    let recent_cutoff_ms =
        now_ms.saturating_sub(CANDLES_RECENT_WINDOW_BARS.saturating_mul(query.timeframe.millis()));
    let mut use_history = query.end_ms < recent_cutoff_ms;
    let mut after_ms = query.end_ms;
    let mut collected: BTreeMap<i64, Candle> = BTreeMap::new();

    for page_idx in 0..MAX_PAGES {
        if cancel.load(Ordering::SeqCst) {
            return Err(MarketDataError::Cancelled);
        }
        let (endpoint_seg, limit) = if use_history {
            ("history-candles", HISTORY_PAGE_LIMIT)
        } else {
            ("candles", CANDLES_PAGE_LIMIT)
        };
        let after_str = after_ms.to_string();
        let limit_str = limit.to_string();
        let url = build_endpoint_url(
            &base_url,
            &["api", "v5", "market", endpoint_seg],
            &[
                ("instId", key.symbol.as_str()),
                ("bar", query.timeframe.okx_bar()),
                ("limit", limit_str.as_str()),
                ("after", after_str.as_str()),
            ],
        )?;

        let page = fetch_candles_page_with_api_retry(
            &client,
            &url,
            key.market_type,
            key.timeframe,
            query.include_unconfirmed,
            cancel,
            is_loopback,
        )
        .await?;
        let pages_fetched = page_idx + 1;

        if page.raw_row_count == 0 {
            if !use_history {
                // Recent `candles` retention window exhausted: switch monotonically to `history-candles`.
                use_history = true;
                continue;
            }
            break;
        }

        let Some(oldest) = page.oldest_raw_ts_ms else {
            break;
        };
        if oldest >= after_ms {
            return Err(MarketDataError::PaginationStalled(format!(
                "OKX cursor did not move backwards (after={after_ms}, oldest={oldest})"
            )));
        }

        for candle in page.candles {
            if candle.open_time_ms >= query.start_ms && candle.open_time_ms < query.end_ms {
                collected.insert(candle.open_time_ms, candle);
            }
        }

        on_page(OkxPageProgress {
            pages_fetched,
            candles_fetched: collected.len(),
            oldest_fetched_ms: Some(oldest),
            endpoint_path: endpoint_seg,
        });

        after_ms = oldest;
        if oldest <= query.start_ms {
            break;
        }
        if !use_history && oldest < recent_cutoff_ms {
            use_history = true;
        }
        if !is_loopback {
            sleep_cancellable(cancel, Duration::from_millis(LIVE_PAGE_DELAY_MS)).await?;
        }
    }

    Ok((
        collected.into_values().collect(),
        base_url.as_str().trim_end_matches('/').to_string(),
    ))
}

#[derive(Default, Deserialize)]
struct OkxInstrumentRow {
    #[serde(rename = "instId", default)]
    inst_id: String,
    #[serde(rename = "baseCcy", default)]
    base_ccy: String,
    #[serde(rename = "quoteCcy", default)]
    quote_ccy: String,
    #[serde(default)]
    uly: String,
    #[serde(default)]
    state: String,
}

pub(crate) async fn fetch_okx_instruments(
    market_type: MarketType,
    base_url_override: Option<&str>,
    cancel: &AtomicBool,
) -> Result<Vec<InstrumentInfo>, MarketDataError> {
    let base_raw = base_url_override.unwrap_or(OKX_DEFAULT_BASE_URL);
    let (base_url, is_loopback) = validate_base_url(base_raw)?;
    let client = build_http_client(Duration::from_secs(REQUEST_TIMEOUT_SECS))?;
    let url = build_endpoint_url(
        &base_url,
        &["api", "v5", "public", "instruments"],
        &[("instType", market_type.okx_inst_type())],
    )?;

    let bytes = get_bytes_with_retry(&client, &url, cancel, is_loopback).await?;
    let env: OkxEnvelope<OkxInstrumentRow> = serde_json::from_slice(&bytes)
        .map_err(|e| MarketDataError::Parse(format!("invalid OKX instruments JSON: {e}")))?;

    if env.code == "50011" {
        return Err(MarketDataError::RateLimited {
            exchange: "okx".into(),
            detail: sanitize_untrusted_text(&env.msg, 160),
        });
    }
    if env.code != "0" {
        return Err(MarketDataError::ExchangeApi {
            code: sanitize_untrusted_text(&env.code, 32),
            message: sanitize_untrusted_text(&env.msg, 200),
            retryable: false,
        });
    }

    let mut out = Vec::new();
    for row in env.data {
        if !row.state.eq_ignore_ascii_case("live") {
            continue;
        }
        let Ok(symbol) = normalize_and_validate_symbol(&row.inst_id) else {
            continue;
        };
        let (base_ccy, quote_ccy) = derive_base_quote(&row, &symbol);
        out.push(InstrumentInfo {
            exchange: ExchangeId::Okx,
            market_type,
            symbol,
            base_ccy,
            quote_ccy,
        });
    }

    out.sort_by(|a, b| instrument_rank(a).cmp(&instrument_rank(b)));
    Ok(out)
}

fn instrument_rank(inst: &InstrumentInfo) -> (u8, usize, &str) {
    let quote_rank = match inst.quote_ccy.as_str() {
        "USDT" => 0u8,
        "USDC" => 1u8,
        "USD" => 2u8,
        _ => 3u8,
    };
    let base_rank = POPULAR_BASES
        .iter()
        .position(|base| *base == inst.base_ccy)
        .unwrap_or(POPULAR_BASES.len());
    (quote_rank, base_rank, inst.symbol.as_str())
}

fn derive_base_quote(row: &OkxInstrumentRow, symbol: &str) -> (String, String) {
    let base = row.base_ccy.trim().to_ascii_uppercase();
    let quote = row.quote_ccy.trim().to_ascii_uppercase();
    if !base.is_empty() && !quote.is_empty() {
        return (base, quote);
    }
    if let Some((u_base, u_quote)) = row.uly.trim().split_once('-') {
        return (
            u_base.trim().to_ascii_uppercase(),
            u_quote.trim().to_ascii_uppercase(),
        );
    }
    let mut parts = symbol.split('-');
    let p0 = parts.next().unwrap_or_default().to_string();
    let p1 = parts.next().unwrap_or_default().to_string();
    (p0, p1)
}
