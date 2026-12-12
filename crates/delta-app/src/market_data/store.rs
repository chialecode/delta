//! Pure-Rust local persistence for K-line datasets under `<data_dir>/market_data/`.
//!
//! Layout: `<data_dir>/market_data/<exchange>/<market_type>/<symbol>/<timeframe>/{candles.csv, meta.json}`.
//! Enforces `ensure_channel_data_isolation`, rejects symlinks/reparse points, writes atomically
//! via unique `.tmp` + `sync_all()` + `fs::rename`, and maintains deduplicated ascending timestamps.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::paths::{ensure_channel_data_isolation, BuildChannel};

use super::types::{
    normalize_and_validate_symbol, Candle, ChartDrawing, DatasetKey, DatasetSummary, ExchangeId,
    MarketDataError, MarketType, Timeframe,
};

pub const MARKET_DATA_DIR_NAME: &str = "market_data";
pub const DATASET_CANDLES_FILE: &str = "candles.csv";
pub const DATASET_META_FILE: &str = "meta.json";
pub const DATASET_SCHEMA_VERSION: u32 = 1;
pub const DATASET_DRAWINGS_FILE: &str = "drawings.json";
pub const SYMBOL_SYNCED_DRAWINGS_FILE: &str = "synced_drawings.json";
pub const DRAWINGS_SCHEMA_VERSION: u32 = 1;

