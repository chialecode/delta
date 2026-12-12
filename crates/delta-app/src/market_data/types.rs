//! Core types, timeframe math, validation, and errors for DELTA's market-data service.

use chrono::{DateTime, Datelike, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

use crate::error::ErrorEnvelope;

const MS_PER_MINUTE: i64 = 60_000;
const MS_PER_HOUR: i64 = 60 * MS_PER_MINUTE;
const MS_PER_DAY: i64 = 24 * MS_PER_HOUR;
const MS_PER_WEEK: i64 = 7 * MS_PER_DAY;
/// Unix epoch (`1970-01-01T00:00:00Z`) fell on a Thursday (`num_days_from_monday() == 3`).
/// Shifting by +3 days aligns Monday 00:00:00 UTC to multiples of `MS_PER_WEEK`.
const MONDAY_EPOCH_SHIFT_MS: i64 = 3 * MS_PER_DAY;

const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MarketDataError {
    #[error("invalid symbol '{0}'")]
    InvalidSymbol(String),
    #[error("invalid time range: {0}")]
    InvalidRange(String),
    #[error("invalid exchange base URL: {0}")]
    InvalidBaseUrl(String),
    #[error("channel data isolation blocked market data access: {0}")]
    ChannelIsolation(String),
    #[error("unsafe symlink or reparse point rejected: {0}")]
    UnsafeLink(String),
    #[error("{exchange} rate limit exceeded: {detail}")]
    RateLimited { exchange: String, detail: String },
    #[error("HTTP error ({status:?}): {message}")]
    Http {
        status: Option<u16>,
        message: String,
        retryable: bool,
    },
    #[error("exchange API error ({code}): {message}")]
    ExchangeApi {
        code: String,
        message: String,
        retryable: bool,
    },
    #[error("failed to parse market data: {0}")]
    Parse(String),
    #[error("pagination stalled: {0}")]
    PaginationStalled(String),
    #[error("download cancelled")]
    Cancelled,
    #[error("market data storage I/O error: {0}")]
    Io(String),
    #[error("no candles available for {0}")]
    EmptyDataset(String),
    #[error("{0}")]
    InvalidInput(String),
}

impl MarketDataError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidSymbol(_) => "MARKET_DATA_INVALID_SYMBOL",
            Self::InvalidRange(_) => "MARKET_DATA_INVALID_RANGE",
            Self::InvalidBaseUrl(_) => "MARKET_DATA_INVALID_URL",
            Self::ChannelIsolation(_) => "MARKET_DATA_CHANNEL_ISOLATION",
            Self::UnsafeLink(_) => "MARKET_DATA_UNSAFE_LINK",
            Self::RateLimited { .. } => "MARKET_DATA_RATE_LIMITED",
            Self::Http { .. } => "MARKET_DATA_HTTP",
            Self::ExchangeApi { .. } => "MARKET_DATA_EXCHANGE_API",
            Self::Parse(_) => "MARKET_DATA_PARSE",
            Self::PaginationStalled(_) => "MARKET_DATA_PAGINATION_STALLED",
            Self::Cancelled => "MARKET_DATA_CANCELLED",
            Self::Io(_) => "MARKET_DATA_IO",
            Self::EmptyDataset(_) => "MARKET_DATA_EMPTY",
            Self::InvalidInput(_) => "MARKET_DATA_INVALID_INPUT",
        }
    }

    pub fn is_retryable(&self) -> bool {
        match self {
            Self::RateLimited { .. } | Self::PaginationStalled(_) | Self::Cancelled => true,
            Self::Http { retryable, .. } | Self::ExchangeApi { retryable, .. } => *retryable,
            Self::InvalidSymbol(_)
            | Self::InvalidRange(_)
            | Self::InvalidBaseUrl(_)
            | Self::ChannelIsolation(_)
            | Self::UnsafeLink(_)
            | Self::Parse(_)
            | Self::Io(_)
            | Self::EmptyDataset(_)
            | Self::InvalidInput(_) => false,
        }
    }

    pub fn to_error_envelope(&self) -> ErrorEnvelope {
        ErrorEnvelope::new(self.code(), self.to_string(), self.is_retryable())
    }
}

