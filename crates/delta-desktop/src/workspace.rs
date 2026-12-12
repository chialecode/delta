//! 3-zone pure-Rust NSH desktop workspace shell (`D-43`).
//!
//! Layout structure:
//! - **Top immersive titlebar** (`main-titlebar`, 40 pt): compact brand mark, active page label,
//!   draggable region, live download pill, and right-sidebar toggle reserving native caption space.
//! - **Body (left to right)**:
//!   1. **Far-left narrow icon rail** (`left-icon-rail`, 52 px): page switchers (`Chart`, `Data`),
//!      and bottom quick theme toggle & standalone Settings window launcher.
//!   2. **Central main panel** (`workspace-main-panel`, flex-1): dynamically hosts `ChartPage`
//!      or `DataPage`.
//!   3. **Expandable right sidebar drawer** (`right-sidebar-drawer`, 300 px when open) +
//!      **far-right narrow icon rail** (`right-icon-rail`, 46 px): top group for page-specific
//!      tools (`ChartOverview` / `ChartDisplay` or `DataActivity` / `DataStorage`) separated by
//!      a hairline divider from global tools (`GlobalDatasets`).

use chrono::{TimeZone, Utc};
use delta_app::market_data::{DatasetSummary, MarketType};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, provide_theme_scope_with, scroll_area, separator,
    theme::{semantic, ScopeTokens, Theme},
    tooltip, BadgeVariant, ButtonVariant, PressEvent, ScrollAreaOrientation, Size,
};

use crate::chart_page::{chart_page, chart_right_tool};
use crate::data_page::{data_page, data_right_tool};
use crate::icons::{
    icon_activity, icon_candlestick, icon_chart_info, icon_close, icon_database, icon_layers,
    icon_monitor, icon_moon, icon_refresh, icon_settings, icon_sliders, icon_storage, icon_sun,
};
use crate::settings::{ActivePage, RightSidebarTool, ShellLayoutConfig, ThemeMode};
use crate::state::{format_bytes, WorkspaceState};
use crate::titlebar::render_main_titlebar;

const LEFT_RAIL_WIDTH: f32 = 52.0;
const RIGHT_RAIL_WIDTH: f32 = 46.0;
const RIGHT_DRAWER_WIDTH: f32 = 300.0;
const DRAWER_HEADER_HEIGHT: f32 = 42.0;

/// Mounts [`WorkspaceRoot`] with a caller-owned [`WorkspaceState`], providing it in NSH context
/// so the workspace shell, pages, and right-sidebar tools all share the same reactive signals.
pub fn mount_workspace_with_state(state: WorkspaceState) -> impl IntoElement {
    provide_context(state);
    workspace_root()
}

/// Root 3-zone desktop workspace component.
///
/// Reads [`WorkspaceState`] from NSH reactive context when provided by `ShellApp` or a test
/// harness, falling back to a clean default state (`"DELTA"`, no `data_dir`) if mounted directly
/// via `Root::of::<WorkspaceRoot>()`.
#[component]
pub fn WorkspaceRoot() -> impl IntoElement {
    let state = use_context::<WorkspaceState>().unwrap_or_else(|| {
        let state = WorkspaceState::new("DELTA", None, ShellLayoutConfig::default());
        provide_context(state);
        state
    });

    // Own the K-line download poller at WorkspaceRoot lifetime so switching pages mid-download
    // never cancels polling or loses download progress / completion notifications.
    state.install_workspace_download_poller();

    let t = provide_theme_scope_with(ScopeTokens::new(), move || state.theme_appearance());

    on_key("escape", move |_| {
        if state.right_sidebar_open.get_untracked() {
            state.close_right_sidebar();
        }
    });

    view()
        .test_id("delta-workspace-root")
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .text_color(move || t.color(semantic::FOREGROUND))
        .child(render_main_titlebar(state))
        .child(
            view()
                .flex()
                .flex_row()
                .flex_1()
                .w_full()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .child(render_left_icon_rail(state, t))
                .child(render_main_panel(state, t))
                .child(when(
                    move || state.right_sidebar_open.get(),
                    move || render_right_sidebar_drawer(state, t),
                ))
                .child(render_right_icon_rail(state, t)),
        )
}

