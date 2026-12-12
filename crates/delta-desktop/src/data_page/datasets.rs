//! Local downloaded K-line datasets search bar, responsive list/table, and row actions
//! (`查看图表`, `更新`, `删除`).

use chrono::{TimeZone, Utc};
use delta_app::market_data::{DatasetSummary, MarketDataStore};
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, empty, empty_description, empty_header, empty_title, input, scroll_area, theme,
    theme::semantic, BadgeVariant, ButtonVariant, PressEvent as UiPressEvent,
    ScrollAreaOrientation, Size as UiSize,
};

use crate::data_page::filters::{
    format_count_with_commas, market_type_label, sanitize_ui_error, DateRangeKind, FilterFormState,
};
use crate::icons::{icon_candlestick, icon_database, icon_refresh, icon_trash};
use crate::state::{format_bytes, WorkspaceState};

/// Format a UTC epoch timestamp in milliseconds as compact `YYYY-MM-DD HH:MM`.
pub fn format_short_utc_timestamp(ms: i64) -> String {
    match Utc.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%Y-%m-%d %H:%M").to_string(),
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

/// Case-insensitive substring matcher for searching local datasets by symbol, timeframe, market
/// type, or exchange.
pub fn matches_dataset_search(summary: &DatasetSummary, query: &str) -> bool {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return true;
    }
    let key = &summary.key;
    key.symbol.to_ascii_lowercase().contains(&needle)
        || key
            .timeframe
            .as_str()
            .to_ascii_lowercase()
            .contains(&needle)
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

/// Render Part B: Local Downloaded Datasets Panel (`test_id("data-datasets-panel")`).
pub fn render_datasets_panel(workspace: WorkspaceState, form: FilterFormState) -> impl IntoElement {
    let t = theme();
    let search_query = signal(String::new());
    let delete_error = signal(Option::<String>::None);

    view()
        .test_id("data-datasets-panel")
        .flex()
        .flex_col()
        .gap(px(12.0))
        .p(px(16.0))
        .w_full()
        .min_w(px(0.0))
        .rounded(px(10.0))
        .border(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .bg(move || t.color(semantic::CARD))
        // Panel Header + Search Input (kept outside `dynamic` so typing never drops focus!)
        .child(
            view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .w_full()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text("本地已下载数据集")
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD),
                        )
                        .child(badge().variant(BadgeVariant::Secondary).child(text(
                            move || {
                                let total = workspace.datasets.get().len();
                                format!("{total} 项")
                            },
                        ))),
                )
                .child(
                    view()
                        .w(px(220.0))
                        .min_w(px(160.0))
                        .child(
                            input()
                                .test_id("data-datasets-search")
                                .size(UiSize::Sm)
                                .value(move || Some(SharedString::from(search_query.get())))
                                .placeholder(Some(SharedString::from("筛选标的或周期...")))
                                .accessibility_label(Some(SharedString::from("筛选本地数据集")))
                                .on_change(move |val: &String| {
                                    search_query.set(val.clone());
                                }),
                        ),
                ),
        )
        // Optional delete error banner
        .child(when(
            move || delete_error.get().is_some(),
            move || {
                view()
                    .test_id("data-datasets-delete-error")
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .border(px(1.0))
                    .border_color(move || t.color(semantic::DESTRUCTIVE))
                    .child(
                        text(move || delete_error.get().unwrap_or_default())
                            .text_xs()
                            .text_color(move || t.color(semantic::DESTRUCTIVE)),
                    )
            },
        ))
        // Reactive dataset table or empty state
        .child(dynamic(move || {
            let all_datasets = workspace.datasets.get();
            if all_datasets.is_empty() {
                return view()
                    .test_id("data-datasets-empty")
                    .py(px(24.0))
                    .items_center()
                    .justify_center()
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
                                    "在上方选择交易对、周期与时间范围，点击「下载 K 线数据」即可保存到本地。",
                                )),
                        ),
                    )
                    .into_element();
            }

            let needle = search_query.get();
            let filtered: Vec<DatasetSummary> = all_datasets
                .into_iter()
                .filter(|ds| matches_dataset_search(ds, &needle))
                .collect();

            if filtered.is_empty() {
                return view()
                    .test_id("data-datasets-no-match")
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.0))
                    .py(px(20.0))
                    .child(
                        text(format!("未找到匹配「{}」的本地数据集", needle.trim()))
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .child(
                        button()
                            .test_id("data-datasets-clear-search")
                            .variant(ButtonVariant::Outline)
                            .size(UiSize::Xs)
                            .on_press(move |_e: &UiPressEvent| {
                                search_query.set(String::new());
                            })
                            .child("清除筛选"),
                    )
                    .into_element();
            }

            let mut table_box = view()
                .flex()
                .flex_col()
                .w_full()
                .min_w(px(720.0))
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
                // Column header row
                .child(render_table_header_row());

            let total_rows = filtered.len();
            for (idx, ds) in filtered.into_iter().enumerate() {
                let is_last = idx + 1 == total_rows;
                table_box = table_box.child(render_dataset_row(
                    workspace,
                    form,
                    delete_error,
                    ds,
                    is_last,
                ));
            }

            scroll_area()
                .orientation(ScrollAreaOrientation::Horizontal)
                .w_full()
                .child(table_box)
                .into_element()
        }))
}

