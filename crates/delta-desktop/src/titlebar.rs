//! Immersive pure-Rust NSH window titlebars (`TitleBarStyle::Hidden`) with reactive native
//! caption insets (`title_bar()`) and draggable regions (`window_drag(true)`).

use nsh_core::{
    desktop::{TitleBarOptions, TitleBarStyle},
    element::desktop::title_bar,
    prelude::*,
};
use nsh_longbridge::{
    button,
    theme::{semantic, theme},
    tooltip, ButtonVariant, PressEvent, Size,
};

use crate::icons::{icon_download, icon_panel_right, icon_settings};
use crate::settings::{ActivePage, RightSidebarTool};
use crate::state::WorkspaceState;

/// Height of the custom immersive titlebar in logical points.
///
/// Sized to `40.0` pt so vertically centered `26.0` pt controls start at `y = 7.0` pt with extra
/// breathing room from Windows' top ~8 pt `HTTOP` resize hit-test strip when unmaximized.
pub const TITLEBAR_HEIGHT: f32 = 40.0;

/// Build NSH [`TitleBarOptions`] for an immersive hidden system titlebar while preserving
/// native Windows 11 chrome, rounded corners, Aero Snap, and caption buttons (`Backdrop::None`).
pub fn immersive_title_bar_options() -> TitleBarOptions {
    let mut tb = TitleBarOptions::default();
    tb.style = TitleBarStyle::Hidden;
    tb.height = Some(px(TITLEBAR_HEIGHT));
    tb
}

/// Shared immersive titlebar chrome reserving platform caption button insets (`title_bar()`)
/// and exposing the open center strip as a native window drag region.
fn render_titlebar_frame(
    test_id: &'static str,
    left_slot: impl IntoElement,
    right_slot: impl IntoElement,
) -> impl IntoElement {
    let t = theme();

    view()
        .test_id(test_id)
        .w_full()
        .h(move || Length::from(px(title_bar().top.0.max(TITLEBAR_HEIGHT))))
        .pl(move || Length::from(title_bar().left))
        .pr(move || Length::from(title_bar().right))
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .select_none()
        .window_drag(true)
        .bg(move || t.color(semantic::SIDEBAR))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .flex_1()
                .h_full()
                .min_w(px(0.0))
                .px_3()
                .gap(px(8.0))
                .child(left_slot)
                .child(view().flex_1().h_full().min_w(px(16.0)))
                .child(right_slot),
        )
}

/// Render the immersive titlebar for the Main desktop workspace window.
pub fn render_main_titlebar(state: WorkspaceState) -> impl IntoElement {
    let t = theme();
    let display_name = state.display_name.with(|name| name.clone());

    let left_slot = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .flex_shrink_0()
        .child(
            view()
                .test_id("workspace-brand-mark")
                .accessible(true)
                .label(display_name.clone())
                .w(px(20.0))
                .h(px(20.0))
                .rounded(px(5.0))
                .flex()
                .items_center()
                .justify_center()
                .bg(move || t.color(semantic::PRIMARY))
                .text_color(move || t.color(semantic::PRIMARY_FOREGROUND))
                .child(text("D").text_xs().font_weight(FontWeight::BOLD)),
        )
        .child(
            text(display_name)
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || t.color(semantic::FOREGROUND)),
        )
        .child(
            text(move || format!("· {}", state.active_page.get().label()))
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        );

    let download_pill = when(
        move || state.is_downloading.get(),
        move || {
            button()
                .test_id("titlebar-download-pill")
                .variant(ButtonVariant::Secondary)
                .size(Size::Xs)
                .h(px(24.0))
                .px(px(8.0))
                .rounded(px(12.0))
                .accessibility_label("查看正在进行的 K 线下载")
                .tooltip(
                    tooltip()
                        .placement(Placement::Bottom)
                        .child("点击前往数据页面查看下载进度"),
                )
                .on_press(move |_: &PressEvent| state.select_page(ActivePage::Data))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .text_color(move || t.color(semantic::PRIMARY))
                        .child(icon_download(12.0))
                        .child(
                            text(move || match state.active_download_progress.get() {
                                Some(progress) => format!(
                                    "下载中 · {} {:.0}%",
                                    progress.key.symbol,
                                    (progress.progress_ratio * 100.0).clamp(0.0, 100.0)
                                ),
                                None => "下载中...".to_string(),
                            })
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM),
                        ),
                )
        },
    );

    let right_sidebar_toggle = button()
        .test_id("titlebar-toggle-right-sidebar")
        .variant(move || {
            if state.right_sidebar_open.get() {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            }
        })
        .size(Size::Xs)
        .icon_only(true)
        .w(px(26.0))
        .h(px(26.0))
        .rounded(px(6.0))
        .selected(move || state.right_sidebar_open.get())
        .expanded(move || state.right_sidebar_open.get())
        .accessibility_label("切换右侧栏")
        .tooltip(tooltip().placement(Placement::Bottom).child(text(move || {
            if state.right_sidebar_open.get() {
                "收起右侧栏"
            } else {
                "展开右侧栏"
            }
        })))
        .text_color(move || {
            if state.right_sidebar_open.get() {
                t.color(semantic::PRIMARY)
            } else {
                t.color(semantic::MUTED_FOREGROUND)
            }
        })
        .on_press(move |_: &PressEvent| {
            if state.right_sidebar_open.get_untracked() {
                state.close_right_sidebar();
            } else {
                let current_tool = state.right_sidebar_tool.get_untracked();
                let page = state.active_page.get_untracked();
                let target_tool = if current_tool.page_scope().is_some_and(|scope| scope != page) {
                    RightSidebarTool::page_tools(page)[0]
                } else {
                    current_tool
                };
                state.toggle_right_tool(target_tool);
            }
        })
        .child(icon_panel_right(14.0));

    let right_slot = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .flex_shrink_0()
        .child(download_pill)
        .child(right_sidebar_toggle);

    render_titlebar_frame("main-titlebar", left_slot, right_slot)
}

/// Render the immersive titlebar for the standalone Settings window.
pub fn render_settings_titlebar(state: WorkspaceState) -> impl IntoElement {
    let t = theme();

    let left_slot = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .flex_shrink_0()
        .child(
            view()
                .flex()
                .items_center()
                .justify_center()
                .text_color(move || t.color(semantic::PRIMARY))
                .child(icon_settings(14.0)),
        )
        .child(
            text("设置")
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || t.color(semantic::FOREGROUND)),
        )
        .child(
            text(move || format!("· {}", state.settings_category.get().label()))
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        );

    render_titlebar_frame("settings-titlebar", left_slot, view())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn immersive_title_bar_options_uses_hidden_style_and_40pt_height() {
        let tb = immersive_title_bar_options();
        assert_eq!(tb.style, TitleBarStyle::Hidden);
        assert_eq!(tb.height, Some(px(TITLEBAR_HEIGHT)));
        assert_eq!(TITLEBAR_HEIGHT, 40.0);
    }
}