const CSV_HEADER: &str = "open_time_ms,open,high,low,close,volume,quote_volume";
const TAIL_BACKFILL_BYTES: u64 = 8 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredDatasetMeta {
    schema_version: u32,
    #[serde(flatten)]
    summary: DatasetSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredDrawings {
    schema_version: u32,
    #[serde(default)]
    drawings: Vec<ChartDrawing>,
}

#[derive(Debug, Clone)]
pub struct MarketDataStore {
    data_dir: PathBuf,
}

impl MarketDataStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn market_data_root(&self) -> PathBuf {
        self.data_dir.join(MARKET_DATA_DIR_NAME)
    }

    pub fn symbol_dir(
        &self,
        exchange: ExchangeId,
        market_type: MarketType,
        symbol: &str,
    ) -> Result<PathBuf, MarketDataError> {
        let symbol = normalize_and_validate_symbol(symbol)?;
        Ok(self
            .market_data_root()
            .join(exchange.as_str())
            .join(market_type.as_str())
            .join(symbol))
    }

    pub fn symbol_synced_drawings_path(
        &self,
        exchange: ExchangeId,
        market_type: MarketType,
        symbol: &str,
    ) -> Result<PathBuf, MarketDataError> {
        Ok(self
            .symbol_dir(exchange, market_type, symbol)?
            .join(SYMBOL_SYNCED_DRAWINGS_FILE))
    }

    pub fn dataset_dir(&self, key: &DatasetKey) -> Result<PathBuf, MarketDataError> {
        Ok(self
            .symbol_dir(key.exchange, key.market_type, &key.symbol)?
            .join(key.timeframe.as_str()))
    }

    /// List every valid dataset stored under `<data_dir>/market_data/`, sorted by `updated_at_ms`
    /// descending (most recently updated first).
    pub fn list_datasets(&self) -> Result<Vec<DatasetSummary>, MarketDataError> {
        let root = self.market_data_root();
        ensure_not_link(&self.data_dir)?;
        ensure_not_link(&root)?;
        if !root.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for ex_entry in read_sorted_dirs(&root)? {
            let ex_name = ex_entry.file_name().to_string_lossy().into_owned();
            if ExchangeId::parse(&ex_name).is_none() {
                continue;
            }
            for mt_entry in read_sorted_dirs(&ex_entry.path())? {
                let mt_name = mt_entry.file_name().to_string_lossy().into_owned();
                if MarketType::parse(&mt_name).is_none() {
                    continue;
                }
                for sym_entry in read_sorted_dirs(&mt_entry.path())? {
                    let sym_name = sym_entry.file_name().to_string_lossy().into_owned();
                    if normalize_and_validate_symbol(&sym_name).is_err() {
                        continue;
                    }
                    for tf_entry in read_sorted_dirs(&sym_entry.path())? {
                        let tf_name = tf_entry.file_name().to_string_lossy().into_owned();
                        if Timeframe::parse(&tf_name).is_none() {
                            continue;
                        }
                        let meta_path = tf_entry.path().join(DATASET_META_FILE);
                        if !meta_path.exists() {
                            continue;
                        }
                        if let Ok(summary) = Self::read_summary_from_meta(&meta_path) {
                            out.push(summary);
                        }
                    }
                }
            }
        }
        out.sort_by(|a, b| {
            b.updated_at_ms
                .cmp(&a.updated_at_ms)
                .then_with(|| a.key.cmp(&b.key))
        });
        Ok(out)
    }

    /// Return stored metadata summary for `key`, or `Ok(None)` if not downloaded.
    pub fn get_summary(&self, key: &DatasetKey) -> Result<Option<DatasetSummary>, MarketDataError> {
        let dir = self.dataset_dir(key)?;
        ensure_no_link_chain(&self.data_dir, &dir)?;
        let meta_path = dir.join(DATASET_META_FILE);
        if !meta_path.exists() {
            return Ok(None);
        }
        Self::read_summary_from_meta(&meta_path).map(Some)
    }

    /// Read a `meta.json` summary, gracefully backfilling `latest_close`, `prev_close`, and
    /// `change_pct` from the last two valid rows of sibling `candles.csv` (without mutating disk)
    /// for legacy metadata files.
    fn read_summary_from_meta(meta_path: &Path) -> Result<DatasetSummary, MarketDataError> {
        let mut summary = read_meta_file(meta_path)?;
        if summary.latest_close.is_none() {
            if let Some(dir) = meta_path.parent() {
                let csv_path = dir.join(DATASET_CANDLES_FILE);
                if let Some((prev, last)) = read_last_two_candles(&csv_path) {
                    let (latest_close, prev_close, change_pct) =
                        compute_price_snapshot(prev.as_ref(), Some(&last));
                    summary.latest_close = latest_close;
                    summary.prev_close = prev_close;
                    summary.change_pct = change_pct;
                }
            }
        }
        Ok(summary)
    }

    /// Load locally persisted candles for `key`, sorted ascending by `open_time_ms`.
    /// Optional `start_ms` / `end_ms` bounds filter inclusively (`start_ms <= open_time_ms <= end_ms`).
    /// Returns an empty `Vec` if the dataset has not been downloaded yet.
    pub fn load_candles(
        &self,
        key: &DatasetKey,
        start_ms: Option<i64>,
        end_ms: Option<i64>,
    ) -> Result<Vec<Candle>, MarketDataError> {
        let dir = self.dataset_dir(key)?;
        ensure_no_link_chain(&self.data_dir, &dir)?;
        let csv_path = dir.join(DATASET_CANDLES_FILE);
        ensure_not_link(&csv_path)?;
        if !csv_path.exists() {
            return Ok(Vec::new());
        }
        read_candles_csv(&csv_path, start_ms, end_ms)
    }

    /// Merge `incoming` candles into any existing dataset for `key` (deduplicating by
    /// `open_time_ms` with `incoming` winning on overlap, sorted strictly ascending) and persist
    /// `candles.csv` + `meta.json` atomically.
    pub fn merge_and_save(
        &self,
        key: &DatasetKey,
        incoming: &[Candle],
        source_endpoint: &str,
    ) -> Result<DatasetSummary, MarketDataError> {
        let normalized_symbol = normalize_and_validate_symbol(&key.symbol)?;
        let normalized_key = DatasetKey {
            exchange: key.exchange,
            market_type: key.market_type,
            symbol: normalized_symbol,
            timeframe: key.timeframe,
        };
        self.ensure_write_allowed()?;

        for candle in incoming {
            candle.validate()?;
        }

        let dir = self.dataset_dir(&normalized_key)?;
        ensure_dir_chain_no_links(&self.data_dir, &dir)?;

        let csv_path = dir.join(DATASET_CANDLES_FILE);
        let meta_path = dir.join(DATASET_META_FILE);
        ensure_not_link(&csv_path)?;
        ensure_not_link(&meta_path)?;

        let mut merged: BTreeMap<i64, Candle> = BTreeMap::new();
        if csv_path.exists() {
            for existing in read_candles_csv(&csv_path, None, None)? {
                merged.insert(existing.open_time_ms, existing);
            }
        }
        for candle in incoming {
            merged.insert(candle.open_time_ms, *candle);
        }
        if merged.is_empty() {
            return Err(MarketDataError::EmptyDataset(normalized_key.id()));
        }

        write_file_atomic(&csv_path, "candles", |file| {
            let mut writer = BufWriter::new(file);
            writeln!(writer, "{CSV_HEADER}")?;
            for c in merged.values() {
                writeln!(
                    writer,
                    "{},{},{},{},{},{},{}",
                    c.open_time_ms, c.open, c.high, c.low, c.close, c.volume, c.quote_volume
                )?;
            }
            writer.flush()
        })?;

        let file_size_bytes = fs::metadata(&csv_path)
            .map_err(|e| MarketDataError::Io(e.to_string()))?
            .len();
        let first_open_time_ms = *merged.keys().next().expect("merged non-empty");
        let last_open_time_ms = *merged.keys().next_back().expect("merged non-empty");
        let mut rev_vals = merged.values().rev();
        let last_candle = rev_vals.next();
        let prev_candle = rev_vals.next();
        let (latest_close, prev_close, change_pct) =
            compute_price_snapshot(prev_candle, last_candle);

        let summary = DatasetSummary {
            key: normalized_key,
            candle_count: merged.len(),
            first_open_time_ms,
            last_open_time_ms,
            updated_at_ms: Utc::now().timestamp_millis(),
            file_size_bytes,
            source_endpoint: source_endpoint.to_string(),
            latest_close,
            prev_close,
            change_pct,
        };
        let stored = StoredDatasetMeta {
            schema_version: DATASET_SCHEMA_VERSION,
            summary: summary.clone(),
        };
        let meta_bytes = serde_json::to_vec_pretty(&stored)
            .map_err(|e| MarketDataError::Parse(e.to_string()))?;

        write_file_atomic(&meta_path, "meta", |file| file.write_all(&meta_bytes))?;
        Ok(summary)
    }

    /// Load locally persisted chart drawings from `<dataset_dir>/drawings.json`.
    /// Returns an empty `Vec` if no drawings file exists yet.
    pub fn load_drawings(&self, key: &DatasetKey) -> Result<Vec<ChartDrawing>, MarketDataError> {
        let dir = self.dataset_dir(key)?;
        ensure_no_link_chain(&self.data_dir, &dir)?;
        let path = dir.join(DATASET_DRAWINGS_FILE);
        read_drawings_file(&path)
    }

    /// Persist chart drawings for `key` atomically under `<dataset_dir>/drawings.json`.
    /// Validates every drawing, enforces channel data isolation, and removes the file cleanly
    /// when `drawings` is empty.
    pub fn save_drawings(
        &self,
        key: &DatasetKey,
        drawings: &[ChartDrawing],
    ) -> Result<(), MarketDataError> {
        let dir = self.dataset_dir(key)?;
        self.ensure_write_allowed()?;
        for drawing in drawings {
            drawing.validate()?;
        }
        let path = dir.join(DATASET_DRAWINGS_FILE);
        self.write_or_remove_drawings_file(&dir, &path, "drawings", drawings)
    }

    /// Load symbol-level cross-timeframe synced drawings from
    /// `<data_dir>/market_data/<exchange>/<market_type>/<symbol>/synced_drawings.json`.
    /// Returns an empty `Vec` if no synced drawings file exists yet.
    pub fn load_symbol_synced_drawings(
        &self,
        exchange: ExchangeId,
        market_type: MarketType,
        symbol: &str,
    ) -> Result<Vec<ChartDrawing>, MarketDataError> {
        let dir = self.symbol_dir(exchange, market_type, symbol)?;
        ensure_no_link_chain(&self.data_dir, &dir)?;
        let path = self.symbol_synced_drawings_path(exchange, market_type, symbol)?;
        read_drawings_file(&path)
    }

    /// Persist symbol-level cross-timeframe synced drawings atomically under
    /// `<data_dir>/market_data/<exchange>/<market_type>/<symbol>/synced_drawings.json`.
    /// Validates every drawing, enforces channel data isolation, rejects symlinks/reparse points,
    /// and removes the file cleanly when `drawings` is empty.
    pub fn save_symbol_synced_drawings(
        &self,
        exchange: ExchangeId,
        market_type: MarketType,
        symbol: &str,
        drawings: &[ChartDrawing],
    ) -> Result<(), MarketDataError> {
        let dir = self.symbol_dir(exchange, market_type, symbol)?;
        let path = self.symbol_synced_drawings_path(exchange, market_type, symbol)?;
        self.ensure_write_allowed()?;
        for drawing in drawings {
            drawing.validate()?;
        }
        self.write_or_remove_drawings_file(&dir, &path, "synced_drawings", drawings)
    }

    /// Load all effective drawings for `key`: timeframe-local `drawings.json` merged with
    /// symbol-level `synced_drawings.json` (marking synced drawings `sync_all_timeframes = true`
    /// and deduplicating by `id`, with synced entries taking precedence over stale local copies).
    pub fn load_effective_drawings(
        &self,
        key: &DatasetKey,
    ) -> Result<Vec<ChartDrawing>, MarketDataError> {
        let local = self.load_drawings(key)?;
        let synced_raw =
            self.load_symbol_synced_drawings(key.exchange, key.market_type, &key.symbol)?;

        let mut synced = Vec::with_capacity(synced_raw.len());
        let mut synced_ids = HashSet::with_capacity(synced_raw.len());
        for mut drawing in synced_raw {
            drawing.style_mut().sync_all_timeframes = true;
            if synced_ids.insert(drawing.id().to_string()) {
                synced.push(drawing);
            }
        }

        let mut out = Vec::with_capacity(local.len() + synced.len());
        let mut seen = synced_ids;
        for mut drawing in local {
            if seen.insert(drawing.id().to_string()) {
                drawing.style_mut().sync_all_timeframes = false;
                out.push(drawing);
            }
        }
        out.extend(synced);
        Ok(out)
    }

    /// Split `drawings` by `d.is_synced()` and persist timeframe-local drawings to
    /// `<dataset_dir>/drawings.json` and cross-timeframe synced drawings to
    /// `<symbol_dir>/synced_drawings.json` atomically.
    pub fn save_effective_drawings(
        &self,
        key: &DatasetKey,
        drawings: &[ChartDrawing],
    ) -> Result<(), MarketDataError> {
        let _ = self.dataset_dir(key)?;
        self.ensure_write_allowed()?;
        for drawing in drawings {
            drawing.validate()?;
        }
        let mut local = Vec::new();
        let mut synced = Vec::new();
        for drawing in drawings {
            if drawing.is_synced() {
                synced.push(drawing.clone());
            } else {
                local.push(drawing.clone());
            }
        }
        self.save_drawings(key, &local)?;
        self.save_symbol_synced_drawings(key.exchange, key.market_type, &key.symbol, &synced)
    }

    fn write_or_remove_drawings_file(
        &self,
        dir: &Path,
        path: &Path,
        stem: &str,
        drawings: &[ChartDrawing],
    ) -> Result<(), MarketDataError> {
        if drawings.is_empty() {
            ensure_no_link_chain(&self.data_dir, dir)?;
            ensure_not_link(path)?;
            if path.exists() {
                fs::remove_file(path).map_err(|e| MarketDataError::Io(e.to_string()))?;
            }
            return Ok(());
        }
        ensure_dir_chain_no_links(&self.data_dir, dir)?;
        ensure_not_link(path)?;
        let stored = StoredDrawings {
            schema_version: DRAWINGS_SCHEMA_VERSION,
            drawings: drawings.to_vec(),
        };
        let bytes = serde_json::to_vec_pretty(&stored)
            .map_err(|e| MarketDataError::Parse(e.to_string()))?;
        write_file_atomic(path, stem, |file| file.write_all(&bytes))
    }

    /// Delete the local dataset for `key` (`candles.csv`, `meta.json`, and `drawings.json`),
    /// pruning empty parent directories up to `<data_dir>/market_data/`. Returns `true` if
    /// anything was deleted.
    pub fn delete_dataset(&self, key: &DatasetKey) -> Result<bool, MarketDataError> {
        self.ensure_write_allowed()?;
        let dir = self.dataset_dir(key)?;
        ensure_no_link_chain(&self.data_dir, &dir)?;
        if !dir.exists() {
            return Ok(false);
        }

        let mut removed = false;
        for name in [
            DATASET_META_FILE,
            DATASET_CANDLES_FILE,
            DATASET_DRAWINGS_FILE,
        ] {
            let path = dir.join(name);
            ensure_not_link(&path)?;
            if path.exists() {
                fs::remove_file(&path).map_err(|e| MarketDataError::Io(e.to_string()))?;
                removed = true;
            }
        }

        let root = self.market_data_root();
        let mut cursor = dir.as_path();
        while cursor != root && cursor.starts_with(&root) {
            if fs::remove_dir(cursor).is_err() {
                break;
            }
            let Some(parent) = cursor.parent() else {
                break;
            };
            cursor = parent;
        }
        Ok(removed)
    }

    fn ensure_write_allowed(&self) -> Result<(), MarketDataError> {
        ensure_channel_data_isolation(&self.data_dir, BuildChannel::current())
            .map_err(|e| MarketDataError::ChannelIsolation(e.to_string()))?;
        ensure_not_link(&self.data_dir)?;
        Ok(())
    }
}

