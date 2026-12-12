//! Shared reactive workspace state and formatting helpers consumed by the 3-zone shell,
//! Data page, Chart page, and right-sidebar tool drawers via `provide_context`/`use_context`.

use std::path::PathBuf;
use std::time::Duration;

use chrono::{TimeZone, Utc};
use delta_app::market_data::{
    DatasetKey, DatasetSummary, DownloadHandle, DownloadProgress, DownloadState, KlineQuery,
    MarketDataService, MarketDataStore,
};
use delta_app::sanitize_terminal_output;
use nsh_core::element::PropEnum;
use nsh_core::platform::Appearance;
use nsh_core::prelude::{
    cleanup, effect, set_color_scheme, signal, spawn, stored, timer, untracked, Signal, Stored,
};
use nsh_longbridge::theme::ThemeAppearance;

use crate::settings::{
    update_layout_config, ActivePage, ChartDisplayPrefs, RightSidebarTool, ShellLayoutConfig,
    ThemeMode,
};
use crate::tray::CloseAction;

const MAX_DOWNLOAD_ACTIVITIES: usize = 30;

/// Category tabs displayed in the left sidebar of the standalone Settings window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PropEnum)]
pub enum SettingsCategory {
    #[default]
    Appearance,
    WindowBehavior,
    ChartDefaults,
    DataAndAbout,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 4] = [
        Self::Appearance,
        Self::WindowBehavior,
        Self::ChartDefaults,
        Self::DataAndAbout,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Appearance => "外观与主题",
            Self::WindowBehavior => "窗口与托盘",
            Self::ChartDefaults => "图表显示",
            Self::DataAndAbout => "数据与关于",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Appearance => "切换工作区浅色、深色或跟随系统外观，并配置 K 线涨跌配色。",
            Self::WindowBehavior => "控制点击主窗口关闭按钮时的系统托盘常驻与退出行为。",
            Self::ChartDefaults => "配置 K 线图表的网格线、成交量副图、高低点标注与最新价参考线。",
            Self::DataAndAbout => "查看本地 K 线存储概况、快速刷新数据以及当前应用构建信息。",
        }
    }

    pub const fn test_id(self) -> &'static str {
        match self {
            Self::Appearance => "settings-cat-appearance",
            Self::WindowBehavior => "settings-cat-window",
            Self::ChartDefaults => "settings-cat-chart",
            Self::DataAndAbout => "settings-cat-about",
        }
    }
}

/// Status item for a K-line download task shown in the Data page and right-sidebar activity drawer.
#[derive(Debug, Clone, PartialEq)]
pub struct DownloadActivityEntry {
    pub id: u64,
    pub key: DatasetKey,
    pub range_label: String,
    pub status_label: String,
    pub candles_fetched: usize,
    pub progress_ratio: f32,
    pub message: String,
    pub is_active: bool,
    pub is_error: bool,
    pub updated_at_ms: i64,
}

/// Snapshot of the currently inspected (or latest visible) candlestick shown in the header and
/// Chart Overview right-sidebar tool.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartReadoutSnapshot {
    pub key: DatasetKey,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub change_pct: f64,
    pub amplitude_pct: f64,
    pub period_high: f64,
    pub period_low: f64,
    pub visible_count: usize,
    pub total_count: usize,
    pub time_ms: i64,
    pub is_hovered: bool,
}

/// Terminal outcome of the most recent K-line download triggered from the workspace.
#[derive(Debug, Clone, PartialEq)]
pub enum DownloadOutcome {
    Success {
        summary: DatasetSummary,
        range_label: String,
    },
    Cancelled {
        key: DatasetKey,
        range_label: String,
    },
    Failed {
        key: DatasetKey,
        range_label: String,
        code: String,
        message: String,
    },
}

impl DownloadOutcome {
    /// Return the [`DatasetKey`] associated with this download outcome.
    pub fn key(&self) -> &DatasetKey {
        match self {
            Self::Success { summary, .. } => &summary.key,
            Self::Cancelled { key, .. } | Self::Failed { key, .. } => key,
        }
    }
}

/// Convert a [`DownloadProgress`] snapshot into a [`DownloadActivityEntry`] for the right sidebar.
pub fn activity_from_progress(
    id: u64,
    snapshot: &DownloadProgress,
    range_label: &str,
    updated_at_ms: i64,
) -> DownloadActivityEntry {
    let (status_label, is_active, is_error, message) = match &snapshot.state {
        DownloadState::Pending => (
            "准备中".to_string(),
            true,
            false,
            sanitize_ui_error(&snapshot.message),
        ),
        DownloadState::Fetching => (
            "下载中".to_string(),
            true,
            false,
            format!(
                "已拉取 {} 根（{} 页）",
                format_count_with_commas(snapshot.candles_fetched),
                snapshot.pages_fetched
            ),
        ),
        DownloadState::Persisting => (
            "保存中".to_string(),
            true,
            false,
            format!(
                "正在写入 {} 根 K 线...",
                format_count_with_commas(snapshot.candles_fetched)
            ),
        ),
        DownloadState::Completed { summary } => (
            "已完成".to_string(),
            false,
            false,
            format!(
                "已保存 {} 根 K 线（{}）",
                format_count_with_commas(summary.candle_count),
                format_bytes(summary.file_size_bytes)
            ),
        ),
        DownloadState::Cancelled => (
            "已取消".to_string(),
            false,
            false,
            "下载已取消，未写入不完整数据".to_string(),
        ),
        DownloadState::Failed { error } => (
            "失败".to_string(),
            false,
            true,
            format!("{}: {}", error.code, sanitize_ui_error(&error.message)),
        ),
    };

    DownloadActivityEntry {
        id,
        key: snapshot.key.clone(),
        range_label: range_label.to_string(),
        status_label,
        candles_fetched: snapshot.candles_fetched,
        progress_ratio: snapshot.progress_ratio.clamp(0.0, 1.0),
        message,
        is_active,
        is_error,
        updated_at_ms,
    }
}

