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

/// Vibrant 10-color swatch palette shared by customizable indicator & drawing pickers.
pub const INDICATOR_COLOR_PALETTE: [&str; 10] = [
    "#F59E0B", "#0EA5E9", "#D946EF", "#3B82F6", "#10B981", "#EF4444", "#06B6D4", "#EAB308",
    "#8B5CF6", "#64748B",
];

/// Discrete stroke width options in tenths of a logical pixel (`10 = 1px`, `15 = 1.5px`,
/// `20 = 2px`, `30 = 3px`).
pub const INDICATOR_WIDTH_CHOICES_TENTHS: [u8; 4] = [10, 15, 20, 30];
pub const DEFAULT_INDICATOR_WIDTH_TENTHS: u8 = 10;

fn default_indicator_color() -> String {
    "#3B82F6".to_string()
}

fn default_indicator_width_tenths() -> u8 {
    DEFAULT_INDICATOR_WIDTH_TENTHS
}

/// Normalize a user-supplied `#RGB`, `RGB`, `#RRGGBB`, or `RRGGBB` hex color string into
/// canonical uppercase `#RRGGBB`. Returns `None` for invalid inputs.
pub fn normalize_hex_color(input: &str) -> Option<String> {
    let trimmed = input.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let bytes = hex.as_bytes();
            let mut out = String::with_capacity(7);
            out.push('#');
            for &b in bytes {
                let c = (b as char).to_ascii_uppercase();
                out.push(c);
                out.push(c);
            }
            Some(out)
        }
        6 => Some(format!("#{}", hex.to_ascii_uppercase())),
        _ => None,
    }
}

/// Parse a `#RGB`/`#RRGGBB` (with or without leading `#`) color into `(r, g, b)` channels.
pub fn parse_hex_color_rgb(input: &str) -> Option<(u8, u8, u8)> {
    let norm = normalize_hex_color(input)?;
    let hex = &norm[1..];
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Styling for a single indicator series (visibility, hex color, and stroke width in tenths of px).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndicatorLineStyle {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_indicator_color")]
    pub color: String,
    #[serde(default = "default_indicator_width_tenths")]
    pub width_tenths: u8,
}

impl Default for IndicatorLineStyle {
    fn default() -> Self {
        Self {
            enabled: true,
            color: default_indicator_color(),
            width_tenths: DEFAULT_INDICATOR_WIDTH_TENTHS,
        }
    }
}

impl IndicatorLineStyle {
    pub fn new(color: impl Into<String>, width_tenths: u8) -> Self {
        let raw = color.into();
        let color = normalize_hex_color(&raw).unwrap_or(raw);
        Self {
            enabled: true,
            color,
            width_tenths: width_tenths.clamp(5, 80),
        }
    }

    pub fn width_px(&self) -> f32 {
        f32::from(self.width_tenths.clamp(5, 80)) / 10.0
    }

    pub fn normalized_color(&self, fallback: &str) -> String {
        normalize_hex_color(&self.color).unwrap_or_else(|| fallback.to_string())
    }
}

/// Configuration for one MA or EMA line series.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaLineConfig {
    pub period: usize,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_indicator_color")]
    pub color: String,
    #[serde(default = "default_indicator_width_tenths")]
    pub width_tenths: u8,
}

impl MaLineConfig {
    pub const MIN_PERIOD: usize = 1;
    pub const MAX_PERIOD: usize = 2000;

    pub fn new(period: usize, color: impl Into<String>, width_tenths: u8) -> Self {
        let raw = color.into();
        let color = normalize_hex_color(&raw).unwrap_or(raw);
        Self {
            period: period.clamp(Self::MIN_PERIOD, Self::MAX_PERIOD),
            enabled: true,
            color,
            width_tenths: width_tenths.clamp(5, 80),
        }
    }

    pub fn clamped_period(&self) -> usize {
        self.period.clamp(Self::MIN_PERIOD, Self::MAX_PERIOD)
    }

    pub fn width_px(&self) -> f32 {
        f32::from(self.width_tenths.clamp(5, 80)) / 10.0
    }

    pub fn normalized_color(&self, fallback: &str) -> String {
        normalize_hex_color(&self.color).unwrap_or_else(|| fallback.to_string())
    }
}