fn ensure_not_link(path: &Path) -> Result<(), MarketDataError> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(MarketDataError::UnsafeLink(path.display().to_string()));
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt as _;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    return Err(MarketDataError::UnsafeLink(path.display().to_string()));
                }
            }
            Ok(())
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(MarketDataError::Io(err.to_string())),
    }
}

fn ensure_no_link_chain(root: &Path, target: &Path) -> Result<(), MarketDataError> {
    ensure_not_link(root)?;
    let Ok(rel) = target.strip_prefix(root) else {
        return Err(MarketDataError::UnsafeLink(target.display().to_string()));
    };
    let mut cur = root.to_path_buf();
    for component in rel.components() {
        cur.push(component.as_os_str());
        ensure_not_link(&cur)?;
    }
    Ok(())
}

fn ensure_dir_chain_no_links(root: &Path, target: &Path) -> Result<(), MarketDataError> {
    ensure_not_link(root)?;
    if !root.exists() {
        fs::create_dir_all(root).map_err(|e| MarketDataError::Io(e.to_string()))?;
    }
    ensure_not_link(root)?;
    let Ok(rel) = target.strip_prefix(root) else {
        return Err(MarketDataError::UnsafeLink(target.display().to_string()));
    };
    let mut cur = root.to_path_buf();
    for component in rel.components() {
        cur.push(component.as_os_str());
        ensure_not_link(&cur)?;
        if !cur.exists() {
            fs::create_dir(&cur).map_err(|e| MarketDataError::Io(e.to_string()))?;
        }
        ensure_not_link(&cur)?;
    }
    Ok(())
}