#[derive(Clone)]
struct ActiveDownloadMeta {
    token: u64,
    activity_id: u64,
    range_label: String,
    poller_started: bool,
}

fn try_update_signal<T: Clone + 'static>(sig: Signal<T>, f: impl FnOnce(&mut T)) -> bool {
    let Some(mut value) = untracked(|| sig.try_get()) else {
        return false;
    };
    f(&mut value);
    sig.try_set(value)
}

/// Shared `Copy` reactive state provided at workspace root and consumed by all pages and tools.
#[derive(Clone, Copy)]
pub struct WorkspaceState {
    pub display_name: Stored<String>,
    pub data_dir: Stored<Option<PathBuf>>,
    pub active_page: Signal<ActivePage>,
    pub theme_mode: Signal<ThemeMode>,
    pub close_action: Signal<CloseAction>,
    pub right_sidebar_open: Signal<bool>,
    pub right_sidebar_tool: Signal<RightSidebarTool>,
    pub chart_display: Signal<ChartDisplayPrefs>,
    pub datasets: Signal<Vec<DatasetSummary>>,
    pub datasets_revision: Signal<u64>,
    pub selected_dataset: Signal<Option<DatasetKey>>,
    pub download_activities: Signal<Vec<DownloadActivityEntry>>,
    pub chart_readout: Signal<Option<ChartReadoutSnapshot>>,
    pub okx_base_url_override: Signal<Option<String>>,
    pub next_activity_id: Signal<u64>,
    pub active_download_handle: Stored<Option<DownloadHandle>>,
    active_download_meta: Stored<Option<ActiveDownloadMeta>>,
    pub is_downloading: Signal<bool>,
    pub active_download_progress: Signal<Option<DownloadProgress>>,
    pub active_download_range_label: Signal<String>,
    pub last_download_outcome: Signal<Option<DownloadOutcome>>,
    pub download_poll_token: Signal<u64>,
    pub has_workspace_poller: Signal<bool>,
    pub settings_window_open: Signal<bool>,
    pub settings_focus_nonce: Signal<u64>,
    pub main_focus_nonce: Signal<u64>,
    pub settings_category: Signal<SettingsCategory>,
}

fn nsh_appearance(mode: ThemeMode) -> Appearance {
    match mode {
        ThemeMode::Light => Appearance::Light,
        ThemeMode::Dark => Appearance::Dark,
        ThemeMode::System => Appearance::System,
    }
}

impl WorkspaceState {
    /// Construct a new reactive workspace state initialized from persisted `ShellLayoutConfig`.
    pub fn new(
        display_name: impl Into<String>,
        data_dir: Option<PathBuf>,
        layout: ShellLayoutConfig,
    ) -> Self {
        let initial_tool = if layout
            .right_sidebar_tool
            .page_scope()
            .is_some_and(|scope| scope != layout.active_page)
        {
            RightSidebarTool::page_tools(layout.active_page)[0]
        } else {
            layout.right_sidebar_tool
        };

        let state = Self {
            display_name: stored(display_name.into()),
            data_dir: stored(data_dir),
            active_page: signal(layout.active_page),
            theme_mode: signal(layout.theme_mode),
            close_action: signal(layout.close_action),
            right_sidebar_open: signal(layout.right_sidebar_open),
            right_sidebar_tool: signal(initial_tool),
            chart_display: signal(layout.chart_display),
            datasets: signal(Vec::new()),
            datasets_revision: signal(0),
            selected_dataset: signal(None),
            download_activities: signal(Vec::new()),
            chart_readout: signal(None),
            okx_base_url_override: signal(None),
            next_activity_id: signal(1),
            active_download_handle: stored(None),
            active_download_meta: stored(None),
            is_downloading: signal(false),
            active_download_progress: signal(None),
            active_download_range_label: signal(String::new()),
            last_download_outcome: signal(None),
            download_poll_token: signal(0),
            has_workspace_poller: signal(false),
            settings_window_open: signal(false),
            settings_focus_nonce: signal(0),
            main_focus_nonce: signal(0),
            settings_category: signal(SettingsCategory::Appearance),
        };
        set_color_scheme(nsh_appearance(layout.theme_mode));
        state.refresh_datasets();
        state
    }

