//! Shell settings persistence (`<data_dir>/settings/layout.json` and `shell-state.json`) with
//! atomic writes, channel data isolation, and corrupt-file recovery (`D-37`, `D-43`).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use chrono::Utc;
use delta_app::{BuildChannel, ErrorEnvelope};
use nsh_core::element::PropEnum;
use serde::{Deserialize, Serialize};

use crate::tray::CloseAction;

pub const LAYOUT_SCHEMA_VERSION: u32 = 1;
pub const SHELL_STATE_SCHEMA_VERSION: u32 = 1;

fn default_true() -> bool {
    true
}

/// Top-level workspace page shown in the central main surface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, PropEnum)]
#[serde(rename_all = "snake_case")]
pub enum ActivePage {
    #[default]
    Chart,
    Data,
}

impl ActivePage {
    pub const ALL: [ActivePage; 2] = [Self::Chart, Self::Data];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chart => "chart",
            Self::Data => "data",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Chart => "图表",
            Self::Data => "数据",
        }
    }

    pub const fn test_id(self) -> &'static str {
        match self {
            Self::Chart => "nav-page-chart",
            Self::Data => "nav-page-data",
        }
    }
}

/// Desktop appearance mode persisted in `settings/layout.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, PropEnum)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
    System,
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 3] = [Self::Light, Self::Dark, Self::System];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
            Self::System => "system",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Light => "浅色",
            Self::Dark => "深色",
            Self::System => "跟随系统",
        }
    }
}

/// Rising/falling candle color convention for K-line charts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, PropEnum)]
#[serde(rename_all = "snake_case")]
pub enum CandleColorScheme {
    #[default]
    GreenUpRedDown,
    RedUpGreenDown,
}

impl CandleColorScheme {
    pub const ALL: [CandleColorScheme; 2] = [Self::GreenUpRedDown, Self::RedUpGreenDown];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GreenUpRedDown => "green_up_red_down",
            Self::RedUpGreenDown => "red_up_green_down",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::GreenUpRedDown => "绿涨红跌",
            Self::RedUpGreenDown => "红涨绿跌",
        }
    }
}

/// Tool panels hosted inside the expandable right sidebar drawer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, PropEnum)]
#[serde(rename_all = "snake_case")]
pub enum RightSidebarTool {
    #[default]
    ChartOverview,
    ChartDisplay,
    DataActivity,
    DataStorage,
    GlobalDatasets,
}

impl RightSidebarTool {
    const CHART_TOOLS: [RightSidebarTool; 2] = [Self::ChartOverview, Self::ChartDisplay];
    const DATA_TOOLS: [RightSidebarTool; 2] = [Self::DataActivity, Self::DataStorage];
    const GLOBAL_TOOLS: [RightSidebarTool; 1] = [Self::GlobalDatasets];

    pub const fn is_global(&self) -> bool {
        matches!(self, Self::GlobalDatasets)
    }

    pub const fn page_scope(&self) -> Option<ActivePage> {
        match self {
            Self::ChartOverview | Self::ChartDisplay => Some(ActivePage::Chart),
            Self::DataActivity | Self::DataStorage => Some(ActivePage::Data),
            Self::GlobalDatasets => None,
        }
    }

    pub const fn page_tools(page: ActivePage) -> &'static [RightSidebarTool] {
        match page {
            ActivePage::Chart => &Self::CHART_TOOLS,
            ActivePage::Data => &Self::DATA_TOOLS,
        }
    }

    pub const fn global_tools() -> &'static [RightSidebarTool] {
        &Self::GLOBAL_TOOLS
    }

    pub const fn label(&self) -> &'static str {
        match self {
            Self::ChartOverview => "标的概览",
            Self::ChartDisplay => "图表设置",
            Self::DataActivity => "下载任务",
            Self::DataStorage => "存储摘要",
            Self::GlobalDatasets => "本地数据",
        }
    }

    pub const fn test_id(&self) -> &'static str {
        match self {
            Self::ChartOverview => "right-rail-chart-overview",
            Self::ChartDisplay => "right-rail-chart-display",
            Self::DataActivity => "right-rail-data-activity",
            Self::DataStorage => "right-rail-data-storage",
            Self::GlobalDatasets => "right-rail-global-datasets",
        }
    }
}

