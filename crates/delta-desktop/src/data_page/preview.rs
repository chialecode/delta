//! Detail Inspector for the selected local dataset: metadata chips, one-click incremental update,
//! and a real OHLCV candle preview table (`最新 50 条` / `最早 50 条`) read from `candles.csv`.

use delta_app::market_data::{Candle, MarketDataStore};
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, scroll_area, theme, theme::semantic, BadgeVariant, ButtonVariant,
    PressEvent as UiPressEvent, ScrollAreaOrientation, Size as UiSize,
};

use crate::data_page::datasets::format_short_utc_timestamp;
use crate::data_page::filters::market_type_label;
use crate::data_page::DataPageUi;
use crate::icons::{icon_candlestick, icon_refresh};
use crate::settings::CandleColorScheme;
use crate::state::{
    format_bytes, format_count_with_commas, format_price, format_utc_timestamp, format_volume,
    sanitize_ui_error, WorkspaceState,
};

/// Maximum candle rows rendered in the preview table.
pub const PREVIEW_ROW_LIMIT: usize = 50;

/// Which end of the dataset the preview table shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviewSlice {
    /// Newest bars first (default, so freshly downloaded bars are visible immediately).
    #[default]
    Latest,
    /// Oldest bars first (to verify the start boundary).
    Earliest,
}

/// One preview table row: a stored candle plus its change versus the previous stored close.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewRow {
    pub candle: Candle,
    pub change_pct: Option<f64>,
}

/// Pre-sliced preview data for the inspected dataset (kept small so toggles never re-read disk).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PreviewData {
    pub total: usize,
    pub high: Option<f64>,
    pub low: Option<f64>,
    /// Newest first.
    pub latest: Vec<PreviewRow>,
    /// Oldest first.
    pub earliest: Vec<PreviewRow>,
    pub error: Option<String>,
}

/// Period high / low across all candles (`None` when empty).
pub fn period_high_low(candles: &[Candle]) -> Option<(f64, f64)> {
    let first = candles.first()?;
    Some(candles.iter().fold((first.high, first.low), |(h, l), c| {
        (h.max(c.high), l.min(c.low))
    }))
}

/// Build preview slices from ascending candles; `change_pct` compares with the previous close.
pub fn build_preview_data(candles: &[Candle], limit: usize) -> PreviewData {
    let row = |idx: usize| {
        let candle = candles[idx];
        let change_pct = idx
            .checked_sub(1)
            .map(|p| candles[p].close)
            .filter(|prev| *prev > 0.0)
            .map(|prev| (candle.close - prev) / prev * 100.0);
        PreviewRow { candle, change_pct }
    };
    let n = candles.len();
    let (high, low) = period_high_low(candles).unzip();
    PreviewData {
        total: n,
        high,
        low,
        latest: (n.saturating_sub(limit)..n).rev().map(row).collect(),
        earliest: (0..n.min(limit)).map(row).collect(),
        error: None,
    }
}

/// Format a percentage change with explicit sign (`+1.23%`, `-0.50%`); missing values show `-`.
pub fn format_change_pct(value: Option<f64>) -> String {
    match value {
        Some(v) if v.is_finite() => format!("{v:+.2}%"),
        _ => "-".to_string(),
    }
}

/// Rising / falling colors for the user's candle color convention.
pub fn trend_color(
    scheme: CandleColorScheme,
    change: Option<f64>,
    neutral: AdaptiveColor,
) -> AdaptiveColor {
    let green: AdaptiveColor = rgb(0x16A34A).into();
    let red: AdaptiveColor = rgb(0xEF4444).into();
    let (up, down) = match scheme {
        CandleColorScheme::GreenUpRedDown => (green, red),
        CandleColorScheme::RedUpGreenDown => (red, green),
    };
    match change {
        Some(v) if v > 0.0 => up,
        Some(v) if v < 0.0 => down,
        _ => neutral,
    }
}

const COLS: [(&str, f32); 8] = [
    ("时间 (UTC)", 120.0),
    ("开盘", 84.0),
    ("最高", 84.0),
    ("最低", 84.0),
    ("收盘", 84.0),
    ("涨跌幅", 68.0),
    ("成交量", 72.0),
    ("成交额", 80.0),
];