    /// Reactive forced appearance for `nsh_longbridge::provide_theme_scope_with`.
    pub fn theme_appearance(&self) -> Option<ThemeAppearance> {
        match self.theme_mode.get() {
            ThemeMode::Light => Some(ThemeAppearance::Light),
            ThemeMode::Dark => Some(ThemeAppearance::Dark),
            ThemeMode::System => None,
        }
    }

    /// Build a `MarketDataService` pointing at the configured `data_dir`, if present.
    pub fn market_service(&self) -> Option<MarketDataService> {
        self.data_dir
            .try_with(|dir| dir.as_ref().map(MarketDataService::new))
            .flatten()
    }

    /// Reload local K-line datasets from `<data_dir>/market_data/`, preserving the active
    /// selection when still present or selecting the first dataset otherwise.
    pub fn refresh_datasets(&self) {
        let Some(dir) = self.data_dir.try_with(|d| d.clone()).flatten() else {
            return;
        };
        let store = MarketDataStore::new(dir);
        let list = store.list_datasets().unwrap_or_default();
        let current_sel = untracked(|| self.selected_dataset.try_get()).flatten();
        let next_sel = match current_sel {
            Some(ref key) if list.iter().any(|item| &item.key == key) => Some(key.clone()),
            _ => list.first().map(|item| item.key.clone()),
        };
        if !self.datasets.try_set(list) {
            return;
        }
        let _ = self.selected_dataset.try_set(next_sel.clone());
        if let Some(readout) = untracked(|| self.chart_readout.try_get()).flatten() {
            if next_sel.as_ref() != Some(&readout.key) {
                let _ = self.chart_readout.try_set(None);
            }
        }
        try_update_signal(self.datasets_revision, |rev| {
            *rev = rev.saturating_add(1);
        });
    }

    /// Switch active main page, keeping global right-sidebar tools open unchanged and adapting
    /// page-scoped tools to the newly selected page's primary tool.
    pub fn select_page(&self, page: ActivePage) {
        self.active_page.set(page);
        if self.right_sidebar_open.get_untracked() {
            let current_tool = self.right_sidebar_tool.get_untracked();
            if current_tool.page_scope().is_some_and(|scope| scope != page) {
                if let Some(&first_tool) = RightSidebarTool::page_tools(page).first() {
                    self.right_sidebar_tool.set(first_tool);
                }
            }
        }
        self.persist_preferences();
    }

    /// Toggle a tool in the expandable right sidebar drawer.
    pub fn toggle_right_tool(&self, tool: RightSidebarTool) {
        let is_open = self.right_sidebar_open.get_untracked();
        let current = self.right_sidebar_tool.get_untracked();
        if is_open && current == tool {
            self.right_sidebar_open.set(false);
        } else {
            self.right_sidebar_tool.set(tool);
            self.right_sidebar_open.set(true);
        }
        self.persist_preferences();
    }

    /// Collapse the right sidebar drawer.
    pub fn close_right_sidebar(&self) {
        self.right_sidebar_open.set(false);
        self.persist_preferences();
    }

    /// Open the standalone non-modal Settings window, or refocus it if already open.
    pub fn open_settings_window(&self) {
        if !self.settings_window_open.get_untracked() {
            self.settings_window_open.set(true);
        } else {
            try_update_signal(self.settings_focus_nonce, |nonce| {
                *nonce = nonce.saturating_add(1);
            });
        }
    }

    /// Select a category and open (or refocus) the standalone Settings window.
    pub fn open_settings_category(&self, category: SettingsCategory) {
        self.settings_category.set(category);
        self.open_settings_window();
    }

    /// Close the standalone Settings window if open.
    pub fn close_settings_window(&self) {
        self.settings_window_open.set(false);
    }

    /// Request restoring and bringing the Main workspace window to the foreground.
    pub fn focus_main_window(&self) {
        try_update_signal(self.main_focus_nonce, |nonce| {
            *nonce = nonce.saturating_add(1);
        });
    }

    /// Select a dataset and switch immediately to the Chart page.
    pub fn open_dataset_in_chart(&self, key: DatasetKey) {
        self.selected_dataset.set(Some(key));
        self.select_page(ActivePage::Chart);
    }

    /// Update theme mode, sync native window appearance, and persist layout preferences.
    pub fn set_theme_mode(&self, mode: ThemeMode) {
        self.theme_mode.set(mode);
        set_color_scheme(nsh_appearance(mode));
        self.persist_preferences();
    }

    /// Update window close-button policy and persist it cleanly to `settings/layout.json`.
    pub fn set_close_action(&self, action: CloseAction) {
        self.close_action.set(action);
        let Some(dir) = self.data_dir.with(|d| d.clone()) else {
            return;
        };
        let active_page = self.active_page.get_untracked();
        let theme_mode = self.theme_mode.get_untracked();
        let right_sidebar_open = self.right_sidebar_open.get_untracked();
        let right_sidebar_tool = self.right_sidebar_tool.get_untracked();
        let chart_display = self.chart_display.get_untracked();
        let _ = update_layout_config(&dir, |cfg| {
            cfg.close_action = action;
            cfg.active_page = active_page;
            cfg.theme_mode = theme_mode;
            cfg.right_sidebar_open = right_sidebar_open;
            cfg.right_sidebar_tool = right_sidebar_tool;
            cfg.chart_display = chart_display;
        });
    }

