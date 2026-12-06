//! Default BTC training data (`S-48`): one job prepares `BINANCE:BTC/USDT` (primary, from its
//! 2017-08-17 listing) and `OKX:BTC/USDT` (cross-check) for `1d`, `4h` and `1h`. Every
//! (instrument, timeframe) batch publishes atomically as its own `dataset_version`; a failed or
//! cancelled batch rolls back alone, already published batches stay, and a retry resumes from
//! each batch's watermark (`sync_checkpoint`). No placeholder bar is ever produced.

use super::*;
use chrono::{Datelike, TimeZone};
use delta_core::{quality_kind_impact, QualityImpact, Timeframe};
use delta_data::{CandidatePoolQuery, CandidateQualityFilter, TrainingBarPortQuery};
use std::collections::BTreeSet;

pub const DEFAULT_TRAINING_INSTRUMENT: &str = "BINANCE:BTC/USDT";
pub const CROSSCHECK_TRAINING_INSTRUMENT: &str = "OKX:BTC/USDT";
/// Binance BTCUSDT first kline, measured 2026-11-14 against `data-api.binance.vision`.
pub const BINANCE_BTC_LISTING_MS: i64 = 1_502_942_400_000;
/// Bars re-read below each watermark so late revisions are noticed (`S-09`).
const OVERLAP_BARS: i64 = 3;
/// Bounded concurrency for immutable Binance monthly archive downloads (Issue #30).
const ARCHIVE_DOWNLOAD_CONCURRENCY: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrepareTrainingDataRequest {
    pub instruments: Vec<String>,
    pub timeframes: Vec<Timeframe>,
    /// Earliest date to prepare; `None` = full available history.
    pub from: Option<NaiveDate>,
    /// Provider base-URL overrides (`binance`, `binance_archive`, `okx`) for fixtures.
    pub base_urls: BTreeMap<String, String>,
}

