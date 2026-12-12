//! High-level market-data service shared by `delta-desktop`, `delta-cli`, and future AI.
//!
//! Encapsulates `tokio` runtime creation and `reqwest` HTTP transport inside `delta-app` so
//! desktop views stay purely synchronous with non-blocking progress polling and cancellation.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use super::okx::{fetch_okx_instruments, fetch_okx_klines};
use super::store::MarketDataStore;
use super::types::{
    DatasetKey, DatasetSummary, DownloadProgress, DownloadState, ExchangeId, InstrumentInfo,
    KlineQuery, MarketDataError, MarketType,
};

fn lock_or_recover<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|err| err.into_inner())
}

type DownloadResult = Result<DatasetSummary, MarketDataError>;
type DoneSignal = Arc<(Mutex<Option<DownloadResult>>, Condvar)>;

/// Handle to a background K-line download task (`Clone + Send + Sync`).
///
/// Desktop views poll `snapshot()` or supply an `on_update` wakeup callback; CLI and tests can
/// block on `wait()`. Calling `cancel()` aborts the in-flight HTTP request promptly without
/// writing partial files.
#[derive(Clone)]
pub struct DownloadHandle {
    progress: Arc<Mutex<DownloadProgress>>,
    cancel: Arc<AtomicBool>,
    done: DoneSignal,
}

