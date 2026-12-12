//! Standalone non-modal Settings window (`SettingsWindowRoot`) with an immersive titlebar,
//! left category navigation sidebar, and live-synced preference panels.

use delta_app::BuildChannel;
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use nsh_longbridge::{
    button, card, card_content, card_description, card_header, card_title,
    provide_theme_scope_with, scroll_area, separator, switch,
    theme::{semantic, ScopeTokens, Theme},
    ButtonVariant, PressEvent, ScrollAreaOrientation, Size,
};

use crate::icons::{icon_monitor, icon_moon, icon_refresh, icon_sliders, icon_storage, icon_sun};
use crate::settings::{ActivePage, CandleColorScheme, ShellLayoutConfig, SubIndicator, ThemeMode};
use crate::state::{format_bytes, format_count_with_commas, SettingsCategory, WorkspaceState};
use crate::titlebar::render_settings_titlebar;
use crate::tray::CloseAction;

const CATEGORY_SIDEBAR_WIDTH: f32 = 184.0;

/// Mounts [`SettingsWindowRoot`] with a caller-owned [`WorkspaceState`], providing it in NSH
/// context so the Settings window and Main window share the exact same reactive signals.
pub fn mount_settings_window_with_state(state: WorkspaceState) -> impl IntoElement {
    provide_context(state);
    settings_window_root()
}

/// Root component for the standalone non-modal Settings window.
///
/// Consumes [`WorkspaceState`] from NSH context when mounted inside `ShellApp` (or falls back to a
/// default state when mounted standalone in tests).
#[component]
pub fn SettingsWindowRoot() -> impl IntoElement {
    let state = use_context::<WorkspaceState>().unwrap_or_else(|| {
        let state = WorkspaceState::new("DELTA", None, ShellLayoutConfig::default());
        provide_context(state);
        state
    });

    let t = provide_theme_scope_with(ScopeTokens::new(), move || state.theme_appearance());

    view()
        .test_id("delta-settings-window")
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .text_color(move || t.color(semantic::FOREGROUND))
        .child(render_settings_titlebar(state))
        .child(
            view()
                .flex()
                .flex_row()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .min_w(px(0.0))
                .child(render_category_sidebar(state, t))
                .child(render_detail_pane(state, t)),
        )
}

fn render_category_sidebar(state: WorkspaceState, t: Theme) -> impl IntoElement {
    view()
        .test_id("settings-category-sidebar")
        .w(px(CATEGORY_SIDEBAR_WIDTH))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .p_2()
        .gap(px(4.0))
        .select_none()
        .bg(move || t.color(semantic::SIDEBAR))
        .border_r(px(1.0))
        .border_color(move || t.color(semantic::SIDEBAR_BORDER))
        .children(
            SettingsCategory::ALL
                .into_iter()
                .map(|cat| render_category_nav_item(state, t, cat)),
        )
}

fn render_category_nav_item(
    state: WorkspaceState,
    t: Theme,
    category: SettingsCategory,
) -> impl IntoElement {
    let icon = match category {
        SettingsCategory::Appearance => icon_sun(15.0).into_element(),
        SettingsCategory::WindowBehavior => icon_monitor(15.0).into_element(),
        SettingsCategory::ChartDefaults => icon_sliders(15.0).into_element(),
        SettingsCategory::DataAndAbout => icon_storage(15.0).into_element(),
    };

    button()
        .test_id(category.test_id())
        .variant(move || {
            if state.settings_category.get() == category {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            }
        })
        .size(Size::Sm)
        .w_full()
        .h(px(34.0))
        .px(px(8.0))
        .rounded(px(8.0))
        .justify_start()
        .selected(move || state.settings_category.get() == category)
        .accessibility_label(category.label())
        .on_press(move |_: &PressEvent| state.settings_category.set(category))
        .child(
            view()
                .w_full()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(view().w(px(3.0)).h(px(16.0)).rounded(px(2.0)).bg(move || {
                    if state.settings_category.get() == category {
                        t.color(semantic::PRIMARY)
                    } else {
                        t.color(semantic::SIDEBAR)
                    }
                }))
                .child(
                    view()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(move || {
                            if state.settings_category.get() == category {
                                t.color(semantic::PRIMARY)
                            } else {
                                t.color(semantic::MUTED_FOREGROUND)
                            }
                        })
                        .child(icon),
                )
                .child(
                    text(category.label())
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || {
                            if state.settings_category.get() == category {
                                t.color(semantic::FOREGROUND)
                            } else {
                                t.color(semantic::MUTED_FOREGROUND)
                            }
                        }),
                ),
        )
}

