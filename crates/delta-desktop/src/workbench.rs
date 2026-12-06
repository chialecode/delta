//! DELTA GPUI desktop workbench (`S-15`, `M2-W03`..`M2-W07`, `M2-K01`, `M2-K02`, `M2-K06`).
//!
//! Built on `gpui-kit =0.9.0`:
//! - `DockSkin::dock_area("delta-workbench-dock", ...)` + `DockLayout` + `DockPlacement` + `Panel`
//! - `DataTable` + `TableDelegate` for 100,000-row virtual scrolling (`TransactionsTableDelegate`)
//! - Modular page renderers (`shell_ui`, `panel_ai`, `page_overview`, `page_data_center`,
//!   `page_assets`, `page_market`, `page_journal`, `page_settings`, `training_ui`)
//! - Strictly depends only on `delta-app` and `gpui-kit` (`S-12`).

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{NaiveDate, Utc};
use delta_app::{
    apply_process_quiet_guards, resolve_app_paths, run_quiet_command, sanitize_terminal_output,
    seed_ac02_fixture_in_service, to_canonical_text, AccountRecord, AdjustmentKind, AgentRuntime,
    AiReviewReport, AnalysisScope, AppHost, AppService, BuildChannel, ChartContextDto,
    CommitImportReceipt, DataQualitySummaryDto, ErrorEnvelope, HoldingsAndLotsDto, ImportPreview,
    InstallIdentity, InstrumentSearchHit, JobId, JobSnapshot, JobState, KlineViewport,
    KlineWindowSliceDto, ManualValuation, MarkerKind, ModelConnection, NoteDto, NoteEditorSession,
    NoteTemplateKind, OverviewMetricsDto, PeriodBreakdownReport, PortfolioRecord,
    PreSendScopeSummary, QualityStatus, QuietJobObject, ReconciliationIssueRecord, ResultEnvelope,
    ScopeTarget, StatementPreset, TransactionFilterDto, TransactionRowDto, WatchlistGroupDto,
};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    dock::{
        BasePanel, DockArea, DockLayout, DockPlacement, DockSkin, Panel, PanelEvent, PanelStyle,
    },
    h_flex,
    input::{InputEvent, TextareaState},
    table::{Column, TableDelegate, TableEvent, TableState},
    v_flex, ActiveTheme as _, IconName,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    px, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, TestSupportExt as _, Window,
    WindowOptions,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::components::{StatusBanner, WorkbenchSystemState};
use crate::controller::{UiAction, WorkbenchController, WorkbenchUpdated};
use crate::i18n::{is_in_scope_nav_key, I18nCatalog, Locale, MarketColorConvention};
use crate::theme::{Chrome, ThemePreference};
use crate::ui_forms::{FormFields, CENTER_FIELDS};

pub use crate::panel_ai::RightAiReviewPanel;
pub use crate::shell_ui::BottomTaskStatusPanel;

pub(crate) static RENDERED_TABLE_CELLS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

// ============================================================================
// 1. Layout Persistence & Corruption Fallback (`S-15`, `M2-A-07`)
// ============================================================================

pub const LAYOUT_SCHEMA_VERSION: u32 = 1;

/// Left-sidebar category selection inside `nav.settings`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsTab {
    #[default]
    Appearance,
    Preferences,
    AiModel,
    WindowAndTray,
    DataAndBackup,
    AboutAndUpdates,
}

impl SettingsTab {
    pub const ALL: &'static [Self] = &[
        Self::Appearance,
        Self::Preferences,
        Self::AiModel,
        Self::WindowAndTray,
        Self::DataAndBackup,
        Self::AboutAndUpdates,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Preferences => "preferences",
            Self::AiModel => "ai_model",
            Self::WindowAndTray => "window_and_tray",
            Self::DataAndBackup => "data_and_backup",
            Self::AboutAndUpdates => "about_and_updates",
        }
    }

    pub fn label_key(&self) -> &'static str {
        match self {
            Self::Appearance => "settings.tab.appearance",
            Self::Preferences => "settings.tab.preferences",
            Self::AiModel => "settings.tab.ai_model",
            Self::WindowAndTray => "settings.tab.window_tray",
            Self::DataAndBackup => "settings.tab.data_backup",
            Self::AboutAndUpdates => "settings.tab.about_updates",
        }
    }

    pub fn icon(&self) -> IconName {
        match self {
            Self::Appearance => IconName::Palette,
            Self::Preferences => IconName::Globe,
            Self::AiModel => IconName::Bot,
            Self::WindowAndTray => IconName::PanelBottom,
            Self::DataAndBackup => IconName::HardDrive,
            Self::AboutAndUpdates => IconName::Info,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkbenchLayoutConfig {
    pub version: u32,
    pub active_nav: String,
    pub right_ai_open: bool,
    pub bottom_tasks_open: bool,
    pub color_convention: MarketColorConvention,
    pub locale: Locale,
    pub report_currency: String,
    pub display_timezone: String,
    #[serde(default)]
    pub close_action: crate::tray::CloseAction,
    #[serde(default)]
    pub theme_mode: ThemePreference,
    #[serde(default)]
    pub settings_tab: SettingsTab,
}

impl Default for WorkbenchLayoutConfig {
    fn default() -> Self {
        Self {
            version: LAYOUT_SCHEMA_VERSION,
            active_nav: "nav.overview".to_string(),
            right_ai_open: false,
            bottom_tasks_open: false,
            color_convention: MarketColorConvention::RedUpGreenDown,
            locale: Locale::ZhCn,
            report_currency: "USD".to_string(),
            display_timezone: "UTC".to_string(),
            close_action: crate::tray::CloseAction::default(),
            theme_mode: ThemePreference::default(),
            settings_tab: SettingsTab::default(),
        }
    }
}

pub fn layout_config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings").join("layout.json")
}

pub fn save_layout_config(
    data_dir: &Path,
    config: &WorkbenchLayoutConfig,
) -> Result<PathBuf, ErrorEnvelope> {
    let path = layout_config_path(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| ErrorEnvelope::new("LAYOUT_SAVE_FAILED", e.to_string(), false))?;
    }
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|e| ErrorEnvelope::new("LAYOUT_SAVE_FAILED", e.to_string(), false))?;
    delta_app::ensure_channel_data_isolation(&path, BuildChannel::current())
        .map_err(|e| ErrorEnvelope::new("LAYOUT_SAVE_FAILED", e.to_string(), false))?;
    let temporary = path.with_file_name(format!("layout-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        use std::io::Write as _;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, &path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(ErrorEnvelope::new(
            "LAYOUT_SAVE_FAILED",
            error.to_string(),
            true,
        ));
    }
    Ok(path)
}

/// Load `<data_dir>/settings/layout.json`, or fall back to the default layout and return
/// `Some(WorkbenchSystemState::LayoutFallback)` if the file is corrupted or has an unsupported version (`S-15`).
pub fn load_or_default_layout(
    data_dir: &Path,
) -> (WorkbenchLayoutConfig, Option<WorkbenchSystemState>) {
    let path = layout_config_path(data_dir);
    if !path.exists() {
        return (WorkbenchLayoutConfig::default(), None);
    }
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            return (
                WorkbenchLayoutConfig::default(),
                Some(WorkbenchSystemState::LayoutFallback {
                    reason: format!("读取 layout.json 失败 ({e})，已回退默认布局"),
                }),
            )
        }
    };
    match serde_json::from_str::<WorkbenchLayoutConfig>(&raw) {
        Ok(mut cfg) => {
            if cfg.version != LAYOUT_SCHEMA_VERSION || !is_in_scope_nav_key(&cfg.active_nav) {
                let reason = format!(
                    "layout.json 版本 ({}) 或导航键 ({}) 不受支持，已恢复默认工作台布局",
                    cfg.version, cfg.active_nav
                );
                cfg = WorkbenchLayoutConfig::default();
                (cfg, Some(WorkbenchSystemState::LayoutFallback { reason }))
            } else {
                (cfg, None)
            }
        }
        Err(e) => (
            WorkbenchLayoutConfig::default(),
            Some(WorkbenchSystemState::LayoutFallback {
                reason: format!("layout.json 解析失败 ({e})，已恢复默认工作台布局"),
            }),
        ),
    }
}

/// Verify via `cargo metadata` that `delta-desktop` does not directly depend on
/// `delta-data`, `delta-core`, `delta-model`, `rusqlite`, `tokio`, or `reqwest` (`S-12`, `M2-K01`, `M2-A-03`).
pub fn verify_desktop_dependency_boundary() -> Result<Vec<String>, ErrorEnvelope> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(&manifest_dir);
    let res = run_quiet_command(
        OsStr::new("cargo"),
        ["metadata", "--locked", "--format-version", "1"],
        Some(root),
        &BTreeMap::new(),
    )
    .map_err(|e| ErrorEnvelope::new("METADATA_FAILED", e, false))?;
    if res.status_code != Some(0) {
        return Err(ErrorEnvelope::new("METADATA_FAILED", res.stderr, false));
    }
    let v: Value = serde_json::from_str(&res.stdout)
        .map_err(|e| ErrorEnvelope::new("METADATA_PARSE", e.to_string(), false))?;
    let pkg = v["packages"]
        .as_array()
        .and_then(|arr| {
            arr.iter()
                .find(|p| p["name"].as_str() == Some("delta-desktop"))
        })
        .ok_or_else(|| ErrorEnvelope::new("METADATA_PKG", "delta-desktop not found", false))?;
    let mut deps: Vec<String> = pkg["dependencies"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|d| d["name"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    deps.sort();
    deps.dedup();
    for forbidden in [
        "delta-data",
        "delta-core",
        "delta-model",
        "rusqlite",
        "tokio",
        "reqwest",
    ] {
        if deps.iter().any(|d| d == forbidden) {
            return Err(ErrorEnvelope::new(
                "BOUNDARY_VIOLATION",
                format!("delta-desktop directly depends on forbidden crate '{forbidden}'"),
                false,
            ));
        }
    }
    Ok(deps)
}

// ============================================================================
// 2. Virtual Scrolling `TransactionsTableDelegate` (`S-15`, `M2-W04`, `M2-K02`)
// ============================================================================

#[derive(Clone)]
pub struct TransactionsTableDelegate {
    columns: Vec<Column>,
    rows: Vec<TransactionRowDto>,
}

impl TransactionsTableDelegate {
    pub fn new(rows: Vec<TransactionRowDto>) -> Self {
        let columns = vec![
            Column::new("occurred_at", "时间 (UTC)").width(px(150.0)),
            Column::new("account_id", "账户").width(px(90.0)),
            Column::new("event_type", "类型").width(px(90.0)),
            Column::new("asset_id", "标的/币种").width(px(120.0)),
            Column::new("quantity", "数量")
                .width(px(110.0))
                .text_right(),
            Column::new("price", "成交价").width(px(110.0)).text_right(),
            Column::new("fee", "费用").width(px(100.0)).text_right(),
            Column::new("source", "来源批次/ID").width(px(140.0)),
        ];
        Self { columns, rows }
    }

    pub fn rows(&self) -> &[TransactionRowDto] {
        &self.rows
    }

    pub fn set_rows(&mut self, rows: Vec<TransactionRowDto>) {
        self.rows = rows;
    }

    pub fn synthetic_100k_rows() -> Vec<TransactionRowDto> {
        let mut out = Vec::with_capacity(100_000);
        for i in 0..100_000usize {
            out.push(TransactionRowDto {
                event_id: format!("EV-SYN-{i:06}"),
                account_id: if i % 2 == 0 {
                    "ACC-1".to_string()
                } else {
                    "ACC-2".to_string()
                },
                event_type: if i % 3 == 0 {
                    "buy".to_string()
                } else if i % 3 == 1 {
                    "sell".to_string()
                } else {
                    "dividend".to_string()
                },
                occurred_at: format!("2026-01-{:02}T15:00:00Z", 1 + (i % 28)),
                asset_id: "NASDAQ:AAPL".to_string(),
                instrument_id: Some("NASDAQ:AAPL".to_string()),
                quantity: Decimal::from((i % 50 + 1) as i64),
                price: Some(Decimal::from(100 + (i % 25) as i64)),
                quote_currency: "USD".to_string(),
                fee_amount: Decimal::ONE,
                fee_currency: "USD".to_string(),
                cost_known: true,
                revision: 1,
                source_ref: Some(format!("SRC-{i:06}")),
                batch_id: Some("BATCH-100K".to_string()),
                raw_payload: None,
            });
        }
        out
    }

    pub fn format_cell(&self, row_ix: usize, col_ix: usize) -> String {
        let Some(r) = self.rows.get(row_ix) else {
            return String::new();
        };
        match col_ix {
            0 => {
                let s = r.occurred_at.as_str();
                if s.len() >= 16 && s.is_char_boundary(16) {
                    s[..16].replace('T', " ")
                } else {
                    s.replace('T', " ")
                }
            }
            1 => r.account_id.clone(),
            2 => match r.event_type.trim().to_ascii_lowercase().as_str() {
                "opening_balance" => "期初余额".to_string(),
                "buy" => "买入".to_string(),
                "sell" => "卖出".to_string(),
                "cash_exchange" => "换汇".to_string(),
                "deposit" => "入金".to_string(),
                "withdrawal" | "withdraw" => "出金".to_string(),
                "transfer_in" => "转入".to_string(),
                "transfer_out" => "转出".to_string(),
                "position_transfer_in" => "持仓转入".to_string(),
                "position_transfer_out" => "持仓转出".to_string(),
                "cash_dividend" | "dividend" => "分红".to_string(),
                "interest" => "利息".to_string(),
                "split" => "拆股".to_string(),
                "fee_only" | "fee" => "费用".to_string(),
                "reversal" => "冲正".to_string(),
                _ => r.event_type.clone(),
            },
            3 => r
                .instrument_id
                .clone()
                .unwrap_or_else(|| r.asset_id.clone()),
            4 => to_canonical_text(r.quantity),
            5 => r
                .price
                .map(|p| format!("{} {}", to_canonical_text(p), r.quote_currency))
                .unwrap_or_else(|| "—".to_string()),
            6 => format!("{} {}", to_canonical_text(r.fee_amount), r.fee_currency),
            7 => r.source_ref.clone().unwrap_or_else(|| "—".to_string()),
            _ => String::new(),
        }
    }
}

impl TableDelegate for TransactionsTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        RENDERED_TABLE_CELLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let text = SharedString::from(self.format_cell(row_ix, col_ix));
        h_flex()
            .size_full()
            .px_2()
            .items_center()
            .text_xs()
            .font_family(cx.theme().mono_font_family.clone())
            .text_color(cx.theme().foreground)
            .child(text.clone())
            .test_text(text)
    }
}

// ============================================================================
// 3. Shared Workbench State & Sub-Views (`M2-W03`..`M2-W07`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetsSubTab {
    Holdings,
    FifoLots,
    Flows,
    Reconciliation,
    ManualValuations,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkerSelectionOutcome {
    TradeFill(TransactionRowDto),
    Note(NoteDto),
}

