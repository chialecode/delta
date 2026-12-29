//! Data page (`DataPage`): a 2-pane Master-Detail workbench (collapsible left download config +
//! right KPI strip, local dataset list, and OHLCV preview inspector), plus page-scoped
//! right-sidebar tools (`DataRightTool`).

pub mod datasets;
pub mod download;
pub mod filters;
pub mod preview;

#[cfg(test)]
mod tests;

use delta_app::market_data::{DatasetKey, DatasetSummary, MarketType, Timeframe};
use nsh_core::prelude::*;
use nsh_longbridge::{badge, progress, separator, theme, theme::semantic, BadgeVariant};

use crate::data_page::datasets::{
    format_short_utc_timestamp, render_datasets_panel, render_kpi_strip, MarketFilter,
};
use crate::data_page::filters::{
    format_count_with_commas, market_type_label, render_filter_and_download_panel, FilterFormState,
};
use crate::data_page::preview::render_preview_panel;
use crate::icons::{icon_activity, icon_storage};
use crate::settings::{RightSidebarTool, ShellLayoutConfig};
use crate::state::{format_bytes, DownloadOutcome, WorkspaceState};

/// Props for [`DataRightTool`].
#[derive(Debug, Clone, PartialEq, Props)]
pub struct DataRightToolProps {
    #[prop(default)]
    pub tool: Prop<RightSidebarTool>,
}

/// Aggregated statistics displayed by the `DataStorage` right-sidebar tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageBreakdown {
    pub total_datasets: usize,
    pub total_candles: usize,
    pub total_bytes: u64,
    pub spot_datasets: usize,
    pub spot_candles: usize,
    pub swap_datasets: usize,
    pub swap_candles: usize,
    pub by_timeframe: Vec<(Timeframe, usize, usize)>,
}

/// Compute local dataset counts, candle totals, byte size, and breakdowns by market type and
/// timeframe.
pub fn compute_storage_breakdown(datasets: &[DatasetSummary]) -> StorageBreakdown {
    let mut total_candles = 0usize;
    let mut total_bytes = 0u64;
    let mut spot_datasets = 0usize;
    let mut spot_candles = 0usize;
    let mut swap_datasets = 0usize;
    let mut swap_candles = 0usize;

    for ds in datasets {
        total_candles = total_candles.saturating_add(ds.candle_count);
        total_bytes = total_bytes.saturating_add(ds.file_size_bytes);
        match ds.key.market_type {
            MarketType::Spot => {
                spot_datasets += 1;
                spot_candles = spot_candles.saturating_add(ds.candle_count);
            }
            MarketType::Swap => {
                swap_datasets += 1;
                swap_candles = swap_candles.saturating_add(ds.candle_count);
            }
        }
    }

    let mut by_timeframe = Vec::new();
    for tf in Timeframe::ALL {
        let mut count = 0usize;
        let mut candles = 0usize;
        for ds in datasets {
            if ds.key.timeframe == tf {
                count += 1;
                candles = candles.saturating_add(ds.candle_count);
            }
        }
        if count > 0 {
            by_timeframe.push((tf, count, candles));
        }
    }

    StorageBreakdown {
        total_datasets: datasets.len(),
        total_candles,
        total_bytes,
        spot_datasets,
        spot_candles,
        swap_datasets,
        swap_candles,
        by_timeframe,
    }
}

/// Page-local reactive UI state of the Data workbench (`Copy` handle of NSH signals).
#[derive(Clone, Copy)]
pub struct DataPageUi {
    /// Dataset shown in the Detail inspector.
    pub inspected: Signal<Option<DatasetKey>>,
    /// Whether the left download config pane is expanded.
    pub config_open: Signal<bool>,
    pub search: Signal<String>,
    pub market_filter: Signal<MarketFilter>,
    /// Last error from an incremental-update action.
    pub action_error: Signal<Option<String>>,
}

impl DataPageUi {
    pub fn new(initial: Option<DatasetKey>) -> Self {
        Self {
            inspected: signal(initial),
            config_open: signal(true),
            search: signal(String::new()),
            market_filter: signal(MarketFilter::All),
            action_error: signal(None),
        }
    }
}