fn render_detail_pane(state: WorkspaceState, t: Theme) -> impl IntoElement {
    view()
        .test_id("settings-detail-pane")
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .h_full()
        .bg(move || t.color(semantic::BACKGROUND))
        .child(
            scroll_area()
                .orientation(ScrollAreaOrientation::Vertical)
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .child(
                    view()
                        .flex()
                        .flex_col()
                        .w_full()
                        .min_w(px(0.0))
                        .p_5()
                        .gap(px(16.0))
                        .child(
                            view()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    text(move || state.settings_category.get().label())
                                        .text_lg()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || t.color(semantic::FOREGROUND)),
                                )
                                .child(
                                    text(move || state.settings_category.get().description())
                                        .text_xs()
                                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                                ),
                        )
                        .child(separator().orientation(Axis::Horizontal))
                        .child(dynamic(move || match state.settings_category.get() {
                            SettingsCategory::Appearance => {
                                render_appearance_category(state, t).into_element()
                            }
                            SettingsCategory::WindowBehavior => {
                                render_window_behavior_category(state, t).into_element()
                            }
                            SettingsCategory::ChartDefaults => {
                                render_chart_defaults_category(state, t).into_element()
                            }
                            SettingsCategory::DataAndAbout => {
                                render_data_and_about_category(state, t).into_element()
                            }
                        })),
                ),
        )
}

fn render_appearance_category(state: WorkspaceState, _t: Theme) -> impl IntoElement {
    let theme_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("外观主题"))
                .child(card_description().child(
                    "即时切换浅色、深色或跟随系统外观，主窗口与设置窗口同步生效并自动保存。",
                )),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(render_theme_choice(
                        state,
                        ThemeMode::Light,
                        "settings-win-theme-light",
                        "浅色",
                        icon_sun(14.0),
                    ))
                    .child(render_theme_choice(
                        state,
                        ThemeMode::Dark,
                        "settings-win-theme-dark",
                        "深色",
                        icon_moon(14.0),
                    ))
                    .child(render_theme_choice(
                        state,
                        ThemeMode::System,
                        "settings-win-theme-system",
                        "跟随系统",
                        icon_monitor(14.0),
                    )),
            ),
        );

    let candle_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("K 线涨跌配色"))
                .child(card_description().child(
                    "切换 K 线柱体与行情涨跌幅的配色习惯，主窗口图表实时更新并持久化保存。",
                )),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(render_candle_color_choice(
                        state,
                        CandleColorScheme::GreenUpRedDown,
                        "settings-win-color-green",
                        "绿涨红跌",
                    ))
                    .child(render_candle_color_choice(
                        state,
                        CandleColorScheme::RedUpGreenDown,
                        "settings-win-color-red",
                        "红涨绿跌",
                    )),
            ),
        );

    view()
        .test_id("settings-panel-appearance")
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(theme_card)
        .child(candle_card)
}