#[derive(Clone)]
pub struct WorkbenchSharedState {
    pub host: AppHost,
    pub runtime: AgentRuntime,
    pub data_dir: PathBuf,
    pub layout: WorkbenchLayoutConfig,
    pub scope: AnalysisScope,
    pub transaction_filter: TransactionFilterDto,
    pub assets_sub_tab: AssetsSubTab,
    pub system_states: Vec<WorkbenchSystemState>,
    pub overview: Option<ResultEnvelope<OverviewMetricsDto>>,
    pub breakdown: Option<ResultEnvelope<PeriodBreakdownReport>>,
    pub holdings_lots: Option<ResultEnvelope<HoldingsAndLotsDto>>,
    pub transactions: Option<Arc<ResultEnvelope<Vec<TransactionRowDto>>>>,
    pub reconciliation_issues: Option<ResultEnvelope<Vec<ReconciliationIssueRecord>>>,
    pub data_quality: Option<ResultEnvelope<DataQualitySummaryDto>>,
    pub accounts: Vec<AccountRecord>,
    pub portfolios: Vec<PortfolioRecord>,
    pub manual_valuations: Vec<ManualValuation>,
    pub import_preview: Option<ImportPreview>,
    pub last_import_receipt: Option<CommitImportReceipt>,
    pub last_import_error: Option<ErrorEnvelope>,
    pub held_import_rows: Vec<String>,
    pub active_sync_job: Option<JobId>,
    pub last_job_snapshot: Option<JobSnapshot>,
    pub active_instrument: String,
    pub active_timeframe: String,
    pub active_adjustment: AdjustmentKind,
    pub kline_viewport: KlineViewport,
    pub kline_slice: Option<Arc<KlineWindowSliceDto>>,
    pub pinned_chart_version: Option<i64>,
    pub latest_dataset_version: i64,
    pub selected_marker_outcome: Option<MarkerSelectionOutcome>,
    pub watchlist_groups: Vec<WatchlistGroupDto>,
    pub search_hits: Vec<InstrumentSearchHit>,
    pub note_editor: NoteEditorSession,
    pub notes_search_query: String,
    pub notes_search_mode: String,
    pub notes_results: Vec<NoteDto>,
    pub notes_result_notice: String,
    pub pre_send_scope: Option<PreSendScopeSummary>,
    pub model_connection_settings: Option<ModelConnection>,
    pub last_ai_report: Option<AiReviewReport>,
    pub opened_ai_evidence: Option<Value>,
    pub last_ai_error: Option<ErrorEnvelope>,
    pub ui_notice: String,
    pub ui_error: Option<ErrorEnvelope>,
    pub saved_ai_reports: Vec<AiReviewReport>,
    pub deletion_preview: Option<delta_app::DeleteLibraryPreviewDto>,
    pub library_deleted: bool,
    pub training: crate::training_ui::TrainingUiState,
}

impl WorkbenchSharedState {
    pub fn new(
        host: AppHost,
        data_dir: PathBuf,
        as_of_date: NaiveDate,
    ) -> Result<Self, ErrorEnvelope> {
        let mut state = Self::loading(host, data_dir, as_of_date)?;
        let (layout, fallback) = load_or_default_layout(&state.data_dir);
        state.layout = layout;
        state.scope.report_currency = state.layout.report_currency.clone();
        if let Some(fallback) = fallback {
            state.system_states.push(fallback);
        }
        state.refresh_all()?;
        Ok(state)
    }

    /// Only creates presentation state. Disk/database work starts on the GPUI background executor.
    pub fn loading(
        host: AppHost,
        data_dir: PathBuf,
        as_of_date: NaiveDate,
    ) -> Result<Self, ErrorEnvelope> {
        let runtime = AgentRuntime::new(host.clone())?;
        let layout = WorkbenchLayoutConfig::default();
        let system_states = Vec::new();
        let scope = AnalysisScope::all_accounts(as_of_date, layout.report_currency.clone());
        let note_editor = NoteEditorSession::new(
            format!("note:{}", uuid::Uuid::new_v4()),
            "新建复盘笔记",
            NoteTemplateKind::PostTrade,
            false,
        );

        let state = Self {
            host,
            runtime,
            data_dir,
            layout,
            scope,
            transaction_filter: TransactionFilterDto::default(),
            assets_sub_tab: AssetsSubTab::Holdings,
            system_states,
            overview: None,
            breakdown: None,
            holdings_lots: None,
            transactions: None,
            reconciliation_issues: None,
            data_quality: None,
            accounts: Vec::new(),
            portfolios: Vec::new(),
            manual_valuations: Vec::new(),
            import_preview: None,
            last_import_receipt: None,
            last_import_error: None,
            held_import_rows: Vec::new(),
            active_sync_job: None,
            last_job_snapshot: None,
            active_instrument: "NASDAQ:AAPL".to_string(),
            active_timeframe: "1d".to_string(),
            active_adjustment: AdjustmentKind::Raw,
            kline_viewport: KlineViewport::new(0, 100),
            kline_slice: None,
            pinned_chart_version: None,
            latest_dataset_version: 0,
            selected_marker_outcome: None,
            watchlist_groups: Vec::new(),
            search_hits: Vec::new(),
            note_editor,
            notes_search_query: String::new(),
            notes_search_mode: "empty_all".to_string(),
            notes_results: Vec::new(),
            notes_result_notice: String::new(),
            pre_send_scope: None,
            model_connection_settings: None,
            last_ai_report: None,
            opened_ai_evidence: None,
            last_ai_error: None,
            ui_notice: "正在读取本地资料库…".into(),
            ui_error: None,
            saved_ai_reports: Vec::new(),
            deletion_preview: None,
            library_deleted: false,
            training: crate::training_ui::TrainingUiState::default(),
        };
        Ok(state)
    }

    pub fn refresh_all(&mut self) -> Result<(), ErrorEnvelope> {
        let gen = self.host.current_generation();
        self.overview = None;
        self.breakdown = None;
        self.holdings_lots = None;
        self.transactions = None;
        self.reconciliation_issues = None;
        self.data_quality = None;
        self.kline_slice = None;
        self.notes_results.clear();
        self.notes_result_notice.clear();
        self.accounts = self.host.list_accounts()?;
        self.portfolios = self.host.list_portfolios()?;
        self.held_import_rows = self.host.list_held_import_rows()?;
        self.latest_dataset_version = self.host.execute(|svc| Ok(svc.latest_dataset_version()))?;
        self.model_connection_settings = self.runtime.model_connection_settings()?;
        crate::training_ui::refresh_training_lists(self)?;
        let mut requested = self.scope.clone();
        requested.versions_frozen = false;
        requested.dataset_version = 0;
        requested.ledger_revision = 0;
        self.scope = self
            .host
            .query_scope_describe(requested, "ui-scope", gen)?
            .scope;

        self.system_states.retain(|s| {
            matches!(
                s,
                WorkbenchSystemState::LayoutFallback { .. }
                    | WorkbenchSystemState::Cancelled { .. }
                    | WorkbenchSystemState::SaveFailed { .. }
                    | WorkbenchSystemState::RateLimitedOrAuthFailed { .. }
            )
        });

        if self.accounts.is_empty() {
            self.system_states.push(WorkbenchSystemState::EmptyLibrary);
            self.ui_notice = "资料库已创建。请添加账户或载入离线示例。".into();
            return Ok(());
        }

        {
            let ov = self.host.query_overview(self.scope.clone(), "ui-ov", gen)?;
            if ov.quality == QualityStatus::Partial {
                self.system_states
                    .push(WorkbenchSystemState::PartialValuation {
                        missing: ov.missing_inputs.clone(),
                    });
            }
            self.overview = Some(ov);
        }
        {
            let bd = self
                .host
                .query_period_breakdown(self.scope.clone(), "ui-bd", gen)?;
            self.breakdown = Some(bd);
        }
        {
            let hl = self
                .host
                .query_holdings_lots(self.scope.clone(), "ui-hl", gen)?;
            self.holdings_lots = Some(hl);
        }
        {
            let txs = self.host.query_transactions(
                self.scope.clone(),
                self.transaction_filter.clone(),
                "ui-txs",
                gen,
            )?;
            self.transactions = Some(Arc::new(txs));
        }
        {
            let recon =
                self.host
                    .query_reconciliation_issues(self.scope.clone(), "ui-recon", gen)?;
            self.reconciliation_issues = Some(recon);
        }
        {
            let dq = self
                .host
                .query_data_quality(self.scope.clone(), "ui-dq", gen)?;
            self.data_quality = Some(dq);
        }

        self.manual_valuations = self
            .host
            .list_manual_valuations(Some(self.scope.resolved_accounts.clone()))?;
        self.watchlist_groups = self.host.list_watchlist_groups()?;

        let dsv = self
            .pinned_chart_version
            .unwrap_or(self.latest_dataset_version);
        let mut chart_scope = self.scope.clone();
        chart_scope.dataset_version = dsv;
        if let Ok(slice) = self.host.load_scoped_kline_window_slice(
            chart_scope,
            &self.active_instrument,
            &self.active_timeframe,
            self.active_adjustment,
            self.kline_viewport.clone(),
            1000,
            gen,
        ) {
            self.kline_viewport.total_bars = slice.total_visible_bars;
            self.kline_viewport.visible_start = slice.visible_start_index;
            self.kline_viewport.visible_end = slice.visible_end_index;
            self.kline_slice = Some(Arc::new(slice));
        }

        self.refresh_notes()?;

        self.pre_send_scope = self.runtime.build_pre_send_summary(&self.scope).ok();
        self.saved_ai_reports = self
            .runtime
            .list_saved_ai_reports_for_scope(self.scope.clone())?;
        self.ui_notice = "本地数据已更新".into();
        Ok(())
    }

    pub fn navigate_to(&mut self, nav_key: &str) -> Result<(), ErrorEnvelope> {
        if !is_in_scope_nav_key(nav_key) {
            return Err(ErrorEnvelope::new(
                "OUT_OF_SCOPE_NAV",
                format!("navigation key '{nav_key}' is not in delivered M2 scope"),
                false,
            ));
        }
        self.layout.active_nav = nav_key.to_string();
        let _ = save_layout_config(&self.data_dir, &self.layout);
        Ok(())
    }

    pub fn drilldown_from_overview_to_flows(
        &mut self,
        instrument_filter: Option<String>,
    ) -> Result<(), ErrorEnvelope> {
        self.layout.active_nav = "nav.assets".to_string();
        self.assets_sub_tab = AssetsSubTab::Flows;
        self.transaction_filter.instrument_id = instrument_filter;
        let gen = self.host.current_generation();
        if let Ok(txs) = self.host.query_transactions(
            self.scope.clone(),
            self.transaction_filter.clone(),
            "ui-drilldown-txs",
            gen,
        ) {
            self.transactions = Some(Arc::new(txs));
        }
        Ok(())
    }

    pub fn set_report_currency(&mut self, report_currency: &str) -> Result<(), ErrorEnvelope> {
        self.layout.report_currency = report_currency.trim().to_ascii_uppercase();
        self.scope.report_currency = self.layout.report_currency.clone();
        self.host.advance_generation();
        let _ = save_layout_config(&self.data_dir, &self.layout);
        self.refresh_all()
    }

    pub fn preview_statement_import(
        &mut self,
        account_id: &str,
        preset: StatementPreset,
        file_path: PathBuf,
    ) -> Result<ImportPreview, ErrorEnvelope> {
        match self
            .host
            .import_statement(account_id, preset, file_path, false)
        {
            Ok((preview, _)) => {
                self.import_preview = Some(preview.clone());
                self.last_import_error = None;
                Ok(preview)
            }
            Err(err) => {
                self.last_import_error = Some(err.clone());
                Err(err)
            }
        }
    }

    pub fn commit_statement_import(
        &mut self,
        account_id: &str,
        preset: StatementPreset,
        file_path: PathBuf,
    ) -> Result<(ImportPreview, CommitImportReceipt), ErrorEnvelope> {
        if let Some(preview) = &self.import_preview {
            let current = self
                .host
                .import_statement(account_id, preset, file_path.clone(), false)?
                .0;
            if preview.account_id != account_id
                || preview.preset != preset
                || preview.file_hash != current.file_hash
            {
                return Err(ErrorEnvelope::new(
                    "IMPORT_PREVIEW_STALE",
                    "文件或映射已改变，请重新预览后提交",
                    false,
                ));
            }
        }
        let (preview, receipt_opt) = self
            .host
            .import_statement(account_id, preset, file_path, true)?;
        let receipt = receipt_opt.ok_or_else(|| {
            ErrorEnvelope::new("IMPORT_NOT_COMMITTED", "missing commit receipt", false)
        })?;
        self.import_preview = Some(preview.clone());
        self.last_import_receipt = Some(receipt.clone());
        self.last_import_error = None;
        self.refresh_all()?;
        Ok((preview, receipt))
    }

    pub(crate) fn start_verification_cancellation_job(
        &mut self,
        duration_ms: u64,
    ) -> Result<JobId, ErrorEnvelope> {
        let job_id = self.host.execute(move |svc| {
            Ok(svc.jobs().spawn_job(
                "verification_cancellation_worker",
                Duration::from_secs(30),
                move |cancel| {
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_millis(duration_ms) {
                        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
                            return Ok(());
                        }
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Ok(())
                },
            ))
        })?;
        self.active_sync_job = Some(job_id);
        self.system_states
            .retain(|s| !matches!(s, WorkbenchSystemState::Cancelled { .. }));
        self.system_states.push(WorkbenchSystemState::Syncing {
            detail: "受控取消验证作业".to_string(),
        });
        Ok(job_id)
    }

    pub fn cancel_active_sync_job(&mut self) -> Result<JobSnapshot, ErrorEnvelope> {
        let job_id = self.active_sync_job.take().ok_or_else(|| {
            ErrorEnvelope::new("NO_ACTIVE_SYNC", "no active sync job to cancel", false)
        })?;
        let snap = self.host.cancel_job(job_id)?;
        self.last_job_snapshot = Some(snap.clone());
        self.system_states
            .retain(|s| !matches!(s, WorkbenchSystemState::Syncing { .. }));
        self.system_states.push(WorkbenchSystemState::Cancelled {
            stage: snap.name.clone(),
        });
        Ok(snap)
    }

    pub fn select_chart_marker(
        &mut self,
        marker_id: &str,
    ) -> Result<MarkerSelectionOutcome, ErrorEnvelope> {
        let slice = self
            .kline_slice
            .as_ref()
            .ok_or_else(|| ErrorEnvelope::new("NO_KLINE_SLICE", "no active K-line slice", false))?;
        let layout = slice
            .markers
            .iter()
            .find(|m| m.marker.id == marker_id)
            .ok_or_else(|| {
                ErrorEnvelope::new("MARKER_NOT_FOUND", format!("no marker {marker_id}"), false)
            })?;
        let target_id = layout.marker.target_id.clone();
        match layout.marker.kind {
            MarkerKind::BuyFill | MarkerKind::SellFill => {
                let gen = self.host.current_generation();
                let row = self
                    .host
                    .get_scoped_transaction(self.scope.clone(), &target_id, gen)?;
                let out = MarkerSelectionOutcome::TradeFill(row);
                self.selected_marker_outcome = Some(out.clone());
                Ok(out)
            }
            MarkerKind::Note | MarkerKind::Plan => {
                let note = self.host.get_scoped_note(
                    self.scope.clone(),
                    &target_id,
                    self.host.current_generation(),
                )?;
                let out = MarkerSelectionOutcome::Note(note);
                self.selected_marker_outcome = Some(out.clone());
                Ok(out)
            }
        }
    }

    pub fn jump_to_chart_context(
        &mut self,
        ctx_id: &str,
    ) -> Result<ChartContextDto, ErrorEnvelope> {
        let ctx = self.host.get_chart_context(ctx_id)?;
        self.layout.active_nav = "nav.market".to_string();
        self.active_instrument = ctx.instrument_id.clone();
        self.active_timeframe = ctx.timeframe.clone();
        self.active_adjustment = ctx.adjustment;
        self.pinned_chart_version = ctx.dataset_version;
        self.latest_dataset_version = ctx.latest_dataset_version;

        let gen = self.host.current_generation();
        let dsv = ctx.dataset_version.unwrap_or(ctx.latest_dataset_version);
        let mut vp = KlineViewport::new(0, 100);
        vp.indicator_config = delta_app::parse_indicator_config(&ctx.indicators_json)?;
        vp.requested_anchor_date = Some(ctx.anchor_date.unwrap_or(ctx.visible_end_date));
        vp.requested_window = Some((ctx.visible_start_date, ctx.visible_end_date));
        let mut scope = self.scope.clone();
        scope.dataset_version = dsv;
        let windowed = self.host.load_scoped_kline_window_slice(
            scope,
            &self.active_instrument,
            &self.active_timeframe,
            self.active_adjustment,
            vp.clone(),
            1000,
            gen,
        )?;
        vp.total_bars = windowed.total_visible_bars;
        vp.visible_start = windowed.visible_start_index;
        vp.visible_end = windowed.visible_end_index;
        if !windowed.bars.is_empty() {
            let anchor = ctx.anchor_date.unwrap_or(ctx.visible_end_date);
            let local = windowed
                .bars
                .partition_point(|bar| bar.session_date < anchor)
                .min(windowed.bars.len() - 1);
            vp.crosshair_index = Some(vp.visible_start + local);
        }
        vp.requested_anchor_date = None;
        vp.requested_window = None;
        self.kline_viewport = vp;
        self.kline_slice = Some(Arc::new(windowed));
        Ok(ctx)
    }

