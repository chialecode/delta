//! Top KPI & filter strip plus the Master list of local K-line datasets (clickable rows with
//! latest close / change and inline `增量` / `图表` / `删除` actions).

use chrono::{TimeZone, Utc};
use delta_app::market_data::{DatasetSummary, MarketDataStore, MarketType};
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, empty, empty_description, empty_header, empty_title, input, scroll_area, theme,
    theme::semantic, BadgeVariant, ButtonVariant, PressEvent as UiPressEvent,
    ScrollAreaOrientation, Size as UiSize,
};

use crate::data_page::filters::{format_count_with_commas, market_type_label, sanitize_ui_error};
use crate::data_page::preview::{format_change_pct, trend_color};
use crate::data_page::{compute_storage_breakdown, DataPageUi};
use crate::icons::{icon_candlestick, icon_database, icon_panel_left, icon_refresh, icon_trash};
use crate::state::{format_bytes, format_price, WorkspaceState};

/// Format a UTC epoch timestamp in milliseconds as compact `YYYY-MM-DD HH:MM`.
pub fn format_short_utc_timestamp(ms: i64) -> String {
    format_utc_with(ms, "%Y-%m-%d %H:%M")
}

fn format_utc_with(ms: i64, pattern: &str) -> String {
    match Utc.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format(pattern).to_string(),
        None => "-".to_string(),
    }
}

/// Format a dataset's time coverage as `YYYY-MM-DD HH:MM ~ YYYY-MM-DD HH:MM`.
pub fn format_coverage_range(first_ms: i64, last_ms: i64) -> String {
    format!(
        "{} ~ {}",
        format_short_utc_timestamp(first_ms),
        format_short_utc_timestamp(last_ms)
    )
}

/// Compact row coverage `MM-DD HH:MM ~ MM-DD HH:MM` (UTC).
pub fn format_compact_coverage(first_ms: i64, last_ms: i64) -> String {
    format!(
        "{} ~ {}",
        format_utc_with(first_ms, "%m-%d %H:%M"),
        format_utc_with(last_ms, "%m-%d %H:%M")
    )
}

/// Case-insensitive substring matcher for searching local datasets by symbol, timeframe, market
/// type, or exchange.
pub fn matches_dataset_search(summary: &DatasetSummary, query: &str) -> bool {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return true;
    }
    let key = &summary.key;
    key.symbol.to_ascii_lowercase().contains(&needle)
        || key.timeframe.as_str().contains(&needle)
        || key
            .timeframe
            .display_label()
            .to_ascii_lowercase()
            .contains(&needle)
        || key.market_type.as_str().contains(&needle)
        || market_type_label(key.market_type).contains(query.trim())
        || key.exchange.as_str().contains(&needle)
        || key
            .exchange
            .display_name()
            .to_ascii_lowercase()
            .contains(&needle)
}

/// Market filter pills of the KPI strip.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MarketFilter {
    #[default]
    All,
    Spot,
    Swap,
}

impl MarketFilter {
    pub const ALL: [MarketFilter; 3] = [Self::All, Self::Spot, Self::Swap];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Spot => "现货",
            Self::Swap => "永续",
        }
    }

    pub const fn test_id(self) -> &'static str {
        match self {
            Self::All => "data-filter-market-all",
            Self::Spot => "data-filter-market-spot",
            Self::Swap => "data-filter-market-swap",
        }
    }

    pub fn matches(self, market: MarketType) -> bool {
        match self {
            Self::All => true,
            Self::Spot => market == MarketType::Spot,
            Self::Swap => market == MarketType::Swap,
        }
    }
}

/// Apply the market filter and search query, preserving list order.
pub fn filter_datasets(
    datasets: &[DatasetSummary],
    query: &str,
    market: MarketFilter,
) -> Vec<DatasetSummary> {
    datasets
        .iter()
        .filter(|ds| market.matches(ds.key.market_type) && matches_dataset_search(ds, query))
        .cloned()
        .collect()
}