    /// Mutate K-line chart display preferences and persist them.
    pub fn update_chart_display(&self, mutate: impl FnOnce(&mut ChartDisplayPrefs)) {
        self.chart_display.update(mutate);
        self.persist_preferences();
    }

    /// Insert or update a download activity item by `id`, capping history at 30 entries.
    pub fn upsert_download_activity(&self, entry: DownloadActivityEntry) {
        try_update_signal(self.download_activities, |items| {
            if let Some(existing) = items.iter_mut().find(|item| item.id == entry.id) {
                *existing = entry;
            } else {
                items.insert(0, entry);
                if items.len() > MAX_DOWNLOAD_ACTIVITIES {
                    items.truncate(MAX_DOWNLOAD_ACTIVITIES);
                }
            }
        });
    }

    /// Allocate a monotonically increasing activity id starting from 1.
    pub fn alloc_activity_id(&self) -> u64 {
        let mut allocated = 0u64;
        try_update_signal(self.next_activity_id, |next| {
            allocated = *next;
            *next = next.saturating_add(1);
        });
        allocated
    }

    /// Register a workspace-root download polling watcher under the current long-lived owner
    /// (`ShellApp` or standalone `WorkspaceRoot`) so switching pages mid-download never cancels
    /// polling or loses UI state. Idempotent when already installed by an outer shell owner.
    pub fn install_workspace_download_poller(&self) {
        if untracked(|| self.has_workspace_poller.try_get()).unwrap_or(false) {
            return;
        }
        let state = *self;
        let _ = state.has_workspace_poller.try_set(true);
        cleanup(move || {
            let _ = state.has_workspace_poller.try_set(false);
        });
        effect(move || {
            let token = state.download_poll_token.get();
            if token == 0 {
                return;
            }
            let pending = untracked(|| {
                let handle = state
                    .active_download_handle
                    .try_with(|slot| slot.clone())
                    .flatten()?;
                let (activity_id, range_label) = state
                    .active_download_meta
                    .try_with(|slot| {
                        let meta = slot.as_mut()?;
                        if meta.token != token || meta.poller_started {
                            return None;
                        }
                        meta.poller_started = true;
                        Some((meta.activity_id, meta.range_label.clone()))
                    })
                    .flatten()?;
                Some((handle, activity_id, range_label))
            });
            if let Some((handle, activity_id, range_label)) = pending {
                state.spawn_download_poller_in_current_owner(handle, activity_id, range_label);
            }
        });
    }

    /// Cancel the currently running K-line download, if any.
    pub fn cancel_kline_download(&self) {
        let _ = self.active_download_handle.try_with(|slot| {
            if let Some(handle) = slot {
                handle.cancel();
            }
        });
    }

    /// Clear the most recent download outcome banner.
    pub fn clear_download_outcome(&self) {
        let _ = self.last_download_outcome.try_set(None);
    }

    /// Clear the most recent download outcome banner if it refers to `key` (e.g., after deleting
    /// that dataset from disk so stale "在图表中打开" CTAs are never shown).
    pub fn clear_download_outcome_for_key(&self, key: &DatasetKey) {
        let matches = untracked(|| self.last_download_outcome.try_get())
            .flatten()
            .is_some_and(|outcome| outcome.key() == key);
        if matches {
            let _ = self.last_download_outcome.try_set(None);
        }
    }

    /// Launch a background K-line download and drive progress polling under `WorkspaceRoot`'s
    /// owner (falling back to the current owner when `DataPage` is mounted standalone in tests).
    pub fn start_kline_download(&self, query: KlineQuery, range_label: String) {
        if untracked(|| self.is_downloading.try_get()).unwrap_or(false) {
            return;
        }

        let now_ms = Utc::now().timestamp_millis();
        let activity_id = self.alloc_activity_id();

        let Some(service) = self.market_service() else {
            let key = DatasetKey {
                exchange: query.exchange,
                market_type: query.market_type,
                symbol: query.symbol.trim().to_ascii_uppercase(),
                timeframe: query.timeframe,
            };
            let message = "未配置本地数据目录，无法保存 K 线数据。".to_string();
            self.upsert_download_activity(DownloadActivityEntry {
                id: activity_id,
                key: key.clone(),
                range_label: range_label.clone(),
                status_label: "失败".to_string(),
                candles_fetched: 0,
                progress_ratio: 0.0,
                message: message.clone(),
                is_active: false,
                is_error: true,
                updated_at_ms: now_ms,
            });
            let _ = self
                .last_download_outcome
                .try_set(Some(DownloadOutcome::Failed {
                    key,
                    range_label,
                    code: "DATA_DIR_UNAVAILABLE".to_string(),
                    message,
                }));
            return;
        };

        let handle = service.start_download(query, None);
        self.attach_download_handle(handle, activity_id, range_label, now_ms);
    }