    pub fn edit_and_autosave_note(&mut self, new_body: String) -> Result<i64, ErrorEnvelope> {
        self.note_editor.begin_edit(new_body);
        let mut editor_clone = self.note_editor.clone();
        let scope = self.scope.clone();
        let res = self.host.execute(move |svc| {
            let r = svc.flush_scoped_note_editor_autosave(&scope, &mut editor_clone);
            Ok((editor_clone, r))
        })?;
        self.note_editor = res.0;
        match res.1 {
            Ok(rev) => {
                self.system_states
                    .retain(|s| !matches!(s, WorkbenchSystemState::SaveFailed { .. }));
                self.refresh_all()?;
                Ok(rev)
            }
            Err(err) => {
                self.system_states.push(WorkbenchSystemState::SaveFailed {
                    detail: err.message.clone(),
                });
                Err(err)
            }
        }
    }

    pub fn search_notes(&mut self, query: &str) -> Result<(Vec<NoteDto>, String), ErrorEnvelope> {
        self.notes_search_query = query.to_string();
        self.refresh_notes()?;
        let mode = if query.chars().count() < 3 {
            "bounded_like_fallback"
        } else {
            "fts5_trigram"
        }
        .to_string();
        self.notes_search_mode = mode.clone();
        Ok((self.notes_results.clone(), mode))
    }

    pub(crate) fn refresh_notes(&mut self) -> Result<(), ErrorEnvelope> {
        let result = self.host.query_notes(
            self.scope.clone(),
            &self.notes_search_query,
            false,
            "ui-notes",
            self.host.current_generation(),
        )?;
        self.notes_result_notice = if result.quality == QualityStatus::Partial {
            result.warnings.join("；")
        } else {
            String::new()
        };
        self.notes_results = result.value;
        Ok(())
    }

    pub fn request_ai_review(
        &mut self,
        session_id: &str,
        prompt: &str,
    ) -> Result<AiReviewReport, ErrorEnvelope> {
        self.pre_send_scope = self.runtime.build_pre_send_summary(&self.scope).ok();
        match self.runtime.run_review(
            session_id,
            prompt,
            self.scope.clone(),
            Arc::new(AtomicBool::new(false)),
        ) {
            Ok(rep) => {
                self.last_ai_report = Some(rep.clone());
                self.last_ai_error = None;
                self.system_states
                    .retain(|s| !matches!(s, WorkbenchSystemState::ModelUnavailable { .. }));
                Ok(rep)
            }
            Err(err) => {
                self.last_ai_error = Some(err.clone());
                if err.code == "model_not_configured" || err.code == "provider_unavailable" {
                    self.system_states
                        .retain(|s| !matches!(s, WorkbenchSystemState::ModelUnavailable { .. }));
                    self.system_states
                        .push(WorkbenchSystemState::ModelUnavailable {
                            reason: err.message.clone(),
                        });
                }
                Err(err)
            }
        }
    }
}

// ============================================================================
// 4. Longbridge `DockArea` Panels & `DeltaWorkbench` (`S-15`, `M2-K01`, `M2-W03`..`M2-W07`)
// ============================================================================

pub struct CenterWorkspacePanel {
    pub(crate) focus_handle: FocusHandle,
    pub(crate) training_workspace_focus: FocusHandle,
    pub(crate) training_ticket_focus: FocusHandle,
    pub(crate) state: Arc<Mutex<WorkbenchSharedState>>,
    pub(crate) controller: Entity<WorkbenchController>,
    pub(crate) fields: FormFields,
    pub(crate) scope_fields: FormFields,
    pub(crate) note_body: Entity<TextareaState>,
    pub(crate) autosave_task: Option<Task<()>>,
    pub(crate) applied_settings: Option<(String, String)>,
    pub(crate) applied_model_settings: Option<ModelConnection>,
    pub(crate) draft_model_connection_id: String,
    _subscriptions: Vec<Subscription>,
    pub(crate) flows_table: Entity<TableState<TransactionsTableDelegate>>,
    last_flows_arc: Option<Arc<ResultEnvelope<Vec<TransactionRowDto>>>>,
    pub(crate) plot_bounds: crate::chart_canvas::PlotBounds,
    pub(crate) chart_drag: Option<(gpui_kit::Point<gpui_kit::Pixels>, KlineViewport)>,
    pub(crate) training_plot_bounds: crate::chart_canvas::PlotBounds,
    pub(crate) training_chart_drag: Option<(gpui_kit::Point<gpui_kit::Pixels>, KlineViewport)>,
    /// Playback / data-preparation ticker (`S-54`); exits by itself when idle.
    pub(crate) training_ticker: Option<Task<()>>,
    pub(crate) training_play_last: Option<std::time::Instant>,
    // Local progressive-disclosure UI toggles owned by the center workspace and page modules.
    pub(crate) scope_show_custom: bool,
    pub(crate) data_center_show_account_form: bool,
    pub(crate) data_center_show_advanced_id: bool,
    pub(crate) data_center_show_portfolios: bool,
    pub(crate) data_center_selected_platform: String,
    pub(crate) settings_show_ai_advanced: bool,
    pub(crate) journal_show_structured: bool,
    pub(crate) market_show_raw_indicators: bool,
}

impl CenterWorkspacePanel {
    pub(crate) fn new(
        state: Arc<Mutex<WorkbenchSharedState>>,
        controller: Entity<WorkbenchController>,
        scope_fields: FormFields,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_arc = crate::lock_or_recover(&state).transactions.clone();
        let initial_rows = initial_arc
            .as_ref()
            .map(|e| e.value.clone())
            .unwrap_or_default();
        let delegate = TransactionsTableDelegate::new(initial_rows);
        let flows_table = cx.new(|cx| TableState::new(delegate, window, cx));
        let fields = FormFields::new(CENTER_FIELDS, window, cx);
        let note_body = cx.new(|cx| TextareaState::new(window, cx));
        let mut subscriptions = vec![
            cx.subscribe_in(
                &controller,
                window,
                |panel, _, _: &WorkbenchUpdated, window, cx| {
                    let current_arc = crate::lock_or_recover(&panel.state).transactions.clone();
                    let changed = match (&panel.last_flows_arc, &current_arc) {
                        (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                        (None, None) => false,
                        _ => true,
                    };
                    if changed {
                        let rows = current_arc
                            .as_ref()
                            .map(|result| result.value.clone())
                            .unwrap_or_default();
                        panel.last_flows_arc = current_arc;
                        panel.flows_table.update(cx, |table, cx| {
                            table.delegate_mut().set_rows(rows);
                            cx.notify();
                        });
                    }
                    panel.sync_inputs(window, cx);
                    cx.notify();
                },
            ),
            cx.subscribe_in(
                &flows_table,
                window,
                |panel, table, event: &TableEvent, window, cx| {
                    let index = match event {
                        TableEvent::SelectRow(index) | TableEvent::DoubleClickedRow(index) => {
                            Some(*index)
                        }
                        TableEvent::SelectCell(index, _) => Some(*index),
                        _ => None,
                    };
                    if let Some(id) = index.and_then(|index| {
                        table
                            .read(cx)
                            .delegate()
                            .rows()
                            .get(index)
                            .map(|row| row.event_id.clone())
                    }) {
                        panel.dispatch(Ok(UiAction::SelectTransaction(id)), window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &note_body,
                window,
                |panel, _, event: &InputEvent, window, cx| {
                    panel.note_input_event(event, window, cx)
                },
            ),
        ];
        for key in [
            "form.note_title",
            "form.note_tags",
            "form.thesis",
            "form.invalidation",
            "form.planned_risk",
            "form.execution",
            "form.emotion",
            "form.conclusion",
        ] {
            subscriptions.push(cx.subscribe_in(
                fields.get(key),
                window,
                |panel, _, event: &InputEvent, window, cx| {
                    panel.note_input_event(event, window, cx)
                },
            ));
        }
        Self {
            focus_handle: cx.focus_handle(),
            training_workspace_focus: cx.focus_handle(),
            training_ticket_focus: cx.focus_handle(),
            state,
            controller,
            fields,
            scope_fields,
            note_body,
            autosave_task: None,
            applied_settings: None,
            applied_model_settings: None,
            draft_model_connection_id: format!("model:{}", uuid::Uuid::new_v4()),
            _subscriptions: subscriptions,
            flows_table,
            last_flows_arc: initial_arc,
            plot_bounds: Default::default(),
            chart_drag: None,
            training_plot_bounds: Default::default(),
            training_chart_drag: None,
            training_ticker: None,
            training_play_last: None,
            scope_show_custom: false,
            data_center_show_account_form: false,
            data_center_show_advanced_id: false,
            data_center_show_portfolios: false,
            data_center_selected_platform: String::new(),
            settings_show_ai_advanced: false,
            journal_show_structured: false,
            market_show_raw_indicators: false,
        }
    }

    pub fn flows_table(&self) -> &Entity<TableState<TransactionsTableDelegate>> {
        &self.flows_table
    }

    pub fn training_workspace_focus(&self) -> &FocusHandle {
        &self.training_workspace_focus
    }

    pub fn training_ticket_focus(&self) -> &FocusHandle {
        &self.training_ticket_focus
    }
}

impl BasePanel for CenterWorkspacePanel {
    fn panel_name(&self) -> &'static str {
        "CenterWorkspacePanel"
    }

    fn closable(&self, _cx: &App) -> bool {
        false
    }
}

impl Panel for CenterWorkspacePanel {
    fn title(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let nav = crate::lock_or_recover(&self.state)
            .layout
            .active_nav
            .clone();
        I18nCatalog::tr(&nav)
    }

    fn title_bar(&self, _cx: &App) -> bool {
        false
    }

    fn inner_padding(&self, _cx: &App) -> bool {
        false
    }
}

impl EventEmitter<PanelEvent> for CenterWorkspacePanel {}

impl Focusable for CenterWorkspacePanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for CenterWorkspacePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Borrow shared state under one lock for the active page only: zero per-frame
        // `WorkbenchSharedState::clone()` and zero off-page widget construction (`UI-Q01`).
        let state_arc = Arc::clone(&self.state);
        let guard = crate::lock_or_recover(&state_arc);
        let active_nav = guard.layout.active_nav.as_str();

        let visible_states: Vec<(usize, &WorkbenchSystemState)> = if active_nav == "nav.training" {
            Vec::new()
        } else {
            guard
                .system_states
                .iter()
                .enumerate()
                .filter(|(_, st)| {
                    !(active_nav == "nav.overview"
                        && matches!(st, WorkbenchSystemState::EmptyLibrary))
                })
                .collect()
        };
        let banners_el = (!visible_states.is_empty()).then(|| {
            v_flex()
                .px_4()
                .pt_3()
                .gap_2()
                .children(visible_states.into_iter().map(|(idx, st)| {
                    let state = st.clone();
                    StatusBanner::new(format!("sys-banner-{idx}"), st.clone())
                        .with_locale(Locale::ZhCn)
                        .render_banner_with_action(
                            cx,
                            cx.listener(move |panel, _, window, cx| match &state {
                                WorkbenchSystemState::Syncing { .. } => {
                                    panel.controller.update(cx, |ctl, cx| ctl.cancel_sync(cx))
                                }
                                WorkbenchSystemState::SaveFailed { .. } => {
                                    panel.save_note(window, cx)
                                }
                                WorkbenchSystemState::StaleReport { .. } => {
                                    panel.dispatch(Ok(UiAction::Refresh), window, cx)
                                }
                                WorkbenchSystemState::EmptyLibrary
                                | WorkbenchSystemState::PartialValuation { .. }
                                | WorkbenchSystemState::Offline { .. }
                                | WorkbenchSystemState::Cancelled { .. } => {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.navigate("nav.data_center", window, cx)
                                    })
                                }
                                _ => panel
                                    .controller
                                    .update(cx, |ctl, cx| ctl.navigate("nav.settings", window, cx)),
                            }),
                        )
                }))
        });

        let body: gpui_kit::AnyElement = if active_nav == "nav.market" {
            self.render_market(&guard, cx)
        } else {
            let mut scroll = v_flex()
                .id("center-scroll")
                .flex_1()
                .min_h(px(0.))
                .w_full()
                .overflow_y_scroll()
                .p_4()
                .gap_3();
            match active_nav {
                "nav.overview" => {
                    scroll = scroll.child(self.render_overview(&guard, cx));
                }
                "nav.data_center" => {
                    scroll = scroll.child(self.render_data_center(&guard, cx));
                }
                "nav.journal" => {
                    scroll = scroll.child(self.render_journal(&guard, cx));
                }
                "nav.settings" => {
                    scroll = scroll.child(self.render_settings(&guard, cx));
                }
                "nav.training" => {
                    scroll = scroll.child(self.render_training_page(&guard, cx));
                }
                "nav.assets" => {
                    scroll = scroll.child(self.render_assets(&guard, cx));
                }
                _ => {}
            }
            scroll.into_any_element()
        };

        let scope_bar_el = self.render_contextual_scope_bar(&guard, cx);

        v_flex()
            .id("center-workspace-root")
            .test_support()
            .aria_label(format!("ActiveView:{active_nav}"))
            .size_full()
            .bg(Chrome::canvas(cx))
            .when_some(scope_bar_el, |root, bar| root.child(bar))
            .when_some(banners_el, |root, banners| root.child(banners))
            .child(body)
    }
}

pub struct DeltaWorkbench {
    pub(crate) state: Arc<Mutex<WorkbenchSharedState>>,
    pub(crate) dock_area: Entity<DockArea>,
    _dock_skin: Rc<DockSkin>,
    pub(crate) center_panel: Entity<CenterWorkspacePanel>,
    pub(crate) right_ai_panel: Entity<RightAiReviewPanel>,
    bottom_task_panel: Entity<BottomTaskStatusPanel>,
    pub(crate) controller: Entity<WorkbenchController>,
    pub(crate) scope_fields: FormFields,
    last_scope_descriptor: String,
    last_applied_theme: Option<ThemePreference>,
    last_training_workspace_run: Option<String>,
    _subscription: Subscription,
    _poll_task: Task<()>,
    pending_exit: Option<crate::lifecycle::PendingExit>,
    update_apply_task: Option<Task<()>>,
    last_update_revision: u64,
}