impl DownloadHandle {
    pub fn snapshot(&self) -> DownloadProgress {
        lock_or_recover(&self.progress).clone()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn is_finished(&self) -> bool {
        lock_or_recover(&self.done.0).is_some()
    }

    pub fn wait(&self) -> Result<DatasetSummary, MarketDataError> {
        let mut guard = lock_or_recover(&self.done.0);
        while guard.is_none() {
            guard = self
                .done
                .1
                .wait(guard)
                .unwrap_or_else(|err| err.into_inner());
        }
        guard
            .clone()
            .expect("condvar notified with completed download result")
    }

    fn finished_error(query: &KlineQuery, error: MarketDataError) -> Self {
        let key = DatasetKey {
            exchange: query.exchange,
            market_type: query.market_type,
            symbol: query.symbol.trim().to_ascii_uppercase(),
            timeframe: query.timeframe,
        };
        let mut progress = DownloadProgress::initial(key, 0);
        progress.message = error.to_string();
        progress.state = DownloadState::Failed {
            error: error.to_error_envelope(),
        };
        Self {
            progress: Arc::new(Mutex::new(progress)),
            cancel: Arc::new(AtomicBool::new(false)),
            done: Arc::new((Mutex::new(Some(Err(error))), Condvar::new())),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MarketDataService {
    store: MarketDataStore,
}

impl MarketDataService {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            store: MarketDataStore::new(data_dir),
        }
    }

    pub fn store(&self) -> &MarketDataStore {
        &self.store
    }

    pub fn data_dir(&self) -> &Path {
        self.store.data_dir()
    }

    /// Built-in offline instrument defaults so the Data page selector is immediately usable
    /// before or without an online `public/instruments` fetch.
    pub fn curated_instruments(
        exchange: ExchangeId,
        market_type: MarketType,
    ) -> Vec<InstrumentInfo> {
        match (exchange, market_type) {
            (ExchangeId::Okx, MarketType::Spot) => [
                ("BTC-USDT", "BTC", "USDT"),
                ("ETH-USDT", "ETH", "USDT"),
                ("SOL-USDT", "SOL", "USDT"),
                ("OKB-USDT", "OKB", "USDT"),
                ("BNB-USDT", "BNB", "USDT"),
                ("XRP-USDT", "XRP", "USDT"),
                ("DOGE-USDT", "DOGE", "USDT"),
            ]
            .into_iter()
            .map(|(symbol, base, quote)| InstrumentInfo {
                exchange,
                market_type,
                symbol: symbol.into(),
                base_ccy: base.into(),
                quote_ccy: quote.into(),
            })
            .collect(),
            (ExchangeId::Okx, MarketType::Swap) => [
                ("BTC-USDT-SWAP", "BTC", "USDT"),
                ("ETH-USDT-SWAP", "ETH", "USDT"),
                ("SOL-USDT-SWAP", "SOL", "USDT"),
                ("XRP-USDT-SWAP", "XRP", "USDT"),
                ("DOGE-USDT-SWAP", "DOGE", "USDT"),
            ]
            .into_iter()
            .map(|(symbol, base, quote)| InstrumentInfo {
                exchange,
                market_type,
                symbol: symbol.into(),
                base_ccy: base.into(),
                quote_ccy: quote.into(),
            })
            .collect(),
        }
    }

    /// Fetch live tradable instruments from the exchange public catalog.
    pub fn fetch_instruments_blocking(
        &self,
        exchange: ExchangeId,
        market_type: MarketType,
        base_url_override: Option<&str>,
    ) -> Result<Vec<InstrumentInfo>, MarketDataError> {
        let cancel = AtomicBool::new(false);
        let runtime = build_single_thread_runtime()?;
        match exchange {
            ExchangeId::Okx => runtime.block_on(fetch_okx_instruments(
                market_type,
                base_url_override,
                &cancel,
            )),
        }
    }

    /// Start an asynchronous K-line download on a dedicated worker thread.
    ///
    /// Optional `on_update` is invoked whenever phase, page progress, or terminal state changes
    /// (for example to wake the desktop UI host loop).
    pub fn start_download(
        &self,
        query: KlineQuery,
        on_update: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> DownloadHandle {
        let key = match query.validate() {
            Ok(key) => key,
            Err(err) => {
                if let Some(cb) = &on_update {
                    cb();
                }
                return DownloadHandle::finished_error(&query, err);
            }
        };

        let progress = Arc::new(Mutex::new(DownloadProgress::initial(
            key,
            query.estimated_candle_count(),
        )));
        let cancel = Arc::new(AtomicBool::new(false));
        let done = Arc::new((Mutex::new(None), Condvar::new()));

        let handle = DownloadHandle {
            progress: Arc::clone(&progress),
            cancel: Arc::clone(&cancel),
            done: Arc::clone(&done),
        };

        let service = self.clone();
        let spawn_res = std::thread::Builder::new()
            .name("delta-kline-dl".into())
            .spawn(move || {
                let result = service.download_blocking(&query, &cancel, |snap| {
                    *lock_or_recover(&progress) = snap.clone();
                    if let Some(cb) = &on_update {
                        cb();
                    }
                });

                {
                    let mut p = lock_or_recover(&progress);
                    match &result {
                        Ok(summary) => {
                            p.state = DownloadState::Completed {
                                summary: summary.clone(),
                            };
                            p.candles_fetched = summary.candle_count;
                            p.progress_ratio = 1.0;
                            p.message = format!(
                                "Downloaded {} candles for {} {}",
                                summary.candle_count,
                                summary.key.symbol,
                                summary.key.timeframe.display_label()
                            );
                        }
                        Err(MarketDataError::Cancelled) => {
                            p.state = DownloadState::Cancelled;
                            p.message = "Download cancelled".into();
                        }
                        Err(err) => {
                            p.state = DownloadState::Failed {
                                error: err.to_error_envelope(),
                            };
                            p.message = err.to_string();
                        }
                    }
                }

                {
                    let mut finished = lock_or_recover(&done.0);
                    *finished = Some(result);
                    done.1.notify_all();
                }
                if let Some(cb) = &on_update {
                    cb();
                }
            });

        if let Err(err) = spawn_res {
            let io_err = MarketDataError::Io(format!("failed to spawn download worker: {err}"));
            let mut p = lock_or_recover(&handle.progress);
            p.state = DownloadState::Failed {
                error: io_err.to_error_envelope(),
            };
            p.message = io_err.to_string();
            drop(p);
            let mut finished = lock_or_recover(&handle.done.0);
            *finished = Some(Err(io_err));
            handle.done.1.notify_all();
        }

        handle
    }

    /// Start an asynchronous incremental catch-up update for an existing local dataset, fetching
    /// from a 2-bar overlap before the stored `last_open_time_ms` up to `now_ms`.
    pub fn start_incremental_update(
        &self,
        key: &DatasetKey,
        now_ms: i64,
        base_url_override: Option<String>,
        on_update: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Result<DownloadHandle, MarketDataError> {
        let summary = self.store.get_summary(key)?.ok_or_else(|| {
            MarketDataError::InvalidInput("本地不存在该数据集，请先完整下载".into())
        })?;
        let query = KlineQuery::incremental_from(&summary, now_ms, base_url_override)?;
        Ok(self.start_download(query, on_update))
    }

    /// Synchronously run an incremental catch-up update for an existing local dataset.
    pub fn update_incremental_blocking(
        &self,
        key: &DatasetKey,
        now_ms: i64,
        base_url_override: Option<String>,
        cancel: &AtomicBool,
        on_progress: impl FnMut(&DownloadProgress),
    ) -> Result<DatasetSummary, MarketDataError> {
        let summary = self.store.get_summary(key)?.ok_or_else(|| {
            MarketDataError::InvalidInput("本地不存在该数据集，请先完整下载".into())
        })?;
        let query = KlineQuery::incremental_from(&summary, now_ms, base_url_override)?;
        self.download_blocking(&query, cancel, on_progress)
    }

    /// Synchronously download, validate, deduplicate, merge, and atomically persist K-lines.
    /// Shared core used by both `start_download` and `delta-cli kline download`.
    pub fn download_blocking<F>(
        &self,
        query: &KlineQuery,
        cancel: &AtomicBool,
        mut on_progress: F,
    ) -> Result<DatasetSummary, MarketDataError>
    where
        F: FnMut(&DownloadProgress),
    {
        let key = query.validate()?;
        let estimated = query.estimated_candle_count();
        let mut progress = DownloadProgress::initial(key.clone(), estimated);
        progress.state = DownloadState::Fetching;
        progress.message = format!(
            "Fetching {} {} {} from {}...",
            key.symbol,
            key.market_type.display_name(),
            key.timeframe.display_label(),
            key.exchange.display_name()
        );
        on_progress(&progress);

        let runtime = build_single_thread_runtime()?;
        let span_ms = query.end_ms.saturating_sub(query.start_ms).max(1) as f64;

        let (candles, source_endpoint) = match key.exchange {
            ExchangeId::Okx => runtime.block_on(fetch_okx_klines(query, cancel, |page| {
                progress.pages_fetched = page.pages_fetched;
                progress.candles_fetched = page.candles_fetched;
                progress.oldest_fetched_ms = page.oldest_fetched_ms;
                if let Some(oldest) = page.oldest_fetched_ms {
                    let covered = query
                        .end_ms
                        .saturating_sub(oldest.max(query.start_ms))
                        .max(0) as f64;
                    progress.progress_ratio = ((covered / span_ms) as f32).clamp(0.0, 0.95);
                }
                progress.message = format!(
                    "Fetched {} candles ({} pages via {})",
                    page.candles_fetched, page.pages_fetched, page.endpoint_path
                );
                on_progress(&progress);
            }))?,
        };

        if cancel.load(Ordering::SeqCst) {
            return Err(MarketDataError::Cancelled);
        }
        if candles.is_empty() {
            return Err(MarketDataError::EmptyDataset(key.id()));
        }

        progress.state = DownloadState::Persisting;
        progress.candles_fetched = candles.len();
        progress.progress_ratio = 0.98;
        progress.message = format!("Saving {} candles locally...", candles.len());
        on_progress(&progress);

        let summary = self
            .store
            .merge_and_save(&key, &candles, &source_endpoint)?;

        progress.state = DownloadState::Completed {
            summary: summary.clone(),
        };
        progress.candles_fetched = summary.candle_count;
        progress.progress_ratio = 1.0;
        progress.message = format!(
            "Saved {} candles ({} {})",
            summary.candle_count,
            summary.key.symbol,
            summary.key.timeframe.display_label()
        );
        on_progress(&progress);

        Ok(summary)
    }
}

fn build_single_thread_runtime() -> Result<tokio::runtime::Runtime, MarketDataError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| MarketDataError::Io(format!("failed to create async runtime: {e}")))
}
