//! Collapsible left local-datasets watchlist sidebar for `ChartPage`.
//!
//! Displays locally downloaded datasets with search filtering, market-type filter pills
//! (`全部` / `现货` / `永续`), latest closing price, and color-coded change percentage pill
//! synchronized with the active [`CandleColorScheme`].

use delta_app::market_data::{DatasetKey, DatasetSummary, MarketType};
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, input, scroll_area,
    theme::{semantic, theme},
    tooltip, BadgeVariant, ButtonVariant, PressEvent as LbPressEvent, ScrollAreaOrientation,
    Size as UiSize,
};

use crate::chart_page::header::market_type_zh_label;
use crate::chart_page::renderer::KlineRenderTheme;
use crate::icons::{icon_panel_left, icon_refresh};
use crate::settings::ActivePage;
use crate::state::{format_price, WorkspaceState};

pub const WATCHLIST_WIDTH: f32 = 208.0;

/// Market filter pill selection inside the chart watchlist panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum WatchlistMarketFilter {
    #[default]
    All,
    Spot,
    Swap,
}

impl WatchlistMarketFilter {
    pub const ALL: [WatchlistMarketFilter; 3] = [Self::All, Self::Spot, Self::Swap];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Spot => "现货",
            Self::Swap => "永续",
        }
    }

    pub const fn test_id(self) -> &'static str {
        match self {
            Self::All => "chart-watchlist-filter-all",
            Self::Spot => "chart-watchlist-filter-spot",
            Self::Swap => "chart-watchlist-filter-swap",
        }
    }

    pub const fn matches(self, market_type: MarketType) -> bool {
        match self {
            Self::All => true,
            Self::Spot => matches!(market_type, MarketType::Spot),
            Self::Swap => matches!(market_type, MarketType::Swap),
        }
    }
}

/// Selector-safe deterministic `test_id` for a watchlist row.
pub fn watchlist_row_test_id(key: &DatasetKey) -> String {
    format!(
        "chart-watchlist-row-{}-{}-{}-{}",
        key.exchange.as_str(),
        key.market_type.as_str(),
        key.symbol.to_ascii_lowercase(),
        key.timeframe.as_str()
    )
}