fn default_ma_lines() -> Vec<MaLineConfig> {
    vec![
        MaLineConfig::new(7, "#F59E0B", DEFAULT_INDICATOR_WIDTH_TENTHS),
        MaLineConfig::new(25, "#0EA5E9", DEFAULT_INDICATOR_WIDTH_TENTHS),
        MaLineConfig::new(99, "#D946EF", DEFAULT_INDICATOR_WIDTH_TENTHS),
    ]
}

fn default_ema_lines() -> Vec<MaLineConfig> {
    vec![
        MaLineConfig::new(12, "#10B981", DEFAULT_INDICATOR_WIDTH_TENTHS),
        MaLineConfig::new(26, "#EF4444", DEFAULT_INDICATOR_WIDTH_TENTHS),
    ]
}

/// Simple Moving Average (`MA`) indicator configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaConfig {
    #[serde(default = "default_ma_lines")]
    pub lines: Vec<MaLineConfig>,
}

impl Default for MaConfig {
    fn default() -> Self {
        Self {
            lines: default_ma_lines(),
        }
    }
}

/// Exponential Moving Average (`EMA`) indicator configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmaConfig {
    #[serde(default = "default_ema_lines")]
    pub lines: Vec<MaLineConfig>,
}

impl Default for EmaConfig {
    fn default() -> Self {
        Self {
            lines: default_ema_lines(),
        }
    }
}

fn default_boll_period() -> usize {
    20
}

fn default_boll_std_dev_tenths() -> u16 {
    20
}

fn default_boll_upper_style() -> IndicatorLineStyle {
    IndicatorLineStyle::new("#8B5CF6", DEFAULT_INDICATOR_WIDTH_TENTHS)
}

fn default_boll_middle_style() -> IndicatorLineStyle {
    IndicatorLineStyle::new("#F59E0B", DEFAULT_INDICATOR_WIDTH_TENTHS)
}

fn default_boll_lower_style() -> IndicatorLineStyle {
    IndicatorLineStyle::new("#8B5CF6", DEFAULT_INDICATOR_WIDTH_TENTHS)
}

/// Bollinger Bands (`BOLL`) indicator configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BollConfig {
    #[serde(default = "default_boll_period")]
    pub period: usize,
    #[serde(default = "default_boll_std_dev_tenths")]
    pub std_dev_tenths: u16,
    #[serde(default = "default_boll_upper_style")]
    pub upper: IndicatorLineStyle,
    #[serde(default = "default_boll_middle_style")]
    pub middle: IndicatorLineStyle,
    #[serde(default = "default_boll_lower_style")]
    pub lower: IndicatorLineStyle,
}

impl Default for BollConfig {
    fn default() -> Self {
        Self {
            period: default_boll_period(),
            std_dev_tenths: default_boll_std_dev_tenths(),
            upper: default_boll_upper_style(),
            middle: default_boll_middle_style(),
            lower: default_boll_lower_style(),
        }
    }
}

impl BollConfig {
    pub fn clamped_period(&self) -> usize {
        self.period.clamp(2, 500)
    }

    pub fn std_dev(&self) -> f64 {
        f64::from(self.std_dev_tenths.clamp(5, 50)) / 10.0
    }
}

fn default_macd_fast_period() -> usize {
    12
}

fn default_macd_slow_period() -> usize {
    26
}

fn default_macd_signal_period() -> usize {
    9
}

fn default_macd_dif_style() -> IndicatorLineStyle {
    IndicatorLineStyle::new("#3B82F6", DEFAULT_INDICATOR_WIDTH_TENTHS)
}

fn default_macd_dea_style() -> IndicatorLineStyle {
    IndicatorLineStyle::new("#F59E0B", DEFAULT_INDICATOR_WIDTH_TENTHS)
}

fn default_macd_hist_style() -> IndicatorLineStyle {
    IndicatorLineStyle::new("#10B981", DEFAULT_INDICATOR_WIDTH_TENTHS)
}

/// MACD sub-pane indicator configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacdConfig {
    #[serde(default = "default_macd_fast_period")]
    pub fast_period: usize,
    #[serde(default = "default_macd_slow_period")]
    pub slow_period: usize,
    #[serde(default = "default_macd_signal_period")]
    pub signal_period: usize,
    #[serde(default = "default_macd_dif_style")]
    pub dif: IndicatorLineStyle,
    #[serde(default = "default_macd_dea_style")]
    pub dea: IndicatorLineStyle,
    #[serde(default = "default_macd_hist_style")]
    pub hist: IndicatorLineStyle,
}