/// Render the lower Detail section (`test_id("data-preview-panel")`).
pub fn render_preview_panel(workspace: WorkspaceState, ui: DataPageUi) -> impl IntoElement {
    let t = theme();
    let slice = signal(PreviewSlice::Latest);
    let preview = computed(move || {
        let key = ui.inspected.get()?;
        let _rev = workspace.datasets_revision.get();
        let dir = workspace.data_dir.with(|d| d.clone())?;
        Some(
            match MarketDataStore::new(dir).load_candles(&key, None, None) {
                Ok(candles) => build_preview_data(&candles, PREVIEW_ROW_LIMIT),
                Err(err) => PreviewData {
                    error: Some(sanitize_ui_error(&err.to_string())),
                    ..PreviewData::default()
                },
            },
        )
    });

    view()
        .test_id("data-preview-panel")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(180.0))
        .w_full()
        .min_w(px(0.0))
        .border_t(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(dynamic(move || {
            let Some(key) = ui.inspected.get() else {
                return view()
                    .test_id("data-preview-empty")
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .p(px(24.0))
                    .child(
                        text("在上方选择一个本地数据集以查看详细元信息与 K 线明细")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .into_element();
            };
            let summary = workspace
                .datasets
                .get()
                .into_iter()
                .find(|ds| ds.key == key);
            let data = preview.get().unwrap_or_default();
            let scheme = workspace.chart_display.get().candle_colors;
            let muted = t.color(semantic::MUTED_FOREGROUND);
            let (latest_close, change, size, endpoint) = match &summary {
                Some(s) => (
                    s.latest_close,
                    s.change_pct,
                    format_bytes(s.file_size_bytes),
                    s.source_endpoint.clone(),
                ),
                None => (None, None, "-".to_string(), String::new()),
            };
            let coverage = match (data.earliest.first(), data.latest.first()) {
                (Some(a), Some(b)) => format!(
                    "{} ~ {}",
                    format_short_utc_timestamp(a.candle.open_time_ms),
                    format_utc_timestamp(b.candle.open_time_ms)
                ),
                _ => "-".to_string(),
            };
            let key_update = key.clone();
            let key_open = key.clone();

            let header = view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    text(key.symbol.clone())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    badge()
                        .variant(BadgeVariant::Outline)
                        .child(market_type_label(key.market_type)),
                )
                .child(
                    badge()
                        .variant(BadgeVariant::Secondary)
                        .child(key.timeframe.display_label()),
                )
                .child(
                    text(format!("{} · {endpoint}", key.exchange.display_name()))
                        .text_xs()
                        .text_color(muted),
                )
                .child(view().flex_1())
                .child(
                    button()
                        .test_id("data-preview-update-btn")
                        .variant(ButtonVariant::Default)
                        .size(UiSize::Xs)
                        .disabled(move || workspace.is_downloading.get())
                        .on_press(move |_e: &UiPressEvent| {
                            let result = workspace.start_incremental_update(key_update.clone());
                            ui.action_error.set(result.err());
                        })
                        .child(icon_label(icon_refresh(12.0), "增量更新最新 K 线")),
                )
                .child(
                    button()
                        .test_id("data-preview-open-chart-btn")
                        .variant(ButtonVariant::Outline)
                        .size(UiSize::Xs)
                        .on_press(move |_e: &UiPressEvent| {
                            workspace.open_dataset_in_chart(key_open.clone());
                        })
                        .child(icon_label(icon_candlestick(12.0), "在图表中打开")),
                );

            let price_color = trend_color(scheme, change, t.color(semantic::FOREGROUND));
            let stats = view()
                .test_id("data-preview-stats")
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(6.0))
                .child(stat_chip("起止时间", coverage, None))
                .child(stat_chip(
                    "总根数",
                    format_count_with_commas(data.total),
                    None,
                ))
                .child(stat_chip(
                    "区间最高",
                    data.high.map_or("-".into(), format_price),
                    None,
                ))
                .child(stat_chip(
                    "区间最低",
                    data.low.map_or("-".into(), format_price),
                    None,
                ))
                .child(stat_chip(
                    "最新收盘",
                    format!(
                        "{} ({})",
                        latest_close.map_or("-".into(), format_price),
                        format_change_pct(change)
                    ),
                    Some(price_color),
                ))
                .child(stat_chip("文件大小", size, None));

            let toggles = view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(slice_button(
                    slice,
                    PreviewSlice::Latest,
                    "data-preview-latest-btn",
                    "最新 50 条",
                ))
                .child(slice_button(
                    slice,
                    PreviewSlice::Earliest,
                    "data-preview-earliest-btn",
                    "最早 50 条",
                ))
                .child(
                    text(move || match slice.get() {
                        PreviewSlice::Latest => "按时间倒序（最新在前）",
                        PreviewSlice::Earliest => "按时间正序（最早在前）",
                    })
                    .text_xs()
                    .text_color(muted),
                );

            let mut body = view()
                .flex()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(8.0))
                .px(px(16.0))
                .py(px(10.0))
                .child(header)
                .child(stats)
                .child(when(
                    move || ui.action_error.get().is_some(),
                    move || {
                        view().test_id("data-preview-action-error").child(
                            text(move || ui.action_error.get().unwrap_or_default())
                                .text_xs()
                                .text_color(move || t.color(semantic::DESTRUCTIVE)),
                        )
                    },
                ))
                .child(toggles);
            body = match data.error {
                Some(err) => body.child(
                    view().test_id("data-preview-error").child(
                        text(format!("读取 K 线明细失败：{err}"))
                            .text_xs()
                            .text_color(move || t.color(semantic::DESTRUCTIVE)),
                    ),
                ),
                None => body.child(render_table(slice, data, scheme)),
            };
            body.into_element()
        }))
}