impl Default for PrepareTrainingDataRequest {
    fn default() -> Self {
        Self {
            instruments: vec![
                DEFAULT_TRAINING_INSTRUMENT.to_string(),
                CROSSCHECK_TRAINING_INSTRUMENT.to_string(),
            ],
            timeframes: Timeframe::ALL.to_vec(),
            from: None,
            base_urls: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingDataBatchDto {
    pub instrument_id: String,
    pub timeframe: Timeframe,
    /// `published`, `up_to_date`, `failed` or `cancelled`.
    pub status: String,
    pub dataset_version: Option<i64>,
    pub bars_committed: usize,
    pub first_open_at: Option<DateTime<Utc>>,
    pub last_close_at: Option<DateTime<Utc>>,
    pub archive_months: usize,
    pub rest_pages: usize,
    pub intraday_gaps: usize,
    pub quality_issues: usize,
    pub cross_source_compared: usize,
    pub cross_source_deviations: usize,
    pub max_cross_source_deviation_bps: Option<String>,
    pub elapsed_ms: u128,
    pub error: Option<ErrorEnvelope>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrepareTrainingDataSummaryDto {
    pub batches: Vec<TrainingDataBatchDto>,
    pub published_versions: Vec<i64>,
    pub failed: usize,
    pub elapsed_ms: u128,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingDataTimeframeStatusDto {
    pub timeframe: Timeframe,
    pub bar_count: usize,
    pub first_open_at: Option<DateTime<Utc>>,
    pub last_close_at: Option<DateTime<Utc>>,
    /// The last finalized bar is more than one period behind the current time.
    pub stale: bool,
    pub candidate_ready: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingDataStatusDto {
    pub instrument_id: String,
    pub dataset_version: Option<i64>,
    pub timeframes: Vec<TrainingDataTimeframeStatusDto>,
    /// No startable daily window for the default instrument: prepare automatically.
    pub needs_preparation: bool,
    /// Data exists but is behind: update in the background without blocking new runs.
    pub needs_update: bool,
}

/// Raw provider payload kept in memory during the fetch phase and stored at commit.
enum RawTrainingPayload {
    Bytes {
        provider: &'static str,
        content_type: &'static str,
        body: Vec<u8>,
    },
    Text {
        provider: &'static str,
        content_type: &'static str,
        body: String,
    },
}

/// Everything one batch fetched from the network, before any library write.
struct FetchedTrainingBatch {
    provider: &'static str,
    fetch_from: DateTime<Utc>,
    had_watermark: bool,
    checkpoint: SyncCheckpointRecord,
    bars: Vec<BarRecord>,
    raw_payloads: Vec<RawTrainingPayload>,
}

fn batch_error(code: &str, error: impl std::fmt::Display, retryable: bool) -> ErrorEnvelope {
    ErrorEnvelope::new(code, error.to_string(), retryable)
}

fn provider_error(error: delta_data::ProviderError) -> ErrorEnvelope {
    let retryable = !matches!(
        error,
        delta_data::ProviderError::ChecksumMismatch { .. }
            | delta_data::ProviderError::ForbiddenEndpoint(_)
    );
    let code = match &error {
        delta_data::ProviderError::Http { provider, .. } if provider == "sync-control" => {
            "sync_cancelled"
        }
        delta_data::ProviderError::RateLimited { .. } => "rate_limited",
        delta_data::ProviderError::ChecksumMismatch { .. } => "archive_checksum_mismatch",
        delta_data::ProviderError::Http { .. } => "network_unavailable",
        _ => "provider_failed",
    };
    ErrorEnvelope::new(code, error.to_string(), retryable)
}

fn month_start(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap()
}

fn at_midnight(date: NaiveDate) -> DateTime<Utc> {
    Utc.from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
}

fn stage_label(tf: Timeframe) -> &'static str {
    match tf {
        Timeframe::D1 => "日线 (1d)",
        Timeframe::H4 => "4小时 (4h)",
        Timeframe::H1 => "1小时 (1h)",
    }
}

fn timeframe_zh(tf: Timeframe) -> &'static str {
    match tf {
        Timeframe::D1 => "日线",
        Timeframe::H4 => "4小时",
        Timeframe::H1 => "1小时",
    }
}

fn source_label_for_instruments(instruments: &[String]) -> String {
    let has_binance = instruments.iter().any(|id| id.starts_with("BINANCE:"));
    let has_okx = instruments.iter().any(|id| id.starts_with("OKX:"));
    match (has_binance, has_okx) {
        (true, true) => "Binance 公开历史行情 + OKX 交叉核验".into(),
        (true, false) => "Binance 公开历史行情".into(),
        (false, true) => "OKX 公开历史行情".into(),
        (false, false) => instruments.join(" + "),
    }
}

fn provider_active_name(provider: &str) -> &'static str {
    match provider {
        "okx" => "OKX",
        _ => "Binance",
    }
}

fn provider_zh_name(provider: &str) -> &'static str {
    match provider {
        "okx" => "欧易",
        _ => "币安",
    }
}

fn display_pair(instrument_id: &str) -> &str {
    instrument_id
        .split_once(':')
        .map(|(_, pair)| pair)
        .unwrap_or(instrument_id)
}

fn batch_weight(instrument_id: &str, timeframe: Timeframe) -> u64 {
    let is_okx = instrument_id.starts_with("OKX:");
    match (timeframe, is_okx) {
        (Timeframe::D1, false) => 6,
        (Timeframe::D1, true) => 4,
        (Timeframe::H4, false) => 10,
        (Timeframe::H4, true) => 15,
        (Timeframe::H1, false) => 15,
        (Timeframe::H1, true) => 50,
    }
}

struct StageAccum {
    timeframe: Timeframe,
    total_batches: usize,
    done_batches: usize,
    failed_batches: usize,
    up_to_date_batches: usize,
    primary_bars_committed: Option<usize>,
}

/// In-memory progress reporter for `prepare_training_data` (zero SQLite lock contention).
struct PrepareProgressTracker {
    sink: Option<Arc<Mutex<JobProgressDto>>>,
    state: JobProgressDto,
    stage_accum: Vec<StageAccum>,
    total_weight: u64,
    completed_weight: u64,
    current_batch_weight: u64,
    committed_bars: usize,
    max_percent: u8,
}

impl PrepareProgressTracker {
    fn new(
        sink: Option<Arc<Mutex<JobProgressDto>>>,
        order: &[(String, Timeframe)],
        instruments: &[String],
        initial_ready: &HashMap<Timeframe, (usize, bool)>,
    ) -> Self {
        let source_label = source_label_for_instruments(instruments);
        let mut stages = Vec::new();
        let mut stage_accum = Vec::new();
        for tf in Timeframe::ALL {
            let tf_batches = order.iter().filter(|(_, t)| *t == tf).count();
            if tf_batches == 0 {
                continue;
            }
            let (existing_bars, already_ready) =
                initial_ready.get(&tf).copied().unwrap_or((0, false));
            stages.push(JobStageProgressDto {
                key: tf.as_str().to_string(),
                label: stage_label(tf).to_string(),
                source_label: source_label.clone(),
                active_source: String::new(),
                status: "pending".to_string(),
                completed_units: 0,
                total_units: None,
                bars_fetched: existing_bars,
                ready_to_train: already_ready,
            });
            stage_accum.push(StageAccum {
                timeframe: tf,
                total_batches: tf_batches,
                done_batches: 0,
                failed_batches: 0,
                up_to_date_batches: 0,
                primary_bars_committed: already_ready.then_some(existing_bars),
            });
        }
        let total_weight: u64 = order.iter().map(|(id, tf)| batch_weight(id, *tf)).sum();
        let state = JobProgressDto {
            phase: "初始化训练数据准备".into(),
            records_prepared: 0,
            records_published: 0,
            detail: format!("正在检查历史数据覆盖（{source_label}）…"),
            current_step: 0,
            total_steps: order.len(),
            percent: Some(0),
            stages,
        };
        let tracker = Self {
            sink,
            state,
            stage_accum,
            total_weight,
            completed_weight: 0,
            current_batch_weight: 0,
            committed_bars: 0,
            max_percent: 0,
        };
        tracker.flush();
        tracker
    }

    fn stage_index(&self, tf: Timeframe) -> Option<usize> {
        self.stage_accum.iter().position(|s| s.timeframe == tf)
    }

    fn update_percent(&mut self, batch_fraction: f64) {
        if self.total_weight == 0 {
            self.state.percent = None;
            return;
        }
        let f = batch_fraction.clamp(0.0, 1.0);
        let weighted = (self.completed_weight as f64) + (self.current_batch_weight as f64) * f;
        let raw = ((weighted / self.total_weight as f64) * 100.0).floor() as u8;
        let clamped = raw.min(99).max(self.max_percent);
        self.max_percent = clamped;
        self.state.percent = Some(clamped);
    }

    fn flush(&self) {
        if let Some(sink) = &self.sink {
            let mut guard = sink.lock().unwrap_or_else(|e| e.into_inner());
            *guard = self.state.clone();
        }
    }

    fn start_batch(&mut self, index: usize, instrument_id: &str, tf: Timeframe) {
        let provider = if instrument_id.starts_with("OKX:") {
            "okx"
        } else {
            "binance"
        };
        self.current_batch_weight = batch_weight(instrument_id, tf);
        self.state.current_step = index + 1;
        self.state.phase = format!(
            "准备训练数据 {}/{} · {} · {}",
            index + 1,
            self.state.total_steps,
            stage_label(tf),
            provider_active_name(provider)
        );
        self.state.detail = format!(
            "正在检查{} {} {} 历史数据水位线…",
            provider_zh_name(provider),
            display_pair(instrument_id),
            timeframe_zh(tf)
        );
        self.state.records_prepared = self.committed_bars;
        self.state.records_published = self.committed_bars;
        if let Some(idx) = self.stage_index(tf) {
            let stage = &mut self.state.stages[idx];
            stage.status = "running".into();
            stage.active_source = provider_active_name(provider).into();
            stage.completed_units = 0;
            stage.total_units = None;
        }
        self.update_percent(0.0);
        self.flush();
    }

    #[allow(clippy::too_many_arguments)]
    fn update_fetch_substep(
        &mut self,
        tf: Timeframe,
        provider: &str,
        detail: String,
        completed_units: usize,
        total_units: Option<usize>,
        batch_bars_fetched: usize,
        batch_fraction: f64,
    ) {
        self.state.detail = detail;
        self.state.records_prepared = self.committed_bars + batch_bars_fetched;
        self.state.records_published = self.committed_bars;
        if let Some(idx) = self.stage_index(tf) {
            let keep_primary_bars =
                provider == "okx" && self.stage_accum[idx].primary_bars_committed.is_some();
            let stage = &mut self.state.stages[idx];
            stage.status = "running".into();
            stage.active_source = provider_active_name(provider).into();
            stage.completed_units = completed_units;
            stage.total_units = total_units;
            if !keep_primary_bars {
                stage.bars_fetched = batch_bars_fetched;
            }
        }
        self.update_percent(batch_fraction.clamp(0.0, 0.92));
        self.flush();
    }

    fn start_commit(
        &mut self,
        instrument_id: &str,
        tf: Timeframe,
        provider: &str,
        batch_bars: usize,
    ) {
        let pair = display_pair(instrument_id);
        let tf_zh = timeframe_zh(tf);
        self.state.detail = if provider == "okx" {
            format!("正在交叉核验并写入本地数据库：欧易 {pair} {tf_zh}（{batch_bars} 根）…")
        } else {
            format!("正在校验并写入本地数据库：币安 {pair} {tf_zh}（{batch_bars} 根）…")
        };
        self.state.records_prepared = self.committed_bars + batch_bars;
        self.state.records_published = self.committed_bars;
        self.update_percent(0.95);
        self.flush();
    }

    fn finish_batch(
        &mut self,
        instrument_id: &str,
        tf: Timeframe,
        status: &str,
        bars_committed: usize,
    ) {
        let is_primary = !instrument_id.starts_with("OKX:");
        let provider = if is_primary { "binance" } else { "okx" };
        self.completed_weight += self.current_batch_weight;
        self.current_batch_weight = 0;
        if status == "published" {
            self.committed_bars += bars_committed;
        }
        self.state.records_prepared = self.committed_bars;
        self.state.records_published = self.committed_bars;
        if let Some(idx) = self.stage_index(tf) {
            let accum = &mut self.stage_accum[idx];
            let stage = &mut self.state.stages[idx];
            accum.done_batches += 1;
            match status {
                "published" => {
                    if is_primary || accum.total_batches == 1 {
                        stage.ready_to_train = true;
                        stage.bars_fetched = stage.bars_fetched.max(bars_committed);
                        accum.primary_bars_committed = Some(stage.bars_fetched);
                        self.state.detail = format!(
                            "{} 主源已入库（{} 根），现在即可开始 {} 训练",
                            stage_label(tf),
                            bars_committed,
                            tf.as_str()
                        );
                    } else {
                        self.state.detail = format!(
                            "{} 欧易交叉核验已完成（{} 根）",
                            stage_label(tf),
                            bars_committed
                        );
                    }
                }
                "up_to_date" => {
                    accum.up_to_date_batches += 1;
                    if is_primary || accum.total_batches == 1 {
                        stage.ready_to_train = true;
                        accum.primary_bars_committed = Some(stage.bars_fetched);
                    }
                    self.state.detail = format!(
                        "{} {} 已是最新，无需重复下载",
                        stage_label(tf),
                        provider_zh_name(provider)
                    );
                }
                "failed" => {
                    accum.failed_batches += 1;
                    stage.status = "failed".into();
                    self.state.detail = format!(
                        "{} {} 批次失败，已保留已完成批次",
                        stage_label(tf),
                        provider_zh_name(provider)
                    );
                }
                _ => {}
            }
            if accum.done_batches >= accum.total_batches {
                stage.active_source.clear();
                if accum.failed_batches > 0 {
                    stage.status = "failed".into();
                } else if accum.up_to_date_batches == accum.total_batches {
                    stage.status = "up_to_date".into();
                } else {
                    stage.status = "done".into();
                    if let Some(total) = stage.total_units {
                        stage.completed_units = total;
                    }
                }
            }
        }
        self.update_percent(0.0);
        self.flush();
    }

    fn mark_cancelled(&mut self, current_tf: Option<Timeframe>, timed_out: bool) {
        for stage in &mut self.state.stages {
            if stage.status == "running"
                || (current_tf.is_some_and(|tf| stage.key == tf.as_str())
                    && stage.status == "pending")
            {
                stage.status = "cancelled".into();
                stage.active_source.clear();
            }
        }
        self.state.phase = if timed_out {
            "训练数据准备超时"
        } else {
            "训练数据准备已中止"
        }
        .into();
        self.state.detail = if timed_out {
            "准备任务已超过时间上限，已完成的批次已保留，可重试继续"
        } else {
            "已取消训练数据准备，已完成的批次已保留，下次将从水位线续传"
        }
        .into();
        self.state.records_prepared = self.committed_bars;
        self.state.records_published = self.committed_bars;
        self.state.percent = Some(self.max_percent.min(99));
        self.flush();
    }

    fn finish_all(&mut self, failed: usize, published_versions: usize) {
        self.state.records_prepared = self.committed_bars;
        self.state.records_published = self.committed_bars;
        if failed == 0 {
            self.state.phase = "训练数据已就绪".into();
            self.state.detail = if published_versions == 0 {
                "比特币历史训练数据已是最新，可直接开始练习".into()
            } else {
                format!(
                    "全部训练数据已准备完成（本次入库 {} 根，共发布 {} 批）",
                    self.committed_bars, published_versions
                )
            };
            // Cap at 99 here; `JobController` promotes `percent` to 100 atomically with `JobState::Succeeded`.
            self.max_percent = self.max_percent.max(99);
            self.state.percent = Some(99);
        } else {
            self.state.phase = format!("{failed} 批未完成，可重试");
            self.state.detail = format!(
                "有 {failed} 个数据批次未完成（已发布 {published_versions} 批保留），点击重试将从断点续传"
            );
            self.state.percent = Some(self.max_percent.min(99));
        }
        self.flush();
    }
}

type ArchiveFetchTaskOutput = (
    usize,
    NaiveDate,
    Result<(Vec<BarRecord>, Vec<u8>, String), delta_data::ProviderError>,
);

enum ArchiveMonthResult {
    Found {
        page: Vec<BarRecord>,
        bytes: Vec<u8>,
        checksum: String,
    },
    NotFound404,
    Err(delta_data::ProviderError),
}

impl AppService {
    /// Start the preparation job (`S-48`): low priority, cancellable, timed out, with progress.
    pub fn start_prepare_training_data(
        &self,
        request: PrepareTrainingDataRequest,
        timeout: Duration,
    ) -> JobId {
        let paths = self.paths.clone();
        let lease = self._lock.clone();
        self.jobs.spawn_controlled_job(
            "prepare_training_data",
            timeout,
            move |cancel, state, deadline, progress| {
                let mut worker = AppService::open_with_lease(paths, "USD", "USD", "UTC", lease)?;
                worker.sync_control = Some((cancel, deadline, state, progress));
                let summary = worker.prepare_training_data(&request)?;
                if summary.failed > 0 {
                    let first = summary
                        .batches
                        .iter()
                        .find_map(|b| b.error.clone())
                        .unwrap_or_else(|| {
                            ErrorEnvelope::new("training_data_failed", "batch failed", true)
                        });
                    return Err(ErrorEnvelope::new(
                        first.code,
                        format!(
                            "{} 批未完成（已发布 {} 批保留）：{}",
                            summary.failed,
                            summary.published_versions.len(),
                            first.message
                        ),
                        first.retryable,
                    ));
                }
                Ok(())
            },
        )
    }

    fn is_sync_timed_out(&self) -> bool {
        self.sync_control
            .as_ref()
            .is_some_and(|(_, deadline, _, _)| Instant::now() >= *deadline)
    }

    fn existing_timeframe_readiness(
        &self,
        instruments: &[String],
    ) -> HashMap<Timeframe, (usize, bool)> {
        let mut out = HashMap::new();
        let primary_id = instruments
            .iter()
            .find(|id| id.starts_with("BINANCE:"))
            .or_else(|| instruments.first())
            .map(String::as_str);
        let Some(primary_id) = primary_id else {
            return out;
        };
        let version: Option<i64> = self
            .store
            .conn()
            .query_row(
                "SELECT MAX(version_num) FROM dataset_publication",
                [],
                |r| r.get(0),
            )
            .ok()
            .flatten();
        let Some(v) = version else {
            return out;
        };
        for tf in Timeframe::ALL {
            if let Ok((count, _, _)) = self.store.training_bar_coverage(primary_id, tf.as_str(), v)
            {
                let bars = usize::try_from(count).unwrap_or(0);
                out.insert(tf, (bars, bars >= 430));
            }
        }
        out
    }

    /// Prepare every requested (instrument, timeframe) batch in dependency order: primary
    /// before cross-check, daily first so a default run can start as early as possible.
    pub fn prepare_training_data(
        &mut self,
        request: &PrepareTrainingDataRequest,
    ) -> Result<PrepareTrainingDataSummaryDto, ErrorEnvelope> {
        let started = Instant::now();
        for base in request.base_urls.values() {
            delta_data::validate_provider_base_url(base)
                .map_err(|e| ErrorEnvelope::new("sync_failed", e.to_string(), false))?;
        }
        for name in ["binance", "binance_archive", "okx"] {
            if !request.base_urls.contains_key(name) {
                if let Ok(env_base) =
                    std::env::var(format!("DELTA_{}_BASE_URL", name.to_ascii_uppercase()))
                {
                    delta_data::validate_provider_base_url(&env_base)
                        .map_err(|e| ErrorEnvelope::new("sync_failed", e.to_string(), false))?;
                }
            }
        }
        let registry = self
            .store
            .load_instrument_registry()
            .map_err(sync_error_local)?;
        for id in &request.instruments {
            let inst = registry
                .instruments
                .get(id)
                .ok_or_else(|| ErrorEnvelope::new("unknown_instrument", id.clone(), false))?;
            if !matches!(inst.venue.as_str(), "BINANCE" | "OKX") {
                return Err(ErrorEnvelope::new(
                    "unsupported_training_source",
                    format!("{id}: training data preparation covers Binance/OKX crypto spot"),
                    false,
                ));
            }
        }
        let mut order: Vec<(String, Timeframe)> = Vec::new();
        for tf in Timeframe::ALL {
            if !request.timeframes.contains(&tf) {
                continue;
            }
            let mut ids = request.instruments.clone();
            ids.sort_by_key(|id| (!id.starts_with("BINANCE:"), id.clone()));
            for id in ids {
                order.push((id, tf));
            }
        }
        let client = build_http_client(20000).map_err(sync_error_local)?;
        let mut summary = PrepareTrainingDataSummaryDto {
            batches: Vec::new(),
            published_versions: Vec::new(),
            failed: 0,
            elapsed_ms: 0,
        };
        let progress_sink = self
            .sync_control
            .as_ref()
            .map(|(_, _, _, progress)| Arc::clone(progress));
        let initial_ready = self.existing_timeframe_readiness(&request.instruments);
        let mut tracker = PrepareProgressTracker::new(
            progress_sink,
            &order,
            &request.instruments,
            &initial_ready,
        );

        for (index, (id, tf)) in order.into_iter().enumerate() {
            if let Err(error) = self.check_sync_control() {
                tracker.mark_cancelled(Some(tf), self.is_sync_timed_out());
                return Err(error);
            }
            let at = Instant::now();
            tracker.start_batch(index, &id, tf);
            let mut batch = TrainingDataBatchDto {
                instrument_id: id.clone(),
                timeframe: tf,
                status: "failed".into(),
                dataset_version: None,
                bars_committed: 0,
                first_open_at: None,
                last_close_at: None,
                archive_months: 0,
                rest_pages: 0,
                intraday_gaps: 0,
                quality_issues: 0,
                cross_source_compared: 0,
                cross_source_deviations: 0,
                max_cross_source_deviation_bps: None,
                elapsed_ms: 0,
                error: None,
            };
            match self.prepare_one_batch(
                &client,
                request,
                &registry,
                &id,
                tf,
                &mut batch,
                &mut tracker,
            ) {
                Ok(()) => {
                    if let Some(v) = batch.dataset_version {
                        summary.published_versions.push(v);
                    }
                    tracker.finish_batch(&id, tf, &batch.status, batch.bars_committed);
                }
                Err(error) => {
                    let cancelled =
                        matches!(error.code.as_str(), "sync_cancelled" | "sync_timed_out")
                            || self.check_sync_control().is_err();
                    if cancelled {
                        let timed_out = error.code == "sync_timed_out" || self.is_sync_timed_out();
                        tracker.mark_cancelled(Some(tf), timed_out);
                        return Err(error);
                    }
                    batch.status = "failed".into();
                    batch.dataset_version = None;
                    batch.bars_committed = 0;
                    batch.error = Some(error);
                    summary.failed += 1;
                    tracker.finish_batch(&id, tf, "failed", 0);
                }
            }
            batch.elapsed_ms = at.elapsed().as_millis();
            summary.batches.push(batch);
        }
        summary.elapsed_ms = started.elapsed().as_millis();
        tracker.finish_all(summary.failed, summary.published_versions.len());
        Ok(summary)
    }

    /// One atomic batch. The network fetch runs first without touching the library, so the
    /// write lock is held only for the short commit (dataset version, raw payloads, bars,
    /// quality and publication) inside one savepoint. Holding it across minutes of downloads
    /// made every other write (start a run, advance a bar, transfer) fail with
    /// `database is locked` while preparation ran.
    #[allow(clippy::too_many_arguments)]
    fn prepare_one_batch(
        &mut self,
        client: &reqwest::Client,
        request: &PrepareTrainingDataRequest,
        registry: &delta_data::InstrumentRegistry,
        instrument_id: &str,
        timeframe: Timeframe,
        batch: &mut TrainingDataBatchDto,
        tracker: &mut PrepareProgressTracker,
    ) -> Result<(), ErrorEnvelope> {
        let Some(fetched) = self.fetch_training_batch(
            client,
            request,
            registry,
            instrument_id,
            timeframe,
            batch,
            tracker,
        )?
        else {
            batch.status = "up_to_date".into();
            return Ok(());
        };
        tracker.start_commit(
            instrument_id,
            timeframe,
            fetched.provider,
            fetched.bars.len(),
        );
        self.store
            .conn()
            .execute_batch("SAVEPOINT training_batch")
            .map_err(|e| batch_error("sync_begin", e, false))?;
        let mut result =
            self.commit_training_batch(fetched, registry, instrument_id, timeframe, batch);
        // Cancellation and publication share the job-state lock, exactly like `market_sync`.
        let state = self
            .sync_control
            .as_ref()
            .map(|(_, _, state, _)| Arc::clone(state));
        let _guard = state
            .as_ref()
            .map(|state| state.lock().unwrap_or_else(|e| e.into_inner()));
        if result.is_ok() {
            if let Err(error) = self.check_sync_control() {
                result = Err(error);
            }
        }
        let keep = matches!(result, Ok(true));
        let sql = if keep {
            "RELEASE training_batch"
        } else {
            "ROLLBACK TO training_batch; RELEASE training_batch"
        };
        self.store
            .conn()
            .execute_batch(sql)
            .map_err(|e| batch_error("sync_finish", e, false))?;
        result.map(|_| ())
    }

    /// Bounded concurrent download of immutable Binance monthly archives (Issue #30).
    /// Preserves exact chronological ordering, SHA-256 verification, 404 stop semantics,
    /// and 20 ms cancellation responsiveness.
    #[allow(clippy::too_many_arguments)]
    fn fetch_binance_archives_concurrent(
        &self,
        client: &reqwest::Client,
        provider: &BinanceSpotProvider,
        instrument_id: &str,
        symbol: &str,
        months: &[NaiveDate],
        listing_month: NaiveDate,
        fetch_from: DateTime<Utc>,
        version: i64,
        timeframe: Timeframe,
        batch: &mut TrainingDataBatchDto,
        bars: &mut Vec<BarRecord>,
        raw_payloads: &mut Vec<RawTrainingPayload>,
        rest_start: &mut DateTime<Utc>,
        tracker: &mut PrepareProgressTracker,
    ) -> Result<(), ErrorEnvelope> {
        if months.is_empty() {
            return Ok(());
        }
        let Some(runtime) = self.runtime.as_ref() else {
            return Err(ErrorEnvelope::new(
                "network_unavailable",
                "async runtime unavailable in read-only snapshot",
                false,
            ));
        };
        let cancel_and_deadline = self
            .sync_control
            .as_ref()
            .map(|(cancel, deadline, _, _)| (Arc::clone(cancel), *deadline));
        let total_months = months.len();
        let pair = display_pair(instrument_id).to_string();
        let tf_zh = timeframe_zh(timeframe);
        tracker.update_fetch_substep(
            timeframe,
            "binance",
            format!("正在下载币安 {pair} {tf_zh}历史归档 (0/{total_months} 月)…"),
            0,
            Some(total_months),
            0,
            0.0,
        );

        let outcomes = runtime.block_on(async {
            let mut outcomes: Vec<Option<ArchiveMonthResult>> =
                (0..total_months).map(|_| None).collect();
            let mut next_idx: usize = 0;
            let mut completed_count: usize = 0;
            let mut live_bars: usize = 0;
            let mut first_stop_404: Option<usize> = None;
            let mut first_err_idx: Option<usize> = None;
            let mut join_set: tokio::task::JoinSet<ArchiveFetchTaskOutput> =
                tokio::task::JoinSet::new();

            let spawn_one = |set: &mut tokio::task::JoinSet<_>, idx: usize| {
                let m = months[idx];
                let p_c = provider.clone();
                let client_c = client.clone();
                let inst_c = instrument_id.to_string();
                let sym_c = symbol.to_string();
                set.spawn(async move {
                    let res = p_c
                        .fetch_monthly_archive_tf(&client_c, &inst_c, &sym_c, m, version, timeframe)
                        .await;
                    (idx, m, res)
                });
            };

            while next_idx < total_months && join_set.len() < ARCHIVE_DOWNLOAD_CONCURRENCY {
                if let Some((ref cancel, deadline)) = cancel_and_deadline {
                    if cancel.load(Ordering::SeqCst) || Instant::now() >= deadline {
                        let timed_out = Instant::now() >= deadline;
                        join_set.abort_all();
                        return Err(ErrorEnvelope::new(
                            if timed_out {
                                "sync_timed_out"
                            } else {
                                "sync_cancelled"
                            },
                            "sync cancelled before publication; no version committed",
                            true,
                        ));
                    }
                }
                spawn_one(&mut join_set, next_idx);
                next_idx += 1;
            }

            while !join_set.is_empty() {
                if let Some((ref cancel, deadline)) = cancel_and_deadline {
                    if cancel.load(Ordering::SeqCst) || Instant::now() >= deadline {
                        let timed_out = Instant::now() >= deadline;
                        join_set.abort_all();
                        return Err(ErrorEnvelope::new(
                            if timed_out {
                                "sync_timed_out"
                            } else {
                                "sync_cancelled"
                            },
                            "sync cancelled before publication; no version committed",
                            true,
                        ));
                    }
                }
                let next_done = tokio::select! {
                    res = join_set.join_next() => res,
                    _ = tokio::time::sleep(Duration::from_millis(20)) => continue,
                };
                let Some(joined) = next_done else {
                    break;
                };
                let (idx, m, res) = match joined {
                    Ok(tuple) => tuple,
                    Err(join_err) => {
                        join_set.abort_all();
                        return Err(ErrorEnvelope::new(
                            "provider_failed",
                            format!("archive download task failed: {join_err}"),
                            true,
                        ));
                    }
                };
                completed_count += 1;
                match res {
                    Ok((page, bytes, checksum)) => {
                        live_bars += page.len();
                        outcomes[idx] = Some(ArchiveMonthResult::Found {
                            page,
                            bytes,
                            checksum,
                        });
                        let frac = (completed_count as f64 / total_months as f64) * 0.85;
                        tracker.update_fetch_substep(
                            timeframe,
                            "binance",
                            format!(
                                "正在下载币安 {pair} {tf_zh}历史归档 ({}/{} 月 · {})",
                                completed_count.min(total_months),
                                total_months,
                                m.format("%Y-%m")
                            ),
                            completed_count.min(total_months),
                            Some(total_months),
                            live_bars,
                            frac,
                        );
                    }
                    Err(delta_data::ProviderError::Http {
                        status: Some(404), ..
                    }) => {
                        outcomes[idx] = Some(ArchiveMonthResult::NotFound404);
                        if m >= listing_month {
                            first_stop_404 = Some(first_stop_404.map_or(idx, |prev| prev.min(idx)));
                            next_idx = total_months;
                        }
                    }
                    Err(err) => {
                        outcomes[idx] = Some(ArchiveMonthResult::Err(err));
                        first_err_idx = Some(first_err_idx.map_or(idx, |prev| prev.min(idx)));
                        next_idx = total_months;
                    }
                }

                let early_limit = match (first_stop_404, first_err_idx) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };
                if let Some(limit) = early_limit {
                    if (0..limit).all(|i| outcomes[i].is_some()) {
                        join_set.abort_all();
                        break;
                    }
                } else if next_idx < total_months && join_set.len() < ARCHIVE_DOWNLOAD_CONCURRENCY {
                    spawn_one(&mut join_set, next_idx);
                    next_idx += 1;
                }
            }
            Ok(outcomes)
        })?;

        for (idx, outcome) in outcomes.into_iter().enumerate() {
            let month = months[idx];
            let next_month = month.checked_add_months(chrono::Months::new(1)).unwrap();
            match outcome {
                Some(ArchiveMonthResult::Found {
                    page,
                    bytes,
                    checksum,
                }) => {
                    raw_payloads.push(RawTrainingPayload::Bytes {
                        provider: "binance-archive",
                        content_type: "application/zip",
                        body: bytes,
                    });
                    raw_payloads.push(RawTrainingPayload::Text {
                        provider: "binance-archive",
                        content_type: "text/plain",
                        body: checksum,
                    });
                    bars.extend(page);
                    batch.archive_months += 1;
                    *rest_start = at_midnight(next_month).max(fetch_from);
                }
                Some(ArchiveMonthResult::NotFound404) => {
                    // Pre-listing months return 404 before archives begin; advance to next month
                    // instead of falling back to slow REST pagination across the whole history.
                    if bars.is_empty() && month < listing_month {
                        *rest_start = at_midnight(next_month).max(fetch_from);
                        continue;
                    }
                    // Not (yet) published: the REST mirror covers the rest.
                    break;
                }
                Some(ArchiveMonthResult::Err(error)) => return Err(provider_error(error)),
                None => break,
            }
        }
        Ok(())
    }

    /// Fetch phase (no library writes): `Ok(None)` when the batch is already up to date.
    #[allow(clippy::too_many_arguments)]
    fn fetch_training_batch(
        &self,
        client: &reqwest::Client,
        request: &PrepareTrainingDataRequest,
        registry: &delta_data::InstrumentRegistry,
        instrument_id: &str,
        timeframe: Timeframe,
        batch: &mut TrainingDataBatchDto,
        tracker: &mut PrepareProgressTracker,
    ) -> Result<Option<FetchedTrainingBatch>, ErrorEnvelope> {
        let inst = &registry.instruments[instrument_id];
        let provider = if inst.venue == "OKX" {
            "okx"
        } else {
            "binance"
        };
        let resource = format!("{instrument_id}:{timeframe}:raw");
        let checkpoint = self
            .store
            .get_sync_checkpoint(provider, "bars", &resource)
            .map_err(sync_error_local)?;
        let watermark = checkpoint.as_ref().and_then(|cp| {
            DateTime::parse_from_rfc3339(&cp.cursor)
                .map(|d| d.with_timezone(&Utc))
                .ok()
                .or_else(|| {
                    NaiveDate::parse_from_str(&cp.cursor, "%Y-%m-%d")
                        .ok()
                        .map(at_midnight)
                })
        });
        let now = Utc::now();
        // Newest bar that can be final now opens one period before the current bar.
        let newest_final_open = timeframe.floor(now) - timeframe.duration();
        let floor_from = request.from.map(at_midnight).unwrap_or_else(|| {
            DateTime::<Utc>::from_timestamp_millis(BINANCE_BTC_LISTING_MS).unwrap()
        });
        // Check whether an earlier preparation only covered a narrower `from` range (`TRN-B13`):
        // if so, allow backfilling from `floor_from` instead of short-circuiting on `watermark`.
        let needs_backfill = if watermark.is_some() {
            let earliest_requested: Option<DateTime<Utc>> = self
                .store
                .conn()
                .query_row(
                    "SELECT MIN(json_extract(dv.coverage_json, '$.from'))
                     FROM dataset_version dv
                     JOIN dataset_publication dp ON dp.version_num = dv.version_num
                     WHERE json_extract(dv.coverage_json, '$.instrument') = ?1
                       AND json_extract(dv.coverage_json, '$.timeframe') = ?2",
                    rusqlite::params![instrument_id, timeframe.as_str()],
                    |r| r.get::<_, Option<String>>(0),
                )
                .ok()
                .flatten()
                .and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                .map(|d| d.with_timezone(&Utc));
            match earliest_requested {
                Some(prev_from) => floor_from < prev_from,
                None => false,
            }
        } else {
            false
        };
        if let Some(mark) = watermark {
            if mark >= newest_final_open && !needs_backfill {
                return Ok(None);
            }
        }
        let fetch_from = match (watermark, needs_backfill) {
            (Some(mark), false) => {
                (mark - timeframe.duration() * OVERLAP_BARS as i32).max(floor_from)
            }
            _ => floor_from,
        };
        // The dataset version is created in the commit phase; storage stamps row ids and
        // `valid_from_version` from it, so parsed bars carry a placeholder.
        let version = 0;
        let mut raw_payloads: Vec<RawTrainingPayload> = Vec::new();
        let resolve_base = |name: &str, default: String| -> Result<String, ErrorEnvelope> {
            let url = request
                .base_urls
                .get(name)
                .cloned()
                .or_else(|| {
                    std::env::var(format!("DELTA_{}_BASE_URL", name.to_ascii_uppercase())).ok()
                })
                .unwrap_or(default);
            delta_data::validate_provider_base_url(&url)
                .map_err(|e| ErrorEnvelope::new("sync_failed", e.to_string(), false))?;
            Ok(url)
        };
        let mut bars: Vec<BarRecord> = Vec::new();
        let endpoint;
        let pair = display_pair(instrument_id).to_string();
        let tf_zh = timeframe_zh(timeframe);
        if provider == "binance" {
            let mut p = BinanceSpotProvider::default();
            p.rest_base_url = resolve_base("binance", p.rest_base_url)?;
            p.archive_base_url = resolve_base("binance_archive", p.archive_base_url)?;
            endpoint = format!("{};{}", p.archive_base_url, p.rest_base_url);
            let symbol = registry
                .external_symbol_for("binance", instrument_id)
                .ok_or_else(|| ErrorEnvelope::new("unknown_symbol", instrument_id, false))?;
            let current_month = month_start(now.date_naive());
            let listing_month = month_start(
                DateTime::<Utc>::from_timestamp_millis(BINANCE_BTC_LISTING_MS)
                    .unwrap()
                    .date_naive(),
            );
            let mut rest_start = fetch_from;
            // Archives for complete months on a first preparation or backfill (immutable, checksummed).
            if watermark.is_none() || needs_backfill {
                let mut months = Vec::new();
                let mut month = month_start(fetch_from.date_naive());
                while month < current_month {
                    months.push(month);
                    month = month.checked_add_months(chrono::Months::new(1)).unwrap();
                }
                self.fetch_binance_archives_concurrent(
                    client,
                    &p,
                    instrument_id,
                    &symbol,
                    &months,
                    listing_month,
                    fetch_from,
                    version,
                    timeframe,
                    batch,
                    &mut bars,
                    &mut raw_payloads,
                    &mut rest_start,
                    tracker,
                )?;
            }
            let archive_months_done = batch.archive_months;
            let mut cursor = rest_start.timestamp_millis();
            let rest_span_ms = (newest_final_open.timestamp_millis() - cursor).max(0);
            let page_ms = 1000i64.saturating_mul(timeframe.millis()).max(1);
            let est_rest_pages = if cursor > newest_final_open.timestamp_millis() {
                0
            } else {
                (rest_span_ms / page_ms) as usize + 1
            };
            loop {
                self.check_sync_control()?;
                if cursor > newest_final_open.timestamp_millis() {
                    break;
                }
                let (page, body) = self
                    .sync_await(p.fetch_klines(
                        client,
                        instrument_id,
                        &symbol,
                        Some(cursor),
                        now,
                        version,
                        timeframe,
                        1000,
                    ))
                    .map_err(provider_error)?;
                batch.rest_pages += 1;
                let raw_opens: Vec<i64> = serde_json::from_str::<Vec<serde_json::Value>>(&body)
                    .map(|rows| {
                        rows.iter()
                            .filter_map(|r| r.get(0).and_then(serde_json::Value::as_i64))
                            .collect()
                    })
                    .unwrap_or_default();
                raw_payloads.push(RawTrainingPayload::Text {
                    provider: "binance",
                    content_type: "application/json",
                    body,
                });
                // The newest raw row drives the cursor, so rows the parser skips (off-grid or
                // not yet final) at the end of a page never stall or silently end pagination.
                let Some(last_raw) = raw_opens.iter().copied().max() else {
                    break;
                };
                let next = last_raw + 1;
                if next <= cursor {
                    return Err(ErrorEnvelope::new(
                        "pagination_stalled",
                        "Binance cursor did not advance",
                        true,
                    ));
                }
                bars.extend(page);
                let shown_rest_total = est_rest_pages.max(batch.rest_pages);
                let done_units = archive_months_done + batch.rest_pages;
                let total_units = archive_months_done + shown_rest_total;
                let rest_ratio = batch.rest_pages as f64 / shown_rest_total.max(1) as f64;
                let frac = if archive_months_done > 0 {
                    0.85 + 0.07 * rest_ratio
                } else {
                    0.90 * rest_ratio
                };
                let detail = if archive_months_done > 0 {
                    format!(
                        "正在拉取币安 {pair} {tf_zh}最新行情 (第 {} 页 · 已获取 {} 根)",
                        batch.rest_pages,
                        bars.len()
                    )
                } else {
                    format!(
                        "正在增量拉取币安 {pair} {tf_zh}行情 (第 {}/{} 页 · 已获取 {} 根)",
                        batch.rest_pages,
                        shown_rest_total,
                        bars.len()
                    )
                };
                tracker.update_fetch_substep(
                    timeframe,
                    provider,
                    detail,
                    done_units,
                    Some(total_units),
                    bars.len(),
                    frac,
                );
                if raw_opens.len() < 1000 {
                    break;
                }
                cursor = next;
            }
        } else {
            let p = OkxSpotProvider {
                base_url: resolve_base("okx", OkxSpotProvider::default().base_url)?,
            };
            endpoint = p.base_url.clone();
            let symbol = registry
                .external_symbol_for("okx", instrument_id)
                .ok_or_else(|| ErrorEnvelope::new("unknown_symbol", instrument_id, false))?;
            let span_ms =
                (newest_final_open.timestamp_millis() - fetch_from.timestamp_millis()).max(1);
            let page_ms = 100i64.saturating_mul(timeframe.millis()).max(1);
            let est_okx_pages = ((span_ms / page_ms) as usize + 1).max(1);
            tracker.update_fetch_substep(
                timeframe,
                provider,
                format!("正在拉取欧易 {pair} {tf_zh}历史核验 (第 0/{est_okx_pages} 页)…"),
                0,
                Some(est_okx_pages),
                0,
                0.0,
            );
            let mut cursor_ms: Option<i64> = None;
            loop {
                self.check_sync_control()?;
                let cursor_str = cursor_ms.map(|ms| ms.to_string());
                let (page, body) = self
                    .sync_await(p.fetch_candles(
                        client,
                        instrument_id,
                        &symbol,
                        cursor_str.as_deref(),
                        version,
                        timeframe,
                    ))
                    .map_err(provider_error)?;
                batch.rest_pages += 1;
                // The oldest row (confirmed or not) drives the backward cursor.
                let oldest_raw = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| {
                        v.get("data").and_then(|d| d.as_array()).and_then(|rows| {
                            rows.iter()
                                .filter_map(|r| {
                                    r.get(0)
                                        .and_then(|c| c.as_str())
                                        .and_then(|s| s.parse::<i64>().ok())
                                })
                                .min()
                        })
                    });
                raw_payloads.push(RawTrainingPayload::Text {
                    provider: "okx",
                    content_type: "application/json",
                    body,
                });
                let Some(oldest) = oldest_raw else {
                    break;
                };
                if cursor_ms.is_some_and(|prev| oldest >= prev) {
                    return Err(ErrorEnvelope::new(
                        "pagination_stalled",
                        "OKX cursor did not move backwards",
                        true,
                    ));
                }
                bars.extend(page);
                let covered_ms = (newest_final_open.timestamp_millis() - oldest).clamp(0, span_ms);
                let time_frac = (covered_ms as f64 / span_ms as f64).clamp(0.0, 1.0);
                let shown_total = est_okx_pages.max(batch.rest_pages);
                tracker.update_fetch_substep(
                    timeframe,
                    provider,
                    format!(
                        "正在拉取欧易 {pair} {tf_zh}历史核验 (第 {}/{} 页 · 已获取 {} 根)",
                        batch.rest_pages,
                        shown_total,
                        bars.len()
                    ),
                    batch.rest_pages,
                    Some(shown_total),
                    bars.len(),
                    time_frac * 0.90,
                );
                if oldest <= fetch_from.timestamp_millis() {
                    break;
                }
                cursor_ms = Some(oldest);
            }
        }
        bars.retain(|b| {
            b.is_final
                && b.open_at >= fetch_from
                && b.close_at <= now
                && timeframe.is_aligned(b.open_at)
        });
        bars.sort_by_key(|b| b.open_at);
        bars.dedup_by_key(|b| b.open_at);
        if bars.is_empty() {
            if watermark.is_some() {
                return Ok(None);
            }
            return Err(ErrorEnvelope::new(
                "empty_training_data",
                format!("no completed {timeframe} bars for {instrument_id}"),
                true,
            ));
        }
        for pair in bars.windows(2) {
            if pair[1].open_at != pair[0].close_at {
                batch.intraday_gaps += 1;
            }
        }
        let last = bars.last().unwrap();
        let cursor = if timeframe == Timeframe::D1 {
            last.session_date.to_string()
        } else {
            last.open_at.to_rfc3339()
        };
        let cp = SyncCheckpointRecord {
            provider: provider.to_string(),
            resource_kind: "bars".into(),
            resource_key: resource,
            connection_id: None,
            cursor,
            last_committed_at: now.to_rfc3339(),
            calendar_version: Some(special_table().version_tag.clone()),
            base_url: Some(endpoint),
        };
        Ok(Some(FetchedTrainingBatch {
            provider,
            fetch_from,
            had_watermark: watermark.is_some(),
            checkpoint: cp,
            bars,
            raw_payloads,
        }))
    }

