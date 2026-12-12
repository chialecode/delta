//! Compact live K-line download progress card and terminal outcome banners, sized for the sticky
//! footer of the 288px left config pane and backed by [`WorkspaceState`].

use delta_app::market_data::DownloadState;
use nsh_core::prelude::*;
use nsh_longbridge::theme::{kind, Token};
use nsh_longbridge::{
    badge, button, progress, theme, theme::semantic, BadgeVariant, ButtonVariant,
    PressEvent as UiPressEvent, Size as UiSize,
};

type ColorToken = Token<kind::Color>;

use crate::data_page::filters::market_type_label;
use crate::icons::icon_candlestick;
pub use crate::state::{activity_from_progress, DownloadOutcome};
use crate::state::{format_bytes, format_count_with_commas, sanitize_ui_error, WorkspaceState};

/// Render the compact progress card while downloading and the outcome banner afterwards.
pub fn render_download_status(workspace: WorkspaceState) -> impl IntoElement {
    view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .w_full()
        .child(when(
            move || workspace.is_downloading.get(),
            move || render_progress_card(workspace),
        ))
        .child(when(
            move || {
                !workspace.is_downloading.get() && workspace.last_download_outcome.get().is_some()
            },
            move || dynamic(move || render_outcome(workspace)),
        ))
}

fn render_progress_card(workspace: WorkspaceState) -> impl IntoElement {
    let t = theme();
    let progress_snapshot = move || workspace.active_download_progress.get();
    view()
        .test_id("data-download-progress")
        .flex()
        .flex_col()
        .gap(px(6.0))
        .p(px(8.0))
        .rounded(px(6.0))
        .border(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .bg(move || t.color(semantic::MUTED))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(badge().variant(BadgeVariant::Default).child(text(move || {
                    match progress_snapshot().map(|p| p.state) {
                        Some(DownloadState::Persisting) => "保存中",
                        Some(DownloadState::Fetching) => "拉取中",
                        _ => "准备中",
                    }
                })))
                .child(
                    view().flex_1().min_w(px(0.0)).child(
                        text(move || match progress_snapshot() {
                            Some(snap) => format!(
                                "{} · {} · {} {:.0}%",
                                snap.key.symbol,
                                snap.key.timeframe.display_label(),
                                workspace.active_download_range_label.get(),
                                snap.progress_ratio.clamp(0.0, 1.0) * 100.0
                            ),
                            None => "正在初始化下载...".to_string(),
                        })
                        .text_xs()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM),
                    ),
                )
                .child(
                    button()
                        .test_id("data-cancel-btn")
                        .variant(ButtonVariant::Outline)
                        .size(UiSize::Xs)
                        .on_press(move |_e: &UiPressEvent| workspace.cancel_kline_download())
                        .child("取消"),
                ),
        )
        // NSH progress().value() expects 0.0..=100.0, NOT 0..=1.
        .child(
            progress()
                .value(move || {
                    progress_snapshot()
                        .map(|p| (p.progress_ratio * 100.0).clamp(0.0, 100.0))
                        .unwrap_or(0.0)
                })
                .accessibility_label(Some(SharedString::from("K 线下载进度"))),
        )
        .child(
            text(move || match progress_snapshot() {
                Some(snap) => format!(
                    "已拉取 {} 根 · {} 页 · {}",
                    format_count_with_commas(snap.candles_fetched),
                    snap.pages_fetched,
                    sanitize_ui_error(&snap.message)
                ),
                None => "等待数据源响应...".to_string(),
            })
            .text_xs()
            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
}

fn outcome_card(tid: &'static str, accent: ColorToken) -> View {
    let t = theme();
    view()
        .test_id(tid)
        .flex()
        .flex_col()
        .gap(px(4.0))
        .p(px(8.0))
        .rounded(px(6.0))
        .border(px(1.0))
        .border_color(move || t.color(accent))
        .bg(move || t.color(semantic::BACKGROUND))
}

fn outcome_text(title: String, accent: ColorToken, detail: String) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(
            text(title)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || t.color(accent)),
        )
        .child(
            text(detail)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
}

fn render_outcome(workspace: WorkspaceState) -> AnyElement {
    match workspace.last_download_outcome.get() {
        Some(DownloadOutcome::Success {
            summary,
            range_label,
        }) => {
            let key_for_open = summary.key.clone();
            outcome_card("data-download-success", semantic::SUCCESS)
                .child(outcome_text(
                    "下载完成并已保存到本地".to_string(),
                    semantic::SUCCESS,
                    format!(
                        "{} · {} · {} · {} · {} · 共 {} 根（{}）",
                        summary.key.exchange.display_name(),
                        market_type_label(summary.key.market_type),
                        summary.key.symbol,
                        summary.key.timeframe.display_label(),
                        range_label,
                        format_count_with_commas(summary.candle_count),
                        format_bytes(summary.file_size_bytes)
                    ),
                ))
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
                                .gap(px(4.0))
                                .child(icon_candlestick(12.0))
                                .child(text("在图表中打开")),
                        ),
                )
                .into_element()
        }
        Some(DownloadOutcome::Cancelled { key, range_label }) => {
            outcome_card("data-download-error", semantic::WARNING)
                .child(outcome_text(
                    "下载已取消".to_string(),
                    semantic::WARNING,
                    format!(
                        "{} · {} · {} 已中止，未写入任何不完整数据。",
                        key.symbol,
                        key.timeframe.display_label(),
                        range_label
                    ),
                ))
                .into_element()
        }
        Some(DownloadOutcome::Failed {
            key,
            range_label,
            code,
            message,
        }) => outcome_card("data-download-error", semantic::DESTRUCTIVE)
            .child(outcome_text(
                format!("下载失败（{code}）"),
                semantic::DESTRUCTIVE,
                format!(
                    "{} · {} · {}：{}（未保存不完整数据，请稍后重试）",
                    key.symbol,
                    key.timeframe.display_label(),
                    range_label,
                    message
                ),
            ))
            .into_element(),
        None => view().into_element(),
    }
}