impl DeltaWorkbench {
    pub fn new(
        host: AppHost,
        data_dir: PathBuf,
        as_of_date: NaiveDate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shared = Arc::new(Mutex::new(
            WorkbenchSharedState::loading(host, data_dir, as_of_date)
                .expect("initialize WorkbenchSharedState"),
        ));
        let controller = cx.new(|_| WorkbenchController::new(Arc::clone(&shared)));
        let scope_fields = FormFields::new(
            &[
                ("form.scope_target", "all"),
                ("form.scope_start", ""),
                ("form.scope_end", &as_of_date.to_string()),
            ],
            window,
            cx,
        );
        let s1 = Arc::clone(&shared);
        let scope_for_center = scope_fields.clone();
        let center_panel = cx.new(|cx| {
            CenterWorkspacePanel::new(s1, controller.clone(), scope_for_center, window, cx)
        });
        let s2 = Arc::clone(&shared);
        let right_ai_panel =
            cx.new(|cx| RightAiReviewPanel::new(s2, controller.clone(), window, cx));
        let s3 = Arc::clone(&shared);
        let bottom_task_panel = cx.new(|cx| BottomTaskStatusPanel::new(s3, controller.clone(), cx));

        let (dock_area, dock_skin) =
            DockSkin::dock_area("delta-workbench-dock", Some(1), window, cx);
        dock_skin.set_panel_style(PanelStyle::Auto, cx);

        let default_layout = WorkbenchLayoutConfig::default();
        let cp = center_panel.clone();
        let rp = right_ai_panel.clone();
        let bp = bottom_task_panel.clone();
        dock_area.update(cx, |area, cx| {
            area.set_center(
                DockLayout::tabs().panel_view(gpui_kit::component::dock::panel_handle(cp), cx),
                window,
                cx,
            );
            area.set_dock(
                DockPlacement::Right,
                DockLayout::tabs().panel_view(gpui_kit::component::dock::panel_handle(rp), cx),
                window,
                cx,
            );
            area.set_dock_size(DockPlacement::Right, px(340.0), window, cx);
            if area.is_dock_open(DockPlacement::Right) != default_layout.right_ai_open {
                area.toggle_dock(DockPlacement::Right, window, cx);
            }
            if default_layout.bottom_tasks_open {
                area.set_dock(
                    DockPlacement::Bottom,
                    DockLayout::tabs().panel_view(gpui_kit::component::dock::panel_handle(bp), cx),
                    window,
                    cx,
                );
                area.set_dock_size(DockPlacement::Bottom, px(96.0), window, cx);
            }
        });
        let subscription = cx.subscribe_in(
            &controller,
            window,
            |workbench, _, _: &WorkbenchUpdated, window, cx| {
                // Drop `workbench.state` lock before updating `scope_fields` entities (`UI-B08`).
                let (
                    target,
                    start_str,
                    end_str,
                    descriptor,
                    right,
                    bottom,
                    theme_mode,
                    current_ws_run,
                ) = {
                    let state = crate::lock_or_recover(&workbench.state);
                    let target = match &state.scope.target {
                        ScopeTarget::AllAccounts => "all".into(),
                        ScopeTarget::Accounts(ids) => ids.join(","),
                        ScopeTarget::Portfolio(id) => format!("portfolio:{id}"),
                        ScopeTarget::TrainingRun(id) => format!("training:{id}"),
                    };
                    let start_str = state
                        .scope
                        .start_date
                        .map(|date| date.to_string())
                        .unwrap_or_default();
                    let end_str = state.scope.as_of_date.to_string();
                    let descriptor = format!("{target}|{:?}|{}", state.scope.start_date, end_str);
                    let current_ws_run = (state.layout.active_nav == "nav.training"
                        && state.training.mode == crate::training_ui::TrainingViewMode::Workspace)
                        .then(|| state.training.active_run_id.clone())
                        .flatten();
                    (
                        target,
                        start_str,
                        end_str,
                        descriptor,
                        state.layout.right_ai_open,
                        state.layout.bottom_tasks_open,
                        state.layout.theme_mode,
                        current_ws_run,
                    )
                };
                if workbench.last_applied_theme != Some(theme_mode) {
                    crate::theme::apply_delta_theme_mode(theme_mode, cx);
                    workbench.last_applied_theme = Some(theme_mode);
                }
                if descriptor != workbench.last_scope_descriptor {
                    workbench
                        .scope_fields
                        .set("form.scope_target", target, window, cx);
                    workbench
                        .scope_fields
                        .set("form.scope_start", start_str, window, cx);
                    workbench
                        .scope_fields
                        .set("form.scope_end", end_str, window, cx);
                    workbench.last_scope_descriptor = descriptor;
                }
                if current_ws_run != workbench.last_training_workspace_run {
                    workbench.last_training_workspace_run = current_ws_run.clone();
                    if current_ws_run.is_some() {
                        let (global_focused, trn_focused) =
                            workbench.is_any_non_workspace_or_training_input_focused(window, cx);
                        if !global_focused && !trn_focused {
                            let fh = workbench
                                .center_panel
                                .read(cx)
                                .training_workspace_focus()
                                .clone();
                            fh.focus(window, cx);
                        }
                    }
                }
                let bp = workbench.bottom_task_panel.clone();
                workbench.dock_area.update(cx, |area, cx| {
                    if area.is_dock_open(DockPlacement::Right) != right {
                        area.toggle_dock(DockPlacement::Right, window, cx);
                    }
                    if bottom {
                        if !area.has_dock(DockPlacement::Bottom) {
                            area.set_dock(
                                DockPlacement::Bottom,
                                DockLayout::tabs()
                                    .panel_view(gpui_kit::component::dock::panel_handle(bp), cx),
                                window,
                                cx,
                            );
                            area.set_dock_size(DockPlacement::Bottom, px(96.0), window, cx);
                        } else if !area.is_dock_open(DockPlacement::Bottom) {
                            area.toggle_dock(DockPlacement::Bottom, window, cx);
                        }
                    } else if area.has_dock(DockPlacement::Bottom) {
                        area.remove_dock(DockPlacement::Bottom, window, cx);
                    }
                });
                cx.notify();
            },
        );
        let tick_controller = controller.clone();
        let executor = cx.background_executor().clone();
        let poll_task = cx.spawn_in(window, async move |workbench, cx| {
            let mut prepare_tick: u8 = 0;
            loop {
                executor.timer(Duration::from_millis(100)).await;
                prepare_tick = (prepare_tick + 1) % 3;
                let poll_prepare_now = prepare_tick == 0;
                if tick_controller
                    .update_in(cx, |ctl, window, cx| {
                        ctl.poll_sync(window, cx);
                        if poll_prepare_now {
                            ctl.poll_prepare(window, cx);
                        }
                        ctl.poll_ai_stream(cx);
                    })
                    .is_err()
                    || workbench
                        .update_in(cx, |workbench, window, cx| {
                            workbench.tick_lifecycle(window, cx)
                        })
                        .is_err()
                {
                    break;
                }
            }
        });
        controller.update(cx, |ctl, cx| ctl.dispatch(UiAction::Initialize, window, cx));
        Self {
            state: shared,
            dock_area,
            _dock_skin: dock_skin,
            center_panel,
            right_ai_panel,
            bottom_task_panel,
            controller,
            scope_fields,
            last_scope_descriptor: String::new(),
            last_applied_theme: None,
            last_training_workspace_run: None,
            _subscription: subscription,
            _poll_task: poll_task,
            pending_exit: None,
            update_apply_task: None,
            last_update_revision: crate::lifecycle::update_revision(),
        }
    }

    pub(crate) fn is_any_non_workspace_or_training_input_focused(
        &self,
        window: &Window,
        cx: &App,
    ) -> (bool, bool) {
        let global_input_focused = self.scope_fields.is_any_focused(
            &["form.scope_target", "form.scope_start", "form.scope_end"],
            window,
            cx,
        ) || self
            .right_ai_panel
            .read(cx)
            .question
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let training_input_focused = self
            .center_panel
            .read(cx)
            .is_any_training_text_input_focused(window, cx);
        (global_input_focused, training_input_focused)
    }

    pub fn shared_state(&self) -> &Arc<Mutex<WorkbenchSharedState>> {
        &self.state
    }

    pub fn center_panel(&self) -> &Entity<CenterWorkspacePanel> {
        &self.center_panel
    }
}

impl DeltaWorkbench {
    /// Drain control-pipe and tray requests and advance a pending save-then-exit (`S-29`, `S-31`, `D-37`).
    pub(crate) fn tick_lifecycle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::lifecycle::{
            emit_event, next_control_request, options, ExitReason, PendingExit, APPLY_REQUESTED,
        };
        use crate::tray::TrayCommand;
        use delta_app::{ControlCommand, ControlReply, ControlStatus};
        let mut show_window_from_tray = false;
        while let Some(tray_cmd) = crate::tray::next_tray_command() {
            match tray_cmd {
                TrayCommand::ShowWindow => {
                    show_window_from_tray = true;
                }
                TrayCommand::QuitApp => {
                    if self.pending_exit.is_none() {
                        self.pending_exit = Some(PendingExit::new(ExitReason::UserQuit));
                    }
                }
            }
        }
        if show_window_from_tray
            && self.pending_exit.is_none()
            && options().is_none_or(|options| options.allow_focus)
        {
            crate::tray::restore_main_window(window);
        }
        if crate::tray::take_user_quit_requested() && self.pending_exit.is_none() {
            self.pending_exit = Some(PendingExit::new(ExitReason::UserQuit));
        }
        while let Some((command, reply)) = next_control_request() {
            match command {
                ControlCommand::Focus => {
                    if self.pending_exit.is_none()
                        && options().is_some_and(|options| options.allow_focus)
                    {
                        crate::tray::restore_main_window(window);
                    }
                    emit_event("control-focus", json!({}));
                    let _ = reply.send(ControlReply::new(ControlStatus::Ok, "focused"));
                }
                ControlCommand::QuitForUpdate if self.pending_exit.is_some() => {
                    let _ = reply.send(ControlReply::new(
                        ControlStatus::Busy,
                        "an exit is already in progress",
                    ));
                }
                ControlCommand::QuitForUpdate => {
                    emit_event("control-quit-for-update", json!({}));
                    self.pending_exit = Some(PendingExit::new(ExitReason::Control(reply)));
                }
            }
        }
        if APPLY_REQUESTED.swap(false, std::sync::atomic::Ordering::SeqCst)
            && self.pending_exit.is_none()
        {
            self.pending_exit = Some(PendingExit::new(ExitReason::ApplyUpdate));
        }
        if options().is_none_or(|options| options.allow_focus) {
            crate::tray::sync_window_frame_for_appearance(window.appearance());
        }
        if crate::tray::is_active() {
            let active_work = {
                let state = crate::lock_or_recover(&self.state);
                if state.active_sync_job.is_some() {
                    Some("同步进行中")
                } else if state.training.prepare_job.is_some() {
                    Some("训练数据准备进行中")
                } else if self.controller.read(cx).ai_running {
                    Some("AI 正在生成")
                } else {
                    None
                }
            };
            crate::tray::sync_tooltip(active_work);
        }
        let rev = crate::lifecycle::update_revision();
        if rev != self.last_update_revision {
            self.last_update_revision = rev;
            cx.notify();
            self.center_panel.update(cx, |_, cx| cx.notify());
        }
        if let Some(mut exit) = self.pending_exit.take() {
            if !self.advance_exit(&mut exit, window, cx) {
                self.pending_exit = Some(exit);
            }
        }
    }

    /// One step of the exit sequence. Returns true when the sequence has ended (exited,
    /// refused as busy, or failed); the app is never terminated with unsaved work.
    fn advance_exit(
        &mut self,
        exit: &mut crate::lifecycle::PendingExit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use crate::lifecycle::{
            emit_event, options, ExitPhase, ExitReason, UpdateStatus, APPLY_CONFIRMED_BUSY,
        };
        use delta_app::{ControlReply, ControlStatus};
        fn refuse(
            exit: &crate::lifecycle::PendingExit,
            status: ControlStatus,
            reason: String,
        ) -> bool {
            crate::lifecycle::emit_event(
                "exit-refused",
                json!({"status": status, "reason": reason}),
            );
            match &exit.reason {
                crate::lifecycle::ExitReason::Control(reply) => {
                    let _ = reply.send(ControlReply::new(status, reason));
                }
                crate::lifecycle::ExitReason::ApplyUpdate => {
                    crate::lifecycle::set_update_failed("UPDATE_BUSY", &reason);
                }
                crate::lifecycle::ExitReason::UserQuit => {}
            }
            true
        }
        if exit.timed_out() && !(matches!(exit.phase, ExitPhase::Finish) && exit.dispatched) {
            if matches!(exit.reason, ExitReason::UserQuit) {
                crate::tray::mark_force_exit();
                crate::tray::dispose_active_tray();
                cx.quit();
                return true;
            }
            return refuse(
                exit,
                ControlStatus::Busy,
                "保存未在期限内完成，应用保持运行".into(),
            );
        }
        let busy = {
            let state = crate::lock_or_recover(&self.state);
            if state.active_sync_job.is_some() {
                Some("同步任务进行中")
            } else if state.training.prepare_job.is_some() {
                Some("训练数据准备进行中")
            } else if self.controller.read(cx).ai_running {
                Some("AI 正在生成")
            } else {
                None
            }
        };
        match exit.phase {
            ExitPhase::CheckBusy => {
                if let Some(reason) = busy {
                    if matches!(exit.reason, ExitReason::UserQuit) {
                        if !exit.dispatched {
                            self.controller.update(cx, |ctl, cx| {
                                ctl.cancel_sync(cx);
                                ctl.cancel_ai(cx);
                            });
                            let prepare_job = {
                                let state = crate::lock_or_recover(&self.state);
                                state
                                    .training
                                    .prepare_job
                                    .map(|job| (state.host.clone(), job))
                            };
                            if let Some((host, job)) = prepare_job {
                                let _ = host.cancel_job(job);
                            }
                            exit.dispatched = true;
                            return false;
                        }
                        // Bounded wait for background job cancellation before proceeding to save.
                        if exit.started.elapsed() < Duration::from_secs(3) {
                            return false;
                        }
                        exit.phase = ExitPhase::SaveNote;
                        exit.dispatched = false;
                        return false;
                    }
                    if matches!(exit.reason, ExitReason::ApplyUpdate)
                        && APPLY_CONFIRMED_BUSY.swap(false, std::sync::atomic::Ordering::SeqCst)
                    {
                        // The user explicitly chose to stop running work and update.
                        self.controller.update(cx, |ctl, cx| {
                            ctl.cancel_sync(cx);
                            ctl.cancel_ai(cx);
                        });
                        let prepare_job = {
                            let state = crate::lock_or_recover(&self.state);
                            state
                                .training
                                .prepare_job
                                .map(|job| (state.host.clone(), job))
                        };
                        if let Some((host, job)) = prepare_job {
                            let _ = host.cancel_job(job);
                        }
                        exit.dispatched = true;
                        return false;
                    }
                    if exit.dispatched {
                        return false; // Waiting for the confirmed cancellation to finish.
                    }
                    if matches!(exit.reason, ExitReason::ApplyUpdate) {
                        let version = crate::lifecycle::update_state()
                            .and_then(|state| state.offer.map(|offer| offer.manifest.version))
                            .unwrap_or_default();
                        emit_event("update-busy-prompt", json!({"detail": reason}));
                        crate::lifecycle::set_update_status(UpdateStatus::BusyConfirm {
                            version,
                            detail: reason.into(),
                        });
                        return true;
                    }
                    return refuse(exit, ControlStatus::Busy, reason.into());
                }
                if !self.controller.read(cx).is_idle() {
                    // An import commit or another queued write is still running: wait for it
                    // to finish instead of exiting mid-write (bounded by the exit deadline).
                    return false;
                }
                exit.phase = ExitPhase::SaveNote;
                exit.dispatched = false;
                false
            }
            ExitPhase::SaveNote => {
                let editor = crate::lock_or_recover(&self.state).note_editor.clone();
                if exit.dispatched
                    && matches!(editor.status, delta_app::AutosaveStatus::SaveFailed { .. })
                {
                    if matches!(exit.reason, ExitReason::UserQuit) {
                        exit.phase = ExitPhase::SaveLayout;
                        exit.dispatched = false;
                        return false;
                    }
                    return refuse(
                        exit,
                        ControlStatus::SaveFailed,
                        "笔记保存失败，应用保持运行以免丢失编辑".into(),
                    );
                }
                if crate::controller::note_is_dirty(&editor) {
                    if !exit.dispatched {
                        exit.dispatched = true;
                        self.controller.update(cx, |ctl, cx| {
                            ctl.dispatch(UiAction::SaveNote(editor), window, cx)
                        });
                    }
                    return false;
                }
                if !self.controller.read(cx).is_idle() {
                    return false;
                }
                emit_event("exit-note-saved", json!({}));
                exit.phase = ExitPhase::SaveLayout;
                exit.dispatched = false;
                false
            }
            ExitPhase::SaveLayout => {
                if !exit.dispatched {
                    exit.dispatched = true;
                    self.controller
                        .update(cx, |ctl, cx| ctl.dispatch(UiAction::SaveLayout, window, cx));
                    return false;
                }
                if !self.controller.read(cx).is_idle() {
                    return false;
                }
                exit.phase = ExitPhase::Finish;
                exit.dispatched = false;
                false
            }
            ExitPhase::Finish => match &exit.reason {
                ExitReason::UserQuit => {
                    crate::tray::mark_force_exit();
                    crate::tray::dispose_active_tray();
                    cx.quit();
                    true
                }
                ExitReason::Control(reply) => {
                    let mut answer = ControlReply::new(ControlStatus::Ok, "saved; exiting");
                    answer.relaunch_args = options()
                        .map(|options| options.relaunch_args.clone())
                        .unwrap_or_default();
                    emit_event("exit-for-update", json!({}));
                    crate::tray::mark_force_exit();
                    crate::tray::dispose_active_tray();
                    let _ = reply.send(answer);
                    cx.quit();
                    true
                }
                ExitReason::ApplyUpdate => {
                    if !exit.dispatched {
                        exit.dispatched = true;
                        let window_was_open = !crate::tray::is_hidden_in_tray();
                        crate::lifecycle::set_update_status(UpdateStatus::Applying {
                            version: crate::lifecycle::update_state()
                                .and_then(|state| state.offer.map(|offer| offer.manifest.version))
                                .unwrap_or_default(),
                        });
                        let host = crate::lock_or_recover(&self.state).host.clone();
                        let op = cx.background_executor().spawn(async move {
                            crate::lifecycle::backup_and_launch_installer(&host, window_was_open)
                        });
                        self.update_apply_task =
                            Some(cx.spawn_in(window, async move |workbench, cx| {
                                let res = op.await;
                                let _ = workbench.update(cx, |workbench, cx| {
                                    workbench.update_apply_task = None;
                                    match res {
                                        Ok(()) => {
                                            emit_event("exit-for-update", json!({}));
                                            crate::tray::mark_force_exit();
                                            crate::tray::dispose_active_tray();
                                            cx.quit();
                                        }
                                        Err(error) => {
                                            workbench.pending_exit = None;
                                            crate::lifecycle::set_update_failed(
                                                error.code(),
                                                &error.to_string(),
                                            );
                                            workbench.last_update_revision =
                                                crate::lifecycle::update_revision();
                                            cx.notify();
                                            workbench.center_panel.update(cx, |_, cx| cx.notify());
                                        }
                                    }
                                });
                            }));
                    }
                    false
                }
            },
        }
    }
}