    /// Commit phase, inside the caller's savepoint: create the dataset version, store raw
    /// payloads, bars and quality, then publish. Returns `Ok(true)` when a version was
    /// published, `Ok(false)` when only the unchanged overlap was re-fetched.
    fn commit_training_batch(
        &mut self,
        fetched: FetchedTrainingBatch,
        registry: &delta_data::InstrumentRegistry,
        instrument_id: &str,
        timeframe: Timeframe,
        batch: &mut TrainingDataBatchDto,
    ) -> Result<bool, ErrorEnvelope> {
        let FetchedTrainingBatch {
            provider,
            fetch_from,
            had_watermark,
            checkpoint: cp,
            bars,
            raw_payloads,
        } = fetched;
        let inst = &registry.instruments[instrument_id];
        let version = self
            .store
            .create_dataset_version(
                &format!("training-data:{provider}"),
                "public_open",
                &serde_json::json!({"instrument": instrument_id, "timeframe": timeframe, "from": fetch_from}).to_string(),
                "exact",
                "reconstructed_history",
            )
            .map_err(sync_error_local)?
            .version_num;
        for payload in &raw_payloads {
            match payload {
                RawTrainingPayload::Bytes {
                    provider,
                    content_type,
                    body,
                } => self.store.store_raw_bytes(provider, content_type, body),
                RawTrainingPayload::Text {
                    provider,
                    content_type,
                    body,
                } => self.store.store_raw_payload(provider, content_type, body),
            }
            .map_err(sync_error_local)?;
        }
        let first_open = bars.first().unwrap().open_at;
        let last_close = bars.last().unwrap().close_at;
        let (count, mut issues) = self
            .store
            .commit_bars_and_checkpoint(&bars, version, Some(&cp))
            .map_err(sync_error_local)?;
        // Only the overlap was re-fetched and nothing changed: no new version is published.
        if count == 0 && issues.is_empty() && had_watermark {
            batch.status = "up_to_date".into();
            return Ok(false);
        }
        if timeframe == Timeframe::D1 {
            let (_, gaps) = self
                .store
                .analyze_coverage_gaps(
                    "CRYPTO_24_7",
                    instrument_id,
                    first_open.date_naive(),
                    (last_close - chrono::Duration::nanoseconds(1)).date_naive(),
                    version,
                )
                .map_err(sync_error_local)?;
            for gap in gaps {
                issues.push(DataQualityIssue {
                    id: format!(
                        "DQ:{instrument_id}:{}:{version}:{}",
                        gap.start_date, gap.gap_kind
                    ),
                    dataset_version: version,
                    instrument_id: instrument_id.to_string(),
                    session_date: gap.start_date,
                    kind: gap.gap_kind.clone(),
                    sources: "training-data".into(),
                    detail: gap.gap_kind,
                });
            }
        }
        // Cross-check the verification venue against the primary at the same timeframe; the
        // deviations are price-affecting and recorded against the verification instrument.
        if inst.venue == "OKX" {
            let primary_id = format!("BINANCE:{}", inst.symbol);
            if registry.instruments.contains_key(&primary_id) {
                let primary = self
                    .store
                    .query_training_visible_final_bars(&TrainingBarPortQuery {
                        instrument_id: primary_id,
                        timeframe: timeframe.as_str().to_string(),
                        source: Some("binance".into()),
                        dataset_version: version,
                        warmup_start_at: Some(first_open),
                        history_start_at: Some(first_open),
                        visible_until: last_close,
                        previous_visible_until: None,
                    })
                    .map_err(sync_error_local)?;
                let by_open: HashMap<DateTime<Utc>, Decimal> =
                    primary.iter().map(|b| (b.open_at, b.close)).collect();
                let threshold = Decimal::new(5, 3);
                let mut max_rel = Decimal::ZERO;
                let mut flagged_dates = BTreeSet::new();
                for bar in &bars {
                    if let Some(other) = by_open.get(&bar.open_at) {
                        batch.cross_source_compared += 1;
                        let denom = bar.close.max(*other);
                        if denom <= Decimal::ZERO {
                            continue;
                        }
                        let rel = (bar.close - *other).abs() / denom;
                        max_rel = max_rel.max(rel);
                        if rel > threshold {
                            batch.cross_source_deviations += 1;
                            if flagged_dates.insert(bar.session_date) {
                                issues.push(DataQualityIssue {
                                    id: format!(
                                        "DQI:MISMATCH:{instrument_id}:{timeframe}:{}:{version}",
                                        bar.session_date
                                    ),
                                    dataset_version: version,
                                    instrument_id: instrument_id.to_string(),
                                    session_date: bar.session_date,
                                    kind: "price_mismatch".into(),
                                    sources: "okx,binance".into(),
                                    detail: format!(
                                        "{timeframe} close {} vs binance {} at {}",
                                        bar.close, other, bar.open_at
                                    ),
                                });
                            }
                        }
                    }
                }
                if batch.cross_source_compared > 0 {
                    batch.max_cross_source_deviation_bps = Some(to_canonical_text(
                        (max_rel * Decimal::from(10_000)).round_dp(2),
                    ));
                }
            }
        }
        debug_assert!(issues.iter().all(|i| quality_kind_impact(&i.kind)
            == QualityImpact::AffectsPrice
            || i.kind == "data_revision"));
        self.store
            .record_quality_issues(&issues)
            .map_err(sync_error_local)?;
        let source = if provider == "binance" {
            "binance"
        } else {
            "okx"
        };
        let coverage = serde_json::json!({
            "kind": "training_data",
            "instrument": instrument_id,
            "timeframe": timeframe,
            "from": fetch_from,
            "first_open_at": first_open,
            "last_close_at": last_close,
            "bars": count,
            "archive_months": batch.archive_months,
            "rest_pages": batch.rest_pages,
            "gaps": batch.intraday_gaps,
        })
        .to_string();
        self.store
            .conn()
            .execute(
                "UPDATE dataset_version SET source=?1, coverage_json=?2, quality=?3 WHERE version_num=?4",
                params![
                    source,
                    coverage,
                    if issues.is_empty() { "exact" } else { "warning" },
                    version
                ],
            )
            .map_err(sync_error_local)?;
        self.store
            .publish_dataset_version(version)
            .map_err(sync_error_local)?;
        batch.status = "published".into();
        batch.dataset_version = Some(version);
        batch.bars_committed = count;
        batch.first_open_at = Some(first_open);
        batch.last_close_at = Some(last_close);
        batch.quality_issues = issues.len();
        Ok(true)
    }