fn render_left_icon_rail(state: WorkspaceState, t: Theme) -> impl IntoElement {
    let top_nav = view()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .gap(px(8.0))
        .children(
            ActivePage::ALL
                .into_iter()
                .map(|page| render_left_page_button(state, t, page)),
        );

    let bottom_utils = view()
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .gap(px(6.0))
        .child(
            view()
                .w_full()
                .px_2()
                .child(separator().orientation(Axis::Horizontal)),
        )
        .child(
            button()
                .test_id("left-rail-theme-toggle")
                .variant(ButtonVariant::Ghost)
                .size(Size::Md)
                .icon_only(true)
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(8.0))
                .accessibility_label("切换主题")
                .tooltip(tooltip().placement(Placement::Right).child("切换主题"))
                .text_color(move || t.color(semantic::MUTED_FOREGROUND))
                .on_press(move |_: &PressEvent| {
                    let next = match state.theme_mode.get_untracked() {
                        ThemeMode::Light => ThemeMode::Dark,
                        ThemeMode::Dark => ThemeMode::System,
                        ThemeMode::System => ThemeMode::Light,
                    };
                    state.set_theme_mode(next);
                })
                .child(dynamic(move || match state.theme_mode.get() {
                    ThemeMode::Light => icon_sun(17.0).into_element(),
                    ThemeMode::Dark => icon_moon(17.0).into_element(),
                    ThemeMode::System => icon_monitor(17.0).into_element(),
                })),
        )
        .child(
            button()
                .test_id("left-rail-settings-btn")
                .variant(move || {
                    if state.settings_window_open.get() {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .size(Size::Md)
                .icon_only(true)
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(8.0))
                .accessibility_label("设置（独立窗口）")
                .tooltip(
                    tooltip()
                        .placement(Placement::Right)
                        .child("设置（独立窗口）"),
                )
                .selected(move || state.settings_window_open.get())
                .text_color(move || {
                    if state.settings_window_open.get() {
                        t.color(semantic::PRIMARY)
                    } else {
                        t.color(semantic::MUTED_FOREGROUND)
                    }
                })
                .on_press(move |_: &PressEvent| {
                    state.open_settings_window();
                })
                .child(icon_settings(17.0)),
        );

    view()
        .test_id("left-icon-rail")
        .w(px(LEFT_RAIL_WIDTH))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .py_2()
        .select_none()
        .bg(move || t.color(semantic::SIDEBAR))
        .border_r(px(1.0))
        .border_color(move || t.color(semantic::SIDEBAR_BORDER))
        .child(top_nav)
        .child(bottom_utils)
}

fn render_left_page_button(state: WorkspaceState, t: Theme, page: ActivePage) -> impl IntoElement {
    let icon = match page {
        ActivePage::Chart => icon_candlestick(18.0).into_element(),
        ActivePage::Data => icon_database(18.0).into_element(),
    };

    view()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(
            // Subtle 2 px left active indicator bar matching desktop icon rail hierarchy.
            view().w(px(2.5)).h(px(20.0)).rounded(px(2.0)).bg(move || {
                if state.active_page.get() == page {
                    t.color(semantic::PRIMARY)
                } else {
                    t.color(semantic::SIDEBAR)
                }
            }),
        )
        .child(
            button()
                .test_id(page.test_id())
                .variant(move || {
                    if state.active_page.get() == page {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .size(Size::Md)
                .icon_only(true)
                .w(px(36.0))
                .h(px(36.0))
                .rounded(px(8.0))
                .accessibility_label(page.label())
                .tooltip(tooltip().placement(Placement::Right).child(page.label()))
                .selected(move || state.active_page.get() == page)
                .text_color(move || {
                    if state.active_page.get() == page {
                        t.color(semantic::PRIMARY)
                    } else {
                        t.color(semantic::MUTED_FOREGROUND)
                    }
                })
                .on_press(move |_: &PressEvent| state.select_page(page))
                .child(icon),
        )
        .child(view().w(px(2.5)).h(px(1.0)))
}

fn render_main_panel(state: WorkspaceState, t: Theme) -> impl IntoElement {
    view()
        .test_id("workspace-main-panel")
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .h_full()
        .bg(move || t.color(semantic::BACKGROUND))
        .child(dynamic(move || match state.active_page.get() {
            ActivePage::Chart => chart_page().into_element(),
            ActivePage::Data => data_page().into_element(),
        }))
}

fn render_right_sidebar_drawer(state: WorkspaceState, t: Theme) -> impl IntoElement {
    let header = view()
        .h(px(DRAWER_HEADER_HEIGHT))
        .flex_shrink_0()
        .w_full()
        .px_3()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .select_none()
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .min_w(px(0.0))
                .child(
                    badge()
                        .test_id("right-sidebar-scope-badge")
                        .variant(move || {
                            if state.right_sidebar_tool.get().is_global() {
                                BadgeVariant::Outline
                            } else {
                                BadgeVariant::Secondary
                            }
                        })
                        .child(text(move || {
                            if state.right_sidebar_tool.get().is_global() {
                                "全局通用"
                            } else {
                                "页面专属"
                            }
                        })),
                )
                .child(
                    text(move || state.right_sidebar_tool.get().label())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || t.color(semantic::CARD_FOREGROUND)),
                ),
        )
        .child(
            button()
                .test_id("right-sidebar-close")
                .variant(ButtonVariant::Ghost)
                .size(Size::Xs)
                .icon_only(true)
                .w(px(26.0))
                .h(px(26.0))
                .rounded(px(6.0))
                .accessibility_label("关闭右侧栏")
                .tooltip(tooltip().placement(Placement::Bottom).child("关闭 (Esc)"))
                .text_color(move || t.color(semantic::MUTED_FOREGROUND))
                .on_press(move |_: &PressEvent| state.close_right_sidebar())
                .child(icon_close(14.0)),
        );

    let body = scroll_area()
        .orientation(ScrollAreaOrientation::Vertical)
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .child(
            view()
                .flex()
                .flex_col()
                .w_full()
                .p_3()
                .gap(px(12.0))
                .child(dynamic(move || {
                    let tool = state.right_sidebar_tool.get();
                    match tool {
                        RightSidebarTool::ChartOverview | RightSidebarTool::ChartDisplay => {
                            chart_right_tool().tool(tool).into_element()
                        }
                        RightSidebarTool::DataActivity | RightSidebarTool::DataStorage => {
                            data_right_tool().tool(tool).into_element()
                        }
                        RightSidebarTool::GlobalDatasets => {
                            render_global_datasets_panel(state, t).into_element()
                        }
                    }
                })),
        );

    view()
        .test_id("right-sidebar-drawer")
        .w(px(RIGHT_DRAWER_WIDTH))
        .flex_shrink_0()
        .h_full()
        .min_h(px(0.0))
        .flex()
        .flex_col()
        .bg(move || t.color(semantic::CARD))
        .text_color(move || t.color(semantic::CARD_FOREGROUND))
        .border_l(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(header)
        .child(body)
}

fn render_right_icon_rail(state: WorkspaceState, t: Theme) -> impl IntoElement {
    let page_group = view()
        .test_id("right-rail-page-group")
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .gap(px(6.0))
        .child(dynamic(move || {
            let page = state.active_page.get();
            view()
                .flex()
                .flex_col()
                .items_center()
                .w_full()
                .gap(px(6.0))
                .children(
                    RightSidebarTool::page_tools(page)
                        .iter()
                        .copied()
                        .map(|tool| render_right_rail_tool_button(state, t, tool)),
                )
        }));

    let global_group = view()
        .test_id("right-rail-global-group")
        .flex()
        .flex_col()
        .items_center()
        .w_full()
        .gap(px(6.0))
        .children(
            RightSidebarTool::global_tools()
                .iter()
                .copied()
                .map(|tool| render_right_rail_tool_button(state, t, tool)),
        );

    view()
        .test_id("right-icon-rail")
        .w(px(RIGHT_RAIL_WIDTH))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .items_center()
        .py_2()
        .gap(px(6.0))
        .select_none()
        .bg(move || t.color(semantic::SIDEBAR))
        .border_l(px(1.0))
        .border_color(move || t.color(semantic::SIDEBAR_BORDER))
        .child(page_group)
        .child(
            view()
                .w_full()
                .px_2()
                .py_1()
                .child(separator().orientation(Axis::Horizontal)),
        )
        .child(global_group)
}

fn render_right_rail_tool_button(
    state: WorkspaceState,
    t: Theme,
    tool: RightSidebarTool,
) -> impl IntoElement {
    let tip = if tool.is_global() {
        format!("全局 · {}", tool.label())
    } else {
        format!("页面专属 · {}", tool.label())
    };
    let icon = match tool {
        RightSidebarTool::ChartOverview => icon_chart_info(17.0).into_element(),
        RightSidebarTool::ChartDisplay => icon_sliders(17.0).into_element(),
        RightSidebarTool::DataActivity => icon_activity(17.0).into_element(),
        RightSidebarTool::DataStorage => icon_storage(17.0).into_element(),
        RightSidebarTool::GlobalDatasets => icon_layers(17.0).into_element(),
    };

    view()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .child(view().w(px(2.5)).h(px(1.0)))
        .child(
            button()
                .test_id(tool.test_id())
                .variant(move || {
                    if state.right_sidebar_open.get() && state.right_sidebar_tool.get() == tool {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .size(Size::Md)
                .icon_only(true)
                .w(px(34.0))
                .h(px(34.0))
                .rounded(px(8.0))
                .accessibility_label(tool.label())
                .tooltip(tooltip().placement(Placement::Left).child(tip))
                .selected(move || {
                    state.right_sidebar_open.get() && state.right_sidebar_tool.get() == tool
                })
                .expanded(move || {
                    state.right_sidebar_open.get() && state.right_sidebar_tool.get() == tool
                })
                .text_color(move || {
                    if state.right_sidebar_open.get() && state.right_sidebar_tool.get() == tool {
                        t.color(semantic::PRIMARY)
                    } else {
                        t.color(semantic::MUTED_FOREGROUND)
                    }
                })
                .on_press(move |_: &PressEvent| state.toggle_right_tool(tool))
                .child(icon),
        )
        .child(view().w(px(2.5)).h(px(18.0)).rounded(px(2.0)).bg(move || {
            if state.right_sidebar_open.get() && state.right_sidebar_tool.get() == tool {
                t.color(semantic::PRIMARY)
            } else {
                t.color(semantic::SIDEBAR)
            }
        }))
}

fn render_global_datasets_panel(state: WorkspaceState, t: Theme) -> impl IntoElement {
    let header_row = view()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            text(move || format!("共 {} 个本地数据集", state.datasets.get().len()))
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            button()
                .test_id("global-datasets-refresh")
                .variant(ButtonVariant::Outline)
                .size(Size::Xs)
                .on_press(move |_: &PressEvent| state.refresh_datasets())
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(icon_refresh(12.0))
                        .child(text("刷新").text_xs()),
                ),
        );

    let list_area = dynamic(move || {
        let datasets = state.datasets.get();
        let selected = state.selected_dataset.get();
        if datasets.is_empty() {
            view()
                .test_id("global-datasets-empty")
                .w_full()
                .p_4()
                .rounded(px(8.0))
                .border(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
                .bg(move || t.color(semantic::MUTED))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.0))
                .child(
                    text("暂无本地 K 线数据集")
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || t.color(semantic::FOREGROUND)),
                )
                .child(
                    text("先从交易所下载历史 K 线后，可在此快速切换标的。")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                )
                .child(
                    button()
                        .test_id("global-datasets-goto-data")
                        .variant(ButtonVariant::Default)
                        .size(Size::Sm)
                        .on_press(move |_: &PressEvent| state.select_page(ActivePage::Data))
                        .child("前往数据页面下载"),
                )
                .into_element()
        } else {
            view()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .children(datasets.into_iter().enumerate().map(|(idx, ds)| {
                    let is_active = selected.as_ref() == Some(&ds.key);
                    render_dataset_card(state, t, idx, ds, is_active)
                }))
                .into_element()
        }
    });

    view()
        .test_id("global-datasets-panel")
        .w_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(header_row)
        .child(list_area)
}

fn render_dataset_card(
    state: WorkspaceState,
    t: Theme,
    idx: usize,
    ds: DatasetSummary,
    is_active: bool,
) -> impl IntoElement {
    let key_for_press = ds.key.clone();
    let card_test_id = format!("global-dataset-item-{idx}");
    let market_label = match ds.key.market_type {
        MarketType::Spot => "现货",
        MarketType::Swap => "永续",
    };
    let timeframe_label = ds.key.timeframe.display_label();
    let meta_line = format!(
        "{} 根 K 线 · {}",
        ds.candle_count,
        format_bytes(ds.file_size_bytes)
    );
    let date_span = format_utc_date_span(ds.first_open_time_ms, ds.last_open_time_ms);

    button()
        .test_id(&card_test_id)
        .variant(ButtonVariant::Ghost)
        .size(Size::Md)
        .selected(is_active)
        .accessibility_label(format!(
            "{} {} {}",
            ds.key.symbol, market_label, timeframe_label
        ))
        .w_full()
        .h(auto())
        .p_2()
        .rounded(px(8.0))
        .border(px(1.0))
        .border_color(move || {
            if is_active {
                t.color(semantic::PRIMARY)
            } else {
                t.color(semantic::BORDER)
            }
        })
        .bg(move || {
            if is_active {
                t.color(semantic::ACCENT)
            } else {
                t.color(semantic::BACKGROUND)
            }
        })
        .on_press(move |_: &PressEvent| state.open_dataset_in_chart(key_for_press.clone()))
        .child(
            view()
                .w_full()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(4.0))
                .child(
                    view()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(6.0))
                        .child(
                            text(ds.key.symbol)
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || t.color(semantic::FOREGROUND)),
                        )
                        .child(
                            view()
                                .flex()
                                .flex_row()
                                .items_center()
                                .gap(px(4.0))
                                .child(badge().variant(BadgeVariant::Secondary).child(market_label))
                                .child(
                                    badge()
                                        .variant(BadgeVariant::Outline)
                                        .child(timeframe_label),
                                ),
                        ),
                )
                .child(
                    text(meta_line)
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                )
                .child(
                    text(date_span)
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                ),
        )
}