fn deserialize_right_sidebar_tool<'de, D>(deserializer: D) -> Result<RightSidebarTool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value::<RightSidebarTool>(value).unwrap_or_default())
}

/// Sub-panel indicator displayed beneath the primary candlestick pane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, PropEnum)]
#[serde(rename_all = "snake_case")]
pub enum SubIndicator {
    #[default]
    Volume,
    Macd,
    Rsi,
    None,
}

impl SubIndicator {
    pub const ALL: [SubIndicator; 4] = [Self::Volume, Self::Macd, Self::Rsi, Self::None];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Volume => "volume",
            Self::Macd => "macd",
            Self::Rsi => "rsi",
            Self::None => "none",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Volume => "成交量",
            Self::Macd => "MACD",
            Self::Rsi => "RSI",
            Self::None => "隐藏",
        }
    }
}

/// Persisted display preferences for the K-line candlestick chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartDisplayPrefs {
    #[serde(default)]
    pub candle_colors: CandleColorScheme,
    #[serde(default = "default_true")]
    pub show_grid: bool,
    #[serde(default = "default_true")]
    pub show_volume: bool,
    #[serde(default = "default_true")]
    pub show_high_low_markers: bool,
    #[serde(default = "default_true")]
    pub show_last_price_line: bool,
    #[serde(default = "default_true")]
    pub show_watchlist: bool,
    #[serde(default = "default_true")]
    pub show_ma: bool,
    #[serde(default)]
    pub show_ema: bool,
    #[serde(default)]
    pub show_boll: bool,
    #[serde(default)]
    pub sub_indicator: SubIndicator,
}

impl Default for ChartDisplayPrefs {
    fn default() -> Self {
        Self {
            candle_colors: CandleColorScheme::default(),
            show_grid: true,
            show_volume: true,
            show_high_low_markers: true,
            show_last_price_line: true,
            show_watchlist: true,
            show_ma: true,
            show_ema: false,
            show_boll: false,
            sub_indicator: SubIndicator::Volume,
        }
    }
}

impl ChartDisplayPrefs {
    /// Resolve the effective sub-pane indicator while remaining backward-compatible with legacy
    /// configs that only persisted `show_volume: false`.
    pub const fn effective_sub_indicator(&self) -> SubIndicator {
        if matches!(self.sub_indicator, SubIndicator::Volume) && !self.show_volume {
            SubIndicator::None
        } else {
            self.sub_indicator
        }
    }
}

/// Persisted shell layout and close-button policy (`<data_dir>/settings/layout.json`).
///
/// Unknown fields from older or future versions are preserved cleanly via `extra` so upgrades
/// never fail to load `close_action`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellLayoutConfig {
    pub version: u32,
    #[serde(default)]
    pub close_action: CloseAction,
    #[serde(default)]
    pub active_page: ActivePage,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub right_sidebar_open: bool,
    #[serde(default, deserialize_with = "deserialize_right_sidebar_tool")]
    pub right_sidebar_tool: RightSidebarTool,
    #[serde(default)]
    pub chart_display: ChartDisplayPrefs,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Default for ShellLayoutConfig {
    fn default() -> Self {
        Self {
            version: LAYOUT_SCHEMA_VERSION,
            close_action: CloseAction::default(),
            active_page: ActivePage::default(),
            theme_mode: ThemeMode::default(),
            right_sidebar_open: false,
            right_sidebar_tool: RightSidebarTool::default(),
            chart_display: ChartDisplayPrefs::default(),
            extra: BTreeMap::new(),
        }
    }
}

pub fn layout_config_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings").join("layout.json")
}

/// Atomically persist `<data_dir>/settings/layout.json` after verifying channel isolation.
pub fn save_layout_config(
    data_dir: &Path,
    config: &ShellLayoutConfig,
) -> Result<PathBuf, ErrorEnvelope> {
    let path = layout_config_path(data_dir);
    let bytes = serde_json::to_vec_pretty(config)
        .map_err(|e| ErrorEnvelope::new("LAYOUT_SAVE_FAILED", e.to_string(), false))?;
    write_settings_atomic(&path, "layout", &bytes, "LAYOUT_SAVE_FAILED")?;
    Ok(path)
}