/// Filter local datasets by case-insensitive search query (matching symbol, timeframe, or market)
/// and market-type pill.
pub fn filter_watchlist_datasets(
    datasets: &[DatasetSummary],
    query: &str,
    filter: WatchlistMarketFilter,
) -> Vec<DatasetSummary> {
    let needle = query.trim().to_ascii_lowercase();
    datasets
        .iter()
        .filter(|ds| {
            if !filter.matches(ds.key.market_type) {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            let sym = ds.key.symbol.to_ascii_lowercase();
            let tf = ds.key.timeframe.as_str().to_ascii_lowercase();
            let mt_en = ds.key.market_type.as_str();
            let mt_zh = market_type_zh_label(ds.key.market_type);
            sym.contains(&needle)
                || tf.contains(&needle)
                || mt_en.contains(&needle)
                || mt_zh.contains(query.trim())
        })
        .cloned()
        .collect()
}

/// Render the collapsible left local-datasets watchlist panel (`width = 208px`).
pub fn chart_watchlist(
    state: WorkspaceState,
    search_query: Signal<String>,
    market_filter: Signal<WatchlistMarketFilter>,
    on_incremental_update: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let t = theme();

    let header = view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_shrink_0()
        .w_full()
        .px_2()
        .py_2()
        .gap(px(4.0))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(
                    text("本地标的")
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || t.color(semantic::FOREGROUND)),
                )
                .child(
                    badge()
                        .test_id("chart-watchlist-count")
                        .variant(BadgeVariant::Secondary)
                        .child(text(move || format!("{}", state.datasets.get().len()))),
                ),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .flex_shrink_0()
                .gap(px(2.0))
                .child(
                    button()
                        .test_id("chart-watchlist-update")
                        .variant(ButtonVariant::Ghost)
                        .size(UiSize::Xs)
                        .icon_only(true)
                        .disabled(move || {
                            state.is_downloading.get() || state.selected_dataset.get().is_none()
                        })
                        .accessibility_label("增量更新当前标的")
                        .tooltip(
                            tooltip()
                                .placement(Placement::Bottom)
                                .child("增量更新当前标的"),
                        )
                        .on_press(move |_: &LbPressEvent| on_incremental_update())
                        .child(icon_refresh(12.0)),
                )
                .child(
                    button()
                        .test_id("chart-watchlist-collapse")
                        .variant(ButtonVariant::Ghost)
                        .size(UiSize::Xs)
                        .icon_only(true)
                        .accessibility_label("收起本地标的列表")
                        .tooltip(tooltip().placement(Placement::Bottom).child("收起标的列表"))
                        .on_press(move |_: &LbPressEvent| {
                            state.update_chart_display(|p| p.show_watchlist = false);
                        })
                        .child(icon_panel_left(13.0)),
                ),
        );

    let mut filter_pills = view()
        .test_id("chart-watchlist-filters")
        .flex()
        .flex_row()
        .items_center()
        .w_full()
        .gap(px(4.0));
    for pill in WatchlistMarketFilter::ALL {
        filter_pills = filter_pills.child(
            button()
                .test_id(pill.test_id())
                .size(UiSize::Xs)
                .flex_1()
                .variant(move || {
                    if market_filter.get() == pill {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .selected(move || market_filter.get() == pill)
                .on_press(move |_: &LbPressEvent| market_filter.set(pill))
                .child(pill.label()),
        );
    }

    let search_and_filters = view()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .w_full()
        .px_2()
        .py_2()
        .gap(px(6.0))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            input()
                .test_id("chart-watchlist-search")
                .size(UiSize::Sm)
                .value(move || Some(SharedString::from(search_query.get())))
                .placeholder(Some(SharedString::from("搜索标的 / 周期...")))
                .accessibility_label(Some(SharedString::from("搜索本地标的")))
                .on_change(move |val: &String| {
                    search_query.set(val.clone());
                }),
        )
        .child(filter_pills);

    let rows_list = scroll_area()
        .orientation(ScrollAreaOrientation::Vertical)
        .flex_1()
        .w_full()
        .min_h(px(0.0))
        .child(dynamic(move || {
            let all_datasets = state.datasets.get();
            let query = search_query.get();
            let filter = market_filter.get();
            let filtered = filter_watchlist_datasets(&all_datasets, &query, filter);
            let selected = state.selected_dataset.get();
            let scheme = state.chart_display.get().candle_colors;
            let (up_color, down_color) = KlineRenderTheme::candle_colors(scheme);

            if all_datasets.is_empty() {
                return view()
                    .test_id("chart-watchlist-empty")
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.0))
                    .p_3()
                    .child(
                        text("暂无本地 K 线标的")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .child(
                        button()
                            .test_id("chart-watchlist-goto-data")
                            .variant(ButtonVariant::Outline)
                            .size(UiSize::Xs)
                            .on_press(move |_: &LbPressEvent| state.select_page(ActivePage::Data))
                            .child("去下载数据"),
                    )
                    .into_element();
            }

            if filtered.is_empty() {
                return view()
                    .test_id("chart-watchlist-no-match")
                    .flex()
                    .flex_col()
                    .items_center()
                    .p_3()
                    .child(
                        text("未找到匹配的标的")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .into_element();
            }

            let mut col = view()
                .test_id("chart-watchlist-rows")
                .flex()
                .flex_col()
                .w_full()
                .py_1()
                .gap(px(2.0));

            for ds in filtered {
                let is_active = selected.as_ref() == Some(&ds.key);
                let row_id = watchlist_row_test_id(&ds.key);
                let click_key = ds.key.clone();
                let symbol_text = ds.key.symbol.clone();
                let market_label = market_type_zh_label(ds.key.market_type);
                let tf_label = ds.key.timeframe.display_label();

                let price_str = ds
                    .latest_close
                    .filter(|v| v.is_finite())
                    .map(format_price)
                    .unwrap_or_else(|| "-".to_string());

                let (pct_str, pct_fg, pct_bg) = match ds.change_pct.filter(|v| v.is_finite()) {
                    Some(pct) => {
                        let accent = if pct >= 0.0 { up_color } else { down_color };
                        (format!("{pct:+.2}%"), accent, accent.alpha(0.14))
                    }
                    None => (
                        "-".to_string(),
                        color(t.color(semantic::MUTED_FOREGROUND)),
                        color(t.color(semantic::MUTED)),
                    ),
                };

                let row =
                    view()
                        .test_id(&row_id)
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .w_full()
                        .px_2()
                        .py(px(6.0))
                        .gap(px(6.0))
                        .cursor(Cursor::Pointer)
                        .select_none()
                        .bg(move || {
                            if is_active {
                                t.color(semantic::ACCENT)
                            } else {
                                t.color(semantic::SIDEBAR)
                            }
                        })
                        .border_l(px(2.5))
                        .border_color(move || {
                            if is_active {
                                t.color(semantic::PRIMARY)
                            } else {
                                t.color(semantic::SIDEBAR)
                            }
                        })
                        .on_press(move |_: &nsh_core::PressEvent| {
                            state.selected_dataset.set(Some(click_key.clone()));
                        })
                        .child(
                            view()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w(px(0.0))
                                .gap(px(3.0))
                                .child(
                                    text(symbol_text)
                                        .text_xs()
                                        .font_weight(if is_active {
                                            FontWeight::SEMIBOLD
                                        } else {
                                            FontWeight::MEDIUM
                                        })
                                        .text_color(move || t.color(semantic::FOREGROUND)),
                                )
                                .child(
                                    view()
                                        .flex()
                                        .flex_row()
                                        .items_center()
                                        .gap(px(4.0))
                                        .child(text(market_label).text_xs().text_color(move || {
                                            t.color(semantic::MUTED_FOREGROUND)
                                        }))
                                        .child(text("·").text_xs().text_color(move || {
                                            t.color(semantic::MUTED_FOREGROUND)
                                        }))
                                        .child(text(tf_label).text_xs().text_color(move || {
                                            t.color(semantic::MUTED_FOREGROUND)
                                        })),
                                ),
                        )
                        .child(
                            view()
                                .flex()
                                .flex_col()
                                .items_end()
                                .flex_shrink_0()
                                .gap(px(2.0))
                                .child(
                                    text(price_str)
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(move || t.color(semantic::FOREGROUND)),
                                )
                                .child(
                                    view()
                                        .px(px(5.0))
                                        .py(px(1.0))
                                        .rounded(px(4.0))
                                        .bg(pct_bg)
                                        .child(
                                            text(pct_str)
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(pct_fg),
                                        ),
                                ),
                        );

                col = col.child(row);
            }

            col.into_element()
        }));

    view()
        .test_id("chart-watchlist")
        .w(px(WATCHLIST_WIDTH))
        .flex_shrink_0()
        .h_full()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .bg(move || t.color(semantic::SIDEBAR))
        .border_r(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(header)
        .child(search_and_filters)
        .child(rows_list)
}