/// Pick the dataset the inspector should show: keep `current` while it still exists, otherwise
/// fall back to the first listed dataset.
pub fn resolve_inspected(
    current: Option<&DatasetKey>,
    datasets: &[DatasetSummary],
) -> Option<DatasetKey> {
    match current {
        Some(key) if datasets.iter().any(|ds| &ds.key == key) => Some(key.clone()),
        _ => datasets.first().map(|ds| ds.key.clone()),
    }
}

/// Main Data page: collapsible left config pane + right Master (datasets) / Detail (preview).
#[component]
pub fn DataPage() -> impl IntoElement {
    let workspace = use_context::<WorkspaceState>().unwrap_or_else(|| {
        let state = WorkspaceState::new("DELTA", None, ShellLayoutConfig::default());
        provide_context(state);
        state
    });

    let t = theme();
    let form = FilterFormState::new();
    let ui = DataPageUi::new(workspace.selected_dataset.get_untracked());

    // Keep the inspector pointed at an existing dataset (first one when unset or deleted).
    effect(move || {
        let datasets = workspace.datasets.get();
        let current = untracked(|| ui.inspected.try_get()).flatten();
        let next = resolve_inspected(current.as_ref(), &datasets);
        if next != current {
            let _ = ui.inspected.try_set(next);
        }
    });
    // Jump to a freshly downloaded / updated dataset.
    effect(move || {
        if let Some(DownloadOutcome::Success { summary, .. }) =
            workspace.last_download_outcome.get()
        {
            if workspace
                .datasets
                .with_untracked(|ds| ds.iter().any(|d| d.key == summary.key))
            {
                let _ = ui.inspected.try_set(Some(summary.key));
            }
        }
    });

    view()
        .test_id("delta-data-page")
        .flex()
        .flex_row()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .text_color(move || t.color(semantic::FOREGROUND))
        .child(when(
            move || ui.config_open.get(),
            move || render_filter_and_download_panel(workspace, form),
        ))
        .child(
            view()
                .test_id("data-workspace-pane")
                .flex()
                .flex_col()
                .flex_1()
                .h_full()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .child(render_kpi_strip(workspace, ui))
                .child(render_datasets_panel(workspace, ui))
                .child(render_preview_panel(workspace, ui)),
        )
}

/// Page-scoped right-sidebar tool content for the Data page (`DataActivity`, `DataStorage`).
#[component]
pub fn DataRightTool(props: DataRightToolProps) -> impl IntoElement {
    let workspace = use_context::<WorkspaceState>().unwrap_or_else(|| {
        let state = WorkspaceState::new("DELTA", None, ShellLayoutConfig::default());
        provide_context(state);
        state
    });
    let tool = props.tool;

    view()
        .test_id("delta-data-right-tool")
        .flex()
        .flex_col()
        .w_full()
        .child(dynamic(move || match tool.get() {
            RightSidebarTool::DataActivity => render_activity_tool(workspace).into_element(),
            RightSidebarTool::DataStorage => render_storage_tool(workspace).into_element(),
            other => view().child(text(other.label()).text_xs()).into_element(),
        }))
}

fn render_activity_tool(workspace: WorkspaceState) -> impl IntoElement {
    let t = theme();
    view()
        .test_id("data-right-activity")
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(icon_activity(14.0))
                        .child(
                            text("下载任务记录")
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                )
                .child(
                    badge()
                        .variant(BadgeVariant::Secondary)
                        .child(text(move || {
                            format!("{} 条", workspace.download_activities.get().len())
                        })),
                ),
        )
        .child(dynamic(move || {
            let entries = workspace.download_activities.get();
            if entries.is_empty() {
                return view()
                    .test_id("data-right-activity-empty")
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(12.0))
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(move || t.color(semantic::BORDER))
                    .bg(move || t.color(semantic::CARD))
                    .child(
                        text("暂无下载任务")
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .child(
                        text("在数据页面发起 K 线下载后，此处将实时追踪每条任务的进度与结果。")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .into_element();
            }

            let mut list = view().flex().flex_col().gap(px(8.0)).w_full();
            for entry in entries {
                let badge_variant = if entry.is_error {
                    BadgeVariant::Destructive
                } else if entry.is_active {
                    BadgeVariant::Default
                } else {
                    BadgeVariant::Secondary
                };
                let pct = (entry.progress_ratio * 100.0).clamp(0.0, 100.0);
                let is_error = entry.is_error;

                let mut card = view()
                    .flex()
                    .flex_col()
                    .gap(px(5.0))
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(move || t.color(semantic::BORDER))
                    .bg(move || t.color(semantic::CARD))
                    .child(
                        view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                text(format!(
                                    "{} · {}",
                                    entry.key.symbol,
                                    entry.key.timeframe.display_label()
                                ))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(badge().variant(badge_variant).child(entry.status_label)),
                    )
                    .child(
                        view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(6.0))
                            .child(
                                text(format!(
                                    "{} · {} · {} 根",
                                    market_type_label(entry.key.market_type),
                                    entry.range_label,
                                    format_count_with_commas(entry.candles_fetched)
                                ))
                                .text_xs()
                                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                            )
                            .child(
                                text(format_short_utc_timestamp(entry.updated_at_ms))
                                    .text_xs()
                                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                            ),
                    );

                if entry.is_active {
                    card = card.child(progress().value(pct));
                }

                card = card.child(text(entry.message).text_xs().text_color(move || {
                    if is_error {
                        t.color(semantic::DESTRUCTIVE)
                    } else {
                        t.color(semantic::MUTED_FOREGROUND)
                    }
                }));

                list = list.child(card);
            }
            list.into_element()
        }))
}