    /// Launch a background incremental catch-up update for an existing local dataset, wired into
    /// the same workspace-root download tracker so Chart and Data pages share live progress,
    /// cancellation, and automatic dataset refresh.
    pub fn start_incremental_update(&self, key: DatasetKey) -> Result<(), String> {
        if untracked(|| self.is_downloading.try_get()).unwrap_or(false) {
            return Err("已有下载任务进行中，请等待完成或取消后再试。".to_string());
        }

        let Some(service) = self.market_service() else {
            return Err("未配置本地数据目录，无法更新 K 线数据。".to_string());
        };

        let now_ms = Utc::now().timestamp_millis();
        let base_url = untracked(|| self.okx_base_url_override.try_get()).flatten();
        let handle = service
            .start_incremental_update(&key, now_ms, base_url, None)
            .map_err(|err| sanitize_ui_error(&err.to_string()))?;

        let activity_id = self.alloc_activity_id();
        self.attach_download_handle(handle, activity_id, "增量更新".to_string(), now_ms);
        Ok(())
    }

    fn attach_download_handle(
        &self,
        handle: DownloadHandle,
        activity_id: u64,
        range_label: String,
        now_ms: i64,
    ) {
        let initial_snapshot = handle.snapshot();
        if initial_snapshot.state.is_terminal() {
            self.apply_download_terminal(activity_id, &range_label, initial_snapshot, now_ms);
            return;
        }

        let next_token = untracked(|| self.download_poll_token.try_get())
            .unwrap_or(0)
            .saturating_add(1);
        let use_workspace_poller =
            untracked(|| self.has_workspace_poller.try_get()).unwrap_or(false);

        let _ = self
            .active_download_handle
            .try_with(|slot| *slot = Some(handle.clone()));
        let _ = self.active_download_meta.try_with(|slot| {
            *slot = Some(ActiveDownloadMeta {
                token: next_token,
                activity_id,
                range_label: range_label.clone(),
                poller_started: !use_workspace_poller,
            });
        });
        let _ = self.is_downloading.try_set(true);
        let _ = self.last_download_outcome.try_set(None);
        let _ = self
            .active_download_range_label
            .try_set(range_label.clone());
        let _ = self
            .active_download_progress
            .try_set(Some(initial_snapshot.clone()));
        self.upsert_download_activity(activity_from_progress(
            activity_id,
            &initial_snapshot,
            &range_label,
            now_ms,
        ));

        if use_workspace_poller {
            let _ = self.download_poll_token.try_set(next_token);
        } else {
            self.spawn_download_poller_in_current_owner(handle, activity_id, range_label);
        }
    }

    fn spawn_download_poller_in_current_owner(
        &self,
        handle: DownloadHandle,
        activity_id: u64,
        range_label: String,
    ) {
        let state = *self;
        let _task = spawn(async move {
            loop {
                timer(Duration::from_millis(50)).await;
                let snap = handle.snapshot();
                let ts_ms = Utc::now().timestamp_millis();
                if snap.state.is_terminal() {
                    state.apply_download_terminal(activity_id, &range_label, snap, ts_ms);
                    break;
                }
                if !state.active_download_progress.try_set(Some(snap.clone())) {
                    // Reactive owner disposed; exit polling cleanly without panicking.
                    break;
                }
                state.upsert_download_activity(activity_from_progress(
                    activity_id,
                    &snap,
                    &range_label,
                    ts_ms,
                ));
            }
        });
    }

    fn apply_download_terminal(
        &self,
        activity_id: u64,
        range_label: &str,
        snapshot: DownloadProgress,
        updated_at_ms: i64,
    ) {
        let entry = activity_from_progress(activity_id, &snapshot, range_label, updated_at_ms);
        self.upsert_download_activity(entry);

        let _ = self.active_download_handle.try_with(|slot| *slot = None);
        let _ = self.active_download_meta.try_with(|slot| *slot = None);
        let _ = self.is_downloading.try_set(false);
        let _ = self.active_download_progress.try_set(None);

        match snapshot.state {
            DownloadState::Completed { summary } => {
                self.refresh_datasets();
                let _ = self
                    .last_download_outcome
                    .try_set(Some(DownloadOutcome::Success {
                        summary,
                        range_label: range_label.to_string(),
                    }));
            }
            DownloadState::Cancelled => {
                let _ = self
                    .last_download_outcome
                    .try_set(Some(DownloadOutcome::Cancelled {
                        key: snapshot.key,
                        range_label: range_label.to_string(),
                    }));
            }
            DownloadState::Failed { error } => {
                let _ = self
                    .last_download_outcome
                    .try_set(Some(DownloadOutcome::Failed {
                        key: snapshot.key,
                        range_label: range_label.to_string(),
                        code: error.code,
                        message: sanitize_ui_error(&error.message),
                    }));
            }
            DownloadState::Pending | DownloadState::Fetching | DownloadState::Persisting => {}
        }
    }

    /// Persist workspace UI layout preferences to `<data_dir>/settings/layout.json`, preserving
    /// any external disk edits to `close_action` and unknown `extra` fields.
    pub fn persist_preferences(&self) {
        let Some(dir) = self.data_dir.with(|d| d.clone()) else {
            return;
        };
        let active_page = self.active_page.get_untracked();
        let theme_mode = self.theme_mode.get_untracked();
        let right_sidebar_open = self.right_sidebar_open.get_untracked();
        let right_sidebar_tool = self.right_sidebar_tool.get_untracked();
        let chart_display = self.chart_display.get_untracked();
        let _ = update_layout_config(&dir, |cfg| {
            cfg.active_page = active_page;
            cfg.theme_mode = theme_mode;
            cfg.right_sidebar_open = right_sidebar_open;
            cfg.right_sidebar_tool = right_sidebar_tool;
            cfg.chart_display = chart_display;
        });
    }
}