impl Default for MacdConfig {
    fn default() -> Self {
        Self {
            fast_period: default_macd_fast_period(),
            slow_period: default_macd_slow_period(),
            signal_period: default_macd_signal_period(),
            dif: default_macd_dif_style(),
            dea: default_macd_dea_style(),
            hist: default_macd_hist_style(),
        }
    }
}

impl MacdConfig {
    pub fn clamped_periods(&self) -> (usize, usize, usize) {
        (
            self.fast_period.clamp(1, 500),
            self.slow_period.clamp(1, 500),
            self.signal_period.clamp(1, 500),
        )
    }
}

fn default_rsi_period() -> usize {
    14
}

fn default_rsi_overbought() -> u8 {
    70
}

fn default_rsi_oversold() -> u8 {
    30
}

fn default_rsi_line_style() -> IndicatorLineStyle {
    IndicatorLineStyle::new("#8B5CF6", DEFAULT_INDICATOR_WIDTH_TENTHS)
}

/// Relative Strength Index (`RSI`) sub-pane indicator configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RsiConfig {
    #[serde(default = "default_rsi_period")]
    pub period: usize,
    #[serde(default = "default_rsi_overbought")]
    pub overbought: u8,
    #[serde(default = "default_rsi_oversold")]
    pub oversold: u8,
    #[serde(default = "default_rsi_line_style")]
    pub line: IndicatorLineStyle,
}

impl Default for RsiConfig {
    fn default() -> Self {
        Self {
            period: default_rsi_period(),
            overbought: default_rsi_overbought(),
            oversold: default_rsi_oversold(),
            line: default_rsi_line_style(),
        }
    }
}

impl RsiConfig {
    pub fn clamped_period(&self) -> usize {
        self.period.clamp(2, 500)
    }

    /// Return clamped `(oversold, overbought)` thresholds satisfying `1 <= oversold < overbought <= 99`.
    pub fn clamped_bounds(&self) -> (u8, u8) {
        let oversold = self.oversold.clamp(1, 98);
        let overbought = self.overbought.clamp(oversold + 1, 99);
        (oversold, overbought)
    }
}

/// Aggregated customizable indicator parameters, colors, and widths persisted in `layout.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartIndicatorsConfig {
    #[serde(default)]
    pub ma: MaConfig,
    #[serde(default)]
    pub ema: EmaConfig,
    #[serde(default)]
    pub boll: BollConfig,
    #[serde(default)]
    pub macd: MacdConfig,
    #[serde(default)]
    pub rsi: RsiConfig,
}