/// Render the top KPI & filter header (`test_id("data-kpi-strip")`).
pub fn render_kpi_strip(workspace: WorkspaceState, ui: DataPageUi) -> impl IntoElement {
    let t = theme();
    let stats = computed(move || compute_storage_breakdown(&workspace.datasets.get()));

    let mut pills = view().flex().flex_row().items_center().gap(px(2.0));
    for filter in MarketFilter::ALL {
        pills = pills.child(
            button()
                .test_id(filter.test_id())
                .size(UiSize::Xs)
                .variant(move || {
                    if ui.market_filter.get() == filter {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .selected(move || ui.market_filter.get() == filter)
                .on_press(move |_e: &UiPressEvent| ui.market_filter.set(filter))
                .child(filter.label()),
        );
    }

    view()
        .test_id("data-kpi-strip")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(16.0))
        .py(px(8.0))
        .flex_shrink_0()
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(8.0))
                .child(
                    button()
                        .test_id("data-toggle-config-btn")
                        .variant(ButtonVariant::Ghost)
                        .size(UiSize::Xs)
                        .selected(move || ui.config_open.get())
                        .accessibility_label(Some(SharedString::from("显示或隐藏下载配置")))
                        .on_press(move |_e: &UiPressEvent| ui.config_open.update(|v| *v = !*v))
                        .child(icon_panel_left(14.0)),
                )
                .child(
                    text("本地 K 线数据")
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(kpi_pill("data-kpi-datasets", "数据集数", move || {
                    format!("{} 个", stats.get().total_datasets)
                }))
                .child(kpi_pill("data-kpi-candles", "总 K 线根数", move || {
                    format_count_with_commas(stats.get().total_candles)
                }))
                .child(kpi_pill("data-kpi-size", "占用空间", move || {
                    format_bytes(stats.get().total_bytes)
                })),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .min_w(px(0.0))
                .gap(px(8.0))
                .child(
                    view().w(px(180.0)).child(
                        input()
                            .test_id("data-datasets-search")
                            .size(UiSize::Sm)
                            .value(move || Some(SharedString::from(ui.search.get())))
                            .placeholder(Some(SharedString::from("筛选标的或周期...")))
                            .accessibility_label(Some(SharedString::from("筛选本地数据集")))
                            .on_change(move |val: &String| ui.search.set(val.clone())),
                    ),
                )
                .child(pills)
                .child(
                    button()
                        .test_id("data-refresh-btn")
                        .variant(ButtonVariant::Outline)
                        .size(UiSize::Xs)
                        .accessibility_label(Some(SharedString::from("刷新本地数据集列表")))
                        .on_press(move |_e: &UiPressEvent| workspace.refresh_datasets())
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(icon_refresh(12.0))
                                .child(text("刷新")),
                        ),
                ),
        )
}

const COLS: [(&str, f32); 6] = [
    ("周期", 44.0),
    ("根数", 64.0),
    ("覆盖时间 (UTC)", 168.0),
    ("最新价 / 涨跌", 112.0),
    ("大小", 64.0),
    ("操作", 168.0),
];