/// Reload the latest `<data_dir>/settings/layout.json` from disk (preserving external edits to
/// `close_action` and unknown `extra` keys), apply `mutate`, and save atomically.
pub fn update_layout_config(
    data_dir: &Path,
    mutate: impl FnOnce(&mut ShellLayoutConfig),
) -> Result<ShellLayoutConfig, ErrorEnvelope> {
    let (mut cfg, _fallback) = load_or_default_layout(data_dir);
    mutate(&mut cfg);
    cfg.version = LAYOUT_SCHEMA_VERSION;
    save_layout_config(data_dir, &cfg)?;
    Ok(cfg)
}

/// Load `<data_dir>/settings/layout.json`, falling back to defaults if the file is corrupted or
/// carries an unsupported schema version.
pub fn load_or_default_layout(data_dir: &Path) -> (ShellLayoutConfig, Option<String>) {
    let path = layout_config_path(data_dir);
    if !path.exists() {
        return (ShellLayoutConfig::default(), None);
    }
    let raw = match fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            return (
                ShellLayoutConfig::default(),
                Some(format!("读取 layout.json 失败 ({e})，已回退默认配置")),
            );
        }
    };
    let had_legacy_global_settings = serde_json::from_str::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| {
            v.get("right_sidebar_tool")
                .and_then(|tool| tool.as_str())
                .map(|s| s == "global_settings")
        })
        .unwrap_or(false);
    match serde_json::from_str::<ShellLayoutConfig>(&raw) {
        Ok(mut cfg) if cfg.version == LAYOUT_SCHEMA_VERSION => {
            if had_legacy_global_settings {
                cfg.right_sidebar_open = false;
            }
            (cfg, None)
        }
        Ok(cfg) => (
            ShellLayoutConfig::default(),
            Some(format!(
                "layout.json 版本 ({}) 不受支持，已恢复默认配置",
                cfg.version
            )),
        ),
        Err(e) => (
            ShellLayoutConfig::default(),
            Some(format!("layout.json 解析失败 ({e})，已恢复默认配置")),
        ),
    }
}

/// Persisted shell state snapshot (`<data_dir>/settings/shell-state.json`), flushed atomically
/// before graceful exit and verified across upgrades (`M3-A-04`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellStateSnapshot {
    pub schema_version: u32,
    pub saved_at: String,
    pub pending_state: String,
}

impl ShellStateSnapshot {
    pub fn new(pending_state: impl Into<String>) -> Self {
        Self {
            schema_version: SHELL_STATE_SCHEMA_VERSION,
            saved_at: Utc::now().to_rfc3339(),
            pending_state: pending_state.into(),
        }
    }
}

pub fn shell_state_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings").join("shell-state.json")
}

pub fn save_shell_state(
    data_dir: &Path,
    snapshot: &ShellStateSnapshot,
) -> Result<PathBuf, ErrorEnvelope> {
    let path = shell_state_path(data_dir);
    let bytes = serde_json::to_vec_pretty(snapshot)
        .map_err(|e| ErrorEnvelope::new("STATE_SAVE_FAILED", e.to_string(), false))?;
    write_settings_atomic(&path, "shell-state", &bytes, "STATE_SAVE_FAILED")?;
    Ok(path)
}