// ============================================================================
// 5. Binary Entrypoint, `--ui-smoke`, and `--ui-bench` (`M2-K02`, `M2-K06`, `M2-A-20`)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiBenchReport {
    pub executed_at: String,
    pub hardware_logical_cores: usize,
    pub transaction_rows: usize,
    pub table_scroll_frames: usize,
    pub table_scroll_p50_us: u64,
    pub table_scroll_p95_us: u64,
    pub kline_total_bars: usize,
    pub kline_visible_bars: usize,
    pub kline_frames: usize,
    pub kline_p50_us: u64,
    pub kline_p95_us: u64,
    pub kline_p99_us: u64,
    pub kline_equivalent_fps_at_p95: f64,
    pub cancel_ui_latency_ms: u64,
    pub cancel_backend_latency_ms: u64,
    pub table_scroll_p99_us: u64,
    pub chart_frame_times_us: Vec<u64>,
    pub table_frame_times_us: Vec<u64>,
    pub chart_update_times_us: Vec<u64>,
    pub native_chart_paints: usize,
    pub native_table_cells: usize,
    pub native_window_created: bool,
    pub focus_stolen: bool,
    pub visible_windows: usize,
    pub build_profile: String,
    pub cpu: String,
    pub gpu: String,
    pub window_size: String,
    pub scale_factor: f32,
    pub measurement: String,
    pub first_screen_times_ms: Vec<u64>,
    pub first_screen_p50_ms: u64,
    pub first_screen_p95_ms: u64,
    pub first_screen_p99_ms: u64,
    pub interaction_times_us: Vec<u64>,
    pub interaction_p50_us: u64,
    pub interaction_p95_us: u64,
    pub interaction_p99_us: u64,
    pub workbench_measurement: String,
    /// Windows power-throttling state of the measuring process (`EXECUTION_SPEED_OPT_OUT`).
    #[serde(default)]
    pub power_throttling: String,
}

/// Verification owns a newly created child, never the caller's supplied root.
pub(crate) struct VerificationDirectory {
    pub(crate) path: PathBuf,
    parent: PathBuf,
}

impl VerificationDirectory {
    pub(crate) fn create(base: &Path, mode: &str) -> Result<Self, ErrorEnvelope> {
        delta_app::ensure_channel_data_isolation(base, BuildChannel::Source)
            .map_err(|e| ErrorEnvelope::new("VERIFICATION_PATH", e.to_string(), false))?;
        fs::create_dir_all(base)
            .map_err(|e| ErrorEnvelope::new("VERIFICATION_PATH", e.to_string(), false))?;
        let parent = fs::canonicalize(base)
            .map_err(|e| ErrorEnvelope::new("VERIFICATION_PATH", e.to_string(), false))?;
        let path = parent.join(format!("delta-{mode}-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path)
            .map_err(|e| ErrorEnvelope::new("VERIFICATION_PATH", e.to_string(), false))?;
        Ok(Self { path, parent })
    }

    pub(crate) fn cleanup(&self) -> Result<(), ErrorEnvelope> {
        if !self.path.exists() {
            return Ok(());
        }
        let metadata = fs::symlink_metadata(&self.path)
            .map_err(|e| ErrorEnvelope::new("VERIFICATION_CLEANUP", e.to_string(), false))?;
        #[cfg(windows)]
        let redirected = {
            use std::os::windows::fs::MetadataExt as _;
            metadata.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
        };
        #[cfg(not(windows))]
        let redirected = metadata.file_type().is_symlink();
        let resolved = fs::canonicalize(&self.path)
            .map_err(|e| ErrorEnvelope::new("VERIFICATION_CLEANUP", e.to_string(), false))?;
        if redirected || resolved != self.path || resolved.parent() != Some(self.parent.as_path()) {
            return Err(ErrorEnvelope::new(
                "VERIFICATION_CLEANUP",
                "验证目录身份已改变，保留目录供检查",
                false,
            ));
        }
        fs::remove_dir_all(&self.path)
            .map_err(|e| ErrorEnvelope::new("VERIFICATION_CLEANUP", e.to_string(), false))
    }
}

pub fn run_fixed_scale_ui_bench(data_dir: &Path) -> Result<UiBenchReport, ErrorEnvelope> {
    let owned = VerificationDirectory::create(data_dir, "bench")?;
    let result = run_fixed_scale_bench_in_owned_directory(&owned.path);
    match (result, owned.cleanup()) {
        (Err(err), _) => Err(err),
        (Ok(_), Err(cleanup_err)) => Err(cleanup_err),
        (Ok(report), Ok(())) => Ok(report),
    }
}

fn run_fixed_scale_bench_in_owned_directory(
    data_dir: &Path,
) -> Result<UiBenchReport, ErrorEnvelope> {
    apply_process_quiet_guards();
    // The hidden benchmark window must not be measured under OS background throttling.
    let power_throttling = delta_app::opt_out_of_execution_speed_throttling();
    let mut report = crate::ui_verification::run_native_benchmark()?;
    report.power_throttling = power_throttling;
    let executable = std::env::current_exe()
        .map_err(|e| ErrorEnvelope::new("BENCH_EXECUTABLE", e.to_string(), false))?;
    for _ in 0..5 {
        let result = run_quiet_command(
            executable.as_os_str(),
            [
                "--ui-smoke",
                "--workbench-bench",
                "--data-dir",
                &data_dir.join("startup-runs").display().to_string(),
            ],
            None,
            &BTreeMap::new(),
        )
        .map_err(|e| ErrorEnvelope::new("BENCH_WORKBENCH", e.to_string(), false))?;
        let sample: Value = serde_json::from_str(&result.stdout).map_err(|_| {
            ErrorEnvelope::new("BENCH_WORKBENCH", "工作台原生测量未返回有效结果", false)
        })?;
        if result.status_code != Some(0)
            || result.timed_out
            || sample["status"] != "passed"
            || sample["native_window_created"] != true
            || sample["visible_windows"] != 0
            || sample["focus_stolen"] != false
            || sample["navigation_actions"] != 60
        {
            return Err(ErrorEnvelope::new(
                "BENCH_WORKBENCH",
                "工作台原生测量没有完成",
                false,
            ));
        }
        report.first_screen_times_ms.push(
            sample["first_screen_ms"]
                .as_u64()
                .ok_or_else(|| ErrorEnvelope::new("BENCH_WORKBENCH", "首屏样本缺失", false))?,
        );
        let navigation = sample["navigation_times_us"]
            .as_array()
            .ok_or_else(|| ErrorEnvelope::new("BENCH_WORKBENCH", "交互样本缺失", false))?;
        if navigation.len() != 60 {
            return Err(ErrorEnvelope::new(
                "BENCH_WORKBENCH",
                "交互样本数量不足",
                false,
            ));
        }
        for time in navigation {
            report.interaction_times_us.push(
                time.as_u64()
                    .ok_or_else(|| ErrorEnvelope::new("BENCH_WORKBENCH", "交互样本无效", false))?,
            );
        }
    }
    (
        report.first_screen_p50_ms,
        report.first_screen_p95_ms,
        report.first_screen_p99_ms,
    ) = crate::ui_verification::percentiles(&report.first_screen_times_ms);
    (
        report.interaction_p50_us,
        report.interaction_p95_us,
        report.interaction_p99_us,
    ) = crate::ui_verification::percentiles(&report.interaction_times_us);
    report.workbench_measurement = "5 fresh processes: AC-02 local library, Rust entry through fixture setup, host load and first native paint (excludes OS executable loader and does not flush disk caches); 300 navigation actions through settings persistence and native paint, including the 20 ms observer interval. 100k table/chart component scale is measured separately.".into();
    let paths = verification_app_paths(data_dir);
    let mut svc = AppService::open(paths, "USD", "USD", "UTC", true)?;
    let _ = seed_ac02_fixture_in_service(&mut svc)?;
    let host = AppHost::from_service(svc);
    let mut shared = WorkbenchSharedState::new(
        host,
        data_dir.to_path_buf(),
        NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
    )?;

    // Controlled worker cancellation measures dispatch separately from actual resource release.
    let job_id = shared.start_verification_cancellation_job(5000)?;
    let cancel_t0 = Instant::now();
    let snap = shared.cancel_active_sync_job()?;
    let cancel_ui_latency_ms = cancel_t0.elapsed().as_millis() as u64;
    let _ = shared
        .host
        .wait_job_finished(job_id, Duration::from_secs(5))?;
    let cancel_backend_latency_ms = cancel_t0.elapsed().as_millis() as u64;
    let _ = shared.host.shutdown();
    if !matches!(snap.state, JobState::Cancelled(_)) {
        return Err(ErrorEnvelope::new(
            "BENCH_CANCEL_FAILED",
            "sync job did not transition to Cancelled",
            false,
        ));
    }

    report.cancel_ui_latency_ms = cancel_ui_latency_ms;
    report.cancel_backend_latency_ms = cancel_backend_latency_ms;
    Ok(report)
}

pub fn run_desktop_entrypoint() -> ExitCode {
    let entry_started = Instant::now();
    apply_process_quiet_guards();
    let _job = QuietJobObject::new().inspect(|j| {
        let _ = j.assign_current_process();
    });

    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // The installer restarts the app with its previous arguments, hex-encoded (`S-31`).
    if let Some(position) = args.iter().position(|a| a == "--restore-args") {
        match args
            .get(position + 1)
            .and_then(|encoded| delta_app::update::decode_relaunch_args(encoded))
        {
            Some(restored) if !restored.iter().any(|a| a == "--restore-args") => args = restored,
            _ => {
                eprintln!("invalid --restore-args");
                return ExitCode::from(2);
            }
        }
    }
    let has_flag = |f: &str| args.iter().any(|a| a == f);
    let parse_flag = |f: &str| args.windows(2).find(|w| w[0] == f).map(|w| w[1].clone());

    if has_flag("--build-info") {
        println!("{}", delta_app::build_info("delta-desktop"));
        return ExitCode::SUCCESS;
    }

    if has_flag("--version") || has_flag("-V") {
        println!(
            "{} {} ({})",
            InstallIdentity::current()
                .map(InstallIdentity::name)
                .unwrap_or("delta-source"),
            delta_app::app_version(),
            BuildChannel::current().as_str()
        );
        return ExitCode::SUCCESS;
    }
    if has_flag("--help") || has_flag("-h") {
        println!(
            "delta (M5) - GPUI desktop investment review & training workbench\n\
             Flags:\n\
             - --data-dir <dir>\n\
             - --background (start in the system tray without showing a window; install-dev uses it)\n\
             - --ui-smoke [--data-dir <dir>]\n\
             - --ui-bench [--data-dir <dir>]\n\
             - --m4-ui-smoke [--data-dir <dir>]\n\
             - --m4-ui-bench [--data-dir <dir>]\n\
             - --m5-ui-smoke [--data-dir <dir>]\n\
             - --m5-ui-bench [--data-dir <dir>]\n\
             - --build-info | --version | --help"
        );
        return ExitCode::SUCCESS;
    }

    let cli_data_dir = parse_flag("--data-dir").map(PathBuf::from);
    if has_flag("--m4-ui-smoke") {
        return match crate::ui_verification::run_m4_ui_smoke(cli_data_dir.as_deref()) {
            Ok(rep) => {
                println!(
                    "{}",
                    sanitize_terminal_output(&serde_json::to_string(&rep).unwrap_or_default())
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", sanitize_terminal_output(&e.message));
                ExitCode::from(1)
            }
        };
    }

    if has_flag("--m5-ui-smoke") {
        return match crate::ui_verification_m5::run_m5_ui_smoke(cli_data_dir.as_deref()) {
            Ok(rep) => {
                println!(
                    "{}",
                    sanitize_terminal_output(&serde_json::to_string(&rep).unwrap_or_default())
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", sanitize_terminal_output(&e.message));
                ExitCode::from(1)
            }
        };
    }
    if has_flag("--m5-ui-bench") {
        return match crate::ui_verification_m5::run_m5_k02_playback_bench(cli_data_dir.as_deref()) {
            Ok(rep) => {
                println!(
                    "{}",
                    sanitize_terminal_output(&serde_json::to_string(&rep).unwrap_or_default())
                );
                if rep.passed {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(e) => {
                eprintln!("{}", sanitize_terminal_output(&e.message));
                ExitCode::from(1)
            }
        };
    }

    if has_flag("--m4-ui-bench") {
        return match crate::ui_verification::run_m4_k03_next_bar_bench(cli_data_dir.as_deref()) {
            Ok(rep) => {
                println!(
                    "{}",
                    sanitize_terminal_output(&serde_json::to_string(&rep).unwrap_or_default())
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", sanitize_terminal_output(&e.message));
                ExitCode::from(1)
            }
        };
    }
    if has_flag("--ui-smoke") {
        // Opt out of Windows EcoQoS so `--ui-smoke --workbench-bench` first-screen and navigation
        // timings are measured at normal execution speed (`UI-B10`).
        let _ = delta_app::opt_out_of_execution_speed_throttling();
        let base = cli_data_dir.unwrap_or_else(std::env::temp_dir);
        let owned = match VerificationDirectory::create(&base, "smoke") {
            Ok(owned) => owned,
            Err(error) => {
                eprintln!("{}", sanitize_terminal_output(&error.message));
                return ExitCode::from(1);
            }
        };
        let tmp_dir = owned.path.clone();
        let res = (|| -> Result<Value, ErrorEnvelope> {
            let paths = verification_app_paths(&tmp_dir);
            let mut svc = AppService::open(paths, "USD", "USD", "UTC", true)?;
            seed_ac02_fixture_in_service(&mut svc)?;
            let host = AppHost::from_service(svc);
            let host_shutdown = host.clone();
            let out = crate::ui_verification::run_native_smoke(
                host,
                tmp_dir.clone(),
                entry_started,
                if has_flag("--workbench-bench") { 10 } else { 1 },
            );
            let _ = host_shutdown.shutdown();
            out
        })();
        let cleanup = owned.cleanup();
        let final_res = match (res, cleanup) {
            (Err(err), _) => Err(err),
            (Ok(_), Err(cleanup_err)) => Err(cleanup_err),
            (Ok(v), Ok(())) => Ok(v),
        };
        return match final_res {
            Ok(mut v) => {
                v["build_info"] = delta_app::build_info("delta-desktop");
                println!("{}", sanitize_terminal_output(&v.to_string()));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", sanitize_terminal_output(&e.message));
                ExitCode::from(1)
            }
        };
    }

    if has_flag("--ui-bench") {
        let base = cli_data_dir.unwrap_or_else(std::env::temp_dir);
        let res = run_fixed_scale_ui_bench(&base);
        return match res {
            Ok(rep) => {
                println!(
                    "{}",
                    sanitize_terminal_output(&serde_json::to_string(&rep).unwrap_or_default())
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", sanitize_terminal_output(&e.message));
                ExitCode::from(1)
            }
        };
    }

    // Gate-only hidden resident mode: never available to the user's release/dev identities.
    let resident = has_flag("--verification-resident");
    let identity = InstallIdentity::current();
    if resident && identity.is_some_and(|identity| !identity.is_test()) {
        eprintln!("verification mode is restricted to test identities");
        return ExitCode::from(2);
    }

    // Single instance (`S-29`): a second start only signals the running instance.
    let _instance = match identity.map(delta_app::SingleInstance::acquire) {
        None => None,
        Some(Ok(instance)) => Some(instance),
        Some(Err(delta_app::InstanceError::AlreadyRunning(_))) => {
            let identity = identity.unwrap();
            // D-36 `--background` must stay silent and never pop/focus an existing window (`UI-B15`).
            if has_flag("--background") {
                println!(
                    "{}",
                    json!({"status": "already-running-background", "identity": identity.name()})
                );
                return ExitCode::SUCCESS;
            }
            let reply = delta_app::send_control_command(
                identity,
                delta_app::ControlCommand::Focus,
                Duration::from_secs(10),
            );
            println!(
                "{}",
                json!({"status": "signalled-existing-instance", "identity": identity.name(),
                    "reply": reply.as_ref().ok(), "error": reply.as_ref().err().map(|e| e.code())})
            );
            return ExitCode::SUCCESS;
        }
        Some(Err(error)) => {
            eprintln!("{}", sanitize_terminal_output(&error.to_string()));
            return ExitCode::from(1);
        }
    };
    #[cfg(windows)]
    if let Some(identity) = identity {
        let aumid: Vec<u16> = identity
            .app_user_model_id()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(aumid.as_ptr());
        }
    }
    let (control_sender, control_receiver) = std::sync::mpsc::channel();
    crate::lifecycle::install_control_receiver(control_receiver);
    let _control = identity.and_then(|identity| {
        delta_app::ControlServer::start(identity, crate::lifecycle::bridge_handler(control_sender))
            .map_err(|error| eprintln!("{}", sanitize_terminal_output(&error.to_string())))
            .ok()
    });

    let paths = match resolve_app_paths(None, cli_data_dir.as_deref()) {
        Ok(paths) => paths,
        Err(error) => {
            eprintln!("{}", sanitize_terminal_output(&error.to_string()));
            return ExitCode::from(1);
        }
    };
    let mut relaunch_args = Vec::new();
    if let Some(dir) = &cli_data_dir {
        relaunch_args.extend(["--data-dir".to_string(), dir.display().to_string()]);
    }
    if resident {
        relaunch_args.push("--verification-resident".into());
        if let Some(seconds) = parse_flag("--verification-max-seconds") {
            relaunch_args.extend(["--verification-max-seconds".into(), seconds]);
        }
    }
    crate::lifecycle::install_options(crate::lifecycle::LifecycleOptions {
        relaunch_args,
        allow_focus: !resident,
        backup_root: paths.default_backup_dir.clone(),
        emit_events: resident,
        event_log: resident.then(|| paths.data_dir.join("verification-events.jsonl")),
    });
    if resident {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            crate::lifecycle::emit_event("resident-panic", json!({"message": info.to_string()}));
            previous(info);
        }));
        crate::lifecycle::emit_event(
            "resident-started",
            json!({"args": std::env::args().skip(1).collect::<Vec<_>>()}),
        );
    }
    if resident {
        let options = crate::ui_verification::ResidentOptions {
            seed: has_flag("--verification-seed"),
            pending_note: parse_flag("--verification-pending-note"),
            busy_sync_ms: parse_flag("--verification-busy-sync-ms").and_then(|v| v.parse().ok()),
            apply_update: has_flag("--verification-apply-update"),
            ignore_control: has_flag("--verification-ignore-control"),
            max_seconds: parse_flag("--verification-max-seconds")
                .and_then(|v| v.parse().ok())
                .unwrap_or(240),
        };
        let code = match crate::ui_verification::run_native_resident(paths, options) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                crate::lifecycle::emit_event(
                    "resident-failed",
                    json!({"code": error.code, "message": error.message}),
                );
                ExitCode::from(1)
            }
        };
        crate::lifecycle::clear_control_receiver();
        return code;
    }

    // Default interactive desktop window launch
    let data_dir = paths.data_dir.clone();
    // `install-dev` starts the dev build this way after every install (D-36): tray icon only,
    // no main window shown (or minimized on the taskbar if tray icon creation failed); clicking
    // the tray icon or launching from the Start menu / desktop shows and focuses the window.
    let background = has_flag("--background");
    let display_name = identity
        .map(InstallIdentity::display_name)
        .unwrap_or("DELTA Dev");
    let host = match AppHost::spawn(paths, "USD", "USD", "UTC") {
        Ok(host) => host,
        Err(error) => {
            crate::lifecycle::clear_control_receiver();
            eprintln!("{}", sanitize_terminal_output(&error.message));
            return ExitCode::from(1);
        }
    };
    let host_shutdown = host.clone();
    crate::lifecycle::initialize_updates(data_dir.clone(), false);
    let _tray_guard = crate::tray::start_interactive_tray(display_name);
    let startup_mode = crate::tray::decide_startup_mode(background, crate::tray::is_active());
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.run(move |cx| {
        gpui_kit::init(cx);
        crate::theme::apply_delta_theme(cx);
        let as_of = Utc::now().date_naive();
        let show_initially = startup_mode != crate::tray::BackgroundStartupMode::TrayOnly;
        let options = WindowOptions {
            titlebar: Some(gpui_kit::TitlebarOptions {
                title: Some(SharedString::from(display_name)),
                ..Default::default()
            }),
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(
                gpui_kit::Bounds::centered(None, gpui_kit::size(px(1440.), px(900.)), cx),
            )),
            window_min_size: Some(gpui_kit::size(px(960.), px(600.))),
            show: show_initially,
            focus: startup_mode == crate::tray::BackgroundStartupMode::NormalWindow,
            ..WindowOptions::default()
        };
        cx.open_window(options, move |window, cx| {
            crate::tray::register_main_window(show_initially);
            if startup_mode == crate::tray::BackgroundStartupMode::MinimizedTaskbar {
                window.minimize_window();
            }
            let view = cx.new(|cx| DeltaWorkbench::new(host, data_dir, as_of, window, cx));
            let shared_for_close = Arc::clone(view.read(cx).shared_state());
            let quit_requested_once = std::sync::atomic::AtomicBool::new(false);
            window.on_window_should_close(cx, move |_window, _cx| {
                let close_action = crate::lock_or_recover(&shared_for_close)
                    .layout
                    .close_action;
                match crate::tray::decide_window_close(
                    close_action,
                    crate::tray::is_active(),
                    crate::tray::is_force_exiting(),
                ) {
                    crate::tray::CloseDecision::AllowImmediateClose => {
                        crate::tray::dispose_active_tray();
                        true
                    }
                    crate::tray::CloseDecision::HideToTray => {
                        if crate::tray::hide_to_tray() {
                            false
                        } else {
                            crate::tray::request_user_quit();
                            false
                        }
                    }
                    crate::tray::CloseDecision::GracefulQuit => {
                        if quit_requested_once.swap(true, std::sync::atomic::Ordering::SeqCst) {
                            crate::tray::mark_force_exit();
                            crate::tray::dispose_active_tray();
                            true
                        } else {
                            crate::tray::request_user_quit();
                            false
                        }
                    }
                }
            });
            cx.new(|cx| gpui_kit::component::Root::new(view, window, cx))
        })
        .expect("open DELTA desktop window");
    });
    crate::tray::dispose_active_tray();
    let _ = host_shutdown.shutdown();
    crate::lifecycle::clear_control_receiver();
    ExitCode::SUCCESS
}

pub(crate) fn verification_app_paths(data_dir: &Path) -> delta_app::ResolvedAppPaths {
    let documents_dir = data_dir.join("documents");
    delta_app::ResolvedAppPaths {
        channel: BuildChannel::Source,
        data_dir: data_dir.to_path_buf(),
        documents_dir: documents_dir.clone(),
        default_export_dir: documents_dir.join("exports"),
        default_backup_dir: data_dir.join("backups"),
        credential_prefix: format!("delta-test-native-{}", uuid::Uuid::new_v4()),
    }
}

// ============================================================================
// 6. Headless `#[gpui_kit::test]` Suite (`M2-K01`, `M2-A-03`, `M2-A-07`..`M2-A-09`, `M2-A-11`, `M2-A-12`, `M2-A-16`)
// ============================================================================

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::i18n::PRIMARY_NAV_KEYS;
    use delta_app::{
        count_visible_windows_for_current_process, parse_decimal_lossless,
        set_note_save_fault_injection_for_test, AccountBalanceSnapshotDto, AutosaveStatus,
        ModelProtocol,
    };
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::TestAppContext;

