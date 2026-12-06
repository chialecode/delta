//! Settings page rendering (`nav.settings`): two-pane categorized settings workspace covering
//! appearance/theme, report preferences, AI model connection, window/tray behavior, local library
//! backup/export/restore/delete, and software updates.

use delta_app::{ModelConnection, ModelProtocol};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _,
};

use crate::components::{filter_pill, section_card, section_heading_with_subtitle, status_pill};
use crate::controller::UiAction;
use crate::i18n::{ChangeDirection, I18nCatalog, MarketColorConvention};
use crate::lifecycle::UpdateStatus;
use crate::theme::{Chrome, ChromePalette, ThemePreference};
use crate::tray::CloseAction;
use crate::ui_forms::{invalid, non_empty_path};
use crate::workbench::{CenterWorkspacePanel, SettingsTab, WorkbenchSharedState};

fn settings_tab_id(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Appearance => "settings-tab-appearance",
        SettingsTab::Preferences => "settings-tab-preferences",
        SettingsTab::AiModel => "settings-tab-ai_model",
        SettingsTab::WindowAndTray => "settings-tab-window_tray",
        SettingsTab::DataAndBackup => "settings-tab-data_backup",
        SettingsTab::AboutAndUpdates => "settings-tab-about_updates",
    }
}

fn settings_tab_description(tab: SettingsTab) -> &'static str {
    match tab {
        SettingsTab::Appearance => "切换浅色与深色视觉主题、行情涨跌配色习惯及界面语言",
        SettingsTab::Preferences => "设置资产汇总的默认报表币种与时间展示口径",
        SettingsTab::AiModel => "配置可选的 AI 复盘模型端点与凭据，本地记账、图表和训练独立可用",
        SettingsTab::WindowAndTray => "自定义点击窗口关闭按钮时的托盘驻留或退出行为",
        SettingsTab::DataAndBackup => "查看本地资料库路径，执行一致性备份、开放导出、恢复或清理",
        SettingsTab::AboutAndUpdates => "查看当前应用版本、运行通道与软件更新状态",
    }
}

fn theme_preview_swatch(is_dark: bool, cx: &App) -> Div {
    let p = ChromePalette::for_mode(is_dark);
    let border = if is_dark { p.hover } else { cx.theme().border };
    h_flex()
        .w(px(54.))
        .h(px(34.))
        .flex_none()
        .rounded(px(5.))
        .overflow_hidden()
        .border_1()
        .border_color(border)
        .bg(p.canvas)
        .child(
            // Mini left rail swatch
            v_flex()
                .w(px(12.))
                .h_full()
                .bg(p.shell)
                .border_r_1()
                .border_color(border)
                .p(px(3.))
                .gap(px(2.))
                .child(div().w_full().h(px(4.)).rounded(px(1.)).bg(p.blue))
                .child(div().w_full().h(px(3.)).rounded(px(1.)).bg(p.hover))
                .child(div().w_full().h(px(3.)).rounded(px(1.)).bg(p.hover)),
        )
        .child(
            // Mini canvas + card swatch
            v_flex()
                .flex_1()
                .h_full()
                .p(px(4.))
                .gap(px(3.))
                .child(
                    div()
                        .w_full()
                        .h(px(12.))
                        .rounded(px(2.))
                        .bg(p.surface)
                        .border_1()
                        .border_color(border),
                )
                .child(
                    h_flex()
                        .w_full()
                        .flex_1()
                        .gap(px(3.))
                        .child(div().flex_1().h_full().rounded(px(2.)).bg(p.surface))
                        .child(div().w(px(10.)).h_full().rounded(px(2.)).bg(p.blue_soft)),
                ),
        )
}

fn radio_indicator(active: bool, cx: &App) -> Div {
    h_flex()
        .size(px(16.))
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(999.))
        .border_1()
        .border_color(if active {
            cx.theme().primary
        } else {
            cx.theme().muted_foreground.opacity(0.5)
        })
        .bg(cx.theme().background)
        .when(active, |circle| {
            circle.child(div().size(px(8.)).rounded(px(999.)).bg(cx.theme().primary))
        })
}

fn kv_info_cell(
    label: &'static str,
    value: impl Into<SharedString>,
    monospace: bool,
    cx: &App,
) -> Div {
    let value = value.into();
    v_flex()
        .flex_1()
        .min_w(px(210.))
        .px_3()
        .py_2p5()
        .gap_1()
        .rounded(cx.theme().radius)
        .bg(Chrome::canvas(cx))
        .border_1()
        .border_color(Chrome::border_subtle(cx))
        .child(div().text_xs().text_color(Chrome::caption(cx)).child(label))
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .when(monospace, |el| {
                    el.font_family(cx.theme().mono_font_family.clone())
                })
                .child(value.clone())
                .test_text(value),
        )
}

impl CenterWorkspacePanel {
    pub(crate) fn render_settings(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_tab = state.layout.settings_tab;
        let model_configured = state.model_connection_settings.is_some();
        let update = crate::lifecycle::update_state();
        let update_ready = update
            .as_ref()
            .is_some_and(|u| matches!(u.status, UpdateStatus::Ready { .. }));
        let update_busy = update
            .as_ref()
            .is_some_and(|u| matches!(u.status, UpdateStatus::BusyConfirm { .. }));

        let detail_body: AnyElement = match active_tab {
            SettingsTab::Appearance => self
                .render_settings_appearance(state, cx)
                .into_any_element(),
            SettingsTab::Preferences => self
                .render_settings_preferences(state, cx)
                .into_any_element(),
            SettingsTab::AiModel => self.render_settings_ai_model(state, cx).into_any_element(),
            SettingsTab::WindowAndTray => self
                .render_settings_window_and_tray(state, cx)
                .into_any_element(),
            SettingsTab::DataAndBackup => self
                .render_settings_data_and_backup(state, cx)
                .into_any_element(),
            SettingsTab::AboutAndUpdates => self
                .render_settings_about_and_updates(state, update, cx)
                .into_any_element(),
        };

        let inline_error = state.ui_error.as_ref().map(|err| {
            let (fg, bg) = Chrome::badge_danger(cx);
            h_flex()
                .id("settings-inline-error")
                .test_support()
                .w_full()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .rounded(cx.theme().radius)
                .bg(bg)
                .border_1()
                .border_color(fg.opacity(0.4))
                .child(Icon::new(IconName::CircleX).small().text_color(fg))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_xs()
                        .text_color(cx.theme().foreground)
                        .child(format!("{}（{}）", err.message, err.code)),
                )
        });