fn render_window_behavior_category(state: WorkspaceState, t: Theme) -> impl IntoElement {
    let close_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("窗口关闭行为"))
                .child(
                    card_description()
                        .child("选择点击主窗口右上角关闭按钮时最小化到系统托盘或直接退出应用。"),
                ),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(render_close_action_choice(
                        state,
                        CloseAction::MinimizeToTray,
                        "settings-win-close-tray",
                        "最小化到托盘（推荐）",
                    ))
                    .child(render_close_action_choice(
                        state,
                        CloseAction::Quit,
                        "settings-win-close-quit",
                        "直接退出",
                    )),
            ),
        );

    let behavior_notes_card = card()
        .w_full()
        .py_4()
        .gap(px(10.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("托盘常驻与快捷键说明"))
                .child(card_description().child(
                    "了解独立设置窗口与系统托盘的协同方式。",
                )),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        text("• 系统托盘常驻：启用“最小化到托盘”后，关闭主窗口将保留托盘图标以便随时恢复，同时自动收起本设置窗口。")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .child(
                        text("• Esc 快捷关闭：在独立设置窗口中按下 Esc 键可立即关闭设置窗口；在主窗口中按下 Esc 键可收起右侧工具栏。")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .child(
                        text("• 非模态独立窗口：设置窗口不会阻塞主窗口，可自由移动或与主窗口并排预览主题与图表改动。")
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    ),
            ),
        );

    view()
        .test_id("settings-panel-window")
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(close_card)
        .child(behavior_notes_card)
}

fn render_chart_defaults_category(state: WorkspaceState, t: Theme) -> impl IntoElement {
    let layers_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("图表默认图层"))
                .child(
                    card_description()
                        .child("所有图层开关与主窗口 K 线图表实时同步，并自动写入本地布局配置。"),
                ),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(render_chart_switch_row(
                        t,
                        "网格线",
                        "在主图背景显示价格与时间辅助网格线",
                        "settings-win-chart-grid",
                        move || state.chart_display.get().show_grid,
                        move |checked| {
                            state.update_chart_display(|prefs| prefs.show_grid = checked);
                        },
                    ))
                    .child(separator().orientation(Axis::Horizontal))
                    .child(render_chart_switch_row(
                        t,
                        "成交量副图",
                        "在主图下方显示与 K 线对齐的成交量柱状图",
                        "settings-win-chart-volume",
                        move || {
                            state.chart_display.get().effective_sub_indicator()
                                == SubIndicator::Volume
                        },
                        move |checked| {
                            state.update_chart_display(|prefs| {
                                prefs.show_volume = checked;
                                if checked {
                                    prefs.sub_indicator = SubIndicator::Volume;
                                } else if prefs.sub_indicator == SubIndicator::Volume {
                                    prefs.sub_indicator = SubIndicator::None;
                                }
                            });
                        },
                    ))
                    .child(separator().orientation(Axis::Horizontal))
                    .child(render_chart_switch_row(
                        t,
                        "高低点标注",
                        "自动标出当前视口区间内的最高价与最低价",
                        "settings-win-chart-high-low",
                        move || state.chart_display.get().show_high_low_markers,
                        move |checked| {
                            state.update_chart_display(|prefs| {
                                prefs.show_high_low_markers = checked;
                            });
                        },
                    ))
                    .child(separator().orientation(Axis::Horizontal))
                    .child(render_chart_switch_row(
                        t,
                        "最新价虚线",
                        "显示横跨主图的最新收盘价参考虚线与价格标签",
                        "settings-win-chart-last-price",
                        move || state.chart_display.get().show_last_price_line,
                        move |checked| {
                            state.update_chart_display(|prefs| {
                                prefs.show_last_price_line = checked;
                            });
                        },
                    ))
                    .child(separator().orientation(Axis::Horizontal))
                    .child(render_chart_switch_row(
                        t,
                        "左侧标的列表",
                        "在图表页面左侧显示带最新价与涨跌幅的本地自选观察栏",
                        "settings-win-chart-watchlist",
                        move || state.chart_display.get().show_watchlist,
                        move |checked| {
                            state.update_chart_display(|prefs| {
                                prefs.show_watchlist = checked;
                            });
                        },
                    )),
            ),
        );

    let overlays_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("主图叠加指标"))
                .child(
                    card_description()
                        .child("控制主图叠加的移动平均线与布林带通道，图表画布实时联动刷新。"),
                ),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(render_chart_switch_row(
                        t,
                        "MA 移动平均线",
                        "在主图叠加 MA7 / MA25 / MA99 简单移动平均线",
                        "settings-win-chart-ma",
                        move || state.chart_display.get().show_ma,
                        move |checked| {
                            state.update_chart_display(|prefs| prefs.show_ma = checked);
                        },
                    ))
                    .child(separator().orientation(Axis::Horizontal))
                    .child(render_chart_switch_row(
                        t,
                        "EMA 指数均线",
                        "在主图叠加 EMA12 / EMA26 指数平滑移动平均线",
                        "settings-win-chart-ema",
                        move || state.chart_display.get().show_ema,
                        move |checked| {
                            state.update_chart_display(|prefs| prefs.show_ema = checked);
                        },
                    ))
                    .child(separator().orientation(Axis::Horizontal))
                    .child(render_chart_switch_row(
                        t,
                        "BOLL 布林带",
                        "在主图叠加 BOLL(20, 2) 上中下轨通道线",
                        "settings-win-chart-boll",
                        move || state.chart_display.get().show_boll,
                        move |checked| {
                            state.update_chart_display(|prefs| prefs.show_boll = checked);
                        },
                    )),
            ),
        );

    let sub_indicator_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("副图指标"))
                .child(card_description().child(
                    "切换主图下方的副图分析面板，选择“成交量”或“隐藏”时自动与成交量开关保持同步。",
                )),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(8.0))
                    .child(render_sub_indicator_choice(
                        state,
                        SubIndicator::Volume,
                        "settings-win-sub-volume",
                    ))
                    .child(render_sub_indicator_choice(
                        state,
                        SubIndicator::Macd,
                        "settings-win-sub-macd",
                    ))
                    .child(render_sub_indicator_choice(
                        state,
                        SubIndicator::Rsi,
                        "settings-win-sub-rsi",
                    ))
                    .child(render_sub_indicator_choice(
                        state,
                        SubIndicator::None,
                        "settings-win-sub-none",
                    )),
            ),
        );

    view()
        .test_id("settings-panel-chart")
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(layers_card)
        .child(overlays_card)
        .child(sub_indicator_card)
}