fn read_sorted_dirs(dir: &Path) -> Result<Vec<fs::DirEntry>, MarketDataError> {
    ensure_not_link(dir)?;
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| MarketDataError::Io(e.to_string()))? {
        let entry = entry.map_err(|e| MarketDataError::Io(e.to_string()))?;
        let path = entry.path();
        if ensure_not_link(&path).is_err() {
            continue;
        }
        if fs::symlink_metadata(&path)
            .map(|m| m.is_dir())
            .unwrap_or(false)
        {
            entries.push(entry);
        }
    }
    entries.sort_by_key(|e| e.file_name());
    Ok(entries)
}

fn write_file_atomic<F>(target: &Path, stem: &str, write_fn: F) -> Result<(), MarketDataError>
where
    F: FnOnce(&mut File) -> io::Result<()>,
{
    let parent = target
        .parent()
        .ok_or_else(|| MarketDataError::Io("target path has no parent directory".into()))?;
    ensure_not_link(target)?;
    let temp = parent.join(format!(".{stem}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        write_fn(&mut file)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, target)
    })();
    if let Err(err) = res {
        let _ = fs::remove_file(&temp);
        return Err(MarketDataError::Io(err.to_string()));
    }
    Ok(())
}

fn read_drawings_file(path: &Path) -> Result<Vec<ChartDrawing>, MarketDataError> {
    ensure_not_link(path)?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read(path).map_err(|e| MarketDataError::Io(e.to_string()))?;
    let stored: StoredDrawings = serde_json::from_slice(&raw)
        .map_err(|e| MarketDataError::Parse(format!("corrupt drawings file: {e}")))?;
    if stored.schema_version != DRAWINGS_SCHEMA_VERSION {
        return Err(MarketDataError::Parse(format!(
            "unsupported drawings schema version {}",
            stored.schema_version
        )));
    }
    for drawing in &stored.drawings {
        drawing.validate()?;
    }
    Ok(stored.drawings)
}