/// Persisted display preferences for the K-line candlestick chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    #[serde(default)]
    pub indicators: ChartIndicatorsConfig,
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
            indicators: ChartIndicatorsConfig::default(),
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

    #[test]
    fn indicator_configs_normalize_hex_default_on_legacy_json_and_roundtrip() {
        assert_eq!(normalize_hex_color("#f0a"), Some("#FF00AA".into()));
        assert_eq!(normalize_hex_color("0ea5e9"), Some("#0EA5E9".into()));
        assert_eq!(normalize_hex_color("  #3b82f6  "), Some("#3B82F6".into()));
        assert_eq!(normalize_hex_color("abc"), Some("#AABBCC".into()));
        for invalid in ["", "#", "#12", "#12345", "#1234567", "#GGGGGG", "##3B82F6"] {
            assert_eq!(
                normalize_hex_color(invalid),
                None,
                "expected reject for '{invalid}'"
            );
        }
        assert_eq!(parse_hex_color_rgb("#0EA5E9"), Some((0x0E, 0xA5, 0xE9)));
        assert_eq!(parse_hex_color_rgb("f0a"), Some((0xFF, 0x00, 0xAA)));
        for swatch in INDICATOR_COLOR_PALETTE {
            assert_eq!(normalize_hex_color(swatch).as_deref(), Some(swatch));
        }

        let tmp = temp_dir("indicators_compat");
        let path = layout_config_path(&tmp);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            serde_json::to_vec_pretty(&json!({
                "version": LAYOUT_SCHEMA_VERSION,
                "chart_display": {
                    "candle_colors": "green_up_red_down",
                    "show_grid": true,
                    "show_volume": true,
                    "show_ma": true
                }
            }))
            .unwrap(),
        )
        .unwrap();

        let (loaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(
            loaded.chart_display.indicators,
            ChartIndicatorsConfig::default()
        );
        assert_eq!(loaded.chart_display.indicators.ma.lines.len(), 3);
        assert_eq!(loaded.chart_display.indicators.ma.lines[0].period, 7);
        assert_eq!(loaded.chart_display.indicators.ma.lines[0].color, "#F59E0B");
        assert_eq!(loaded.chart_display.indicators.ema.lines.len(), 2);
        assert_eq!(loaded.chart_display.indicators.ema.lines[0].period, 12);
        assert_eq!(loaded.chart_display.indicators.boll.period, 20);
        assert!((loaded.chart_display.indicators.boll.std_dev() - 2.0).abs() < 1e-9);
        assert_eq!(
            loaded.chart_display.indicators.macd.clamped_periods(),
            (12, 26, 9)
        );
        assert_eq!(loaded.chart_display.indicators.rsi.period, 14);
        assert_eq!(
            loaded.chart_display.indicators.rsi.clamped_bounds(),
            (30, 70)
        );

        // Mutate indicator configs and verify lossless JSON roundtrip.
        let updated = update_layout_config(&tmp, |cfg| {
            let ind = &mut cfg.chart_display.indicators;
            ind.ma.lines.push(MaLineConfig::new(200, "#06b6d4", 20));
            ind.ma.lines[1].enabled = false;
            ind.ema.lines[0].period = 9;
            ind.ema.lines[0].width_tenths = 15;
            ind.boll.period = 21;
            ind.boll.std_dev_tenths = 25;
            ind.boll.upper = IndicatorLineStyle::new("#ef4444", 20);
            ind.macd.fast_period = 8;
            ind.macd.slow_period = 21;
            ind.macd.signal_period = 5;
            ind.macd.dif.width_tenths = 30;
            ind.rsi.period = 6;
            ind.rsi.overbought = 80;
            ind.rsi.oversold = 20;
            ind.rsi.line.color = "#0EA5E9".into();
        })
        .unwrap();

        let (reloaded, fb) = load_or_default_layout(&tmp);
        assert!(fb.is_none());
        assert_eq!(reloaded, updated);
        let ind = &reloaded.chart_display.indicators;
        assert_eq!(ind.ma.lines.len(), 4);
        assert_eq!(ind.ma.lines[3].period, 200);
        assert_eq!(ind.ma.lines[3].color, "#06B6D4");
        assert!((ind.ma.lines[3].width_px() - 2.0).abs() < 1e-6);
        assert!(!ind.ma.lines[1].enabled);
        assert!((ind.ema.lines[0].width_px() - 1.5).abs() < 1e-6);
        assert!((ind.boll.std_dev() - 2.5).abs() < 1e-9);
        assert_eq!(ind.boll.upper.color, "#EF4444");
        assert_eq!(ind.macd.clamped_periods(), (8, 21, 5));
        assert!((ind.macd.dif.width_px() - 3.0).abs() < 1e-6);
        assert_eq!(ind.rsi.clamped_period(), 6);
        assert_eq!(ind.rsi.clamped_bounds(), (20, 80));

        // Verify clamping helpers handle extreme values gracefully.
        let extreme_ma = MaLineConfig {
            period: 9999,
            enabled: true,
            color: "invalid".into(),
            width_tenths: 0,
        };
        assert_eq!(extreme_ma.clamped_period(), MaLineConfig::MAX_PERIOD);
        assert!((extreme_ma.width_px() - 0.5).abs() < 1e-6);
        assert_eq!(extreme_ma.normalized_color("#F59E0B"), "#F59E0B");

        let inverted_rsi = RsiConfig {
            period: 1,
            overbought: 25,
            oversold: 60,
            line: IndicatorLineStyle::default(),
        };
        assert_eq!(inverted_rsi.clamped_period(), 2);
        assert_eq!(inverted_rsi.clamped_bounds(), (60, 61));

        fs::remove_dir_all(&tmp).unwrap();
    }
}
