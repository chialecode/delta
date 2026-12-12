//! Live K-line download progress card and terminal outcome banners backed by [`WorkspaceState`].

use delta_app::market_data::DownloadState;
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, progress, theme, theme::semantic, BadgeVariant, ButtonVariant,
    PressEvent as UiPressEvent, Size as UiSize,
};

use crate::data_page::filters::market_type_label;
use crate::icons::icon_candlestick;
pub use crate::state::{activity_from_progress, DownloadOutcome};
use crate::state::{format_bytes, format_count_with_commas, sanitize_ui_error, WorkspaceState};

/// Render live progress bar while downloading and completion/error banners after finish.
pub fn render_download_status(workspace: WorkspaceState) -> impl IntoElement {
    let t = theme();

    view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .w_full()
        // Active download progress card
        .child(when(
            move || workspace.is_downloading.get(),
            move || {
                view()
                    .test_id("data-download-progress")
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .p(px(12.0))
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(move || t.color(semantic::BORDER))
                    .bg(move || t.color(semantic::MUTED))
                    .child(
                        view()
                            .flex()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .child(
                                view()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(badge().variant(BadgeVariant::Default).child(text(
                                        move || {
                                            match workspace
                                                .active_download_progress
                                                .get()
                                                .map(|p| p.state)
                                            {
                                                Some(DownloadState::Persisting) => "保存中",
                                                Some(DownloadState::Fetching) => "拉取中",
                                                _ => "准备中",
                                            }
                                        },
                                    )))
                                    .child(
                                        text(move || {
                                            match workspace.active_download_progress.get() {
                                                Some(snap) => format!(
                                                    "{} · {} · {} ({:.0}%)",
                                                    snap.key.symbol,
                                                    snap.key.timeframe.display_label(),
                                                    workspace.active_download_range_label.get(),
                                                    (snap.progress_ratio.clamp(0.0, 1.0) * 100.0)
                                                ),
                                                None => "正在初始化下载...".to_string(),
                                            }
                                        })
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("data-cancel-btn")
                                    .variant(ButtonVariant::Outline)
                                    .size(UiSize::Xs)
                                    .on_press(move |_e: &UiPressEvent| {
                                        workspace.cancel_kline_download();
                                    })
                                    .child("取消"),
                            ),
                    )
                    // NSH progress().value() expects 0.0..=100.0, NOT 0..=1.
                    .child(
                        progress()
                            .value(move || {
                                workspace
                                    .active_download_progress
                                    .get()
                                    .map(|p| (p.progress_ratio * 100.0).clamp(0.0, 100.0))
                                    .unwrap_or(0.0)
                            })
                            .accessibility_label(Some(SharedString::from("K 线下载进度"))),
                    )
                    .child(
                        text(move || match workspace.active_download_progress.get() {
                            Some(snap) => format!(
                                "已拉取 {} 根 K 线 · {} 页 · {}",
                                format_count_with_commas(snap.candles_fetched),
                                snap.pages_fetched,
                                sanitize_ui_error(&snap.message)
                            ),
                            None => "等待数据源响应...".to_string(),
                        })
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
            },
        ))
        // Terminal outcome banner (success / cancelled / failed)
        .child(when(
            move || {
                !workspace.is_downloading.get() && workspace.last_download_outcome.get().is_some()
            },
            move || {
                dynamic(move || match workspace.last_download_outcome.get() {
                    Some(DownloadOutcome::Success {
                        summary,
                        range_label,
                    }) => {
                        let key_for_open = summary.key.clone();
                        view()
                            .test_id("data-download-success")
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap(px(10.0))
                            .p(px(12.0))
                            .rounded(px(8.0))
                            .border(px(1.0))
                            .border_color(move || t.color(semantic::SUCCESS))
                            .bg(move || t.color(semantic::BACKGROUND))
                            .child(
                                view()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .flex_1()
                                    .min_w(px(200.0))
                                    .child(
                                        text("下载完成并已保存到本地")
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(move || t.color(semantic::SUCCESS)),
                                    )
                                    .child(
                                        text(format!(
                                            "{} · {} · {} · {} · {} · 共 {} 根 K 线（{}）",
                                            summary.key.exchange.display_name(),
                                            market_type_label(summary.key.market_type),
                                            summary.key.symbol,
                                            summary.key.timeframe.display_label(),
                                            range_label,
                                            format_count_with_commas(summary.candle_count),
                                            format_bytes(summary.file_size_bytes)
                                        ))
                                        .text_xs()
                                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("data-open-downloaded-btn")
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
                                            .gap(px(5.0))
                                            .child(icon_candlestick(13.0))
                                            .child(text("在图表中打开")),
                                    ),
                            )
                            .into_element()
                    }
                    Some(DownloadOutcome::Cancelled { key, range_label }) => view()
                        .test_id("data-download-error")
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .border(px(1.0))
                        .border_color(move || t.color(semantic::WARNING))
                        .bg(move || t.color(semantic::BACKGROUND))
                        .child(
                            text("下载已取消")
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || t.color(semantic::WARNING)),
                        )
                        .child(
                            text(format!(
                                "{} · {} · {} 已中止，未写入任何不完整数据。",
                                key.symbol,
                                key.timeframe.display_label(),
                                range_label
                            ))
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                        )
                        .into_element(),
                    Some(DownloadOutcome::Failed {
                        key,
                        range_label,
                        code,
                        message,
                    }) => view()
                        .test_id("data-download-error")
                        .flex()
                        .flex_col()
                        .gap(px(3.0))
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .border(px(1.0))
                        .border_color(move || t.color(semantic::DESTRUCTIVE))
                        .bg(move || t.color(semantic::BACKGROUND))
                        .child(
                            text(format!("下载失败（{code}）"))
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || t.color(semantic::DESTRUCTIVE)),
                        )
                        .child(
                            text(format!(
                                "{} · {} · {}：{}（未保存不完整数据，请稍后重试）",
                                key.symbol,
                                key.timeframe.display_label(),
                                range_label,
                                message
                            ))
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                        )
                        .into_element(),
                    None => view().into_element(),
                })
            },
        ))
}