fn read_meta_file(path: &Path) -> Result<DatasetSummary, MarketDataError> {
    ensure_not_link(path)?;
    let raw = fs::read(path).map_err(|e| MarketDataError::Io(e.to_string()))?;
    let meta: StoredDatasetMeta = serde_json::from_slice(&raw)
        .map_err(|e| MarketDataError::Parse(format!("corrupt dataset meta: {e}")))?;
    if meta.schema_version != DATASET_SCHEMA_VERSION {
        return Err(MarketDataError::Parse(format!(
            "unsupported dataset schema version {}",
            meta.schema_version
        )));
    }
    Ok(meta.summary)
}

fn compute_price_snapshot(
    prev: Option<&Candle>,
    last: Option<&Candle>,
) -> (Option<f64>, Option<f64>, Option<f64>) {
    let Some(last) = last else {
        return (None, None, None);
    };
    let latest_close = last.close.is_finite().then_some(last.close);
    let prev_close = prev.and_then(|p| p.close.is_finite().then_some(p.close));
    let change_pct = match prev {
        Some(prev) if prev.close > 0.0 && prev.close.is_finite() && last.close.is_finite() => {
            Some((last.close - prev.close) / prev.close * 100.0)
        }
        None if last.open > 0.0 && last.open.is_finite() && last.close.is_finite() => {
            Some((last.close - last.open) / last.open * 100.0)
        }
        _ => None,
    };
    (latest_close, prev_close, change_pct)
}