        let detail_pane = v_flex()
            .id("settings-detail-pane")
            .flex_1()
            .min_w(px(0.))
            .max_w(px(920.))
            .gap_3()
            .child(
                v_flex()
                    .w_full()
                    .gap_0p5()
                    .pb_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(I18nCatalog::tr(active_tab.label_key())),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::caption(cx))
                            .child(settings_tab_description(active_tab)),
                    ),
            )
            .when_some(inline_error, |pane, banner| pane.child(banner))
            .child(detail_body);

        h_flex()
            .id("settings-form")
            .test_support()
            .w_full()
            .items_start()
            .gap_4()
            .child(self.render_settings_sidebar(
                active_tab,
                model_configured,
                update_ready,
                update_busy,
                cx,
            ))
            .child(detail_pane)
    }

    fn render_settings_sidebar(
        &self,
        active_tab: SettingsTab,
        model_configured: bool,
        update_ready: bool,
        update_busy: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut sidebar = v_flex()
            .id("settings-sidebar")
            .w(px(204.))
            .flex_none()
            .p_2()
            .gap_1()
            .bg(Chrome::surface(cx))
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .child(
                div()
                    .px_2p5()
                    .pt_1()
                    .pb_1p5()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(Chrome::caption(cx))
                    .child("设置分类"),
            );

        for &tab in SettingsTab::ALL {
            let active = active_tab == tab;
            let tab_id = settings_tab_id(tab);
            let label = I18nCatalog::tr(tab.label_key());
            let text_fg = if active {
                cx.theme().primary
            } else {
                Chrome::text_secondary(cx)
            };
            let icon_fg = if active {
                cx.theme().primary
            } else {
                Chrome::caption(cx)
            };
            let hover_bg = if active {
                cx.theme().list_active
            } else {
                Chrome::hover(cx)
            };
            let status_dot_color = match tab {
                SettingsTab::AiModel => Some(if model_configured {
                    cx.theme().success
                } else {
                    cx.theme().muted_foreground.opacity(0.45)
                }),
                SettingsTab::AboutAndUpdates if update_ready => Some(cx.theme().primary),
                SettingsTab::AboutAndUpdates if update_busy => Some(cx.theme().warning),
                _ => None,
            };

            let item = h_flex()
                .id(tab_id)
                .test_support()
                .aria_label(label)
                .relative()
                .w_full()
                .px_2p5()
                .py_2()
                .gap_2()
                .items_center()
                .justify_between()
                .rounded(cx.theme().radius)
                .cursor_pointer()
                .when(active, |el| el.bg(cx.theme().list_active))
                .hover(move |el| el.bg(hover_bg))
                .when(active, |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(0.))
                            .w(px(3.))
                            .h(px(18.))
                            .rounded(px(2.))
                            .bg(cx.theme().primary),
                    )
                })
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .min_w(px(0.))
                        .child(Icon::new(tab.icon()).small().text_color(icon_fg))
                        .child(
                            div()
                                .text_sm()
                                .text_color(text_fg)
                                .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                                .child(label)
                                .test_text(label),
                        ),
                )
                .when_some(status_dot_color, |row, dot_color| {
                    row.child(
                        div()
                            .size(px(7.))
                            .flex_none()
                            .rounded(px(999.))
                            .bg(dot_color),
                    )
                })
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel
                        .controller
                        .update(cx, |ctl, cx| ctl.set_settings_tab(tab, window, cx));
                }));

            sidebar = sidebar.child(item);
        }

        sidebar
    }

    fn render_settings_appearance(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme_mode = state.layout.theme_mode;
        let convention = state.layout.color_convention;
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let hover_border = cx.theme().primary.opacity(0.5);

        let theme_card = |id: &'static str,
                          mode: ThemePreference,
                          title: &'static str,
                          desc: &'static str,
                          icon: IconName,
                          cx: &mut Context<Self>| {
            let active = theme_mode == mode;
            let (card_bg, card_border) = if active {
                (Chrome::blue_soft(cx), cx.theme().primary)
            } else {
                (Chrome::canvas(cx), cx.theme().border)
            };
            let title_fg = if active {
                cx.theme().primary
            } else {
                cx.theme().foreground
            };
            h_flex()
                .id(id)
                .test_support()
                .aria_label(format!("{title} · {desc}"))
                .flex_1()
                .min_w(px(250.))
                .p_3()
                .gap_3()
                .items_center()
                .rounded(cx.theme().radius_lg)
                .border_1()
                .border_color(card_border)
                .bg(card_bg)
                .cursor_pointer()
                .hover(move |el| el.border_color(hover_border))
                .child(theme_preview_swatch(mode.is_dark(), cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_1()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(Icon::new(icon).small().text_color(title_fg))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(title_fg)
                                                .child(title)
                                                .test_text(title),
                                        ),
                                )
                                .when(active, |row| {
                                    row.child(status_pill("当前使用", info_fg, info_bg))
                                }),
                        )
                        .child(div().text_xs().text_color(Chrome::caption(cx)).child(desc)),
                )
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel
                        .controller
                        .update(cx, |ctl, cx| ctl.set_theme_mode(mode, window, cx));
                }))
        };

        let color_card = |id: &'static str,
                          target: MarketColorConvention,
                          title: &'static str,
                          subtitle: &'static str,
                          cx: &mut Context<Self>| {
            let active = convention == target;
            let (card_bg, card_border) = if active {
                (Chrome::blue_soft(cx), cx.theme().primary)
            } else {
                (Chrome::canvas(cx), cx.theme().border)
            };
            let title_fg = if active {
                cx.theme().primary
            } else {
                cx.theme().foreground
            };
            let (up_fg, up_bg) = target.colors(ChangeDirection::Up, cx);
            let (down_fg, down_bg) = target.colors(ChangeDirection::Down, cx);
            let mono = cx.theme().mono_font_family.clone();

            v_flex()
                .id(id)
                .test_support()
                .aria_label(title)
                .flex_1()
                .min_w(px(250.))
                .p_3()
                .gap_2()
                .rounded(cx.theme().radius_lg)
                .border_1()
                .border_color(card_border)
                .bg(card_bg)
                .cursor_pointer()
                .hover(move |el| el.border_color(hover_border))
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(title_fg)
                                .child(title)
                                .test_text(title),
                        )
                        .when(active, |row| {
                            row.child(status_pill("当前使用", info_fg, info_bg))
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(Chrome::caption(cx))
                        .child(subtitle),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .flex_wrap()
                        .child(status_pill("+6.8% ▲ 涨", up_fg, up_bg).font_family(mono.clone()))
                        .child(status_pill("-3.2% ▼ 跌", down_fg, down_bg).font_family(mono)),
                )
                .on_click(cx.listener(move |panel, _, window, cx| {
                    {
                        let mut state = crate::lock_or_recover(&panel.state);
                        state.layout.color_convention = target;
                    }
                    panel.dispatch(Ok(UiAction::SaveLayout), window, cx);
                    cx.notify();
                }))
        };

        let light_card = theme_card(
            "settings-theme-light",
            ThemePreference::Light,
            "浅色模式",
            "清爽分层白底，适合日间阅读",
            IconName::Sun,
            cx,
        );
        let dark_card = theme_card(
            "settings-theme-dark",
            ThemePreference::Dark,
            "深色模式",
            "深邃石板蓝，护眼看盘",
            IconName::Moon,
            cx,
        );

        let red_up_card = color_card(
            "settings-color-red-up",
            MarketColorConvention::RedUpGreenDown,
            "红涨绿跌（中国/港股习惯）",
            "上涨显示红色、下跌显示绿色",
            cx,
        );
        let green_up_card = color_card(
            "settings-color-green-up",
            MarketColorConvention::GreenUpRedDown,
            "绿涨红跌（美股/国际习惯）",
            "上涨显示绿色、下跌显示红色",
            cx,
        );

        let toggle_colors_btn = self.button(
            "settings-colors",
            "action.change_colors",
            |panel, window, cx| {
                {
                    let mut state = crate::lock_or_recover(&panel.state);
                    state.layout.color_convention = state.layout.color_convention.toggle();
                }
                panel.dispatch(Ok(UiAction::SaveLayout), window, cx);
                cx.notify();
            },
            cx,
        );

        let locale_code = state.layout.locale.as_str();
        let locale_label = match state.layout.locale {
            crate::i18n::Locale::ZhCn => "简体中文",
            crate::i18n::Locale::EnUs => "English (US)",
        };

        v_flex()
            .w_full()
            .gap_3()
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "主题模式",
                        "点击立即切换并保存到本地布局",
                        cx,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .flex_wrap()
                            .child(light_card)
                            .child(dark_card),
                    ),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "涨跌配色习惯",
                        "始终同时展示正负号与涨跌方向词",
                        cx,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_3()
                            .flex_wrap()
                            .child(red_up_card)
                            .child(green_up_card),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(Chrome::caption(cx))
                                    .child(format!(
                                        "当前配色：{}",
                                        convention.label(state.layout.locale)
                                    )),
                            )
                            .child(toggle_colors_btn),
                    ),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "界面语言",
                        "当前桌面端优先提供简体中文界面",
                        cx,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .px_3()
                            .py_2()
                            .rounded(cx.theme().radius)
                            .bg(Chrome::canvas(cx))
                            .border_1()
                            .border_color(Chrome::border_subtle(cx))
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().foreground)
                                            .child(locale_label),
                                    )
                                    .child(
                                        div().text_xs().text_color(Chrome::caption(cx)).child(
                                            "只读展示 · 金融术语与风险提示采用统一中文化口径",
                                        ),
                                    ),
                            )
                            .child(
                                status_pill(locale_code, neutral_fg, neutral_bg)
                                    .font_family(cx.theme().mono_font_family.clone()),
                            ),
                    ),
            )
    }

    fn render_settings_preferences(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let draft_currency = self
            .fields
            .value("form.report_currency", cx)
            .trim()
            .to_ascii_uppercase();
        let draft_timezone = self.fields.value("form.timezone", cx).trim().to_string();

        let currency_presets: &[(&'static str, &'static str, &'static str)] = &[
            ("settings-ccy-usd", "USD", "USD 美元"),
            ("settings-ccy-hkd", "HKD", "HKD 港币"),
            ("settings-ccy-cny", "CNY", "CNY 人民币"),
        ];
        let mut currency_pills = h_flex().w_full().gap_2().flex_wrap().items_center();
        for &(id, code, label) in currency_presets {
            let active = draft_currency == code;
            currency_pills = currency_pills.child(filter_pill(id, label, active, cx).on_click(
                cx.listener(move |panel, _, window, cx| {
                    panel.fields.set("form.report_currency", code, window, cx);
                    cx.notify();
                }),
            ));
        }

        let timezone_presets: &[(&'static str, &'static str, &'static str)] = &[
            (
                "settings-tz-shanghai",
                "Asia/Shanghai",
                "Asia/Shanghai · 北京时间",
            ),
            (
                "settings-tz-newyork",
                "America/New_York",
                "America/New_York · 美东时间",
            ),
            ("settings-tz-utc", "UTC", "UTC"),
        ];
        let mut timezone_pills = h_flex().w_full().gap_2().flex_wrap().items_center();
        for &(id, iana, label) in timezone_presets {
            let active = draft_timezone == iana;
            timezone_pills = timezone_pills.child(filter_pill(id, label, active, cx).on_click(
                cx.listener(move |panel, _, window, cx| {
                    panel.fields.set("form.timezone", iana, window, cx);
                    cx.notify();
                }),
            ));
        }

        let save_btn = Button::new("settings-save")
            .small()
            .primary()
            .label("保存报表与偏好")
            .on_click(cx.listener(|panel, _, window, cx| {
                panel.dispatch(
                    Ok(UiAction::Settings {
                        currency: panel.fields.value("form.report_currency", cx),
                        timezone: panel.fields.value("form.timezone", cx),
                    }),
                    window,
                    cx,
                );
            }));

        v_flex()
            .w_full()
            .gap_3()
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "默认报表币种",
                        format!("当前生效：{}", state.layout.report_currency),
                        cx,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::text_secondary(cx))
                            .child(
                                "跨市场资产将按历史参考汇率自动折算为所选报表币种汇总显示，不会修改原始成交账本。",
                            ),
                    )
                    .child(currency_pills)
                    .child(self.fields.row(&["form.report_currency"])),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "显示时区",
                        format!("当前生效：{}", state.layout.display_timezone),
                        cx,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::text_secondary(cx))
                            .child("决定界面中时间与交易日期的展示口径，支持任意标准 IANA 时区名称。"),
                    )
                    .child(timezone_pills)
                    .child(self.fields.row(&["form.timezone"]))
                    .child(
                        h_flex()
                            .w_full()
                            .pt_1()
                            .gap_3()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(Chrome::caption(cx))
                                    .child("保存后将立即按新口径刷新总览与报表。"),
                            )
                            .child(save_btn),
                    ),
            )
    }

    fn render_settings_ai_model(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (ok_fg, ok_bg) = Chrome::badge_success(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let (danger_fg, danger_bg) = Chrome::badge_danger(cx);

        let saved_conn = state.model_connection_settings.as_ref();
        let has_saved_secret = saved_conn.is_some_and(|c| c.credential_ref.is_some());

        let (status_pill_el, status_detail) = match saved_conn {
            Some(conn) => {
                let key_state = if conn.credential_ref.is_some() {
                    "已加密保存 API Key"
                } else {
                    "未保存 API Key（本地/免密端点可直接使用）"
                };
                (
                    status_pill(format!("已连接 · {}", conn.model_id), ok_fg, ok_bg),
                    format!(
                        "协议 {} · 地址 {} · {key_state}",
                        conn.protocol.as_str(),
                        conn.base_url
                    ),
                )
            }
            None => (
                status_pill(
                    "未配置 · 本地记账/图表/训练不受影响",
                    neutral_fg,
                    neutral_bg,
                ),
                "AI 复盘助手为可选能力，配置兼容 OpenAI 接口的模型后可在右侧面板发起核验复盘。"
                    .to_string(),
            ),
        };

        let current_protocol = self.fields.value("form.model_protocol", cx);
        let is_chat = current_protocol.trim() == "openai-chat-completions";
        let is_responses = !is_chat;

        let protocol_btn = |id: &'static str,
                            value: &'static str,
                            label: &'static str,
                            active: bool,
                            cx: &mut Context<Self>| {
            let (bg, fg) = if active {
                (cx.theme().tab_active, cx.theme().primary)
            } else {
                (cx.theme().tab_bar_segmented, Chrome::text_secondary(cx))
            };
            h_flex()
                .id(id)
                .test_support()
                .aria_label(label)
                .px_3()
                .py_1()
                .rounded(px(4.))
                .bg(bg)
                .when(active, |el| {
                    el.border_1()
                        .border_color(cx.theme().primary.opacity(0.4))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .text_xs()
                .text_color(fg)
                .cursor_pointer()
                .child(div().child(label).test_text(label))
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel.fields.set("form.model_protocol", value, window, cx);
                    cx.notify();
                }))
        };

        let protocol_segment = h_flex()
            .flex_none()
            .p_0p5()
            .gap_1()
            .rounded(cx.theme().radius)
            .bg(cx.theme().tab_bar_segmented)
            .border_1()
            .border_color(cx.theme().border)
            .child(protocol_btn(
                "settings-protocol-responses",
                "openai-responses",
                "OpenAI Responses",
                is_responses,
                cx,
            ))
            .child(protocol_btn(
                "settings-protocol-chat",
                "openai-chat-completions",
                "Chat Completions",
                is_chat,
                cx,
            ));

        let configure_btn = Button::new("model-configure")
            .small()
            .primary()
            .label(I18nCatalog::tr("action.save_connection"))
            .on_click(cx.listener(|panel, _, window, cx| {
                let result = (|| {
                    let protocol =
                        ModelProtocol::parse(&panel.fields.value("form.model_protocol", cx))
                            .map_err(|e| invalid(e.safe_message))?;
                    let saved = crate::lock_or_recover(&panel.state)
                        .model_connection_settings
                        .clone();
                    let id = saved
                        .as_ref()
                        .map(|connection| connection.id.clone())
                        .unwrap_or_else(|| panel.draft_model_connection_id.clone());
                    let mut connection =
                        saved.unwrap_or_else(|| ModelConnection::loopback(id, protocol, "", ""));
                    connection.protocol = protocol;
                    connection.base_url = panel.fields.value("form.base_url", cx);
                    connection.model_id = panel.fields.value("form.model_id", cx);
                    connection.context_window = panel
                        .fields
                        .value("form.context_window", cx)
                        .parse()
                        .map_err(|_| invalid("上下文窗口请填写正整数"))?;
                    connection.budget.max_output_tokens = panel
                        .fields
                        .value("form.output_tokens", cx)
                        .parse()
                        .map_err(|_| invalid("输出预算请填写正整数"))?;
                    let seconds: u64 = panel
                        .fields
                        .value("form.run_timeout", cx)
                        .parse()
                        .map_err(|_| invalid("超时请填写正整数秒"))?;
                    if seconds == 0
                        || connection.budget.max_output_tokens == 0
                        || connection.context_window == 0
                    {
                        return Err(invalid("上下文窗口、超时和输出预算必须大于零"));
                    }
                    connection.budget.max_run_duration_ms = seconds
                        .checked_mul(1000)
                        .ok_or_else(|| invalid("超时过大"))?;
                    connection.timeouts.total_ms = connection.budget.max_run_duration_ms;
                    let key = panel.fields.value("form.api_key", cx);
                    connection
                        .validate_endpoint()
                        .map_err(|e| invalid(e.safe_message))?;
                    Ok(UiAction::ConfigureModel {
                        connection,
                        secret: if key.trim().is_empty() {
                            None
                        } else {
                            Some(key)
                        },
                    })
                })();
                let valid = result.is_ok();
                panel.dispatch(result, window, cx);
                if valid {
                    panel.fields.set("form.api_key", "", window, cx);
                }
            }));

        let probe_btn = Button::new("model-probe")
            .small()
            .label("测试连通性")
            .on_click(cx.listener(|panel, _, window, cx| {
                panel.dispatch(Ok(UiAction::ProbeModel), window, cx);
            }));

        let probe_badge = if state.ui_notice.contains("模型文本流和正常终态已验证") {
            Some(status_pill("连通性测试通过", ok_fg, ok_bg))
        } else if state.ui_notice.contains("模型连接已保存") {
            Some(status_pill("连接已保存 · 可测试连通性", info_fg, info_bg))
        } else if state.ui_error.is_some() {
            Some(status_pill("连通性或配置未通过", danger_fg, danger_bg))
        } else {
            None
        };

        let ctx_val = self.fields.value("form.context_window", cx);
        let out_val = self.fields.value("form.output_tokens", cx);
        let timeout_val = self.fields.value("form.run_timeout", cx);
        let advanced_open = self.settings_show_ai_advanced;
        let adv_hover = Chrome::hover(cx);

        v_flex()
            .w_full()
            .gap_3()
            .child(
                section_card(cx)
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .flex_wrap()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Icon::new(IconName::Bot)
                                            .small()
                                            .text_color(Chrome::ai_accent(cx)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(cx.theme().foreground)
                                            .child("连接状态"),
                                    ),
                            )
                            .child(status_pill_el),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::caption(cx))
                            .child(status_detail),
                    ),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "基础连接配置",
                        "仅在主动点击复盘或测试时发送请求",
                        cx,
                    ))
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(Chrome::caption(cx))
                                    .child(I18nCatalog::tr("form.model_protocol")),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_3()
                                    .items_center()
                                    .flex_wrap()
                                    .child(protocol_segment)
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(Chrome::caption(cx))
                                            .child("推荐 OpenAI Responses；兼容中转或本地接口可选 Chat Completions"),
                                    ),
                            ),
                    )
                    .child(self.fields.row(&["form.base_url", "form.model_id"]))
                    .child(
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(self.fields.row(&["form.api_key"]))
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .child(
                                        Icon::new(IconName::Info)
                                            .xsmall()
                                            .text_color(Chrome::caption(cx)),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(Chrome::caption(cx))
                                            .child("仅通过 Windows DPAPI 本机加密保存，不写入明文也不回显；留空代表保留原密钥"),
                                    )
                                    .when(has_saved_secret, |row| {
                                        row.child(status_pill("本机已存加密密钥", ok_fg, ok_bg))
                                    }),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .pt_1()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(configure_btn)
                            .child(probe_btn)
                            .when_some(probe_badge, |row, badge| row.child(badge)),
                    ),
            )
            .child(
                section_card(cx)
                    .child(
                        h_flex()
                            .id("settings-ai-advanced-toggle")
                            .test_support()
                            .aria_label("高级运行预算")
                            .w_full()
                            .px_2()
                            .py_1p5()
                            .gap_2()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .rounded(cx.theme().radius)
                            .cursor_pointer()
                            .hover(move |el| el.bg(adv_hover))
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(
                                        Icon::new(IconName::Settings2)
                                            .small()
                                            .text_color(Chrome::caption(cx)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(cx.theme().foreground)
                                            .child(if advanced_open {
                                                "高级运行预算 ▾"
                                            } else {
                                                "高级运行预算 ▸"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(Chrome::caption(cx))
                                    .child(format!(
                                        "上下文 {ctx_val} · 输出 {out_val} · 超时 {timeout_val}s"
                                    )),
                            )
                            .on_click(cx.listener(|panel, _, _, cx| {
                                panel.settings_show_ai_advanced =
                                    !panel.settings_show_ai_advanced;
                                cx.notify();
                            })),
                    )
                    .when(advanced_open, |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(Chrome::caption(cx))
                                .child("限制单次 AI 复盘的上下文长度、最大输出 token 与运行超时时间，修改后请点击上方“保存模型连接”。"),
                        )
                        .child(self.fields.row(&[
                            "form.context_window",
                            "form.output_tokens",
                            "form.run_timeout",
                        ]))
                    }),
            )
    }

    fn render_settings_window_and_tray(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let close_action = state.layout.close_action;
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let hover_border = cx.theme().primary.opacity(0.5);

        let radio_card = |id: &'static str,
                          target: CloseAction,
                          title: &'static str,
                          description: &'static str,
                          cx: &mut Context<Self>| {
            let active = close_action == target;
            let (card_bg, card_border) = if active {
                (Chrome::blue_soft(cx), cx.theme().primary)
            } else {
                (Chrome::canvas(cx), cx.theme().border)
            };
            let title_fg = if active {
                cx.theme().primary
            } else {
                cx.theme().foreground
            };

            h_flex()
                .id(id)
                .test_support()
                .aria_label(title)
                .w_full()
                .p_3()
                .gap_3()
                .items_start()
                .rounded(cx.theme().radius_lg)
                .border_1()
                .border_color(card_border)
                .bg(card_bg)
                .cursor_pointer()
                .hover(move |el| el.border_color(hover_border))
                .child(div().pt_0p5().child(radio_indicator(active, cx)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_1()
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(title_fg)
                                        .child(title)
                                        .test_text(title),
                                )
                                .when(active, |row| {
                                    row.child(status_pill("已启用", info_fg, info_bg))
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(Chrome::text_secondary(cx))
                                .child(description),
                        ),
                )
                .on_click(cx.listener(move |panel, _, window, cx| {
                    {
                        let mut state = crate::lock_or_recover(&panel.state);
                        state.layout.close_action = target;
                    }
                    panel.dispatch(Ok(UiAction::SaveLayout), window, cx);
                    cx.notify();
                }))
        };

        let tray_card = radio_card(
            "settings-close-to-tray",
            CloseAction::MinimizeToTray,
            "最小化到系统托盘（推荐）",
            "点击窗口关闭按钮后隐藏到右下角托盘继续运行，随时单击图标恢复窗口。",
            cx,
        );
        let quit_card = radio_card(
            "settings-close-quit",
            CloseAction::Quit,
            "直接退出程序",
            "点击窗口关闭按钮时立即保存数据并彻底退出。",
            cx,
        );

        section_card(cx)
            .child(section_heading_with_subtitle(
                I18nCatalog::tr("settings.window"),
                "最小化按钮始终最小化到任务栏",
                cx,
            ))
            .child(
                div()
                    .id("settings-close-action-hint")
                    .test_support()
                    .text_xs()
                    .text_color(Chrome::caption(cx))
                    .child(I18nCatalog::tr("settings.close_action_hint")),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap_2p5()
                    .child(tray_card)
                    .child(quit_card),
            )
    }

    fn render_settings_data_and_backup(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (danger_fg, danger_bg) = Chrome::badge_danger(cx);
        let data_dir_text = state.data_dir.display().to_string();

        let backup_btn = Button::new("library-backup")
            .small()
            .primary()
            .label(I18nCatalog::tr("action.backup"))
            .on_click(cx.listener(|panel, _, window, cx| {
                let result = non_empty_path(
                    &panel.fields.value("form.backup_path", cx),
                    "请填写备份路径",
                )
                .map(UiAction::Backup);
                panel.dispatch(result, window, cx);
            }));

        let export_btn = self.button(
            "library-export",
            "action.export",
            |panel, window, cx| {
                let result = non_empty_path(
                    &panel.fields.value("form.export_path", cx),
                    "请填写导出路径",
                )
                .map(UiAction::Export);
                panel.dispatch(result, window, cx);
            },
            cx,
        );

        let restore_btn = self.button(
            "library-restore",
            "action.restore",
            |panel, window, cx| {
                let result = (|| {
                    Ok(UiAction::Restore {
                        backup: non_empty_path(
                            &panel.fields.value("form.restore_backup", cx),
                            "请填写备份文件路径",
                        )?,
                        target: non_empty_path(
                            &panel.fields.value("form.restore_target", cx),
                            "请填写恢复目标目录",
                        )?,
                    })
                })();
                panel.dispatch(result, window, cx);
            },
            cx,
        );

        let delete_preview_btn = self.button(
            "library-delete-preview",
            "action.delete_preview",
            |panel, window, cx| panel.dispatch(Ok(UiAction::DeletePreview), window, cx),
            cx,
        );

        let danger_zone_card = v_flex()
            .w_full()
            .rounded(cx.theme().radius_lg)
            .overflow_hidden()
            .bg(cx.theme().background)
            .border_1()
            .border_color(danger_fg.opacity(0.45))
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_2p5()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .bg(danger_bg)
                    .border_b_1()
                    .border_color(danger_fg.opacity(0.25))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::TriangleAlert).small().text_color(danger_fg))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(danger_fg)
                                    .child("危险操作区 · 删除本地资料库"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(danger_fg)
                            .child("不可逆操作，需先预览并输入编号确认"),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .p_4()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::text_secondary(cx))
                            .child("删除本地资料库将永久清除当前目录下的全部账本、笔记、附件与 AI 复盘记录并退出程序。建议先完成一致性备份。"),
                    )
                    .child(h_flex().gap_2().child(delete_preview_btn))
                    .children(state.deletion_preview.as_ref().into_iter().map(|preview| {
                        let preview_for_click = preview.clone();
                        v_flex()
                            .w_full()
                            .p_3()
                            .gap_2p5()
                            .rounded(cx.theme().radius)
                            .bg(Chrome::canvas(cx))
                            .border_1()
                            .border_color(danger_fg.opacity(0.35))
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(cx.theme().foreground)
                                    .child(format!(
                                        "{} · {} · {} 个账户 · {} 篇笔记 · {} 个附件 · {} 个会话 · {} 个文件 · {} 字节",
                                        preview.library_id,
                                        preview.target_data_dir.display(),
                                        preview.accounts,
                                        preview.notes,
                                        preview.attachments,
                                        preview.ai_sessions,
                                        preview.file_count,
                                        preview.total_bytes
                                    )),
                            )
                            .child(self.fields.row(&["form.delete_confirm"]))
                            .child(
                                h_flex().gap_2().child(
                                    Button::new("library-delete-confirm")
                                        .small()
                                        .danger()
                                        .label(I18nCatalog::tr("action.delete_confirm"))
                                        .on_click(cx.listener(move |panel, _, window, cx| {
                                            panel.dispatch(
                                                Ok(UiAction::DeleteLibrary {
                                                    preview: preview_for_click.clone(),
                                                    typed_id: panel
                                                        .fields
                                                        .value("form.delete_confirm", cx),
                                                }),
                                                window,
                                                cx,
                                            )
                                        })),
                                ),
                            )
                    })),
            );

        let data_notice = (state.ui_notice.starts_with("一致性备份已保存")
            || state.ui_notice.starts_with("开放格式已导出")
            || state.ui_notice.starts_with("已恢复到新目录"))
        .then(|| {
            let (ok_fg, ok_bg) = Chrome::badge_success(cx);
            h_flex()
                .w_full()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .rounded(cx.theme().radius)
                .bg(ok_bg)
                .border_1()
                .border_color(ok_fg.opacity(0.35))
                .child(Icon::new(IconName::CircleCheck).small().text_color(ok_fg))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .text_xs()
                        .text_color(cx.theme().foreground)
                        .child(state.ui_notice.clone()),
                )
        });

        v_flex()
            .w_full()
            .gap_3()
            .when_some(data_notice, |col, notice| col.child(notice))
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "本地资料库位置",
                        "正式版、开发版与源码运行数据严格隔离",
                        cx,
                    ))
                    .child(
                        div()
                            .id("settings-data-dir")
                            .test_support()
                            .w_full()
                            .px_3()
                            .py_2()
                            .rounded(cx.theme().radius)
                            .bg(Chrome::canvas(cx))
                            .border_1()
                            .border_color(cx.theme().border)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .text_color(cx.theme().foreground)
                            .child(data_dir_text.clone())
                            .test_text(data_dir_text),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::caption(cx))
                            .child("全部账本、历史行情缓存、交易笔记与布局配置均保存在本地目录。"),
                    ),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "一致性备份与开放导出",
                        I18nCatalog::tr("form.library_operations"),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(IconName::Info)
                                    .xsmall()
                                    .text_color(Chrome::caption(cx)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(0.))
                                    .text_xs()
                                    .text_color(Chrome::text_secondary(cx))
                                    .child("备份不含加密 API Key，恢复到新目录后需重新录入密钥。"),
                            ),
                    )
                    .child(self.fields.row(&["form.backup_path", "form.export_path"]))
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .child(backup_btn)
                            .child(export_btn),
                    ),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "从备份恢复",
                        "恢复到新的空目录并自动校验完整性，不覆盖现有资料库",
                        cx,
                    ))
                    .child(
                        self.fields
                            .row(&["form.restore_backup", "form.restore_target"]),
                    )
                    .child(h_flex().gap_2().child(restore_btn)),
            )
            .child(danger_zone_card)
    }

    fn render_settings_about_and_updates(
        &self,
        state: &WorkbenchSharedState,
        update: Option<crate::lifecycle::UpdateUiState>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let identity = delta_app::InstallIdentity::current();
        let display_name = identity
            .map(delta_app::InstallIdentity::display_name)
            .unwrap_or("DELTA (源码运行)");
        let channel_label = match identity {
            Some(delta_app::InstallIdentity::Release) => "正式版 (delta)",
            Some(delta_app::InstallIdentity::Dev) => "开发版 (delta-dev)",
            Some(delta_app::InstallIdentity::Test) => "测试版 (delta-test)",
            Some(delta_app::InstallIdentity::DevTest) => "开发测试版 (delta-dev-test)",
            None => "源码运行 (source)",
        };
        let fingerprint_full = delta_app::build_source_fingerprint();
        let fingerprint_short = &fingerprint_full[..fingerprint_full.len().min(12)];

        let update_text = update
            .as_ref()
            .map(crate::lifecycle::describe_update)
            .unwrap_or_else(|| "此构建不提供在线更新（源码运行）".into());
        let update_ready = update
            .as_ref()
            .is_some_and(|u| matches!(u.status, UpdateStatus::Ready { .. }));
        let update_busy = update
            .as_ref()
            .is_some_and(|u| matches!(u.status, UpdateStatus::BusyConfirm { .. }));
        let update_available = update
            .as_ref()
            .is_some_and(|u| !matches!(u.status, UpdateStatus::Unavailable { .. }));
        let auto_check = update.as_ref().is_some_and(|u| u.auto_check);

        let (ok_fg, ok_bg) = Chrome::badge_success(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
        let (danger_fg, danger_bg) = Chrome::badge_danger(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);

        let update_pill = match update.as_ref().map(|u| &u.status) {
            None | Some(UpdateStatus::Unavailable { .. }) => {
                status_pill("源码构建 · 无在线更新", neutral_fg, neutral_bg)
            }
            Some(UpdateStatus::Idle) => status_pill("尚未检查", neutral_fg, neutral_bg),
            Some(UpdateStatus::Checking) => status_pill("正在检查…", info_fg, info_bg),
            Some(UpdateStatus::UpToDate) => status_pill("已是最新版本", ok_fg, ok_bg),
            Some(UpdateStatus::Downloading { version }) => {
                status_pill(format!("正在下载 {version}"), info_fg, info_bg)
            }
            Some(UpdateStatus::Ready { version }) => {
                status_pill(format!("更新就绪 · {version}"), info_fg, info_bg)
            }
            Some(UpdateStatus::BusyConfirm { version, .. }) => {
                status_pill(format!("待确认更新 · {version}"), warn_fg, warn_bg)
            }
            Some(UpdateStatus::Applying { version }) => {
                status_pill(format!("正在安装 · {version}"), info_fg, info_bg)
            }
            Some(UpdateStatus::Failed { .. }) => status_pill("更新检查失败", danger_fg, danger_bg),
        };

        let data_dir = state.data_dir.clone();
        let data_dir_toggle = state.data_dir.clone();

        v_flex()
            .w_full()
            .gap_3()
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "应用版本信息",
                        I18nCatalog::tr("settings.about"),
                        cx,
                    ))
                    .child(
                        v_flex()
                            .id("settings-about")
                            .test_support()
                            .w_full()
                            .gap_2()
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(kv_info_cell("应用名称", display_name, false, cx))
                                    .child(kv_info_cell(
                                        "版本号",
                                        delta_app::app_version(),
                                        true,
                                        cx,
                                    )),
                            )
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(kv_info_cell("运行通道", channel_label, false, cx))
                                    .child(kv_info_cell("源码指纹", fingerprint_short, true, cx)),
                            ),
                    ),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        I18nCatalog::tr("settings.update"),
                        "安装更新前自动备份本地资料库",
                        cx,
                    ))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2p5()
                            .items_center()
                            .flex_wrap()
                            .child(update_pill)
                            .child(
                                div()
                                    .id("settings-update-status")
                                    .test_support()
                                    .flex_1()
                                    .min_w(px(200.))
                                    .text_xs()
                                    .text_color(Chrome::text_secondary(cx))
                                    .child(update_text.clone())
                                    .test_text(update_text),
                            ),
                    )
                    .when(update_available, |card| {
                        card.child(
                            h_flex()
                                .w_full()
                                .pt_1()
                                .gap_2()
                                .flex_wrap()
                                .child(
                                    Button::new("update-check")
                                        .small()
                                        .label(I18nCatalog::tr("action.check_update"))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            crate::lifecycle::start_check(data_dir.clone());
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    Button::new("update-auto-check")
                                        .small()
                                        .label(I18nCatalog::tr(if auto_check {
                                            "action.auto_check_on"
                                        } else {
                                            "action.auto_check_off"
                                        }))
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            crate::lifecycle::set_auto_check(
                                                data_dir_toggle.clone(),
                                                !auto_check,
                                            );
                                            cx.notify();
                                        })),
                                )
                                .when(update_ready, |row| {
                                    row.child(
                                        Button::new("update-apply")
                                            .small()
                                            .primary()
                                            .label(I18nCatalog::tr("action.apply_update"))
                                            .on_click(|_, _, _| {
                                                crate::lifecycle::APPLY_REQUESTED.store(
                                                    true,
                                                    std::sync::atomic::Ordering::SeqCst,
                                                )
                                            }),
                                    )
                                })
                                .when(update_busy, |row| {
                                    row.child(
                                        Button::new("update-apply-busy")
                                            .small()
                                            .warning()
                                            .label(I18nCatalog::tr("action.apply_update_busy"))
                                            .on_click(|_, _, _| {
                                                crate::lifecycle::APPLY_CONFIRMED_BUSY.store(
                                                    true,
                                                    std::sync::atomic::Ordering::SeqCst,
                                                );
                                                crate::lifecycle::APPLY_REQUESTED.store(
                                                    true,
                                                    std::sync::atomic::Ordering::SeqCst,
                                                );
                                            }),
                                    )
                                }),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use chrono::NaiveDate;
    use delta_app::{
        apply_process_quiet_guards, count_visible_windows_for_current_process, AppHost, AppService,
    };
    use gpui_kit::{px, size, TestAppContext};

    use crate::controller::WorkbenchUpdated;
    use crate::i18n::MarketColorConvention;
    use crate::test_support::{click_id, has_rendered_id, temp_test_dir};
    use crate::theme::ThemePreference;
    use crate::tray::CloseAction;
    use crate::workbench::{verification_app_paths, DeltaWorkbench, SettingsTab};

    #[gpui_kit::test]
    async fn categorized_settings_sidebar_tabs_and_controls_work(cx: &mut TestAppContext) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("settings_categorized", "tabs");
        let host = AppHost::from_service(
            AppService::open(verification_app_paths(&tmp), "USD", "USD", "UTC", true).unwrap(),
        );
        cx.update(gpui_kit::init);
        let (workbench, cx) = cx.add_window_view(|window, cx| {
            DeltaWorkbench::new(
                host.clone(),
                tmp.clone(),
                NaiveDate::from_ymd_opt(2026, 1, 15).unwrap(),
                window,
                cx,
            )
        });
        cx.simulate_resize(size(px(1400.), px(960.)));
        let (controller, center, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (
                view.controller.clone(),
                view.center_panel.clone(),
                Arc::clone(view.shared_state()),
            )
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        click_id(cx, "nav-btn-nav-settings");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        // Sidebar displays all 6 categories and defaults to Appearance.
        assert!(has_rendered_id(cx, "settings-form"));
        for tab_id in [
            "settings-tab-appearance",
            "settings-tab-preferences",
            "settings-tab-ai_model",
            "settings-tab-window_tray",
            "settings-tab-data_backup",
            "settings-tab-about_updates",
        ] {
            assert!(
                has_rendered_id(cx, tab_id),
                "expected sidebar tab '{tab_id}'"
            );
        }
        assert!(has_rendered_id(cx, "settings-theme-light"));
        assert!(has_rendered_id(cx, "settings-theme-dark"));
        assert!(has_rendered_id(cx, "settings-color-red-up"));
        assert!(has_rendered_id(cx, "settings-color-green-up"));
        assert!(has_rendered_id(cx, "settings-colors"));

        // Appearance: switch theme to Dark and color convention to GreenUpRedDown.
        click_id(cx, "settings-theme-dark");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().layout.theme_mode,
            ThemePreference::Dark
        );

        click_id(cx, "settings-color-green-up");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().layout.color_convention,
            MarketColorConvention::GreenUpRedDown
        );

        // Preferences: 1-click currency & timezone presets update fields and persist on save.
        click_id(cx, "settings-tab-preferences");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().layout.settings_tab,
            SettingsTab::Preferences
        );
        click_id(cx, "settings-ccy-hkd");
        click_id(cx, "settings-tz-shanghai");
        cx.update(|_, cx| {
            let panel = center.read(cx);
            assert_eq!(panel.fields.value("form.report_currency", cx), "HKD");
            assert_eq!(panel.fields.value("form.timezone", cx), "Asia/Shanghai");
        });
        click_id(cx, "settings-save");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(state.lock().unwrap().layout.report_currency, "HKD");
        assert_eq!(
            state.lock().unwrap().layout.display_timezone,
            "Asia/Shanghai"
        );

        // AI Model: protocol toggle syncs form.model_protocol; advanced budget starts collapsed.
        click_id(cx, "settings-tab-ai_model");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(has_rendered_id(cx, "model-configure"));
        assert!(has_rendered_id(cx, "model-probe"));
        assert!(has_rendered_id(cx, "settings-ai-advanced-toggle"));
        cx.update(|_, cx| assert!(!center.read(cx).settings_show_ai_advanced));

        click_id(cx, "settings-protocol-chat");
        cx.update(|_, cx| {
            assert_eq!(
                center.read(cx).fields.value("form.model_protocol", cx),
                "openai-chat-completions"
            );
        });
        click_id(cx, "settings-ai-advanced-toggle");
        cx.update(|_, cx| assert!(center.read(cx).settings_show_ai_advanced));

        // Window & Tray: radio cards persist D-37 close action.
        click_id(cx, "settings-tab-window_tray");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        click_id(cx, "settings-close-quit");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(state.lock().unwrap().layout.close_action, CloseAction::Quit);

        click_id(cx, "settings-close-to-tray");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state.lock().unwrap().layout.close_action,
            CloseAction::MinimizeToTray
        );

        // Data & Backup tab renders path + backup/export/restore/delete controls.
        click_id(cx, "settings-tab-data_backup");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(has_rendered_id(cx, "settings-data-dir"));
        assert!(has_rendered_id(cx, "library-backup"));
        assert!(has_rendered_id(cx, "library-export"));
        assert!(has_rendered_id(cx, "library-restore"));
        assert!(has_rendered_id(cx, "library-delete-preview"));

        // About & Updates tab renders version info and update status.
        click_id(cx, "settings-tab-about_updates");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(has_rendered_id(cx, "settings-about"));
        assert!(has_rendered_id(cx, "settings-update-status"));
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