/// Render the upper Master section (`test_id("data-datasets-panel")`).
pub fn render_datasets_panel(workspace: WorkspaceState, ui: DataPageUi) -> impl IntoElement {
    let t = theme();
    let delete_error = signal(Option::<String>::None);

    view()
        .test_id("data-datasets-panel")
        .flex()
        .flex_col()
        .flex_1()
        .min_h(px(160.0))
        .w_full()
        .min_w(px(0.0))
        .child(when(
            move || delete_error.get().is_some(),
            move || {
                view().test_id("data-datasets-delete-error").px(px(16.0)).py(px(6.0)).child(
                    text(move || delete_error.get().unwrap_or_default())
                        .text_xs()
                        .text_color(move || t.color(semantic::DESTRUCTIVE)),
                )
            },
        ))
        .child(dynamic(move || {
            let all = workspace.datasets.get();
            if all.is_empty() {
                return view()
                    .test_id("data-datasets-empty")
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .py(px(24.0))
                    .child(
                        empty().child(
                            empty_header()
                                .child(
                                    view()
                                        .mb(px(6.0))
                                        .text_color(move || t.color(semantic::MUTED_FOREGROUND))
                                        .child(icon_database(26.0)),
                                )
                                .child(empty_title().child("暂无本地 K 线数据集"))
                                .child(empty_description().child(
                                    "在左侧下载配置中选择交易对、周期与时间范围，点击「下载 K 线数据」即可保存到本地。",
                                )),
                        ),
                    )
                    .into_element();
            }

            let needle = ui.search.get();
            let filtered = filter_datasets(&all, &needle, ui.market_filter.get());
            if filtered.is_empty() {
                return view()
                    .test_id("data-datasets-no-match")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .py(px(20.0))
                    .child(
                        text("没有符合当前筛选条件的本地数据集")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .child(
                        button()
                            .test_id("data-datasets-clear-search")
                            .variant(ButtonVariant::Outline)
                            .size(UiSize::Xs)
                            .on_press(move |_e: &UiPressEvent| {
                                ui.search.set(String::new());
                                ui.market_filter.set(MarketFilter::All);
                            })
                            .child("清除筛选"),
                    )
                    .into_element();
            }

            let mut table = view()
                .flex()
                .flex_col()
                .min_w(px(760.0))
                .child(render_header_row());
            for ds in filtered {
                table = table.child(render_dataset_row(workspace, ui, delete_error, ds));
            }
            scroll_area()
                .orientation(ScrollAreaOrientation::Both)
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .child(table)
                .into_element()
        }))
}

fn render_header_row() -> impl IntoElement {
    let t = theme();
    let head = |label: &'static str| {
        text(label)
            .text_xs()
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || t.color(semantic::MUTED_FOREGROUND))
    };
    let mut row = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(6.0))
        .bg(move || t.color(semantic::MUTED))
        .child(view().flex_1().min_w(px(140.0)).child(head("标的 & 市场")));
    for (label, w) in COLS {
        row = row.child(view().w(px(w)).flex_shrink_0().child(head(label)));
    }
    row
}