pub fn load_shell_state(data_dir: &Path) -> Option<ShellStateSnapshot> {
    let path = shell_state_path(data_dir);
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub(crate) fn write_settings_atomic(
    path: &Path,
    stem: &str,
    bytes: &[u8],
    error_code: &str,
) -> Result<(), ErrorEnvelope> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| ErrorEnvelope::new(error_code, e.to_string(), false))?;
    }
    delta_app::ensure_channel_data_isolation(path, BuildChannel::current())
        .map_err(|e| ErrorEnvelope::new(error_code, e.to_string(), false))?;
    let temporary = path.with_file_name(format!("{stem}-{}.tmp", uuid::Uuid::new_v4().simple()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(ErrorEnvelope::new(error_code, error.to_string(), true));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::var_os("DELTA_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!(
                "delta_settings_{tag}_{}",
                uuid::Uuid::new_v4().simple()
            ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn layout_defaults_to_minimize_to_tray_and_reads_legacy_json() {
        let tmp = temp_dir("legacy");
        let (default_cfg, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(default_cfg.close_action, CloseAction::MinimizeToTray);

        let path = layout_config_path(&tmp);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "active_nav": "nav.overview",
                "locale": "zh_cn"
            }))
            .unwrap(),
        )
        .unwrap();
        let (loaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(loaded.close_action, CloseAction::MinimizeToTray);

        let mut updated = loaded;
        updated.close_action = CloseAction::Quit;
        save_layout_config(&tmp, &updated).unwrap();
        let (reloaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(reloaded.close_action, CloseAction::Quit);

        // Corrupt JSON falls back cleanly.
        fs::write(&path, b"{corrupt!!!").unwrap();
        let (recovered, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_some());
        assert_eq!(recovered.close_action, CloseAction::MinimizeToTray);

        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn shell_state_snapshot_roundtrips_atomically() {
        let tmp = temp_dir("state");
        assert!(load_shell_state(&tmp).is_none());
        let snap = ShellStateSnapshot::new("unsaved shell preference");
        save_shell_state(&tmp, &snap).unwrap();
        let loaded = load_shell_state(&tmp).expect("shell state persisted");
        assert_eq!(loaded.pending_state, "unsaved shell preference");
        assert_eq!(loaded.schema_version, SHELL_STATE_SCHEMA_VERSION);
        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn workspace_layout_prefs_default_on_legacy_json_and_roundtrip_with_extra() {
        let tmp = temp_dir("workspace_prefs");
        let path = layout_config_path(&tmp);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "close_action": "quit",
                "custom_external_key": "keep-value"
            }))
            .unwrap(),
        )
        .unwrap();

        let (loaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(loaded.close_action, CloseAction::Quit);
        assert_eq!(loaded.active_page, ActivePage::Chart);
        assert_eq!(loaded.theme_mode, ThemeMode::Light);
        assert!(!loaded.right_sidebar_open);
        assert_eq!(loaded.right_sidebar_tool, RightSidebarTool::ChartOverview);
        assert_eq!(loaded.chart_display, ChartDisplayPrefs::default());
        assert_eq!(
            loaded.extra.get("custom_external_key"),
            Some(&json!("keep-value"))
        );

        let updated = update_layout_config(&tmp, |cfg| {
            cfg.active_page = ActivePage::Data;
            cfg.theme_mode = ThemeMode::Dark;
            cfg.right_sidebar_open = true;
            cfg.right_sidebar_tool = RightSidebarTool::DataActivity;
            cfg.chart_display.candle_colors = CandleColorScheme::RedUpGreenDown;
            cfg.chart_display.show_volume = false;
        })
        .unwrap();

        assert_eq!(updated.close_action, CloseAction::Quit);
        assert_eq!(
            updated.extra.get("custom_external_key"),
            Some(&json!("keep-value"))
        );

        let (reloaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(reloaded, updated);
        assert_eq!(reloaded.active_page, ActivePage::Data);
        assert_eq!(reloaded.theme_mode, ThemeMode::Dark);
        assert!(reloaded.right_sidebar_open);
        assert_eq!(reloaded.right_sidebar_tool, RightSidebarTool::DataActivity);
        assert_eq!(
            reloaded.chart_display.candle_colors,
            CandleColorScheme::RedUpGreenDown
        );
        assert!(!reloaded.chart_display.show_volume);
        assert!(reloaded.chart_display.show_grid);
        assert!(reloaded.chart_display.show_high_low_markers);
        assert!(reloaded.chart_display.show_last_price_line);

        // Verify RightSidebarTool metadata & scoping helpers.
        assert!(!RightSidebarTool::ChartOverview.is_global());
        assert_eq!(
            RightSidebarTool::ChartOverview.page_scope(),
            Some(ActivePage::Chart)
        );
        assert_eq!(
            RightSidebarTool::DataStorage.page_scope(),
            Some(ActivePage::Data)
        );
        assert!(RightSidebarTool::GlobalDatasets.is_global());
        assert_eq!(RightSidebarTool::GlobalDatasets.page_scope(), None);
        assert_eq!(
            RightSidebarTool::page_tools(ActivePage::Chart),
            &[
                RightSidebarTool::ChartOverview,
                RightSidebarTool::ChartDisplay
            ]
        );
        assert_eq!(
            RightSidebarTool::page_tools(ActivePage::Data),
            &[
                RightSidebarTool::DataActivity,
                RightSidebarTool::DataStorage
            ]
        );
        assert_eq!(
            RightSidebarTool::global_tools(),
            &[RightSidebarTool::GlobalDatasets]
        );

        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn legacy_global_settings_right_tool_migrates_cleanly_without_fallback() {
        let tmp = temp_dir("legacy_global_settings");
        let path = layout_config_path(&tmp);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "close_action": "quit",
                "active_page": "data",
                "theme_mode": "dark",
                "right_sidebar_open": true,
                "right_sidebar_tool": "global_settings",
                "chart_display": {
                    "candle_colors": "red_up_green_down",
                    "show_grid": false,
                    "show_volume": true,
                    "show_high_low_markers": false,
                    "show_last_price_line": true
                },
                "custom_extra_key": "keep-value"
            }))
            .unwrap(),
        )
        .unwrap();

        let (loaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert!(!loaded.right_sidebar_open);
        assert_eq!(loaded.right_sidebar_tool, RightSidebarTool::ChartOverview);
        assert_eq!(loaded.close_action, CloseAction::Quit);
        assert_eq!(loaded.active_page, ActivePage::Data);
        assert_eq!(loaded.theme_mode, ThemeMode::Dark);
        assert_eq!(
            loaded.chart_display.candle_colors,
            CandleColorScheme::RedUpGreenDown
        );
        assert!(!loaded.chart_display.show_grid);
        assert!(!loaded.chart_display.show_high_low_markers);
        assert_eq!(
            loaded.extra.get("custom_extra_key"),
            Some(&json!("keep-value"))
        );

        // Unknown future tool strings also map to default without failing deserialization.
        fs::write(
            &path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "close_action": "quit",
                "right_sidebar_open": true,
                "right_sidebar_tool": "future_unknown_tool"
            }))
            .unwrap(),
        )
        .unwrap();
        let (future_loaded, future_fb) = load_or_default_layout(&tmp);
        assert!(future_fb.is_none());
        assert!(future_loaded.right_sidebar_open);
        assert_eq!(
            future_loaded.right_sidebar_tool,
            RightSidebarTool::ChartOverview
        );
        assert_eq!(future_loaded.close_action, CloseAction::Quit);

        fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn chart_display_prefs_new_fields_default_on_legacy_json_and_roundtrip() {
        let tmp = temp_dir("chart_prefs_compat");
        let path = layout_config_path(&tmp);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "chart_display": {
                    "candle_colors": "green_up_red_down",
                    "show_grid": true,
                    "show_volume": false,
                    "show_high_low_markers": true,
                    "show_last_price_line": false
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let (loaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert!(!loaded.chart_display.show_volume);
        assert!(loaded.chart_display.show_watchlist);
        assert!(loaded.chart_display.show_ma);
        assert!(!loaded.chart_display.show_ema);
        assert!(!loaded.chart_display.show_boll);
        assert_eq!(loaded.chart_display.sub_indicator, SubIndicator::Volume);
        assert_eq!(
            loaded.chart_display.effective_sub_indicator(),
            SubIndicator::None
        );

        let updated = update_layout_config(&tmp, |cfg| {
            cfg.chart_display.show_watchlist = false;
            cfg.chart_display.show_ma = false;
            cfg.chart_display.show_ema = true;
            cfg.chart_display.show_boll = true;
            cfg.chart_display.sub_indicator = SubIndicator::Macd;
            cfg.chart_display.show_volume = false;
        })
        .unwrap();
        assert_eq!(
            updated.chart_display.effective_sub_indicator(),
            SubIndicator::Macd
        );

        let (reloaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert!(!reloaded.chart_display.show_watchlist);
        assert!(!reloaded.chart_display.show_ma);
        assert!(reloaded.chart_display.show_ema);
        assert!(reloaded.chart_display.show_boll);
        assert_eq!(reloaded.chart_display.sub_indicator, SubIndicator::Macd);
        assert_eq!(
            reloaded.chart_display.effective_sub_indicator(),
            SubIndicator::Macd
        );
        assert_eq!(SubIndicator::ALL.len(), 4);
        assert_eq!(SubIndicator::Volume.as_str(), "volume");
        assert_eq!(SubIndicator::Macd.label(), "MACD");
        assert_eq!(SubIndicator::Rsi.label(), "RSI");
        assert_eq!(SubIndicator::None.label(), "隐藏");

        fs::remove_dir_all(&tmp).unwrap();
    }
}