/// Format an integer count with thousands commas (e.g., `2880` -> `"2,880"`).
pub fn format_count_with_commas(value: usize) -> String {
    let digits = value.to_string();
    let bytes = digits.as_bytes();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, &b) in bytes.iter().enumerate() {
        if idx > 0 && (bytes.len() - idx).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

/// Sanitize error text from remote APIs or I/O errors before rendering in the desktop UI.
pub fn sanitize_ui_error(raw: &str) -> String {
    let cleaned = sanitize_terminal_output(raw);
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "未知错误".to_string()
    } else if trimmed.chars().count() > 260 {
        let prefix: String = trimmed.chars().take(260).collect();
        format!("{prefix}…")
    } else {
        trimmed.to_string()
    }
}

/// Format a UTC epoch timestamp in milliseconds as `YYYY-MM-DD HH:MM UTC`.
pub fn format_utc_timestamp(ms: i64) -> String {
    match Utc.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M UTC").to_string(),
        None => "-".to_string(),
    }
}

/// Format a byte count into a human-readable string (`B`, `KB`, `MB`, `GB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let value = bytes as f64;
    if value < KB {
        format!("{bytes} B")
    } else if value < MB {
        format!("{:.1} KB", value / KB)
    } else if value < GB {
        format!("{:.2} MB", value / MB)
    } else {
        format!("{:.2} GB", value / GB)
    }
}

/// Format a market price with magnitude-appropriate precision for axes and OHLC readouts.
pub fn format_price(value: f64) -> String {
    if !value.is_finite() {
        return "-".to_string();
    }
    let abs = value.abs();
    if abs == 0.0 || abs >= 100.0 {
        format!("{value:.2}")
    } else if abs >= 10.0 {
        format!("{value:.3}")
    } else if abs >= 1.0 {
        format!("{value:.4}")
    } else if abs >= 0.01 {
        format!("{value:.5}")
    } else if abs >= 0.0001 {
        format!("{value:.6}")
    } else {
        format!("{value:.8}")
    }
}