fn render_data_and_about_category(state: WorkspaceState, t: Theme) -> impl IntoElement {
    let display_name = state.display_name.with(|name| name.clone());
    let build_info = delta_app::build_info("delta-desktop");
    let version = build_info
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or("0.0.0")
        .to_string();
    let channel_label = match BuildChannel::current() {
        BuildChannel::Release => "正式版 (release)",
        BuildChannel::Dev => "开发版 (dev)",
        BuildChannel::Source => "源码构建 (source)",
    };
    let storage_status = state.data_dir.with(|dir| match dir {
        Some(path) if path.exists() => "已初始化（通道隔离目录）",
        Some(_) => "已配置（等待首次写入）",
        None => "内存模式（未挂载数据目录）",
    });

    let data_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("本地数据摘要"))
                .child(card_description().child(
                    "统计当前通道隔离目录内缓存的本地 K 线数据集，支持即时刷新或跳转管理。",
                )),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .child(dynamic(move || {
                        let datasets = state.datasets.get();
                        let count = datasets.len();
                        let total_candles: usize = datasets
                            .iter()
                            .fold(0usize, |acc, ds| acc.saturating_add(ds.candle_count));
                        let total_bytes: u64 = datasets
                            .iter()
                            .fold(0u64, |acc, ds| acc.saturating_add(ds.file_size_bytes));
                        view()
                            .w_full()
                            .p_3()
                            .rounded(px(8.0))
                            .border(px(1.0))
                            .border_color(move || t.color(semantic::BORDER))
                            .bg(move || t.color(semantic::MUTED))
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(render_kv_row(t, "本地数据集数", format!("{count} 个")))
                            .child(render_kv_row(
                                t,
                                "累计 K 线数",
                                format!("{} 根", format_count_with_commas(total_candles)),
                            ))
                            .child(render_kv_row(t, "本地存储占用", format_bytes(total_bytes)))
                    }))
                    .child(
                        view()
                            .w_full()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                button()
                                    .test_id("settings-win-refresh-data")
                                    .variant(ButtonVariant::Outline)
                                    .size(Size::Sm)
                                    .on_press(move |_: &PressEvent| state.refresh_datasets())
                                    .child(
                                        view()
                                            .flex()
                                            .flex_row()
                                            .items_center()
                                            .gap(px(5.0))
                                            .child(icon_refresh(13.0))
                                            .child(text("刷新本地数据")),
                                    ),
                            )
                            .child(
                                button()
                                    .test_id("settings-win-goto-data")
                                    .variant(ButtonVariant::Default)
                                    .size(Size::Sm)
                                    .on_press(move |_: &PressEvent| {
                                        state.select_page(ActivePage::Data);
                                        state.focus_main_window();
                                    })
                                    .child("前往数据页面"),
                            ),
                    ),
            ),
        );

    let about_card = card()
        .w_full()
        .py_4()
        .gap(px(12.0))
        .child(
            card_header()
                .px_4()
                .child(card_title().child("关于应用"))
                .child(
                    card_description()
                        .child("纯 Rust NSH 桌面外壳，正式版与开发版严格按通道隔离本地数据。"),
                ),
        )
        .child(
            card_content().px_4().child(
                view()
                    .w_full()
                    .p_3()
                    .rounded(px(8.0))
                    .border(px(1.0))
                    .border_color(move || t.color(semantic::BORDER))
                    .bg(move || t.color(semantic::MUTED))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(render_kv_row(t, "应用名称", display_name))
                    .child(render_kv_row(t, "当前版本", format!("v{version}")))
                    .child(render_kv_row(t, "构建通道", channel_label.to_string()))
                    .child(render_kv_row(t, "通道隔离状态", storage_status.to_string())),
            ),
        );

    view()
        .test_id("settings-panel-about")
        .w_full()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(data_card)
        .child(about_card)
}