fn format_utc_date_span(first_ms: i64, last_ms: i64) -> String {
    match (
        Utc.timestamp_millis_opt(first_ms).single(),
        Utc.timestamp_millis_opt(last_ms).single(),
    ) {
        (Some(start), Some(end)) => {
            let start_day = start.format("%Y-%m-%d").to_string();
            let end_day = end.format("%Y-%m-%d").to_string();
            if start_day == end_day {
                format!(
                    "{start_day} {} ~ {} UTC",
                    start.format("%H:%M"),
                    end.format("%H:%M")
                )
            } else {
                format!("{start_day} ~ {end_day} UTC")
            }
        }
        _ => "-".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use delta_app::market_data::{Candle, DatasetKey, ExchangeId, MarketDataStore, Timeframe};
    use delta_app::{apply_process_quiet_guards, count_visible_windows_for_current_process};
    use nsh_core::geometry::size;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    use crate::settings::{layout_config_path, load_or_default_layout};

    static WORKSPACE_TEST_LOCK: Mutex<()> = Mutex::new(());
    static WORKSPACE_TEST_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    static WORKSPACE_TEST_BASE_URL: Mutex<Option<String>> = Mutex::new(None);
    static WORKSPACE_TEST_SELECTED: Mutex<Option<DatasetKey>> = Mutex::new(None);
    static WORKSPACE_TEST_DATASET_KEYS: Mutex<Vec<DatasetKey>> = Mutex::new(Vec::new());
    static WORKSPACE_TEST_ACTIVITY_STATUSES: Mutex<Vec<String>> = Mutex::new(Vec::new());
    static WORKSPACE_TEST_SETTINGS_OPEN: Mutex<bool> = Mutex::new(false);
    static WORKSPACE_TEST_SETTINGS_FOCUS_NONCE: Mutex<u64> = Mutex::new(0);

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let path = std::env::var_os("DELTA_TEST_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join(format!(
                    "delta_workspace_{tag}_{}",
                    uuid::Uuid::new_v4().simple()
                ));
            fs::create_dir_all(&path).expect("create workspace temp dir");
            Self { path }
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            if self.path.exists() {
                let _ = fs::remove_dir_all(&self.path);
            }
        }
    }

    #[component]
    fn WorkspaceHarnessRoot() -> impl IntoElement {
        let dir = crate::lock_or_recover(&WORKSPACE_TEST_DIR).clone();
        let base_url = crate::lock_or_recover(&WORKSPACE_TEST_BASE_URL).clone();
        let layout = dir
            .as_deref()
            .map(|d| load_or_default_layout(d).0)
            .unwrap_or_default();
        let state = WorkspaceState::new("DELTA", dir, layout);
        state.okx_base_url_override.set(base_url);
        effect(move || {
            let sel = state.selected_dataset.get();
            *crate::lock_or_recover(&WORKSPACE_TEST_SELECTED) = sel;
            let keys: Vec<DatasetKey> = state.datasets.get().into_iter().map(|ds| ds.key).collect();
            *crate::lock_or_recover(&WORKSPACE_TEST_DATASET_KEYS) = keys;
            let statuses: Vec<String> = state
                .download_activities
                .get()
                .into_iter()
                .map(|item| item.status_label)
                .collect();
            *crate::lock_or_recover(&WORKSPACE_TEST_ACTIVITY_STATUSES) = statuses;
            *crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_OPEN) =
                state.settings_window_open.get();
            *crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_FOCUS_NONCE) =
                state.settings_focus_nonce.get();
        });
        mount_workspace_with_state(state)
    }

    fn start_harness_with_base_url(dir: Option<PathBuf>, base_url: Option<String>) -> Headless {
        apply_process_quiet_guards();
        *crate::lock_or_recover(&WORKSPACE_TEST_DIR) = dir;
        *crate::lock_or_recover(&WORKSPACE_TEST_BASE_URL) = base_url;
        *crate::lock_or_recover(&WORKSPACE_TEST_SELECTED) = None;
        crate::lock_or_recover(&WORKSPACE_TEST_DATASET_KEYS).clear();
        crate::lock_or_recover(&WORKSPACE_TEST_ACTIVITY_STATUSES).clear();
        *crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_OPEN) = false;
        *crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_FOCUS_NONCE) = 0;
        let mut app = Headless::start(EngineConfig::new(Root::of::<WorkspaceHarnessRoot>()))
            .expect("headless NSH engine starts");
        app.set_viewport(size(px(1280.0), px(800.0)))
            .expect("set desktop viewport");
        app.wait_for("id:delta-workspace-root")
            .expect("workspace root mounts");
        app
    }

    fn start_harness(dir: Option<PathBuf>) -> Headless {
        start_harness_with_base_url(dir, None)
    }

    #[test]
    fn left_rail_switches_pages_and_swaps_right_rail_page_specific_tools() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let mut app = start_harness(None);

        // Default page is Chart with immersive titlebar, Chart page-specific right-rail icons,
        // and discoverable DELTA brand mark.
        app.wait_for("id:main-titlebar")
            .expect("main immersive titlebar mounts");
        app.wait_for("id:titlebar-toggle-right-sidebar")
            .expect("titlebar right-sidebar toggle mounts");
        app.wait_for("id:workspace-brand-mark")
            .expect("brand mark mounts");
        app.wait_for("label:DELTA")
            .expect("DELTA brand label discoverable via accessibility");
        app.wait_for("id:delta-chart-page")
            .expect("default chart page mounts");
        app.wait_for("id:right-rail-chart-overview")
            .expect("chart overview right icon visible");
        app.wait_for("id:right-rail-chart-display")
            .expect("chart display right icon visible");
        app.wait_for("id:right-rail-global-datasets")
            .expect("global datasets icon visible");
        assert_eq!(app.screen().count("id:right-rail-global-settings"), Ok(0));
        assert_eq!(app.screen().count("id:right-rail-data-activity"), Ok(0));

        // Switch to Data via left icon rail.
        app.press("id:nav-page-data").expect("click Data nav");
        app.wait_for("id:delta-data-page")
            .expect("data page mounts");
        app.wait_for("id:right-rail-data-activity")
            .expect("data activity right icon visible");
        app.wait_for("id:right-rail-data-storage")
            .expect("data storage right icon visible");
        assert_eq!(app.screen().count("id:right-rail-chart-overview"), Ok(0));

        // Switch back to Chart via left icon rail.
        app.press("id:nav-page-chart").expect("click Chart nav");
        app.wait_for("id:delta-chart-page")
            .expect("chart page remounts");
        app.wait_for("id:right-rail-chart-overview")
            .expect("chart overview right icon restored");
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn right_rail_expands_drawer_with_scope_badges_and_collapses_via_toggle_or_escape() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let mut app = start_harness(None);

        assert_eq!(app.screen().count("id:right-sidebar-drawer"), Ok(0));

        // Open a page-specific tool on Chart page -> shows "页面专属".
        app.press("id:right-rail-chart-overview")
            .expect("open chart overview");
        app.wait_for("id:right-sidebar-drawer")
            .expect("right drawer expands");
        app.wait_for("id:right-sidebar-scope-badge")
            .expect("scope badge visible");
        assert!(app.screen().shows("页面专属"));
        assert!(app.screen().shows("标的概览"));
        app.wait_for("id:delta-chart-right-tool")
            .expect("chart right tool mounts");

        // Switch to a global tool -> badge updates to "全局通用".
        app.press("id:right-rail-global-datasets")
            .expect("switch to global datasets");
        app.wait_for("id:global-datasets-panel")
            .expect("global datasets panel mounts");
        assert!(app.screen().shows("全局通用"));
        assert!(app.screen().shows("本地数据"));

        // Clicking the same active icon collapses the drawer.
        app.press("id:right-rail-global-datasets")
            .expect("toggle off global datasets");
        app.wait_for_gone("id:right-sidebar-drawer", Duration::from_secs(2))
            .expect("drawer collapses on re-click");

        // Titlebar toggle button expands & collapses right sidebar.
        app.press("id:titlebar-toggle-right-sidebar")
            .expect("expand drawer from titlebar");
        app.wait_for("id:right-sidebar-drawer")
            .expect("drawer expands via titlebar toggle");
        app.press("id:titlebar-toggle-right-sidebar")
            .expect("collapse drawer from titlebar");
        app.wait_for_gone("id:right-sidebar-drawer", Duration::from_secs(2))
            .expect("drawer collapses via titlebar toggle");

        // Open again and verify Escape collapses it.
        app.press("id:right-rail-chart-display")
            .expect("open chart display");
        app.wait_for("id:right-sidebar-drawer")
            .expect("drawer re-opens");
        app.press_key("escape").expect("press Escape");
        app.wait_for_gone("id:right-sidebar-drawer", Duration::from_secs(2))
            .expect("drawer collapses on Escape");

        // Close button also collapses drawer.
        app.press("id:right-rail-global-datasets")
            .expect("open global datasets");
        app.wait_for("id:global-datasets-panel")
            .expect("global datasets panel mounts");
        app.press("id:right-sidebar-close")
            .expect("click drawer close");
        app.wait_for_gone("id:right-sidebar-drawer", Duration::from_secs(2))
            .expect("drawer collapses on close button");

        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn page_switch_adapts_page_specific_right_tool_but_preserves_global_tool() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let mut app = start_harness(None);

        // Open Chart page-specific tool (`ChartDisplay`), then switch to Data page.
        app.press("id:right-rail-chart-display")
            .expect("open chart display");
        app.wait_for("id:delta-chart-right-tool")
            .expect("chart right tool visible");

        app.press("id:nav-page-data").expect("switch to Data page");
        app.wait_for("id:delta-data-page")
            .expect("data page visible");
        app.wait_for("id:right-sidebar-drawer")
            .expect("drawer stays open");
        app.wait_for("id:delta-data-right-tool")
            .expect("right tool swaps to data page tool");
        assert!(app.screen().shows("页面专属"));
        assert!(app.screen().shows("下载任务"));

        // Now open GlobalDatasets and switch back to Chart -> GlobalDatasets stays open.
        app.press("id:right-rail-global-datasets")
            .expect("open global datasets");
        app.wait_for("id:global-datasets-panel")
            .expect("global datasets visible");

        app.press("id:nav-page-chart")
            .expect("switch back to Chart page");
        app.wait_for("id:delta-chart-page")
            .expect("chart page visible");
        app.wait_for("id:global-datasets-panel")
            .expect("global datasets remains open across page switch");
        assert!(app.screen().shows("全局通用"));

        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn left_rail_settings_button_opens_settings_window_signal_and_theme_toggle_persists() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let tmp = TempDirGuard::new("settings_btn_theme");

        // Seed layout.json with an unknown `extra` field to verify non-destructive persistence.
        let layout_path = layout_config_path(&tmp.path);
        fs::create_dir_all(layout_path.parent().unwrap()).unwrap();
        fs::write(
            &layout_path,
            br#"{"version":1,"close_action":"minimize_to_tray","custom_extra_key":"keep-intact"}"#,
        )
        .unwrap();

        let mut app = start_harness(Some(tmp.path.clone()));

        assert!(!*crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_OPEN));
        assert_eq!(
            *crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_FOCUS_NONCE),
            0
        );

        // Clicking left-rail Settings opens standalone Settings window without expanding right drawer.
        app.press("id:left-rail-settings-btn")
            .expect("open standalone settings window from left rail");
        assert!(*crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_OPEN));
        assert_eq!(app.screen().count("id:right-sidebar-drawer"), Ok(0));

        // Clicking again while already open requests focus via focus nonce without opening right drawer.
        app.press("id:left-rail-settings-btn")
            .expect("refocus standalone settings window");
        assert!(*crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_OPEN));
        assert_eq!(
            *crate::lock_or_recover(&WORKSPACE_TEST_SETTINGS_FOCUS_NONCE),
            1
        );

        // Quick theme toggle on left rail cycles Light -> Dark -> System -> Light preserving extra keys.
        app.press("id:left-rail-theme-toggle")
            .expect("cycle Light -> Dark");
        let (reloaded, fallback) = load_or_default_layout(&tmp.path);
        assert!(fallback.is_none());
        assert_eq!(reloaded.theme_mode, ThemeMode::Dark);
        assert_eq!(
            reloaded.extra.get("custom_extra_key"),
            Some(&serde_json::json!("keep-intact"))
        );
        app.press("id:left-rail-theme-toggle")
            .expect("cycle Dark -> System");
        assert_eq!(
            load_or_default_layout(&tmp.path).0.theme_mode,
            ThemeMode::System
        );
        app.press("id:left-rail-theme-toggle")
            .expect("cycle System -> Light");
        assert_eq!(
            load_or_default_layout(&tmp.path).0.theme_mode,
            ThemeMode::Light
        );

        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn global_datasets_lists_seeded_datasets_and_clicking_opens_in_chart() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let tmp = TempDirGuard::new("global_datasets");

        let store = MarketDataStore::new(&tmp.path);
        let btc_key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        let eth_key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Swap,
            "ETH-USDT-SWAP",
            Timeframe::H1,
        )
        .unwrap();

        let sample_candle = |ts: i64, price: f64| Candle {
            open_time_ms: ts,
            open: price,
            high: price + 50.0,
            low: price - 40.0,
            close: price + 20.0,
            volume: 12.5,
            quote_volume: price * 12.5,
        };
        store
            .merge_and_save(
                &btc_key,
                &[
                    sample_candle(1_736_121_600_000, 95_000.0),
                    sample_candle(1_736_122_500_000, 95_100.0),
                ],
                "https://www.okx.com",
            )
            .unwrap();
        store
            .merge_and_save(
                &eth_key,
                &[sample_candle(1_736_121_600_000, 3_400.0)],
                "https://www.okx.com",
            )
            .unwrap();

        let mut app = start_harness(Some(tmp.path.clone()));

        // Switch to Data page first so we can verify clicking a dataset card jumps back to Chart.
        app.press("id:nav-page-data").expect("navigate to Data");
        app.wait_for("id:delta-data-page")
            .expect("data page visible");

        // Open Global Datasets drawer.
        app.press("id:right-rail-global-datasets")
            .expect("open global datasets drawer");
        app.wait_for("id:global-datasets-panel")
            .expect("global datasets panel mounts");
        assert!(app.screen().shows("BTC-USDT"));
        assert!(app.screen().shows("ETH-USDT-SWAP"));
        assert!(app.screen().shows("现货"));
        assert!(app.screen().shows("永续"));

        // Find and click the ETH-USDT-SWAP dataset card.
        app.press("text:ETH-USDT-SWAP")
            .expect("click ETH-USDT-SWAP dataset card");
        app.wait_for("id:delta-chart-page")
            .expect("clicking dataset opens Chart page");

        let selected = crate::lock_or_recover(&WORKSPACE_TEST_SELECTED).clone();
        assert_eq!(selected, Some(eth_key));
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn global_datasets_empty_state_jumps_to_data_and_refresh_loads_new_disk_dataset() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let tmp = TempDirGuard::new("datasets_empty_refresh");
        let mut app = start_harness(Some(tmp.path.clone()));

        // Open Global Datasets with empty data dir -> shows empty state and jump button.
        app.press("id:right-rail-global-datasets")
            .expect("open global datasets drawer");
        app.wait_for("id:global-datasets-empty")
            .expect("empty state mounts");
        assert!(app.screen().shows("前往数据页面下载"));

        // Clicking empty-state action switches to Data page.
        app.press("id:global-datasets-goto-data")
            .expect("click go to Data page");
        app.wait_for("id:delta-data-page")
            .expect("data page opens from empty-state CTA");

        // Seed a new dataset on disk while app is running, then click Refresh.
        let store = MarketDataStore::new(&tmp.path);
        let sol_key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "SOL-USDT",
            Timeframe::M15,
        )
        .unwrap();
        store
            .merge_and_save(
                &sol_key,
                &[Candle {
                    open_time_ms: 1_736_121_600_000,
                    open: 190.0,
                    high: 195.0,
                    low: 188.0,
                    close: 192.0,
                    volume: 42.0,
                    quote_volume: 8_064.0,
                }],
                "https://www.okx.com",
            )
            .unwrap();

        app.press("id:global-datasets-refresh")
            .expect("click refresh datasets");
        app.wait_for("text:SOL-USDT")
            .expect("refreshed dataset appears in Global Datasets panel");
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    fn parse_mock_query(target: &str) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if let Some((_, qs)) = target.split_once('?') {
            for pair in qs.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    out.insert(k.to_string(), v.to_string());
                }
            }
        }
        out
    }

    #[test]
    fn mid_download_page_switch_completes_updates_workspace_and_preserves_outcome() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let tmp = TempDirGuard::new("mid_download_page_switch");

        let now_ms = Utc::now().timestamp_millis();
        let step = Timeframe::M15.millis();
        let latest_closed = Timeframe::M15.floor_ms(now_ms) - step;
        let bar_times = [
            latest_closed,
            latest_closed - step,
            latest_closed - 2 * step,
        ];

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind slow mock OKX server");
        listener
            .set_nonblocking(true)
            .expect("set nonblocking mock listener");
        let base_url = format!("http://{}", listener.local_addr().unwrap());

        let stop = Arc::new(AtomicBool::new(false));
        let first_req_received = Arc::new(AtomicBool::new(false));
        let release_first_req = Arc::new(AtomicBool::new(false));

        let stop_c = Arc::clone(&stop);
        let received_c = Arc::clone(&first_req_received);
        let release_c = Arc::clone(&release_first_req);
        let server_thread = std::thread::spawn(move || {
            while !stop_c.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut buf = [0u8; 4096];
                        let n = stream.read(&mut buf).unwrap_or(0);
                        if n == 0 {
                            continue;
                        }
                        let req_text = String::from_utf8_lossy(&buf[..n]);
                        let target = req_text
                            .lines()
                            .next()
                            .and_then(|line| line.split_whitespace().nth(1))
                            .unwrap_or_default();
                        let params = parse_mock_query(target);
                        let after = params
                            .get("after")
                            .and_then(|v| v.parse::<i64>().ok())
                            .unwrap_or(i64::MAX);

                        let body = if after > bar_times[0] {
                            // Hold the first page response until the test switches to ChartPage
                            // so page-switch mid-download is exercised deterministically.
                            received_c.store(true, Ordering::SeqCst);
                            while !release_c.load(Ordering::SeqCst)
                                && !stop_c.load(Ordering::SeqCst)
                            {
                                std::thread::sleep(Duration::from_millis(10));
                            }
                            let rows: Vec<String> = bar_times
                                .iter()
                                .enumerate()
                                .map(|(i, &ts)| {
                                    let open = 95_000.0 - (i as f64) * 50.0;
                                    format!(
                                        r#"["{ts}","{open}","{}","{}","{}","12.5","12.5","1187500","1"]"#,
                                        open + 60.0,
                                        open - 40.0,
                                        open + 25.0
                                    )
                                })
                                .collect();
                            format!(r#"{{"code":"0","msg":"","data":[{}]}}"#, rows.join(","))
                        } else {
                            r#"{"code":"0","msg":"","data":[]}"#.to_string()
                        };

                        let wire = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(wire.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        let mut app = start_harness_with_base_url(Some(tmp.path.clone()), Some(base_url));

        // 1. Navigate to DataPage and start the slow download.
        app.press("id:nav-page-data").expect("navigate to DataPage");
        app.wait_for("id:delta-data-page").expect("DataPage mounts");
        app.press("id:data-download-btn")
            .expect("click start download");
        app.wait_for("id:data-download-progress")
            .expect("download progress card visible before switching pages");

        // Ensure the background downloader thread has actually reached the mock server.
        let wait_req_deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !first_req_received.load(Ordering::SeqCst)
            && std::time::Instant::now() < wait_req_deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            first_req_received.load(Ordering::SeqCst),
            "mock OKX server must receive the in-flight request before page switch"
        );

        // 2. Immediately switch to ChartPage while downloading -> unmounts DataPage cleanly.
        app.press("id:nav-page-chart")
            .expect("switch to ChartPage mid-download");
        app.wait_for("id:delta-chart-page")
            .expect("ChartPage mounts while download is active");

        // 3. Release the slow mock response while staying on ChartPage; WorkspaceRoot's poller
        //    must finish polling, refresh `workspace.datasets`, and render the new candles!
        release_first_req.store(true, Ordering::SeqCst);
        app.wait_for("id:kline-canvas-node")
            .expect("ChartPage loads newly downloaded dataset after mid-download page switch");

        let expected_key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        assert!(
            crate::lock_or_recover(&WORKSPACE_TEST_DATASET_KEYS).contains(&expected_key),
            "workspace.datasets must contain the downloaded dataset"
        );
        assert!(
            crate::lock_or_recover(&WORKSPACE_TEST_ACTIVITY_STATUSES)
                .iter()
                .any(|status| status == "已完成"),
            "download activity status must reach 已完成"
        );

        // 4. Switch back to DataPage and open DataActivity right sidebar: both must show the
        //    completed outcome with zero panics.
        app.press("id:nav-page-data")
            .expect("switch back to DataPage");
        app.wait_for("id:delta-data-page")
            .expect("DataPage remounts cleanly");
        app.wait_for("id:data-download-success")
            .expect("completed outcome banner preserved on DataPage");
        app.wait_for("id:data-open-downloaded-btn")
            .expect("open-in-chart CTA available after returning to DataPage");

        app.press("id:right-rail-data-activity")
            .expect("open DataActivity right drawer");
        app.wait_for("id:data-right-activity")
            .expect("DataActivity drawer mounts");
        assert!(
            app.screen().shows("已完成"),
            "DataActivity right sidebar must display 已完成"
        );

        stop.store(true, Ordering::SeqCst);
        let _ = server_thread.join();
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }

    #[test]
    fn chart_toolbar_stays_within_main_panel_at_960x600_with_right_drawer_open() {
        let _guard = crate::lock_or_recover(&WORKSPACE_TEST_LOCK);
        let tmp = TempDirGuard::new("toolbar_wrap_960x600");

        let store = MarketDataStore::new(&tmp.path);
        let key = DatasetKey::new(
            ExchangeId::Okx,
            MarketType::Spot,
            "BTC-USDT",
            Timeframe::M15,
        )
        .unwrap();
        store
            .merge_and_save(
                &key,
                &[
                    Candle {
                        open_time_ms: 1_736_121_600_000,
                        open: 95_000.0,
                        high: 95_200.0,
                        low: 94_900.0,
                        close: 95_100.0,
                        volume: 15.0,
                        quote_volume: 1_426_500.0,
                    },
                    Candle {
                        open_time_ms: 1_736_122_500_000,
                        open: 95_100.0,
                        high: 95_300.0,
                        low: 95_000.0,
                        close: 95_250.0,
                        volume: 18.0,
                        quote_volume: 1_714_500.0,
                    },
                ],
                "https://www.okx.com",
            )
            .unwrap();

        let mut app = start_harness(Some(tmp.path.clone()));
        app.set_viewport(size(px(960.0), px(600.0)))
            .expect("set minimum window size 960x600");

        app.press("id:right-rail-chart-overview")
            .expect("open ChartOverview right drawer");
        app.wait_for("id:right-sidebar-drawer")
            .expect("right sidebar drawer open");
        app.wait_for("id:chart-toolbar")
            .expect("chart toolbar rendered");
        app.wait_for("id:chart-goto-data")
            .expect("chart goto-data button rendered");

        let main_layout = app
            .screen()
            .layout("id:workspace-main-panel")
            .expect("query workspace-main-panel layout")
            .expect("workspace-main-panel has layout");
        let toolbar_layout = app
            .screen()
            .layout("id:chart-toolbar")
            .expect("query chart-toolbar layout")
            .expect("chart-toolbar has layout");
        let goto_data_layout = app
            .screen()
            .layout("id:chart-goto-data")
            .expect("query chart-goto-data layout")
            .expect("chart-goto-data has layout");

        let main_left = main_layout.bounds.origin.x.0;
        let main_right = main_left + main_layout.bounds.size.width.0;
        let toolbar_right = toolbar_layout.bounds.origin.x.0 + toolbar_layout.bounds.size.width.0;
        let goto_left = goto_data_layout.bounds.origin.x.0;
        let goto_right = goto_left + goto_data_layout.bounds.size.width.0;

        assert!(
            toolbar_right <= main_right + 0.5,
            "chart-toolbar right edge ({toolbar_right}) overflowed workspace-main-panel ({main_right})"
        );
        assert!(
            goto_left >= main_left - 0.5 && goto_right <= main_right + 0.5,
            "chart-goto-data bounds [{goto_left}, {goto_right}] escaped workspace-main-panel [{main_left}, {main_right}]"
        );
        assert!(
            !goto_data_layout.clipped,
            "chart-goto-data must not be clipped at 960x600 with right drawer open"
        );
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }
}