impl From<MarketDataError> for ErrorEnvelope {
    fn from(value: MarketDataError) -> Self {
        value.to_error_envelope()
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum ExchangeId {
    #[default]
    Okx,
}

impl ExchangeId {
    pub const ALL: [ExchangeId; 1] = [ExchangeId::Okx];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Okx => "okx",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Okx => "OKX",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "okx" => Some(Self::Okx),
            _ => None,
        }
    }
}

impl fmt::Display for ExchangeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MarketType {
    #[default]
    Spot,
    Swap,
}

impl MarketType {
    pub const ALL: [MarketType; 2] = [MarketType::Spot, MarketType::Swap];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Spot => "spot",
            Self::Swap => "swap",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Spot => "Spot",
            Self::Swap => "Swap",
        }
    }

    pub const fn okx_inst_type(self) -> &'static str {
        match self {
            Self::Spot => "SPOT",
            Self::Swap => "SWAP",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "spot" => Some(Self::Spot),
            "swap" | "perp" | "perpetual" => Some(Self::Swap),
            _ => None,
        }
    }
}

impl fmt::Display for MarketType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum Timeframe {
    #[serde(rename = "1m")]
    M1,
    #[serde(rename = "5m")]
    M5,
    #[default]
    #[serde(rename = "15m")]
    M15,
    #[serde(rename = "30m")]
    M30,
    #[serde(rename = "1h")]
    H1,
    #[serde(rename = "4h")]
    H4,
    #[serde(rename = "1d")]
    D1,
    #[serde(rename = "1w")]
    W1,
}

impl Timeframe {
    pub const ALL: [Timeframe; 8] = [
        Self::M1,
        Self::M5,
        Self::M15,
        Self::M30,
        Self::H1,
        Self::H4,
        Self::D1,
        Self::W1,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::M1 => "1m",
            Self::M5 => "5m",
            Self::M15 => "15m",
            Self::M30 => "30m",
            Self::H1 => "1h",
            Self::H4 => "4h",
            Self::D1 => "1d",
            Self::W1 => "1w",
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::M1 => "1m",
            Self::M5 => "5m",
            Self::M15 => "15m",
            Self::M30 => "30m",
            Self::H1 => "1H",
            Self::H4 => "4H",
            Self::D1 => "1D",
            Self::W1 => "1W",
        }
    }

    /// OKX v5 `bar` query parameter. Daily and weekly bars MUST use the UTC variants
    /// (`1Dutc`, `1Wutc`) because plain `1D`/`1W` on OKX open on UTC+8 boundaries.
    pub const fn okx_bar(self) -> &'static str {
        match self {
            Self::M1 => "1m",
            Self::M5 => "5m",
            Self::M15 => "15m",
            Self::M30 => "30m",
            Self::H1 => "1H",
            Self::H4 => "4H",
            Self::D1 => "1Dutc",
            Self::W1 => "1Wutc",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "1m" => Some(Self::M1),
            "5m" => Some(Self::M5),
            "15m" => Some(Self::M15),
            "30m" => Some(Self::M30),
            "1h" | "60m" => Some(Self::H1),
            "4h" | "240m" => Some(Self::H4),
            "1d" | "1dutc" | "d" | "day" => Some(Self::D1),
            "1w" | "1wutc" | "w" | "week" => Some(Self::W1),
            _ => None,
        }
    }

    pub const fn millis(self) -> i64 {
        match self {
            Self::M1 => MS_PER_MINUTE,
            Self::M5 => 5 * MS_PER_MINUTE,
            Self::M15 => 15 * MS_PER_MINUTE,
            Self::M30 => 30 * MS_PER_MINUTE,
            Self::H1 => MS_PER_HOUR,
            Self::H4 => 4 * MS_PER_HOUR,
            Self::D1 => MS_PER_DAY,
            Self::W1 => MS_PER_WEEK,
        }
    }

    /// Floor a UTC epoch timestamp (ms) onto this timeframe's grid.
    /// Weekly bars (`W1`) align to Monday 00:00:00 UTC.
    pub const fn floor_ms(self, ts_ms: i64) -> i64 {
        match self {
            Self::W1 => {
                let shifted = ts_ms.saturating_add(MONDAY_EPOCH_SHIFT_MS);
                shifted
                    .div_euclid(MS_PER_WEEK)
                    .saturating_mul(MS_PER_WEEK)
                    .saturating_sub(MONDAY_EPOCH_SHIFT_MS)
            }
            _ => {
                let step = self.millis();
                ts_ms.div_euclid(step).saturating_mul(step)
            }
        }
    }

    /// Returns `true` when `ts_ms` sits exactly on this timeframe's UTC open boundary.
    pub fn is_aligned(self, ts_ms: i64) -> bool {
        if self.floor_ms(ts_ms) != ts_ms {
            return false;
        }
        if matches!(self, Self::W1) {
            return Utc
                .timestamp_millis_opt(ts_ms)
                .single()
                .is_some_and(|dt: DateTime<Utc>| {
                    dt.weekday() == chrono::Weekday::Mon
                        && dt.hour() == 0
                        && dt.minute() == 0
                        && dt.second() == 0
                        && dt.nanosecond() == 0
                });
        }
        true
    }
}