fn render_dataset_row(
    workspace: WorkspaceState,
    ui: DataPageUi,
    delete_error: Signal<Option<String>>,
    ds: DatasetSummary,
) -> impl IntoElement {
    let t = theme();
    let key_id = ds.key.id();
    let key = ds.key.clone();
    let (key_sel, key_hl, key_ref, key_open, key_del) = (
        key.clone(),
        key.clone(),
        key.clone(),
        key.clone(),
        key.clone(),
    );
    let scheme = workspace.chart_display.get().candle_colors;
    let change_color = trend_color(scheme, ds.change_pct, t.color(semantic::FOREGROUND));
    let muted = move || t.color(semantic::MUTED_FOREGROUND);
    let cell = |w: f32, child: AnyElement| view().w(px(w)).flex_shrink_0().child(child);

    view()
        .test_id(&format!("dataset-row-{key_id}"))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(16.0))
        .py(px(8.0))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .bg(move || {
            if ui.inspected.get().as_ref() == Some(&key_hl) {
                t.color(semantic::ACCENT)
            } else {
                t.color(semantic::BACKGROUND)
            }
        })
        .on_press(move || ui.inspected.set(Some(key_sel.clone())))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .flex_1()
                .min_w(px(140.0))
                // Single "symbol · exchange" label keeps a bare-symbol `text:` selector unambiguous
                // against other pressable dataset cards (e.g. the Global Datasets drawer).
                .child(
                    text(format!(
                        "{} · {}",
                        ds.key.symbol,
                        ds.key.exchange.display_name()
                    ))
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    badge()
                        .variant(BadgeVariant::Outline)
                        .child(market_type_label(ds.key.market_type)),
                ),
        )
        .child(cell(
            44.0,
            badge()
                .variant(BadgeVariant::Secondary)
                .child(ds.key.timeframe.display_label())
                .into_element(),
        ))
        .child(cell(
            64.0,
            text(format_count_with_commas(ds.candle_count))
                .text_xs()
                .tabular_nums()
                .into_element(),
        ))
        .child(cell(
            168.0,
            text(format_compact_coverage(
                ds.first_open_time_ms,
                ds.last_open_time_ms,
            ))
            .text_xs()
            .tabular_nums()
            .text_color(muted)
            .into_element(),
        ))
        .child(cell(
            112.0,
            text(format!(
                "{} {}",
                ds.latest_close.map_or("-".to_string(), format_price),
                format_change_pct(ds.change_pct)
            ))
            .text_xs()
            .tabular_nums()
            .text_color(change_color)
            .into_element(),
        ))
        .child(cell(
            64.0,
            text(format_bytes(ds.file_size_bytes))
                .text_xs()
                .text_color(muted)
                .into_element(),
        ))
        .child(
            view()
                .w(px(168.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    button()
                        .test_id(&format!("dataset-refresh-{key_id}"))
                        .variant(ButtonVariant::Outline)
                        .size(UiSize::Xs)
                        .disabled(move || workspace.is_downloading.get())
                        .accessibility_label(Some(SharedString::from("增量更新最新 K 线")))
                        .on_press(move |_e: &UiPressEvent| {
                            ui.inspected.set(Some(key_ref.clone()));
                            ui.action_error
                                .set(workspace.start_incremental_update(key_ref.clone()).err());
                        })
                        .child(icon_text(icon_refresh(11.0).into_element(), "增量")),
                )
                .child(
                    button()
                        .test_id(&format!("dataset-open-{key_id}"))
                        .variant(ButtonVariant::Default)
                        .size(UiSize::Xs)
                        .on_press(move |_e: &UiPressEvent| {
                            workspace.open_dataset_in_chart(key_open.clone());
                        })
                        .child(icon_text(icon_candlestick(11.0).into_element(), "图表")),
                )
                .child(
                    button()
                        .test_id(&format!("dataset-delete-{key_id}"))
                        .variant(ButtonVariant::Ghost)
                        .size(UiSize::Xs)
                        .accessibility_label(Some(SharedString::from("删除数据集")))
                        .on_press(move |_e: &UiPressEvent| {
                            delete_error.set(None);
                            let Some(dir) = workspace.data_dir.with(|d| d.clone()) else {
                                delete_error
                                    .set(Some("未配置本地数据目录，无法删除。".to_string()));
                                return;
                            };
                            match MarketDataStore::new(dir).delete_dataset(&key_del) {
                                Ok(_) => {
                                    workspace.clear_download_outcome_for_key(&key_del);
                                    if ui.inspected.get_untracked().as_ref() == Some(&key_del) {
                                        ui.inspected.set(None);
                                    }
                                    workspace.refresh_datasets();
                                }
                                Err(err) => delete_error.set(Some(format!(
                                    "删除数据集失败：{}",
                                    sanitize_ui_error(&err.to_string())
                                ))),
                            }
                        })
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .text_color(move || t.color(semantic::DESTRUCTIVE))
                                .child(icon_trash(11.0))
                                .child(text("删除")),
                        ),
                ),
        )
}

fn kpi_pill(
    tid: &'static str,
    label: &'static str,
    value: impl Fn() -> String + 'static,
) -> impl IntoElement {
    let t = theme();
    view()
        .test_id(tid)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4.0))
        .px(px(8.0))
        .py(px(3.0))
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
                .font_weight(FontWeight::SEMIBOLD),
        )
}

fn icon_text(icon: AnyElement, label: &'static str) -> impl IntoElement {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .child(icon)
        .child(text(label))
}