    fn temp_test_dir(tag: &str) -> PathBuf {
        crate::test_support::temp_test_dir("delta_m2_desktop", tag)
    }

    fn click_control(cx: &mut gpui_kit::VisualTestContext, id: &'static str) {
        crate::test_support::click_id(cx, id);
    }

    #[gpui_kit::test]
    async fn actual_controls_preserve_input_save_before_scope_switch_and_recover_failure(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("interaction_regression");
        let mut service = AppService::open(
            resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap(),
            "USD",
            "USD",
            "UTC",
            true,
        )
        .unwrap();
        seed_ac02_fixture_in_service(&mut service).unwrap();
        let host = AppHost::from_service(service);
        let mut runtime = AgentRuntime::new(host.clone()).unwrap();
        runtime
            .configure_model_connection(
                ModelConnection::loopback(
                    "saved-library-model",
                    ModelProtocol::OpenAiChatCompletions,
                    "http://127.0.0.1:1/v1",
                    "restored-model",
                ),
                None,
            )
            .unwrap();
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(
                host.clone(),
                tmp.clone(),
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                window,
                cx,
            )
        });
        let (controller, center, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (
                view.controller.clone(),
                view.center_panel.clone(),
                Arc::clone(view.shared_state()),
            )
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().overview.is_some()
            })
            .await;

        click_control(cx, "nav-btn-nav-journal");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        assert_eq!(state.lock().unwrap().layout.active_nav, "nav.journal");
        click_control(cx, "scope-custom-toggle");
        cx.update(|window, cx| {
            let body = center.read(cx).note_body.clone();
            let focus = body.read(cx).focus_handle(cx);
            focus.focus(window, cx);
        });
        cx.simulate_input("复核输入");
        assert_eq!(state.lock().unwrap().note_editor.body_buffer, "复核输入");
        cx.executor().advance_clock(Duration::from_millis(1100));
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy
                    && matches!(
                        ctl.state.lock().unwrap().note_editor.status,
                        AutosaveStatus::Saved { .. }
                    )
            })
            .await;
        let note_id = state.lock().unwrap().note_editor.note_id.clone();
        assert_eq!(host.get_note(&note_id).unwrap().body_markdown, "复核输入");

        host.execute(|_| {
            set_note_save_fault_injection_for_test(true);
            Ok(())
        })
        .unwrap();
        cx.simulate_input(" · 保存失败缓冲");
        cx.update(|window, cx| {
            workbench.update(cx, |workbench, cx| {
                workbench
                    .scope_fields
                    .set("form.scope_target", "ACC-1", window, cx)
            });
        });
        click_control(cx, "scope-apply");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().ui_error.is_some()
            })
            .await;
        assert!(matches!(
            state.lock().unwrap().scope.target,
            ScopeTarget::AllAccounts
        ));
        assert_eq!(state.lock().unwrap().note_editor.note_id, note_id);
        assert!(state
            .lock()
            .unwrap()
            .note_editor
            .body_buffer
            .contains("保存失败缓冲"));
        assert!(matches!(
            state.lock().unwrap().note_editor.status,
            AutosaveStatus::SaveFailed { .. }
        ));
        host.execute(|_| {
            set_note_save_fault_injection_for_test(false);
            Ok(())
        })
        .unwrap();
        click_control(cx, "note-save");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy
                    && matches!(
                        ctl.state.lock().unwrap().note_editor.status,
                        AutosaveStatus::Saved { .. }
                    )
            })
            .await;
        assert!(host
            .get_note(&note_id)
            .unwrap()
            .body_markdown
            .contains("保存失败缓冲"));
        click_control(cx, "scope-apply");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy
                    && matches!(
                        ctl.state.lock().unwrap().scope.target,
                        ScopeTarget::Accounts(_)
                    )
            })
            .await;
        assert_eq!(state.lock().unwrap().scope.resolved_accounts, vec!["ACC-1"]);
        assert_ne!(state.lock().unwrap().note_editor.note_id, note_id);

        click_control(cx, "nav-btn-nav-settings");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        cx.update(|_, cx| {
            let panel = center.read(cx);
            assert_eq!(
                panel.fields.value("form.model_protocol", cx),
                "openai-chat-completions"
            );
            assert_eq!(
                panel.fields.value("form.base_url", cx),
                "http://127.0.0.1:1/v1"
            );
            assert_eq!(panel.fields.value("form.model_id", cx), "restored-model");
            assert_eq!(panel.fields.value("form.api_key", cx), "");
        });
        cx.update(|window, cx| {
            center.update(cx, |panel, cx| {
                panel.fields.set("form.report_currency", "EUR", window, cx);
                panel
                    .fields
                    .set("form.model_id", "unsaved-model-draft", window, cx);
            });
            controller.update(cx, |ctl, cx| ctl.dispatch(UiAction::Refresh, window, cx));
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        cx.update(|_, cx| {
            assert_eq!(
                center.read(cx).fields.value("form.report_currency", cx),
                "EUR"
            );
            assert_eq!(
                center.read(cx).fields.value("form.model_id", cx),
                "unsaved-model-draft"
            );
        });
        assert_eq!(state.lock().unwrap().layout.report_currency, "USD");
        click_control(cx, "settings-tab-ai_model");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        click_control(cx, "model-configure");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        let saved = runtime.model_connection_settings().unwrap().unwrap();
        assert_eq!(saved.id, "saved-library-model");
        assert_eq!(saved.model_id, "unsaved-model-draft");
        assert_eq!(count_visible_windows_for_current_process(), 0);
        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn actual_first_run_import_preview_commit_and_ai_failure_controls_reach_the_host(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("first_run_controls");
        let host = AppHost::from_service(
            AppService::open(verification_app_paths(&tmp), "USD", "USD", "UTC", true).unwrap(),
        );
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(
                host.clone(),
                tmp.clone(),
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui_kit::size(px(1400.), px(1500.)));
        let (controller, center, ai, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (
                view.controller.clone(),
                view.center_panel.clone(),
                view.right_ai_panel.clone(),
                Arc::clone(view.shared_state()),
            )
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        click_control(cx, "nav-btn-nav-data_center");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        cx.update(|window, cx| {
            center.update(cx, |panel, cx| {
                panel.fields.set("form.account_id", "ACC-UI", window, cx);
                panel
                    .fields
                    .set("form.account_name", "离线控件账户", window, cx);
            })
        });
        click_control(cx, "account-save");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && !ctl.state.lock().unwrap().accounts.is_empty()
            })
            .await;
        assert_eq!(host.list_accounts().unwrap()[0].id, "ACC-UI");
        let statement = tmp.join("synthetic-statement.csv");
        let contents = concat!(
            "account,event_type,occurred_at,timezone,symbol,side,quantity,price,quote_currency,fee_amount,fee_currency,source_id\n",
            "ACC-UI,opening_balance,2026-01-02 10:00:00,UTC,USD,buy,2000,1,USD,0,USD,UI-OPEN\n",
            "ACC-UI,buy,2026-01-05 15:00:00,UTC,NASDAQ:AAPL,buy,2,100,USD,1,USD,UI-BUY\n",
        );
        fs::write(&statement, contents).unwrap();
        cx.update(|window, cx| {
            center.update(cx, |panel, cx| {
                panel
                    .fields
                    .set("form.import_account", "ACC-UI", window, cx);
                panel.fields.set(
                    "form.import_path",
                    statement.display().to_string(),
                    window,
                    cx,
                );
            })
        });
        click_control(cx, "import-preview");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().import_preview.is_some()
            })
            .await;
        assert_eq!(
            state
                .lock()
                .unwrap()
                .import_preview
                .as_ref()
                .unwrap()
                .rows
                .len(),
            2
        );
        fs::write(&statement, contents.replace(",2,100,", ",2,101,")).unwrap();
        click_control(cx, "import-commit");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().ui_error.is_some()
            })
            .await;
        assert_eq!(
            state.lock().unwrap().ui_error.as_ref().unwrap().code,
            "IMPORT_PREVIEW_STALE"
        );
        assert!(state
            .lock()
            .unwrap()
            .transactions
            .as_ref()
            .unwrap()
            .value
            .is_empty());
        fs::write(&statement, contents).unwrap();
        click_control(cx, "import-preview");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        click_control(cx, "import-commit");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().last_import_receipt.is_some()
            })
            .await;
        assert_eq!(
            state
                .lock()
                .unwrap()
                .last_import_receipt
                .as_ref()
                .unwrap()
                .committed_events,
            2
        );
        click_control(cx, "import-preview");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        assert!(state
            .lock()
            .unwrap()
            .import_preview
            .as_ref()
            .unwrap()
            .already_imported_batch_id
            .is_some());
        click_control(cx, "import-commit");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        assert!(
            state
                .lock()
                .unwrap()
                .last_import_receipt
                .as_ref()
                .unwrap()
                .idempotent_skipped
        );
        assert_eq!(
            state
                .lock()
                .unwrap()
                .transactions
                .as_ref()
                .unwrap()
                .value
                .len(),
            2
        );
        click_control(cx, "dock-toggle-ai");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        cx.update(|window, cx| {
            let question = ai.read(cx).question.clone();
            question.read(cx).focus_handle(cx).focus(window, cx);
        });
        cx.simulate_input("解释当前范围的复盘结果");
        click_control(cx, "ai-send");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().last_ai_error.is_some()
            })
            .await;
        assert_eq!(
            state.lock().unwrap().last_ai_error.as_ref().unwrap().code,
            "model_not_configured"
        );
        assert!(state.lock().unwrap().overview.is_some());
        assert!(state.lock().unwrap().last_ai_report.is_none());
        assert_eq!(count_visible_windows_for_current_process(), 0);
        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn chart_mouse_wheel_crosshair_escape_and_marker_click_reach_scoped_host(
        cx: &mut TestAppContext,
    ) {
        let tmp = temp_test_dir("chart_pointer");
        let mut service = AppService::open(
            resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap(),
            "USD",
            "USD",
            "UTC",
            true,
        )
        .unwrap();
        seed_ac02_fixture_in_service(&mut service).unwrap();
        let host = AppHost::from_service(service);
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(
                host.clone(),
                tmp.clone(),
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                window,
                cx,
            )
        });
        cx.simulate_resize(gpui_kit::size(px(1400.), px(1100.)));
        let (controller, center, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (
                view.controller.clone(),
                view.center_panel.clone(),
                Arc::clone(view.shared_state()),
            )
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().kline_slice.is_some()
            })
            .await;
        click_control(cx, "nav-btn-nav-market");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        state.lock().unwrap().kline_viewport.min_visible_bars = 1;
        let bounds = cx.update(|window, cx| {
            window.render_frame(cx);
            center.read(cx).plot_bounds.lock().unwrap().unwrap()
        });
        cx.simulate_mouse_move(bounds.center(), None, gpui_kit::Modifiers::default());
        assert!(state
            .lock()
            .unwrap()
            .kline_viewport
            .crosshair_index
            .is_some());
        assert!(state
            .lock()
            .unwrap()
            .kline_viewport
            .crosshair_price
            .is_some());
        let old_len = state.lock().unwrap().kline_viewport.visible_len();
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: bounds.center(),
            delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(240.))),
            modifiers: gpui_kit::Modifiers::default(),
            touch_phase: gpui_kit::TouchPhase::Moved,
            source: gpui_kit::ScrollSource::Pointer,
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| !ctl.busy)
            .await;
        assert!(state.lock().unwrap().kline_viewport.visible_len() < old_len);
        cx.simulate_click(bounds.center(), gpui_kit::Modifiers::default());
        cx.simulate_keystrokes("escape");
        assert!(state
            .lock()
            .unwrap()
            .kline_viewport
            .crosshair_index
            .is_none());
        let (point, target) = cx.update(|window, cx| {
            window.render_frame(cx);
            let bounds = center.read(cx).plot_bounds.lock().unwrap().unwrap();
            let state = state.lock().unwrap();
            let marker = state.kline_slice.as_ref().unwrap().markers.last().unwrap();
            (
                gpui_kit::point(
                    bounds.origin.x + bounds.size.width * marker.x_ratio,
                    bounds.origin.y + bounds.size.height * marker.y_ratio,
                ),
                marker.marker.target_id.clone(),
            )
        });
        cx.simulate_click(point, gpui_kit::Modifiers::default());
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().selected_marker_outcome.is_some()
            })
            .await;
        assert!(
            matches!(&state.lock().unwrap().selected_marker_outcome, Some(MarkerSelectionOutcome::TradeFill(row)) if row.event_id == target)
        );
        assert_eq!(state.lock().unwrap().layout.active_nav, "nav.assets");
        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn test_m2_k01_and_a03_thin_slice_ac02_overview_and_dependency_boundary(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("k01_a03");
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let mut svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let _dsv = seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
        let as_of = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();

        let (handle, _wb) = cx.update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| DeltaWorkbench::new(host.clone(), tmp.clone(), as_of, window, cx))
            })
            .unwrap()
        });
        cx.run_until_parked();

        // 1. Verify headless GPUI bounds and rendered MetricCard values (Cash 1438, NAV 2068, Total P&L 68)
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let root = window.find("delta-workbench-root");
            assert!(root.bounds().size.width > px(0.0));

            let cash_card = window.find("card-cash");
            let nav_card = window.find("card-nav");
            let pnl_card = window.find("card-total-pnl");

            assert!(cash_card.label().unwrap_or_default().contains("1438"));
            assert!(nav_card.label().unwrap_or_default().contains("2068"));
            assert!(pnl_card.label().unwrap_or_default().contains("+68 USD"));
        })
        .unwrap();

        // 2. Verify 0 visible windows during headless GPUI test (`D-25`)
        assert_eq!(count_visible_windows_for_current_process(), 0);

        // 3. Verify `cargo metadata` direct dependency boundary (`S-12`)
        let direct_deps = verify_desktop_dependency_boundary().unwrap();
        assert!(direct_deps.contains(&"delta-app".to_string()));
        assert!(direct_deps.contains(&"gpui-kit".to_string()));
        for forbidden in [
            "delta-data",
            "delta-core",
            "delta-model",
            "rusqlite",
            "tokio",
            "reqwest",
        ] {
            assert!(!direct_deps.contains(&forbidden.to_string()));
        }

        cx.update_window(handle, |_, window, _| window.remove_window())
            .unwrap();
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn test_m2_a07_workbench_navigation_scope_bar_layout_recovery_and_import_preview(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("a07");

        // 1. Write a corrupted `settings/layout.json` before startup -> must fall back to default layout with `LayoutFallback` notice
        let settings_dir = tmp.join("settings");
        fs::create_dir_all(&settings_dir).unwrap();
        fs::write(settings_dir.join("layout.json"), b"{corrupted_json!!!").unwrap();

        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let host = AppHost::from_service(svc);
        let as_of = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();

        let mut shared_opt: Option<Arc<Mutex<WorkbenchSharedState>>> = None;
        let (handle, _wb) = cx.update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let wb =
                    cx.new(|cx| DeltaWorkbench::new(host.clone(), tmp.clone(), as_of, window, cx));
                shared_opt = Some(Arc::clone(wb.read(cx).shared_state()));
                wb
            })
            .unwrap()
        });
        cx.run_until_parked();
        let shared = shared_opt.unwrap();

        {
            let mut g = shared.lock().unwrap();
            // Corrupted layout recovered to default `nav.overview` and emitted `LayoutFallback` + `EmptyLibrary` states
            assert_eq!(g.layout.active_nav, "nav.overview");
            assert!(g
                .system_states
                .iter()
                .any(|s| matches!(s, WorkbenchSystemState::LayoutFallback { .. })));
            assert!(g
                .system_states
                .iter()
                .any(|s| matches!(s, WorkbenchSystemState::EmptyLibrary)));

            // 2. Navigate across all in-scope pages (including M4 training) and reject out-of-scope strategy (`S-15`, `S-46`)
            for &key in PRIMARY_NAV_KEYS {
                g.navigate_to(key).unwrap();
                assert_eq!(g.layout.active_nav, key);
            }
            assert!(g.navigate_to("nav.training").is_ok());
            assert!(g.navigate_to("nav.strategy").is_err());

            // 3. First-run wizard: add account, preview CSV with a held row (missing source_id), resolve held row, commit, and re-import duplicate
            g.host
                .upsert_account(
                    "ACC-WIZ",
                    "Wizard Account",
                    "broker",
                    "futu",
                    None,
                    "active",
                )
                .unwrap();
            let csv_path = tmp.join("imports").join("wiz_import.csv");
            let csv_body = concat!(
                "account,event_type,occurred_at,timezone,symbol,side,quantity,price,quote_currency,fee_amount,fee_currency,source_id\n",
                "ACC-WIZ,opening_balance,2026-01-02 10:00:00,UTC,USD,buy,5000,1,USD,0,USD,WIZ-OPEN-1\n",
                "ACC-WIZ,buy,2026-01-05 15:00:00,UTC,NASDAQ:AAPL,buy,2,100,USD,1,USD,\n",
            );
            fs::write(&csv_path, csv_body).unwrap();

            let preview = g
                .preview_statement_import("ACC-WIZ", StatementPreset::GenericCsv, csv_path.clone())
                .unwrap();
            assert_eq!(preview.rows.len(), 2);
            let (_, receipt) = g
                .commit_statement_import("ACC-WIZ", StatementPreset::GenericCsv, csv_path.clone())
                .unwrap();
            assert_eq!(receipt.committed_events, 2);

            // Second file with a matching no-source_id row -> held as suspected duplicate!
            let csv2_path = tmp.join("imports").join("wiz_import2.csv");
            let csv2_body = concat!(
                "account,event_type,occurred_at,timezone,symbol,side,quantity,price,quote_currency,fee_amount,fee_currency,source_id\n",
                "ACC-WIZ,buy,2026-01-05 15:00:00,UTC,NASDAQ:AAPL,buy,2,100,USD,1,USD,\n",
            );
            fs::write(&csv2_path, csv2_body).unwrap();
            assert_eq!(
                g.commit_statement_import(
                    "ACC-WIZ",
                    StatementPreset::GenericCsv,
                    csv2_path.clone(),
                )
                .unwrap_err()
                .code,
                "IMPORT_PREVIEW_STALE"
            );
            g.preview_statement_import("ACC-WIZ", StatementPreset::GenericCsv, csv2_path.clone())
                .unwrap();
            let (_, receipt2) = g
                .commit_statement_import("ACC-WIZ", StatementPreset::GenericCsv, csv2_path)
                .unwrap();
            assert_eq!(receipt2.suspected_duplicates_held, 1);

            // Re-import the same file -> detects duplicate!
            let dup_preview = g
                .preview_statement_import("ACC-WIZ", StatementPreset::GenericCsv, csv_path)
                .unwrap();
            assert!(dup_preview.already_imported_batch_id.is_some());

            // Switch report currency and verify settings persist without altering raw events
            g.set_report_currency("HKD").unwrap();
            assert_eq!(g.scope.report_currency, "HKD");
            let (reloaded_cfg, fb) = load_or_default_layout(&tmp);
            assert!(fb.is_none());
            assert_eq!(reloaded_cfg.report_currency, "HKD");
        }

        cx.update_window(handle, |_, window, _| window.remove_window())
            .unwrap();
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn test_m2_a08_data_center_sync_progress_cancel_and_failure_states(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("a08");
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let mut svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let _ = seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
        let as_of = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();

        let mut shared_opt: Option<Arc<Mutex<WorkbenchSharedState>>> = None;
        let (handle, _wb) = cx.update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let wb =
                    cx.new(|cx| DeltaWorkbench::new(host.clone(), tmp.clone(), as_of, window, cx));
                shared_opt = Some(Arc::clone(wb.read(cx).shared_state()));
                wb
            })
            .unwrap()
        });
        cx.run_until_parked();
        let shared = shared_opt.unwrap();

        {
            let mut g = shared.lock().unwrap();

            // 1. Start a sync job and verify `Syncing` state is active
            let job_id = g.start_verification_cancellation_job(4000).unwrap();
            assert!(g
                .system_states
                .iter()
                .any(|s| matches!(s, WorkbenchSystemState::Syncing { .. })));

            // 2. Cancel mid-run: UI acknowledges within <= 1 s (`< 1000 ms`) and job reaches terminal state within <= 5 s
            let t0 = Instant::now();
            let snap = g.cancel_active_sync_job().unwrap();
            let ui_ms = t0.elapsed().as_millis();
            assert!(
                ui_ms <= 1000,
                "cancel UI acknowledgment took {ui_ms} ms (> 1000 ms)"
            );
            assert!(matches!(snap.state, JobState::Cancelled(_)));
            assert!(g
                .system_states
                .iter()
                .any(|s| matches!(s, WorkbenchSystemState::Cancelled { .. })));

            let term_snap = g
                .host
                .wait_job_finished(job_id, Duration::from_secs(5))
                .unwrap();
            assert!(matches!(term_snap.state, JobState::Cancelled(_)));
        }

        cx.update_window(handle, |_, window, _| window.remove_window())
            .unwrap();
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn test_m2_a09_assets_holdings_fifo_lots_flows_reconciliation_and_drilldown(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("a09");
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let mut svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let _ = seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
        let as_of = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();

        let mut shared_opt: Option<Arc<Mutex<WorkbenchSharedState>>> = None;
        let (handle, _wb) = cx.update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let wb =
                    cx.new(|cx| DeltaWorkbench::new(host.clone(), tmp.clone(), as_of, window, cx));
                shared_opt = Some(Arc::clone(wb.read(cx).shared_state()));
                wb
            })
            .unwrap()
        });
        cx.run_until_parked();
        let shared = shared_opt.unwrap();

        {
            let mut g = shared.lock().unwrap();

            // 1. Verify AC-02 FIFO open lot: remaining quantity 6, cost 600.6, realized PnL 38.6
            let hl = g.holdings_lots.as_ref().unwrap();
            assert_eq!(hl.value.open_lots.len(), 1);
            assert_eq!(
                hl.value.open_lots[0].remaining_quantity,
                parse_decimal_lossless("6").unwrap()
            );
            assert_eq!(
                hl.value.open_lots[0].remaining_cost_book,
                parse_decimal_lossless("600.6").unwrap()
            );
            assert_eq!(
                g.breakdown.as_ref().unwrap().value.realized_pnl,
                Some(parse_decimal_lossless("38.6").unwrap())
            );

            // 2. Enter a manual balance snapshot that differs from the ledger (observed 5 shares vs 6 expected)
            let issues = g
                .host
                .reconcile_account(
                    "ACC-1",
                    vec![AccountBalanceSnapshotDto {
                        asset_id: "NASDAQ:AAPL".to_string(),
                        quantity: parse_decimal_lossless("5").unwrap(),
                        as_of: Utc::now(),
                    }],
                )
                .unwrap();
            assert_eq!(issues.len(), 1);
            assert_eq!(issues[0].expected, "6");
            assert_eq!(issues[0].observed, "5");
            assert_eq!(issues[0].difference, "-1");

            // Holdings must NOT be auto-adjusted by reconciliation!
            g.refresh_all().unwrap();
            let hl_after = g.holdings_lots.as_ref().unwrap();
            assert_eq!(
                hl_after.value.open_lots[0].remaining_quantity,
                parse_decimal_lossless("6").unwrap()
            );

            // 3. Drill-down from Overview P&L to Assets Flows preserving scope and filter
            g.drilldown_from_overview_to_flows(Some("NASDAQ:AAPL".to_string()))
                .unwrap();
            assert_eq!(g.layout.active_nav, "nav.assets");
            assert_eq!(g.assets_sub_tab, AssetsSubTab::Flows);
            assert_eq!(
                g.transaction_filter.instrument_id.as_deref(),
                Some("NASDAQ:AAPL")
            );
            let txs = g.transactions.as_ref().unwrap();
            assert_eq!(txs.value.len(), 2); // AC-02 Buy & Sell of AAPL
        }

        cx.update_window(handle, |_, window, _| window.remove_window())
            .unwrap();
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn test_m2_a11_and_a12_markers_chart_context_roundtrip_and_journal_autosave(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("a11_a12");
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let mut svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let dsv = seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
        let as_of = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();

        let mut shared_opt: Option<Arc<Mutex<WorkbenchSharedState>>> = None;
        let (handle, _wb) = cx.update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let wb =
                    cx.new(|cx| DeltaWorkbench::new(host.clone(), tmp.clone(), as_of, window, cx));
                shared_opt = Some(Arc::clone(wb.read(cx).shared_state()));
                wb
            })
            .unwrap()
        });
        cx.run_until_parked();
        let shared = shared_opt.unwrap();

        {
            let mut g = shared.lock().unwrap();

            // 1. Save a ChartContext and a Note linked to both the ChartContext and the Buy trade fill
            let ctx_id = g
                .host
                .save_chart_context(ChartContextDto {
                    id: "CTX-A11-1".to_string(),
                    instrument_id: "NASDAQ:AAPL".to_string(),
                    venue: "NASDAQ".to_string(),
                    timeframe: "1d".to_string(),
                    visible_start_date: NaiveDate::from_ymd_opt(2026, 1, 5).unwrap(),
                    visible_end_date: NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                    anchor_date: Some(NaiveDate::from_ymd_opt(2026, 1, 10).unwrap()),
                    adjustment: AdjustmentKind::Raw,
                    indicators_json: r#"["SMA5","EMA12"]"#.to_string(),
                    dataset_version: Some(dsv),
                    latest_dataset_version: dsv,
                    has_newer_dataset_version: false,
                })
                .unwrap();

            g.note_editor = NoteEditorSession::new(
                "NOTE-A11-1",
                "苹果交易复盘笔记",
                NoteTemplateKind::PostTrade,
                true,
            );
            let rev1 = g
                .edit_and_autosave_note("苹果突破买点与部分止盈复盘结论".to_string())
                .unwrap();
            assert_eq!(rev1, 1);
            assert!(matches!(
                g.note_editor.status,
                AutosaveStatus::Saved { revision: 1, .. }
            ));

            let buy_event_id = g
                .transactions
                .as_ref()
                .unwrap()
                .value
                .iter()
                .find(|r| r.event_type == "buy")
                .unwrap()
                .event_id
                .clone();
            g.host
                .link_plan_or_note_fill(
                    None,
                    Some("NOTE-A11-1"),
                    &buy_event_id,
                    parse_decimal_lossless("6").unwrap(),
                    "entry_fill",
                )
                .unwrap();
            // Over-linking beyond fill quantity (10) must be rejected (`M2-A-11`)
            assert!(g
                .host
                .link_plan_or_note_fill(
                    None,
                    Some("NOTE-A11-1"),
                    &buy_event_id,
                    parse_decimal_lossless("5").unwrap(),
                    "overflow_fill",
                )
                .is_err());

            g.host
                .add_note_link("NOTE-A11-1", "chart_context", &ctx_id, dsv, None, "anchor")
                .unwrap();
            g.refresh_all().unwrap();

            // 2. Click trade marker and note marker on K-line slice (`M2-A-11`)
            let trade_marker_id = format!("MK:EV:{buy_event_id}");
            let out_trade = g.select_chart_marker(&trade_marker_id).unwrap();
            assert!(
                matches!(out_trade, MarkerSelectionOutcome::TradeFill(ref r) if r.event_id == buy_event_id)
            );

            let out_note = g.select_chart_marker("MK:NOTE:NOTE-A11-1").unwrap();
            assert!(
                matches!(out_note, MarkerSelectionOutcome::Note(ref n) if n.id == "NOTE-A11-1")
            );

            // 3. Jump from note back to chart context (`jump_to_chart_context`)
            let restored_ctx = g.jump_to_chart_context(&ctx_id).unwrap();
            assert_eq!(restored_ctx.instrument_id, "NASDAQ:AAPL");
            assert_eq!(g.layout.active_nav, "nav.market");

            // 4. Inject write failure during autosave (`M2-A-12`): status -> `SaveFailed`, buffer retained, never shows `Saved`
            g.host
                .execute(|_| {
                    set_note_save_fault_injection_for_test(true);
                    Ok(())
                })
                .unwrap();
            let err_save = g
                .edit_and_autosave_note("未保存草稿内容保留测试".to_string())
                .unwrap_err();
            assert_eq!(err_save.code, "autosave_failed");
            assert!(matches!(
                g.note_editor.status,
                AutosaveStatus::SaveFailed {
                    retryable: true,
                    ..
                }
            ));
            assert_eq!(g.note_editor.body_buffer, "未保存草稿内容保留测试");

            // Retry save succeeds -> revision 2
            let rev2 = g
                .edit_and_autosave_note("未保存草稿内容保留测试".to_string())
                .unwrap();
            assert_eq!(rev2, 2);

            // 5. Search 1-, 2-, and 3+-character Chinese queries
            let (hits_1, mode_1) = g.search_notes("苹").unwrap();
            assert_eq!(mode_1, "bounded_like_fallback");
            assert_eq!(hits_1.len(), 1);
            let (hits_2, mode_2) = g.search_notes("复盘").unwrap();
            assert_eq!(mode_2, "bounded_like_fallback");
            assert_eq!(hits_2.len(), 1);
            let (hits_3, mode_3) = g.search_notes("交易复盘").unwrap();
            assert_eq!(mode_3, "fts5_trigram");
            assert_eq!(hits_3.len(), 1);
        }

        cx.update_window(handle, |_, window, _| window.remove_window())
            .unwrap();
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn test_m2_a16_local_workbench_without_model_and_unreachable_endpoint(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("a16");
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let mut svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let _ = seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
        let as_of = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();

        let mut shared_opt: Option<Arc<Mutex<WorkbenchSharedState>>> = None;
        let (handle, _wb) = cx.update(|cx| {
            gpui_kit::init(cx);
            gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let wb =
                    cx.new(|cx| DeltaWorkbench::new(host.clone(), tmp.clone(), as_of, window, cx));
                shared_opt = Some(Arc::clone(wb.read(cx).shared_state()));
                wb
            })
            .unwrap()
        });
        cx.run_until_parked();
        let shared = shared_opt.unwrap();

        {
            let mut g = shared.lock().unwrap();

            // 1. All local tabs (Overview, Assets, Market K-Line, Journal) work without any model configured
            assert!(g.overview.is_some());
            assert!(g.holdings_lots.is_some());
            assert!(g.kline_slice.is_some());

            // 2. Request AI review without model -> sets `ModelUnavailable` status banner with retryable error while local reports remain readable
            let err = g
                .request_ai_review("sess-ui-a16", "Explain my portfolio")
                .unwrap_err();
            assert_eq!(err.code, "model_not_configured");
            assert!(err.retryable);
            assert!(g
                .system_states
                .iter()
                .any(|s| matches!(s, WorkbenchSystemState::ModelUnavailable { .. })));

            let report_id = g.overview.as_ref().unwrap().value.report_id.clone();
            let saved = g.host.get_saved_report_status(&report_id).unwrap();
            assert!(!saved.is_stale);
        }

        cx.update_window(handle, |_, window, _| window.remove_window())
            .unwrap();
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn controller_preserves_sync_job_and_pending_scope_across_concurrent_actions(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("controller_races");
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let mut svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(
                host.clone(),
                tmp.clone(),
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                window,
                cx,
            )
        });
        let (controller, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (view.controller.clone(), Arc::clone(view.shared_state()))
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        // UI-B05a: a background Refresh completing must not clobber a sync job started/cancelled
        // on the UI thread while Refresh was running.
        let job_id = state
            .lock()
            .unwrap()
            .start_verification_cancellation_job(3000)
            .unwrap();
        cx.update(|window, cx| {
            controller.update(cx, |ctl, cx| {
                ctl.dispatch(UiAction::SaveLayout, window, cx);
                // Cancel the sync job on the UI thread while SaveLayout is in flight.
                ctl.cancel_sync(cx);
            });
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        {
            let g = state.lock().unwrap();
            let snap = g
                .last_job_snapshot
                .as_ref()
                .expect("cancel snapshot must survive SaveLayout completion");
            assert!(matches!(snap.state, JobState::Cancelled(_)));
        }
        let _ = host.wait_job_finished(job_id, Duration::from_secs(5));

        // UI-B05b: changing scope while a dirty note exists and an unrelated AI action fails must
        // NOT drop pending_scope — the dirty note is flushed and the scope switch completes.
        {
            let mut g = state.lock().unwrap();
            g.note_editor.body_buffer = "并发范围切换前保留的笔记".into();
            g.note_editor.status = AutosaveStatus::Editing;
        }
        let target_scope = {
            let mut scope =
                AnalysisScope::all_accounts(NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(), "USD");
            scope.target = ScopeTarget::Accounts(vec!["ACC-1".into()]);
            scope
        };
        cx.update(|window, cx| {
            controller.update(cx, |ctl, cx| {
                // Trigger an unrelated background action (`ProbeModel`) that fails without flushing
                // the dirty note while queuing a scope change (`UI-B05`).
                ctl.dispatch(UiAction::ProbeModel, window, cx);
                ctl.change_scope(target_scope, window, cx);
            });
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(state.lock().unwrap().scope.resolved_accounts, vec!["ACC-1"]);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn settings_close_action_defaults_to_tray_and_persists_choice(cx: &mut TestAppContext) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("close_action_settings");
        // Legacy layout.json without `close_action` must deserialize cleanly to MinimizeToTray.
        let legacy_path = layout_config_path(&tmp);
        fs::create_dir_all(legacy_path.parent().unwrap()).unwrap();
        fs::write(
            &legacy_path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "active_nav": "nav.overview",
                "right_ai_open": true,
                "bottom_tasks_open": true,
                "color_convention": "red_up_green_down",
                "locale": "zh_cn",
                "report_currency": "USD",
                "display_timezone": "UTC"
            }))
            .unwrap(),
        )
        .unwrap();
        let (loaded_legacy, fallback) = load_or_default_layout(&tmp);
        assert!(fallback.is_none());
        assert_eq!(
            loaded_legacy.close_action,
            crate::tray::CloseAction::MinimizeToTray
        );

        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let host = AppHost::from_service(svc);
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(
                host.clone(),
                tmp.clone(),
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                window,
                cx,
            )
        });
        let (controller, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (view.controller.clone(), Arc::clone(view.shared_state()))
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().layout.close_action,
            crate::tray::CloseAction::MinimizeToTray
        );
        assert!(!crate::tray::is_active());

        // Navigate to Settings -> Window & Tray and switch close button to Quit.
        cx.update(|window, cx| {
            controller.update(cx, |ctl, cx| ctl.navigate("nav.settings", window, cx));
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        click_control(cx, "settings-tab-window_tray");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        click_control(cx, "settings-close-quit");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().layout.close_action,
            crate::tray::CloseAction::Quit
        );
        let (reloaded_quit, fallback) = load_or_default_layout(&tmp);
        assert!(fallback.is_none());
        assert_eq!(reloaded_quit.close_action, crate::tray::CloseAction::Quit);

        // Switch back to MinimizeToTray and verify persistence.
        click_control(cx, "settings-close-to-tray");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().layout.close_action,
            crate::tray::CloseAction::MinimizeToTray
        );
        let (reloaded_tray, fallback) = load_or_default_layout(&tmp);
        assert!(fallback.is_none());
        assert_eq!(
            reloaded_tray.close_action,
            crate::tray::CloseAction::MinimizeToTray
        );
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn theme_mode_and_settings_tab_persist_and_survive_legacy_layout_json(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("theme_and_settings_tab");
        let legacy_path = layout_config_path(&tmp);
        fs::create_dir_all(legacy_path.parent().unwrap()).unwrap();
        fs::write(
            &legacy_path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "active_nav": "nav.overview",
                "right_ai_open": true,
                "bottom_tasks_open": true,
                "color_convention": "red_up_green_down",
                "locale": "zh_cn",
                "report_currency": "USD",
                "display_timezone": "UTC"
            }))
            .unwrap(),
        )
        .unwrap();
        let (loaded, fallback) = load_or_default_layout(&tmp);
        assert!(fallback.is_none());
        assert_eq!(loaded.theme_mode, ThemePreference::Light);
        assert_eq!(loaded.settings_tab, SettingsTab::Appearance);

        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        let host = AppHost::from_service(svc);
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(
                host.clone(),
                tmp.clone(),
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                window,
                cx,
            )
        });
        let (controller, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (view.controller.clone(), Arc::clone(view.shared_state()))
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        cx.update(|window, cx| {
            controller.update(cx, |ctl, cx| {
                ctl.toggle_theme_mode(window, cx);
                ctl.set_settings_tab(SettingsTab::AiModel, window, cx);
            });
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        assert_eq!(
            state.lock().unwrap().layout.theme_mode,
            ThemePreference::Dark
        );
        assert_eq!(
            state.lock().unwrap().layout.settings_tab,
            SettingsTab::AiModel
        );
        let (reloaded, fallback) = load_or_default_layout(&tmp);
        assert!(fallback.is_none());
        assert_eq!(reloaded.theme_mode, ThemePreference::Dark);
        assert_eq!(reloaded.settings_tab, SettingsTab::AiModel);
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[gpui_kit::test]
    async fn contextual_scope_bar_renders_only_on_data_pages_and_presets_apply_immediately(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let cfg = WorkbenchLayoutConfig::default();
        assert!(!cfg.right_ai_open);
        assert!(!cfg.bottom_tasks_open);

        let tmp = temp_test_dir("contextual_scope_bar");
        let paths = resolve_app_paths(Some(BuildChannel::Source), Some(&tmp)).unwrap();
        let mut svc = AppService::open(paths, "USD", "USD", "UTC", true).unwrap();
        seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
        let as_of = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(host.clone(), tmp.clone(), as_of, window, cx)
        });
        let (controller, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (view.controller.clone(), Arc::clone(view.shared_state()))
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                !ctl.busy && ctl.state.lock().unwrap().overview.is_some()
            })
            .await;

        assert!(crate::test_support::has_rendered_id(
            cx,
            "contextual-scope-bar"
        ));
        assert!(crate::test_support::has_rendered_id(cx, "dock-toggle-ai"));
        assert!(crate::test_support::has_rendered_id(cx, "theme-toggle"));
        assert!(
            !crate::test_support::has_rendered_id(cx, "scope-apply"),
            "custom scope inputs must be collapsed by default"
        );
        // Bottom dock must be completely removed (not merely collapsed) when closed so gpui-base
        // does not reserve `CLOSED_BOTTOM_STRIP` (29px dead band), and must re-attach on toggle.
        cx.update(|_, cx| {
            let area = workbench.read(cx).dock_area.read(cx);
            assert!(!area.has_dock(DockPlacement::Bottom));
            assert!(!area.is_dock_open(DockPlacement::Bottom));
        });
        click_control(cx, "dock-toggle-tasks");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        cx.update(|_, cx| {
            let area = workbench.read(cx).dock_area.read(cx);
            assert!(area.has_dock(DockPlacement::Bottom));
            assert!(area.is_dock_open(DockPlacement::Bottom));
        });
        click_control(cx, "dock-toggle-tasks");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        cx.update(|_, cx| {
            let area = workbench.read(cx).dock_area.read(cx);
            assert!(!area.has_dock(DockPlacement::Bottom));
            assert!(!area.is_dock_open(DockPlacement::Bottom));
        });
        click_control(cx, "scope-preset-1m");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().scope.start_date,
            Some(NaiveDate::from_ymd_opt(2025, 12, 16).unwrap())
        );
        click_control(cx, "scope-preset-all");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(state.lock().unwrap().scope.start_date, None);

        // Other data pages (Assets, Journal) also show the contextual scope bar.
        for nav_btn in ["nav-btn-nav-assets", "nav-btn-nav-journal"] {
            click_control(cx, nav_btn);
            controller
                .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
                .await;
            assert!(
                crate::test_support::has_rendered_id(cx, "contextual-scope-bar"),
                "contextual-scope-bar should be visible on {nav_btn}"
            );
        }

        // Non-data pages (Settings, Training, Market, Data Center) must NOT render the scope bar.
        for nav_btn in [
            "nav-btn-nav-settings",
            "nav-btn-nav-training",
            "nav-btn-nav-market",
            "nav-btn-nav-data_center",
        ] {
            click_control(cx, nav_btn);
            controller
                .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
                .await;
            assert!(
                !crate::test_support::has_rendered_id(cx, "contextual-scope-bar"),
                "contextual-scope-bar should be hidden on {nav_btn}"
            );
        }
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