fn render_theme_choice(
    state: WorkspaceState,
    mode: ThemeMode,
    test_id: &'static str,
    label: &'static str,
    icon: impl IntoElement,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .flex_1()
        .size(Size::Sm)
        .variant(move || {
            if state.theme_mode.get() == mode {
                ButtonVariant::Default
            } else {
                ButtonVariant::Outline
            }
        })
        .selected(move || state.theme_mode.get() == mode)
        .on_press(move |_: &PressEvent| state.set_theme_mode(mode))
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .child(icon)
                .child(text(label)),
        )
}

fn render_candle_color_choice(
    state: WorkspaceState,
    scheme: CandleColorScheme,
    test_id: &'static str,
    label: &'static str,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .flex_1()
        .size(Size::Sm)
        .variant(move || {
            if state.chart_display.get().candle_colors == scheme {
                ButtonVariant::Default
            } else {
                ButtonVariant::Outline
            }
        })
        .selected(move || state.chart_display.get().candle_colors == scheme)
        .on_press(move |_: &PressEvent| {
            state.update_chart_display(|prefs| prefs.candle_colors = scheme);
        })
        .child(label)
}

fn render_sub_indicator_choice(
    state: WorkspaceState,
    indicator: SubIndicator,
    test_id: &'static str,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .flex_1()
        .size(Size::Sm)
        .variant(move || {
            if state.chart_display.get().effective_sub_indicator() == indicator {
                ButtonVariant::Default
            } else {
                ButtonVariant::Outline
            }
        })
        .selected(move || state.chart_display.get().effective_sub_indicator() == indicator)
        .on_press(move |_: &PressEvent| {
            state.update_chart_display(|prefs| {
                prefs.sub_indicator = indicator;
                prefs.show_volume = indicator == SubIndicator::Volume;
            });
        })
        .child(indicator.label())
}

fn render_close_action_choice(
    state: WorkspaceState,
    action: CloseAction,
    test_id: &'static str,
    label: &'static str,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .w_full()
        .size(Size::Sm)
        .variant(move || {
            if state.close_action.get() == action {
                ButtonVariant::Default
            } else {
                ButtonVariant::Outline
            }
        })
        .selected(move || state.close_action.get() == action)
        .on_press(move |_: &PressEvent| state.set_close_action(action))
        .child(label)
}