fn render_table_header_row() -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(8.0))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .bg(move || t.color(semantic::MUTED))
        .child(
            view().flex_1().min_w(px(120.0)).child(
                text("标的 & 市场")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        .child(
            view().w(px(48.0)).child(
                text("周期")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        .child(
            view().w(px(68.0)).child(
                text("K 线根数")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        .child(
            view().flex_1().min_w(px(155.0)).child(
                text("时间覆盖 (UTC)")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        .child(
            view().w(px(68.0)).child(
                text("文件大小")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        .child(
            view().w(px(108.0)).child(
                text("更新时间 (UTC)")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        .child(
            view().w(px(176.0)).flex_shrink_0().child(
                text("操作")
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
}

fn render_dataset_row(
    workspace: WorkspaceState,
    form: FilterFormState,
    delete_error: Signal<Option<String>>,
    ds: DatasetSummary,
    is_last: bool,
) -> impl IntoElement {
    let t = theme();
    let key_id = ds.key.id();
    let key_for_open = ds.key.clone();
    let key_for_refresh = ds.key.clone();
    let key_for_delete = ds.key.clone();

    let open_tid = format!("dataset-open-{key_id}");
    let refresh_tid = format!("dataset-refresh-{key_id}");
    let delete_tid = format!("dataset-delete-{key_id}");
    let row_tid = format!("dataset-row-{key_id}");

    let coverage = format_coverage_range(ds.first_open_time_ms, ds.last_open_time_ms);
    let updated = format_short_utc_timestamp(ds.updated_at_ms);
    let count_str = format_count_with_commas(ds.candle_count);
    let size_str = format_bytes(ds.file_size_bytes);
    let symbol = ds.key.symbol.clone();
    let exchange_label = ds.key.exchange.display_name();
    let market_label = market_type_label(ds.key.market_type);
    let tf_label = ds.key.timeframe.display_label();

    view()
        .test_id(&row_tid)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(10.0))
        .when(!is_last, |el| {
            el.border_b(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
        })
        // Col 1: Symbol + Market Badge
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(3.0))
                .flex_1()
                .min_w(px(120.0))
                .child(text(symbol).text_xs().font_weight(FontWeight::SEMIBOLD))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(badge().variant(BadgeVariant::Outline).child(market_label))
                        .child(
                            text(exchange_label)
                                .text_xs()
                                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                        ),
                ),
        )
        // Col 2: Timeframe
        .child(
            view()
                .w(px(48.0))
                .child(badge().variant(BadgeVariant::Secondary).child(tf_label)),
        )
        // Col 3: Candle count
        .child(
            view()
                .w(px(68.0))
                .child(text(count_str).text_xs().font_weight(FontWeight::MEDIUM)),
        )
        // Col 4: Time coverage
        .child(
            view().flex_1().min_w(px(155.0)).child(
                text(coverage)
                    .text_xs()
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        // Col 5: File size
        .child(
            view().w(px(68.0)).child(
                text(size_str)
                    .text_xs()
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        // Col 6: Updated at
        .child(
            view().w(px(108.0)).child(
                text(updated)
                    .text_xs()
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            ),
        )
        // Col 7: Actions
        .child(
            view()
                .w(px(176.0))
                .flex_shrink_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(
                    button()
                        .test_id(&open_tid)
                        .variant(ButtonVariant::Default)
                        .size(UiSize::Xs)
                        .on_press(move |_e: &UiPressEvent| {
                            workspace.open_dataset_in_chart(key_for_open.clone());
                        })
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(3.0))
                                .child(icon_candlestick(12.0))
                                .child(text("查看图表")),
                        ),
                )
                .child(
                    button()
                        .test_id(&refresh_tid)
                        .variant(ButtonVariant::Outline)
                        .size(UiSize::Xs)
                        .disabled(move || workspace.is_downloading.get())
                        .on_press(move |_e: &UiPressEvent| {
                            if workspace.is_downloading.get_untracked() {
                                return;
                            }
                            form.apply_dataset_key(&key_for_refresh);
                            if form.build_query(workspace).is_err() {
                                form.range_kind.set(DateRangeKind::Days30);
                            }
                            if let Ok(query) = form.build_query(workspace) {
                                let range_label = form.current_range_label();
                                workspace.start_kline_download(query, range_label);
                            }
                        })
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(3.0))
                                .child(icon_refresh(11.0))
                                .child(text("更新")),
                        ),
                )
                .child(
                    button()
                        .test_id(&delete_tid)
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
                            let store = MarketDataStore::new(dir);
                            match store.delete_dataset(&key_for_delete) {
                                Ok(_) => {
                                    workspace.clear_download_outcome_for_key(&key_for_delete);
                                    workspace.refresh_datasets();
                                }
                                Err(err) => {
                                    delete_error.set(Some(format!(
                                        "删除数据集失败：{}",
                                        sanitize_ui_error(&err.to_string())
                                    )));
                                }
                            }
                        })
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(2.0))
                                .text_color(move || t.color(semantic::DESTRUCTIVE))
                                .child(icon_trash(12.0))
                                .child(text("删除")),
                        ),
                ),
        )
}