fn render_storage_tool(workspace: WorkspaceState) -> impl IntoElement {
    let t = theme();
    view()
        .test_id("data-right-storage")
        .flex()
        .flex_col()
        .gap(px(12.0))
        .w_full()
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(icon_storage(14.0))
                .child(
                    text("本地存储概览")
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .child(dynamic(move || {
            let datasets = workspace.datasets.get();
            let stats = compute_storage_breakdown(&datasets);

            let mut body = view()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .w_full()
                // Top KPI summary cards
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .border(px(1.0))
                        .border_color(move || t.color(semantic::BORDER))
                        .bg(move || t.color(semantic::CARD))
                        .child(storage_metric_row(
                            "数据集总数",
                            format!("{} 个", stats.total_datasets),
                        ))
                        .child(storage_metric_row(
                            "累计 K 线根数",
                            format!("{} 根", format_count_with_commas(stats.total_candles)),
                        ))
                        .child(storage_metric_row(
                            "磁盘占用空间",
                            format_bytes(stats.total_bytes),
                        )),
                )
                // Market type breakdown
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .p(px(10.0))
                        .rounded(px(8.0))
                        .border(px(1.0))
                        .border_color(move || t.color(semantic::BORDER))
                        .bg(move || t.color(semantic::CARD))
                        .child(
                            text("按市场类型分布")
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                        )
                        .child(storage_metric_row(
                            "现货 (SPOT)",
                            format!(
                                "{} 个 · {} 根",
                                stats.spot_datasets,
                                format_count_with_commas(stats.spot_candles)
                            ),
                        ))
                        .child(storage_metric_row(
                            "永续 (SWAP)",
                            format!(
                                "{} 个 · {} 根",
                                stats.swap_datasets,
                                format_count_with_commas(stats.swap_candles)
                            ),
                        )),
                );

            // Timeframe breakdown
            let mut tf_card = view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .p(px(10.0))
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
                .bg(move || t.color(semantic::CARD))
                .child(
                    text("按 K 线周期分布")
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                );
            if stats.by_timeframe.is_empty() {
                tf_card = tf_card.child(
                    text("暂无已保存的周期数据")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                );
            } else {
                for (tf, count, candles) in stats.by_timeframe {
                    tf_card = tf_card.child(storage_metric_row(
                        tf.display_label(),
                        format!(
                            "{count} 个 · {} 根",
                            format_count_with_commas(candles)
                        ),
                    ));
                }
            }
            body = body.child(tf_card);

            // Channel isolation explanation
            body = body.child(separator()).child(
                view()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(move || t.color(semantic::MUTED))
                    .child(
                        text("通道隔离存储说明")
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(
                        text("所有 K 线数据均按构建通道隔离保存在当前数据目录的 market_data/ 子目录下，正式资料与源码沙箱独立存放；写入采用临时文件原子替换与时间戳去重合并。")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    ),
            );

            body.into_element()
        }))
}

fn storage_metric_row(label: &'static str, value: String) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            text(label)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(text(value).text_xs().font_weight(FontWeight::MEDIUM))
}