fn render_chart_switch_row(
    t: Theme,
    title: &'static str,
    subtitle: &'static str,
    test_id: &'static str,
    checked: impl Fn() -> bool + 'static,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    view()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .child(
            view()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(title)
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || t.color(semantic::FOREGROUND)),
                )
                .child(
                    text(subtitle)
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                ),
        )
        .child(
            switch()
                .test_id(test_id)
                .size(Size::Sm)
                .checked(checked)
                .accessibility_label(title)
                .on_change(move |v: &bool| on_toggle(*v)),
        )
}

fn render_kv_row(t: Theme, key: &'static str, value: String) -> impl IntoElement {
    view()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(
            text(key)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            text(value)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || t.color(semantic::FOREGROUND)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use delta_app::market_data::{
        Candle, DatasetKey, ExchangeId, MarketDataStore, MarketType, Timeframe,
    };
    use delta_app::{apply_process_quiet_guards, count_visible_windows_for_current_process};
    use nsh_core::geometry::size;
    use nsh_engine::{EngineConfig, Root};
    use nsh_testing::Headless;

    use crate::settings::{layout_config_path, load_or_default_layout};

    static SETTINGS_TEST_LOCK: Mutex<()> = Mutex::new(());
    static SETTINGS_TEST_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
    static SETTINGS_TEST_PAGE: Mutex<ActivePage> = Mutex::new(ActivePage::Chart);
    static SETTINGS_TEST_MAIN_FOCUS_NONCE: Mutex<u64> = Mutex::new(0);

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(tag: &str) -> Self {
            let path = std::env::var_os("DELTA_TEST_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join(format!(
                    "delta_settings_win_{tag}_{}",
                    uuid::Uuid::new_v4().simple()
                ));
            fs::create_dir_all(&path).expect("create settings window temp dir");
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
    fn SettingsWindowHarness() -> impl IntoElement {
        let dir = crate::lock_or_recover(&SETTINGS_TEST_DIR).clone();
        let layout = dir
            .as_deref()
            .map(|d| load_or_default_layout(d).0)
            .unwrap_or_default();
        let state = WorkspaceState::new("DELTA", dir, layout);
        effect(move || {
            *crate::lock_or_recover(&SETTINGS_TEST_PAGE) = state.active_page.get();
            *crate::lock_or_recover(&SETTINGS_TEST_MAIN_FOCUS_NONCE) = state.main_focus_nonce.get();
        });
        mount_settings_window_with_state(state)
    }

    #[test]
    fn settings_window_switches_all_categories_and_persists_without_clobbering_extra() {
        let _guard = crate::lock_or_recover(&SETTINGS_TEST_LOCK);
        apply_process_quiet_guards();

        let tmp = TempDirGuard::new("categories_persist");
        let layout_path = layout_config_path(&tmp.path);
        fs::create_dir_all(layout_path.parent().unwrap()).unwrap();
        fs::write(
            &layout_path,
            br#"{"version":1,"close_action":"minimize_to_tray","custom_extra_key":"keep-intact"}"#,
        )
        .unwrap();

        *crate::lock_or_recover(&SETTINGS_TEST_DIR) = Some(tmp.path.clone());
        *crate::lock_or_recover(&SETTINGS_TEST_PAGE) = ActivePage::Chart;
        *crate::lock_or_recover(&SETTINGS_TEST_MAIN_FOCUS_NONCE) = 0;

        let mut app = Headless::start(EngineConfig::new(Root::of::<SettingsWindowHarness>()))
            .expect("headless settings window starts");
        app.set_viewport(size(px(760.0), px(540.0)))
            .expect("set settings viewport");
        app.wait_for("id:delta-settings-window")
            .expect("settings window mounts");
        app.wait_for("id:settings-titlebar")
            .expect("settings titlebar mounts");
        app.wait_for("id:settings-category-sidebar")
            .expect("category sidebar mounts");

        // 1. Appearance (default category): toggle Dark theme & RedUpGreenDown candle colors.
        app.wait_for("id:settings-panel-appearance")
            .expect("appearance panel visible");
        app.press("id:settings-win-theme-dark")
            .expect("select Dark theme");
        app.press("id:settings-win-color-red")
            .expect("select RedUpGreenDown");

        // 2. WindowBehavior: switch category & select Quit close action.
        app.press("id:settings-cat-window")
            .expect("open WindowBehavior category");
        app.wait_for("id:settings-panel-window")
            .expect("window panel visible");
        app.press("id:settings-win-close-quit")
            .expect("select Quit close action");

        // 3. ChartDefaults: toggle chart switches and indicator controls.
        app.press("id:settings-cat-chart")
            .expect("open ChartDefaults category");
        app.wait_for("id:settings-panel-chart")
            .expect("chart defaults panel visible");
        app.press("id:settings-win-chart-grid")
            .expect("toggle show_grid off");
        app.press("id:settings-win-chart-volume")
            .expect("toggle show_volume off");
        app.press("id:settings-win-chart-high-low")
            .expect("toggle show_high_low_markers off");
        app.press("id:settings-win-chart-last-price")
            .expect("toggle show_last_price_line off");
        app.press("id:settings-win-chart-watchlist")
            .expect("toggle show_watchlist off");
        app.press("id:settings-win-chart-ma")
            .expect("toggle show_ma off");
        app.press("id:settings-win-chart-ema")
            .expect("toggle show_ema on");
        app.press("id:settings-win-chart-boll")
            .expect("toggle show_boll on");
        app.press("id:settings-win-sub-macd")
            .expect("select MACD sub-indicator");

        // 4. DataAndAbout: seed dataset on disk, refresh, and click goto-data.
        app.press("id:settings-cat-about")
            .expect("open DataAndAbout category");
        app.wait_for("id:settings-panel-about")
            .expect("data & about panel visible");
        assert!(app.screen().shows("0 个"));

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
                &[Candle {
                    open_time_ms: 1_736_121_600_000,
                    open: 95_000.0,
                    high: 95_200.0,
                    low: 94_900.0,
                    close: 95_100.0,
                    volume: 10.0,
                    quote_volume: 951_000.0,
                }],
                "https://www.okx.com",
            )
            .unwrap();
        app.press("id:settings-win-refresh-data")
            .expect("refresh local data summary");
        app.wait_for("text:1 个")
            .expect("dataset count updates after refresh");
        app.press("id:settings-win-goto-data")
            .expect("click goto data page");
        assert_eq!(
            *crate::lock_or_recover(&SETTINGS_TEST_PAGE),
            ActivePage::Data
        );
        assert_eq!(
            *crate::lock_or_recover(&SETTINGS_TEST_MAIN_FOCUS_NONCE),
            1,
            "clicking goto-data must request focusing the Main window"
        );

        // Verify persisted layout.json saved every setting and kept unknown extra keys intact.
        let (reloaded, fallback) = load_or_default_layout(&tmp.path);
        assert!(fallback.is_none());
        assert_eq!(reloaded.theme_mode, ThemeMode::Dark);
        assert_eq!(reloaded.close_action, CloseAction::Quit);
        assert_eq!(
            reloaded.chart_display.candle_colors,
            CandleColorScheme::RedUpGreenDown
        );
        assert!(!reloaded.chart_display.show_grid);
        assert!(!reloaded.chart_display.show_volume);
        assert!(!reloaded.chart_display.show_high_low_markers);
        assert!(!reloaded.chart_display.show_last_price_line);
        assert!(!reloaded.chart_display.show_watchlist);
        assert!(!reloaded.chart_display.show_ma);
        assert!(reloaded.chart_display.show_ema);
        assert!(reloaded.chart_display.show_boll);
        assert_eq!(reloaded.chart_display.sub_indicator, SubIndicator::Macd);
        assert_eq!(
            reloaded.chart_display.effective_sub_indicator(),
            SubIndicator::Macd
        );
        assert_eq!(reloaded.active_page, ActivePage::Data);
        assert_eq!(
            reloaded.extra.get("custom_extra_key"),
            Some(&serde_json::json!("keep-intact"))
        );

        *crate::lock_or_recover(&SETTINGS_TEST_DIR) = None;
        assert_eq!(count_visible_windows_for_current_process(), 0);
    }
}