/// Format a trading volume with compact SI suffixes (`K`, `M`, `B`).
pub fn format_volume(value: f64) -> String {
    if !value.is_finite() {
        return "-".to_string();
    }
    let abs = value.abs();
    if abs >= 1_000_000_000.0 {
        format!("{:.2}B", value / 1_000_000_000.0)
    } else if abs >= 1_000_000.0 {
        format!("{:.2}M", value / 1_000_000.0)
    } else if abs >= 1_000.0 {
        format!("{:.2}K", value / 1_000.0)
    } else if abs == 0.0 {
        "0".to_string()
    } else if abs >= 1.0 {
        format!("{value:.2}")
    } else {
        format!("{value:.4}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;

    use delta_app::market_data::{Candle, ExchangeId, MarketType, Timeframe};
    use nsh_core::prelude::*;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    use crate::settings::{layout_config_path, load_or_default_layout};

    static TEST_DIR_SLOT: Mutex<Option<PathBuf>> = Mutex::new(None);

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_state_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[component]
    fn StateContractProbe() -> impl IntoElement {
        let dir = TEST_DIR_SLOT.lock().unwrap().clone();
        let layout = dir
            .as_deref()
            .map(|d| load_or_default_layout(d).0)
            .unwrap_or_default();
        let state = WorkspaceState::new("DELTA", dir.clone(), layout);
        provide_context(state);

        // Verify page selection, right-sidebar tool scoping, theme switching, activity capping,
        // and disk persistence preserving external close_action & extra fields inside Headless.
        assert_eq!(state.theme_appearance(), Some(ThemeAppearance::Light));
        state.set_theme_mode(ThemeMode::Dark);
        assert_eq!(state.theme_appearance(), Some(ThemeAppearance::Dark));
        state.set_theme_mode(ThemeMode::System);
        assert_eq!(state.theme_appearance(), None);
        state.set_theme_mode(ThemeMode::Dark);

        state.toggle_right_tool(RightSidebarTool::ChartDisplay);
        assert!(state.right_sidebar_open.get_untracked());
        assert_eq!(
            state.right_sidebar_tool.get_untracked(),
            RightSidebarTool::ChartDisplay
        );

        // Switching to Data adapts page-scoped ChartDisplay -> DataActivity.
        state.select_page(ActivePage::Data);
        assert_eq!(
            state.right_sidebar_tool.get_untracked(),
            RightSidebarTool::DataActivity
        );

        // Global tools stay open unchanged across page switches.
        state.toggle_right_tool(RightSidebarTool::GlobalDatasets);
        state.select_page(ActivePage::Chart);
        assert!(state.right_sidebar_open.get_untracked());
        assert_eq!(
            state.right_sidebar_tool.get_untracked(),
            RightSidebarTool::GlobalDatasets
        );

        // Toggling active tool closes drawer.
        state.toggle_right_tool(RightSidebarTool::GlobalDatasets);
        assert!(!state.right_sidebar_open.get_untracked());

        // Standalone Settings window open / refocus / category switch / close contract.
        assert!(!state.settings_window_open.get_untracked());
        assert_eq!(state.settings_focus_nonce.get_untracked(), 0);
        assert_eq!(
            state.settings_category.get_untracked(),
            SettingsCategory::Appearance
        );
        state.open_settings_window();
        assert!(state.settings_window_open.get_untracked());
        assert_eq!(state.settings_focus_nonce.get_untracked(), 0);
        state.open_settings_window();
        assert_eq!(state.settings_focus_nonce.get_untracked(), 1);
        state.open_settings_category(SettingsCategory::ChartDefaults);
        assert_eq!(
            state.settings_category.get_untracked(),
            SettingsCategory::ChartDefaults
        );
        assert_eq!(state.settings_focus_nonce.get_untracked(), 2);
        state.close_settings_window();
        assert!(!state.settings_window_open.get_untracked());
        assert_eq!(state.main_focus_nonce.get_untracked(), 0);
        state.focus_main_window();
        assert_eq!(state.main_focus_nonce.get_untracked(), 1);
        state.focus_main_window();
        assert_eq!(state.main_focus_nonce.get_untracked(), 2);

        // Activity allocation & capping at 30 entries.
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        for idx in 0..35usize {
            let id = state.alloc_activity_id();
            state.upsert_download_activity(DownloadActivityEntry {
                id,
                key: key.clone(),
                range_label: "7D".into(),
                status_label: "已完成".into(),
                candles_fetched: idx,
                progress_ratio: 1.0,
                message: format!("batch {idx}"),
                is_active: false,
                is_error: false,
                updated_at_ms: 1_735_689_600_000,
            });
        }
        assert_eq!(state.download_activities.get_untracked().len(), 30);
        assert_eq!(state.download_activities.get_untracked()[0].id, 35);

        // Updating an existing id updates in place without duplicating.
        state.upsert_download_activity(DownloadActivityEntry {
            id: 35,
            key: key.clone(),
            range_label: "7D".into(),
            status_label: "更新完成".into(),
            candles_fetched: 99,
            progress_ratio: 1.0,
            message: "updated".into(),
            is_active: false,
            is_error: false,
            updated_at_ms: 1_735_689_600_001,
        });
        assert_eq!(state.download_activities.get_untracked().len(), 30);
        assert_eq!(
            state.download_activities.get_untracked()[0].candles_fetched,
            99
        );

        // Refresh picks up seeded dataset on disk and auto-selects it.
        assert!(state.market_service().is_some());
        assert_eq!(state.datasets.get_untracked().len(), 1);
        assert_eq!(state.selected_dataset.get_untracked(), Some(key.clone()));

        // Open dataset in chart, update chart display prefs, and collapse right sidebar.
        state.select_page(ActivePage::Data);
        state.open_dataset_in_chart(key.clone());
        assert_eq!(state.active_page.get_untracked(), ActivePage::Chart);
        assert_eq!(state.selected_dataset.get_untracked(), Some(key));
        state.update_chart_display(|prefs| prefs.show_grid = false);
        assert!(!state.chart_display.get_untracked().show_grid);
        state.toggle_right_tool(RightSidebarTool::ChartOverview);
        assert!(state.right_sidebar_open.get_untracked());
        state.close_right_sidebar();
        assert!(!state.right_sidebar_open.get_untracked());

        view().test_id("state-contract-probe").child(text("OK"))
    }

    #[test]
    fn formatting_helpers_handle_normal_and_edge_values() {
        assert_eq!(
            format_utc_timestamp(1_736_121_600_000),
            "2025-01-06 00:00 UTC"
        );
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.00 MB");
        assert_eq!(format_price(95123.456), "95123.46");
        assert_eq!(format_price(18.4256), "18.426");
        assert_eq!(format_price(2.34567), "2.3457");
        assert_eq!(format_price(0.184523), "0.18452");
        assert_eq!(format_price(0.0012346), "0.001235");
        assert_eq!(format_price(0.00001234), "0.00001234");
        assert_eq!(format_price(f64::NAN), "-");
        assert_eq!(format_volume(0.0), "0");
        assert_eq!(format_volume(12.345), "12.35");
        assert_eq!(format_volume(25_400.0), "25.40K");
        assert_eq!(format_volume(3_250_000.0), "3.25M");
        assert_eq!(format_volume(1_500_000_000.0), "1.50B");
        assert_eq!(format_volume(f64::INFINITY), "-");
    }

    #[test]
    fn workspace_state_headless_lifecycle_and_disk_preservation() {
        let dir = temp_dir("headless_contract");
        let layout_path = layout_config_path(&dir);
        fs::create_dir_all(layout_path.parent().unwrap()).unwrap();
        fs::write(
            &layout_path,
            br#"{"version":1,"close_action":"quit","external_flag":true}"#,
        )
        .unwrap();

        let store = MarketDataStore::new(&dir);
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        store
            .merge_and_save(
                &key,
                &[Candle {
                    open_time_ms: 1_736_121_600_000,
                    open: 95000.0,
                    high: 95200.0,
                    low: 94900.0,
                    close: 95100.0,
                    volume: 10.0,
                    quote_volume: 951000.0,
                }],
                "https://www.okx.com",
            )
            .unwrap();

        *TEST_DIR_SLOT.lock().unwrap() = Some(dir.clone());
        let mut app = Headless::start(EngineConfig::new(Root::of::<StateContractProbe>()))
            .expect("headless NSH engine starts");
        app.wait_for("id:state-contract-probe")
            .expect("probe mounts");
        *TEST_DIR_SLOT.lock().unwrap() = None;

        // Verify persisted layout preserved external `close_action` and `external_flag`.
        let (reloaded, fb) = load_or_default_layout(&dir);
        assert!(fb.is_none());
        assert_eq!(reloaded.close_action, CloseAction::Quit);
        assert_eq!(reloaded.theme_mode, ThemeMode::Dark);
        assert_eq!(
            reloaded.extra.get("external_flag"),
            Some(&serde_json::json!(true))
        );

        fs::remove_dir_all(&dir).unwrap();
    }

    static INCR_TEST_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    static INCR_TEST_URL: Mutex<Option<String>> = Mutex::new(None);

    #[component]
    fn IncrementalUpdateProbe() -> impl IntoElement {
        let dir = INCR_TEST_DIR.lock().unwrap().clone();
        let url = INCR_TEST_URL.lock().unwrap().clone();
        let state = WorkspaceState::new("DELTA", dir, ShellLayoutConfig::default());
        state.install_workspace_download_poller();
        state.okx_base_url_override.set(url);
        provide_context(state);

        // Missing local dataset returns Err cleanly without setting is_downloading.
        let missing = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "SOL-USDT",
            Timeframe::M15,
        )
        .unwrap();
        assert!(state.start_incremental_update(missing).is_err());
        assert!(!state.is_downloading.get_untracked());

        // Existing dataset starts incremental update and rejects concurrent start while busy.
        let existing = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        state
            .start_incremental_update(existing.clone())
            .expect("incremental update starts");
        assert!(state.is_downloading.get_untracked());
        assert_eq!(
            state.active_download_range_label.get_untracked(),
            "增量更新"
        );
        assert!(state.start_incremental_update(existing).is_err());

        view().test_id("incremental-probe").child(dynamic(move || {
            let count = state
                .datasets
                .get()
                .first()
                .map(|d| d.candle_count)
                .unwrap_or(0);
            let done = !state.is_downloading.get();
            text(format!("count={count},done={done}"))
        }))
    }

    #[test]
    fn workspace_state_start_incremental_update_tracks_progress_and_refreshes() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let dir = temp_dir("incremental_state");
        let store = MarketDataStore::new(&dir);
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        let step = Timeframe::M15.millis();
        let now_floor = Timeframe::M15.floor_ms(Utc::now().timestamp_millis());
        let t0 = now_floor - 5 * step;
        let t1 = now_floor - 4 * step;
        let t2 = now_floor - 3 * step;
        let t3 = now_floor - 2 * step;
        let t4 = now_floor - step;

        store
            .merge_and_save(
                &key,
                &[
                    Candle {
                        open_time_ms: t0,
                        open: 95000.0,
                        high: 95200.0,
                        low: 94900.0,
                        close: 95100.0,
                        volume: 10.0,
                        quote_volume: 951000.0,
                    },
                    Candle {
                        open_time_ms: t1,
                        open: 95100.0,
                        high: 95300.0,
                        low: 95050.0,
                        close: 95200.0,
                        volume: 11.0,
                        quote_volume: 1047200.0,
                    },
                    Candle {
                        open_time_ms: t2,
                        open: 95200.0,
                        high: 95350.0,
                        low: 95150.0,
                        close: 95300.0,
                        volume: 12.0,
                        quote_volume: 1143600.0,
                    },
                ],
                "https://www.okx.com",
            )
            .unwrap();

        let body = format!(
            r#"{{"code":"0","msg":"","data":[["{t4}","95450","95600","95400","95550","15.0","1433250","1433250","1"],["{t3}","95300","95500","95250","95450","14.0","1336300","1336300","1"],["{t2}","95200","95350","95150","95300","12.0","1143600","1143600","1"],["{t1}","95100","95300","95050","95200","11.0","1047200","1047200","1"],["{t0}","95000","95200","94900","95100","10.0","951000","951000","1"]]}}"#
        );
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base_url = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let server = std::thread::spawn(move || {
            while !stop_c.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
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
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        *INCR_TEST_DIR.lock().unwrap() = Some(dir.clone());
        *INCR_TEST_URL.lock().unwrap() = Some(base_url);

        let mut app = Headless::start(EngineConfig::new(Root::of::<IncrementalUpdateProbe>()))
            .expect("headless NSH engine starts");
        app.wait_for("text:count=5,done=true")
            .expect("incremental update finishes and refreshes datasets");

        *INCR_TEST_DIR.lock().unwrap() = None;
        *INCR_TEST_URL.lock().unwrap() = None;
        stop.store(true, Ordering::SeqCst);
        let _ = server.join();
        fs::remove_dir_all(&dir).unwrap();
    }
}