impl fmt::Display for Timeframe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DateRangePreset {
    Days7,
    Days30,
    Days90,
    Custom { start_ms: i64, end_ms: i64 },
}

impl DateRangePreset {
    pub fn parse_preset(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "7d" | "7" | "1w" => Some(Self::Days7),
            "30d" | "30" | "1m" | "1mo" => Some(Self::Days30),
            "90d" | "90" | "3m" | "3mo" => Some(Self::Days90),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Days7 => "7D",
            Self::Days30 => "1M",
            Self::Days90 => "3M",
            Self::Custom { .. } => "Custom",
        }
    }

    /// Resolve this preset into a half-open UTC range `[start_ms, end_ms)`.
    pub fn resolve_utc(self, now_ms: i64) -> Result<(i64, i64), MarketDataError> {
        let (start_ms, end_ms) = match self {
            Self::Days7 => (now_ms.saturating_sub(7 * MS_PER_DAY), now_ms),
            Self::Days30 => (now_ms.saturating_sub(30 * MS_PER_DAY), now_ms),
            Self::Days90 => (now_ms.saturating_sub(90 * MS_PER_DAY), now_ms),
            Self::Custom { start_ms, end_ms } => (start_ms, end_ms),
        };
        validate_time_range(start_ms, end_ms)?;
        Ok((start_ms, end_ms))
    }
}

pub fn validate_time_range(start_ms: i64, end_ms: i64) -> Result<(), MarketDataError> {
    if start_ms <= 0 || end_ms <= 0 {
        return Err(MarketDataError::InvalidRange(
            "timestamps must be positive UTC milliseconds".into(),
        ));
    }
    if start_ms >= end_ms {
        return Err(MarketDataError::InvalidRange(format!(
            "start_ms ({start_ms}) must be strictly before end_ms ({end_ms})"
        )));
    }
    Ok(())
}

/// Normalize and strictly validate an exchange instrument symbol (e.g., `BTC-USDT`,
/// `BTC-USDT-SWAP`) so it is safe both for HTTP query params and Windows path segments.
pub fn normalize_and_validate_symbol(raw: &str) -> Result<String, MarketDataError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(MarketDataError::InvalidSymbol("symbol is empty".into()));
    }
    let upper = trimmed.to_ascii_uppercase();
    if !(3..=40).contains(&upper.len()) {
        return Err(MarketDataError::InvalidSymbol(format!(
            "symbol length must be 3..=40 characters: '{upper}'"
        )));
    }
    if upper.starts_with('-') || upper.ends_with('-') || upper.contains("--") {
        return Err(MarketDataError::InvalidSymbol(format!(
            "malformed hyphen placement in '{upper}'"
        )));
    }
    if !upper.contains('-') {
        return Err(MarketDataError::InvalidSymbol(format!(
            "symbol must use hyphen-separated instrument id (e.g. BTC-USDT): '{upper}'"
        )));
    }
    if !upper
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(MarketDataError::InvalidSymbol(format!(
            "symbol contains disallowed characters: '{upper}'"
        )));
    }
    if WINDOWS_RESERVED_NAMES.contains(&upper.as_str()) {
        return Err(MarketDataError::InvalidSymbol(format!(
            "reserved filename rejected: '{upper}'"
        )));
    }
    Ok(upper)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DatasetKey {
    pub exchange: ExchangeId,
    pub market_type: MarketType,
    pub symbol: String,
    pub timeframe: Timeframe,
}