fn parse_candle_csv_row(trimmed: &str, line_num: usize) -> Result<Candle, MarketDataError> {
    let mut cols = trimmed.split(',');
    let mut next = |name: &str| {
        cols.next().ok_or_else(|| {
            MarketDataError::Parse(format!("missing CSV column {name} at line {line_num}"))
        })
    };
    let open_time_ms: i64 = next("open_time_ms")?
        .parse()
        .map_err(|_| MarketDataError::Parse(format!("bad open_time_ms at line {line_num}")))?;
    let parse_f = |raw: &str, name: &str| {
        raw.parse::<f64>()
            .map_err(|_| MarketDataError::Parse(format!("bad {name} at line {line_num}")))
    };
    let candle = Candle {
        open_time_ms,
        open: parse_f(next("open")?, "open")?,
        high: parse_f(next("high")?, "high")?,
        low: parse_f(next("low")?, "low")?,
        close: parse_f(next("close")?, "close")?,
        volume: parse_f(next("volume")?, "volume")?,
        quote_volume: parse_f(next("quote_volume")?, "quote_volume")?,
    };
    candle.validate()?;
    Ok(candle)
}

fn scan_last_two_candles_from<R: BufRead>(
    mut reader: R,
    skip_first_line: bool,
) -> (Option<Candle>, Option<Candle>) {
    let mut buf = Vec::new();
    let mut skipped = !skip_first_line;
    let mut prev: Option<Candle> = None;
    let mut last: Option<Candle> = None;
    let mut line_idx = 0usize;
    loop {
        buf.clear();
        let Ok(n) = reader.read_until(b'\n', &mut buf) else {
            break;
        };
        if n == 0 {
            break;
        }
        line_idx += 1;
        if !skipped {
            skipped = true;
            continue;
        }
        let Ok(text) = std::str::from_utf8(&buf) else {
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() || trimmed.starts_with("open_time_ms,") {
            continue;
        }
        if let Ok(candle) = parse_candle_csv_row(trimmed, line_idx) {
            prev = last;
            last = Some(candle);
        }
    }
    (prev, last)
}

fn read_last_two_candles(path: &Path) -> Option<(Option<Candle>, Candle)> {
    ensure_not_link(path).ok()?;
    if !path.exists() {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len > TAIL_BACKFILL_BYTES {
        let start = len.saturating_sub(TAIL_BACKFILL_BYTES);
        if file.seek(SeekFrom::Start(start)).is_ok() {
            let (prev, last) = scan_last_two_candles_from(BufReader::new(&file), true);
            if let (Some(p), Some(l)) = (prev, last) {
                return Some((Some(p), l));
            }
        }
        let _ = file.seek(SeekFrom::Start(0));
    }
    let (prev, last) = scan_last_two_candles_from(BufReader::new(&file), false);
    last.map(|l| (prev, l))
}

fn read_candles_csv(
    path: &Path,
    start_ms: Option<i64>,
    end_ms: Option<i64>,
) -> Result<Vec<Candle>, MarketDataError> {
    let file = File::open(path).map_err(|e| MarketDataError::Io(e.to_string()))?;
    let reader = BufReader::new(file);
    let mut candles = Vec::new();
    for (idx, line) in reader.lines().enumerate() {
        let line = line.map_err(|e| MarketDataError::Io(e.to_string()))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if idx == 0 && trimmed.starts_with("open_time_ms,") {
            continue;
        }
        let first_col = trimmed.split(',').next().ok_or_else(|| {
            MarketDataError::Parse(format!(
                "missing CSV column open_time_ms at line {}",
                idx + 1
            ))
        })?;
        let open_time_ms: i64 = first_col
            .parse()
            .map_err(|_| MarketDataError::Parse(format!("bad open_time_ms at line {}", idx + 1)))?;
        if start_ms.is_some_and(|s| open_time_ms < s) {
            continue;
        }
        if end_ms.is_some_and(|e| open_time_ms > e) {
            break;
        }
        candles.push(parse_candle_csv_row(trimmed, idx + 1)?);
    }
    Ok(candles)
}