    /// Readiness of the default training data (`S-48` trigger): counts at the latest published
    /// version and, if asked, whether a default-length window can be drawn per timeframe.
    pub fn training_data_status(
        &self,
        instrument_id: &str,
        check_pool: bool,
    ) -> Result<TrainingDataStatusDto, ErrorEnvelope> {
        let version: Option<i64> = self
            .store
            .conn()
            .query_row(
                "SELECT MAX(version_num) FROM dataset_publication",
                [],
                |r| r.get(0),
            )
            .map_err(sync_error_local)?;
        let now = Utc::now();
        let mut timeframes = Vec::new();
        for tf in Timeframe::ALL {
            let (count, first, last): (i64, Option<String>, Option<String>) = match version {
                Some(v) => self
                    .store
                    .training_bar_coverage(instrument_id, tf.as_str(), v)
                    .map_err(sync_error_local)?,
                None => (0, None, None),
            };
            let parse = |s: Option<String>| {
                s.and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
                    .map(|d| d.with_timezone(&Utc))
            };
            let last_close = parse(last);
            let stale = last_close.is_none_or(|c| c + tf.duration() < now);
            let candidate_ready = match (check_pool, version) {
                (true, Some(v)) if count > 0 => {
                    let pool = self
                        .store
                        .query_training_candidate_pool(&CandidatePoolQuery {
                            dataset_version: v,
                            market_category: "crypto_spot".into(),
                            instrument_id: Some(instrument_id.to_string()),
                            start_date: None,
                            end_date: None,
                            warmup_bars: 0,
                            history_len: 120,
                            train_len: 250,
                            reveal_len: 60,
                            timeframe: tf.as_str().into(),
                            quality_filter: CandidateQualityFilter::PriceAffectingOnly,
                        })
                        .map_err(sync_error_local)?;
                    Some(!pool.candidates.is_empty())
                }
                (true, _) => Some(false),
                _ => None,
            };
            timeframes.push(TrainingDataTimeframeStatusDto {
                timeframe: tf,
                bar_count: usize::try_from(count).unwrap_or(0),
                first_open_at: parse(first),
                last_close_at: last_close,
                stale,
                candidate_ready,
            });
        }
        let daily = &timeframes[0];
        let needs_preparation = if check_pool {
            daily.candidate_ready != Some(true)
        } else {
            daily.bar_count < 430
        };
        let needs_update =
            !needs_preparation && timeframes.iter().any(|t| t.bar_count > 0 && t.stale);
        Ok(TrainingDataStatusDto {
            instrument_id: instrument_id.to_string(),
            dataset_version: version,
            timeframes,
            needs_preparation,
            needs_update,
        })
    }
}

fn sync_error_local(error: impl std::fmt::Display) -> ErrorEnvelope {
    ErrorEnvelope::new("sync_failed", error.to_string(), true)
}