impl DatasetKey {
    pub fn new(
        exchange: ExchangeId,
        market_type: MarketType,
        symbol: impl AsRef<str>,
        timeframe: Timeframe,
    ) -> Result<Self, MarketDataError> {
        let normalized = normalize_and_validate_symbol(symbol.as_ref())?;
        Ok(Self {
            exchange,
            market_type,
            symbol: normalized,
            timeframe,
        })
    }

    pub fn id(&self) -> String {
        format!(
            "{}:{}:{}:{}",
            self.exchange.as_str(),
            self.market_type.as_str(),
            self.symbol,
            self.timeframe.as_str()
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Candle {
    pub open_time_ms: i64,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub quote_volume: f64,
}

impl Candle {
    pub const fn close_time_ms(&self, timeframe: Timeframe) -> i64 {
        self.open_time_ms.saturating_add(timeframe.millis())
    }

    pub fn validate(&self) -> Result<(), MarketDataError> {
        if self.open_time_ms <= 0 {
            return Err(MarketDataError::Parse(format!(
                "candle open_time_ms must be positive: {}",
                self.open_time_ms
            )));
        }
        let values = [
            self.open,
            self.high,
            self.low,
            self.close,
            self.volume,
            self.quote_volume,
        ];
        if !values.iter().all(|v| v.is_finite()) {
            return Err(MarketDataError::Parse(
                "candle contains non-finite numeric value".into(),
            ));
        }
        if self.open <= 0.0 || self.high <= 0.0 || self.low <= 0.0 || self.close <= 0.0 {
            return Err(MarketDataError::Parse(
                "candle OHLC prices must be positive".into(),
            ));
        }
        if self.high < self.open.max(self.close) || self.low > self.open.min(self.close) {
            return Err(MarketDataError::Parse(
                "candle high/low bounds inconsistent with open/close".into(),
            ));
        }
        if self.volume < 0.0 || self.quote_volume < 0.0 {
            return Err(MarketDataError::Parse(
                "candle volumes cannot be negative".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentInfo {
    pub exchange: ExchangeId,
    pub market_type: MarketType,
    pub symbol: String,
    pub base_ccy: String,
    pub quote_ccy: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetSummary {
    pub key: DatasetKey,
    pub candle_count: usize,
    pub first_open_time_ms: i64,
    pub last_open_time_ms: i64,
    pub updated_at_ms: i64,
    pub file_size_bytes: u64,
    pub source_endpoint: String,
    #[serde(default)]
    pub latest_close: Option<f64>,
    #[serde(default)]
    pub prev_close: Option<f64>,
    #[serde(default)]
    pub change_pct: Option<f64>,
}

pub const DEFAULT_DRAWING_COLOR: &str = "#3B82F6";
pub const DEFAULT_DRAWING_LINE_WIDTH: f32 = 1.5;
pub const DEFAULT_DRAWING_OPACITY_PCT: u8 = 100;
pub const MIN_DRAWING_OPACITY_PCT: u8 = 10;
pub const MAX_DRAWING_OPACITY_PCT: u8 = 100;

fn default_drawing_color() -> String {
    DEFAULT_DRAWING_COLOR.to_string()
}

fn default_drawing_line_width() -> f32 {
    DEFAULT_DRAWING_LINE_WIDTH
}

fn default_drawing_opacity() -> u8 {
    DEFAULT_DRAWING_OPACITY_PCT
}

fn is_valid_hex_color(raw: &str) -> bool {
    let Some(hex) = raw.strip_prefix('#') else {
        return false;
    };
    (hex.len() == 3 || hex.len() == 6) && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Stroke dash pattern for persisted chart drawings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawingLineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
    DashDot,
    DashDotDot,
}

impl DrawingLineStyle {
    pub const ALL: [DrawingLineStyle; 5] = [
        Self::Solid,
        Self::Dashed,
        Self::Dotted,
        Self::DashDot,
        Self::DashDotDot,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Dashed => "dashed",
            Self::Dotted => "dotted",
            Self::DashDot => "dash_dot",
            Self::DashDotDot => "dash_dot_dot",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Solid => "实线",
            Self::Dashed => "虚线",
            Self::Dotted => "点线",
            Self::DashDot => "点划线",
            Self::DashDotDot => "双点划线",
        }
    }
}

/// Visual appearance, lock state, and cross-timeframe sync settings for a [`ChartDrawing`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrawingStyle {
    #[serde(default = "default_drawing_color")]
    pub color: String,
    #[serde(default = "default_drawing_line_width")]
    pub line_width: f32,
    #[serde(default)]
    pub line_style: DrawingLineStyle,
    #[serde(default = "default_drawing_opacity")]
    pub opacity_pct: u8,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub sync_all_timeframes: bool,
}

impl Default for DrawingStyle {
    fn default() -> Self {
        Self {
            color: default_drawing_color(),
            line_width: default_drawing_line_width(),
            line_style: DrawingLineStyle::default(),
            opacity_pct: default_drawing_opacity(),
            locked: false,
            sync_all_timeframes: false,
        }
    }
}

impl DrawingStyle {
    /// Normalized alpha factor in `0.10..=1.00` derived from `opacity_pct`.
    pub fn opacity_alpha(&self) -> f32 {
        (f32::from(
            self.opacity_pct
                .clamp(MIN_DRAWING_OPACITY_PCT, MAX_DRAWING_OPACITY_PCT),
        ) / 100.0)
            .clamp(0.1, 1.0)
    }

    pub fn validate(&self) -> Result<(), MarketDataError> {
        if !is_valid_hex_color(&self.color) {
            return Err(MarketDataError::InvalidInput(format!(
                "drawing color must be #RGB or #RRGGBB hex: '{}'",
                self.color
            )));
        }
        if !self.line_width.is_finite() || !(0.5..=8.0).contains(&self.line_width) {
            return Err(MarketDataError::InvalidInput(format!(
                "drawing line_width must be finite and within 0.5..=8.0: {}",
                self.line_width
            )));
        }
        if !(MIN_DRAWING_OPACITY_PCT..=MAX_DRAWING_OPACITY_PCT).contains(&self.opacity_pct) {
            return Err(MarketDataError::InvalidInput(format!(
                "drawing opacity_pct must be within {MIN_DRAWING_OPACITY_PCT}..={MAX_DRAWING_OPACITY_PCT}: {}",
                self.opacity_pct
            )));
        }
        Ok(())
    }
}

/// User-drawn technical annotations persisted per dataset in `<dataset_dir>/drawings.json`
/// or shared across all timeframes of a symbol in `<symbol_dir>/synced_drawings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChartDrawing {
    HorizontalLine {
        id: String,
        price: f64,
        #[serde(default)]
        label: Option<String>,
        #[serde(default)]
        style: DrawingStyle,
    },
    TrendLine {
        id: String,
        start_time_ms: i64,
        start_price: f64,
        end_time_ms: i64,
        end_price: f64,
        #[serde(default)]
        style: DrawingStyle,
    },
    MeasureRange {
        id: String,
        start_time_ms: i64,
        start_price: f64,
        end_time_ms: i64,
        end_price: f64,
        #[serde(default)]
        style: DrawingStyle,
    },
}

impl ChartDrawing {
    pub fn id(&self) -> &str {
        match self {
            Self::HorizontalLine { id, .. }
            | Self::TrendLine { id, .. }
            | Self::MeasureRange { id, .. } => id.as_str(),
        }
    }

    pub fn style(&self) -> &DrawingStyle {
        match self {
            Self::HorizontalLine { style, .. }
            | Self::TrendLine { style, .. }
            | Self::MeasureRange { style, .. } => style,
        }
    }

    pub fn style_mut(&mut self) -> &mut DrawingStyle {
        match self {
            Self::HorizontalLine { style, .. }
            | Self::TrendLine { style, .. }
            | Self::MeasureRange { style, .. } => style,
        }
    }

    pub fn is_locked(&self) -> bool {
        self.style().locked
    }

    pub fn is_synced(&self) -> bool {
        self.style().sync_all_timeframes
    }

    pub fn validate(&self) -> Result<(), MarketDataError> {
        if self.id().trim().is_empty() {
            return Err(MarketDataError::InvalidInput(
                "drawing id must not be empty".into(),
            ));
        }
        self.style().validate()?;
        match self {
            Self::HorizontalLine { price, .. } => {
                if !price.is_finite() || *price <= 0.0 {
                    return Err(MarketDataError::InvalidInput(
                        "drawing price must be finite and positive".into(),
                    ));
                }
            }
            Self::TrendLine {
                start_time_ms,
                start_price,
                end_time_ms,
                end_price,
                ..
            }
            | Self::MeasureRange {
                start_time_ms,
                start_price,
                end_time_ms,
                end_price,
                ..
            } => {
                if *start_time_ms <= 0 || *end_time_ms <= 0 {
                    return Err(MarketDataError::InvalidInput(
                        "drawing timestamps must be positive UTC milliseconds".into(),
                    ));
                }
                if !start_price.is_finite()
                    || *start_price <= 0.0
                    || !end_price.is_finite()
                    || *end_price <= 0.0
                {
                    return Err(MarketDataError::InvalidInput(
                        "drawing prices must be finite and positive".into(),
                    ));
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KlineQuery {
    pub exchange: ExchangeId,
    pub market_type: MarketType,
    pub symbol: String,
    pub timeframe: Timeframe,
    /// Inclusive lower bound (UTC epoch ms).
    pub start_ms: i64,
    /// Exclusive upper bound (UTC epoch ms).
    pub end_ms: i64,
    #[serde(default)]
    pub include_unconfirmed: bool,
    #[serde(default)]
    pub base_url_override: Option<String>,
}

impl KlineQuery {
    pub fn for_preset(
        exchange: ExchangeId,
        market_type: MarketType,
        symbol: impl Into<String>,
        timeframe: Timeframe,
        preset: DateRangePreset,
        now_ms: i64,
    ) -> Result<Self, MarketDataError> {
        let symbol = normalize_and_validate_symbol(&symbol.into())?;
        let (start_ms, end_ms) = preset.resolve_utc(now_ms)?;
        Ok(Self {
            exchange,
            market_type,
            symbol,
            timeframe,
            start_ms,
            end_ms,
            include_unconfirmed: false,
            base_url_override: None,
        })
    }

    pub fn incremental_from(
        summary: &DatasetSummary,
        now_ms: i64,
        base_url_override: Option<String>,
    ) -> Result<Self, MarketDataError> {
        let symbol = normalize_and_validate_symbol(&summary.key.symbol)?;
        let step = summary.key.timeframe.millis();
        let overlap = step.saturating_mul(2);
        let start_ms = summary.last_open_time_ms.saturating_sub(overlap).max(0);
        let end_ms = now_ms.max(start_ms.saturating_add(step));
        validate_time_range(start_ms, end_ms)?;
        Ok(Self {
            exchange: summary.key.exchange,
            market_type: summary.key.market_type,
            symbol,
            timeframe: summary.key.timeframe,
            start_ms,
            end_ms,
            include_unconfirmed: false,
            base_url_override,
        })
    }

    pub fn validate(&self) -> Result<DatasetKey, MarketDataError> {
        let key = DatasetKey::new(
            self.exchange,
            self.market_type,
            &self.symbol,
            self.timeframe,
        )?;
        validate_time_range(self.start_ms, self.end_ms)?;
        Ok(key)
    }

    pub fn estimated_candle_count(&self) -> usize {
        let span = self.end_ms.saturating_sub(self.start_ms).max(0);
        let step = self.timeframe.millis().max(1);
        ((span + step - 1) / step).max(1) as usize
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DownloadState {
    Pending,
    Fetching,
    Persisting,
    Completed { summary: DatasetSummary },
    Cancelled,
    Failed { error: ErrorEnvelope },
}

impl DownloadState {
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Completed { .. } | Self::Cancelled | Self::Failed { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadProgress {
    pub key: DatasetKey,
    pub state: DownloadState,
    pub pages_fetched: usize,
    pub candles_fetched: usize,
    pub estimated_total_candles: usize,
    pub progress_ratio: f32,
    pub oldest_fetched_ms: Option<i64>,
    pub message: String,
}

impl DownloadProgress {
    pub fn initial(key: DatasetKey, estimated_total_candles: usize) -> Self {
        Self {
            key,
            state: DownloadState::Pending,
            pages_fetched: 0,
            candles_fetched: 0,
            estimated_total_candles,
            progress_ratio: 0.0,
            oldest_fetched_ms: None,
            message: "Waiting to start download".into(),
        }
    }
}