fn icon_label(icon: impl IntoElement, label: &'static str) -> impl IntoElement {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .child(icon)
        .child(text(label))
}

fn stat_chip(label: &'static str, value: String, color: Option<AdaptiveColor>) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(8.0))
        .py(px(4.0))
        .rounded(px(6.0))
        .bg(move || t.color(semantic::MUTED))
        .child(
            text(label)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            text(value)
                .text_xs()
                .tabular_nums()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || color.unwrap_or_else(|| t.color(semantic::FOREGROUND))),
        )
}

fn slice_button(
    slice: Signal<PreviewSlice>,
    value: PreviewSlice,
    tid: &'static str,
    label: &'static str,
) -> impl IntoElement {
    button()
        .test_id(tid)
        .size(UiSize::Xs)
        .variant(move || {
            if slice.get() == value {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            }
        })
        .selected(move || slice.get() == value)
        .on_press(move |_e: &UiPressEvent| slice.set(value))
        .child(label)
}

fn render_table(
    slice: Signal<PreviewSlice>,
    data: PreviewData,
    scheme: CandleColorScheme,
) -> impl IntoElement {
    let t = theme();
    let mut header = view()
        .flex()
        .flex_row()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(6.0))
        .bg(move || t.color(semantic::MUTED));
    for (label, w) in COLS {
        header = header.child(
            view().w(px(w)).flex_shrink_0().child(
                text(label)
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        );
    }
    let rows = dynamic(move || {
        let list = match slice.get() {
            PreviewSlice::Latest => &data.latest,
            PreviewSlice::Earliest => &data.earliest,
        };
        let mut col = view().flex().flex_col();
        if list.is_empty() {
            col = col.child(
                view().p(px(12.0)).child(
                    text("该数据集暂无可预览的 K 线")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                ),
            );
        }
        for row in list {
            let c = row.candle;
            let fg = t.color(semantic::FOREGROUND);
            let color = trend_color(scheme, row.change_pct, fg);
            let cells = [
                (format_short_utc_timestamp(c.open_time_ms), fg),
                (format_price(c.open), fg),
                (format_price(c.high), fg),
                (format_price(c.low), fg),
                (format_price(c.close), color),
                (format_change_pct(row.change_pct), color),
                (format_volume(c.volume), fg),
                (format_volume(c.quote_volume), fg),
            ];
            let mut line = view()
                .test_id(&format!("data-preview-row-{}", c.open_time_ms))
                .flex()
                .flex_row()
                .gap(px(8.0))
                .px(px(10.0))
                .py(px(4.0))
                .border_b(px(1.0))
                .border_color(move || t.color(semantic::BORDER));
            for ((value, color), (_, w)) in cells.into_iter().zip(COLS) {
                line = line.child(
                    view()
                        .w(px(w))
                        .flex_shrink_0()
                        .child(text(value).text_xs().tabular_nums().text_color(color)),
                );
            }
            col = col.child(line);
        }
        col.into_element()
    });
    scroll_area()
        .test_id("data-preview-table")
        .orientation(ScrollAreaOrientation::Both)
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            view()
                .flex()
                .flex_col()
                .min_w(px(760.0))
                .child(header)
                .child(rows),
        )
}
