//! Data Center page rendering (`nav.data_center`): guided account creation with platform presets,
//! 3-step statement import preview/commit, public market/FX synchronization, and collapsible
//! portfolio grouping.

use std::collections::BTreeMap;

use delta_app::{StatementPreset, SyncRequest};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, App, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, Window,
};

use crate::components::{
    filter_pill, preset_chip, section_card, section_heading_with_subtitle, status_pill, MetricCard,
};
use crate::controller::UiAction;
use crate::i18n::{I18nCatalog, Locale};
use crate::theme::Chrome;
use crate::ui_forms::{date, invalid, names, non_empty_path};
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

#[derive(Clone, Copy)]
struct PlatformPreset {
    key: &'static str,
    title: &'static str,
    subtitle: &'static str,
    kind: &'static str,
    platform: &'static str,
    default_id: &'static str,
    default_name: &'static str,
    import_preset: &'static str,
}

const PLATFORM_PRESETS: &[PlatformPreset] = &[
    PlatformPreset {
        key: "futu",
        title: "富途牛牛",
        subtitle: "港美股券商",
        kind: "broker",
        platform: "futu",
        default_id: "FUTU-1",
        default_name: "富途牛牛账户",
        import_preset: "futu_csv",
    },
    PlatformPreset {
        key: "okx",
        title: "欧易 OKX",
        subtitle: "加密现货",
        kind: "exchange",
        platform: "okx",
        default_id: "OKX-1",
        default_name: "欧易 OKX 现货",
        import_preset: "okx_csv",
    },
    PlatformPreset {
        key: "binance",
        title: "币安 Binance",
        subtitle: "加密现货",
        kind: "exchange",
        platform: "binance",
        default_id: "BINANCE-1",
        default_name: "币安现货",
        import_preset: "binance_csv",
    },
    PlatformPreset {
        key: "ibkr",
        title: "盈透 IBKR",
        subtitle: "多市场券商",
        kind: "broker",
        platform: "ibkr",
        default_id: "IBKR-1",
        default_name: "盈透证券",
        import_preset: "ibkr_flex_xml",
    },
    PlatformPreset {
        key: "tiger",
        title: "老虎证券",
        subtitle: "美港股券商",
        kind: "broker",
        platform: "tiger",
        default_id: "TIGER-1",
        default_name: "老虎证券",
        import_preset: "tiger_csv",
    },
    PlatformPreset {
        key: "longbridge",
        title: "长桥证券",
        subtitle: "港美股券商",
        kind: "broker",
        platform: "longbridge",
        default_id: "LONGBRIDGE-1",
        default_name: "长桥证券",
        import_preset: "longbridge_csv",
    },
    PlatformPreset {
        key: "bank",
        title: "银行 / 现金",
        subtitle: "活期与法币",
        kind: "bank",
        platform: "bank",
        default_id: "CASH-1",
        default_name: "银行现金账户",
        import_preset: "generic_csv",
    },
    PlatformPreset {
        key: "manual",
        title: "手工账户",
        subtitle: "自定义记账",
        kind: "manual",
        platform: "manual",
        default_id: "MANUAL-1",
        default_name: "手工记账账户",
        import_preset: "generic_csv",
    },
];

const ACCOUNT_KIND_OPTIONS: &[(&str, &str)] = &[
    ("broker", "券商 broker"),
    ("exchange", "交易所 exchange"),
    ("bank", "银行 bank"),
    ("wallet", "钱包 wallet"),
    ("manual", "手工 manual"),
];

const IMPORT_PRESET_OPTIONS: &[(&str, &str, &str, StatementPreset)] = &[
    ("futu", "富途牛牛 CSV", "futu_csv", StatementPreset::FutuCsv),
    ("okx", "欧易 OKX CSV", "okx_csv", StatementPreset::OkxCsv),
    (
        "binance",
        "币安 CSV",
        "binance_csv",
        StatementPreset::BinanceCsv,
    ),
    (
        "ibkr",
        "盈透 Flex XML",
        "ibkr_flex_xml",
        StatementPreset::IbkrFlexXml,
    ),
    ("tiger", "老虎 CSV", "tiger_csv", StatementPreset::TigerCsv),
    (
        "longbridge",
        "长桥 CSV",
        "longbridge_csv",
        StatementPreset::LongbridgeCsv,
    ),
    (
        "generic",
        "通用 CSV",
        "generic_csv",
        StatementPreset::GenericCsv,
    ),
];

fn import_preset_friendly_label(preset: Option<StatementPreset>, raw: &str) -> String {
    if let Some(p) = preset {
        if let Some((_, label, _, _)) = IMPORT_PRESET_OPTIONS
            .iter()
            .find(|(_, _, _, expected)| *expected == p)
        {
            return (*label).to_string();
        }
        return match p {
            StatementPreset::SchwabCsv => "嘉信 Schwab CSV".to_string(),
            StatementPreset::EastMoneyCsv => "东方财富 CSV".to_string(),
            StatementPreset::IbkrActivityCsv => "盈透 Activity CSV".to_string(),
            _ => p.as_str().to_string(),
        };
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        "未选择格式".to_string()
    } else {
        trimmed.to_string()
    }
}

fn platform_display_label(provider: &str) -> String {
    let normalized = provider.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "futu" => "富途牛牛".to_string(),
        "okx" => "欧易 OKX".to_string(),
        "binance" => "币安 Binance".to_string(),
        "ibkr" => "盈透 IBKR".to_string(),
        "tiger" => "老虎证券".to_string(),
        "longbridge" | "longport" => "长桥证券".to_string(),
        "bank" => "银行 / 现金".to_string(),
        "manual" | "" => "手工账户".to_string(),
        _ => provider.trim().to_string(),
    }
}

fn account_kind_display_label(kind: &str) -> &'static str {
    match kind.trim().to_ascii_lowercase().as_str() {
        "broker" => "券商",
        "exchange" => "交易所",
        "bank" => "银行",
        "wallet" => "钱包",
        "spot" => "现货",
        _ => "手工",
    }
}

fn account_status_display(
    status: &str,
    cx: &App,
) -> (&'static str, gpui_kit::Hsla, gpui_kit::Hsla) {
    if status.eq_ignore_ascii_case("active") {
        let (fg, bg) = Chrome::badge_success(cx);
        ("启用中", fg, bg)
    } else {
        let (fg, bg) = Chrome::badge_neutral(cx);
        ("已停用", fg, bg)
    }
}

fn default_import_preset_for_provider(provider: &str) -> Option<&'static str> {
    match provider.trim().to_ascii_lowercase().as_str() {
        "futu" => Some("futu_csv"),
        "okx" => Some("okx_csv"),
        "binance" => Some("binance_csv"),
        "ibkr" => Some("ibkr_flex_xml"),
        "tiger" => Some("tiger_csv"),
        "longbridge" | "longport" => Some("longbridge_csv"),
        "bank" | "manual" => Some("generic_csv"),
        _ => None,
    }
}

fn is_auto_filled_account_id(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.is_empty() || PLATFORM_PRESETS.iter().any(|p| p.default_id == trimmed)
}

fn is_auto_filled_account_name(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.is_empty() || PLATFORM_PRESETS.iter().any(|p| p.default_name == trimmed)
}

impl CenterWorkspacePanel {
    pub(crate) fn render_data_center(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .id("data-center-form")
            .test_support()
            .w_full()
            .gap_4()
            .child(self.render_accounts_card(state, cx))
            .child(self.render_import_card(state, cx))
            .child(self.render_sync_card(state, cx))
            .child(self.render_portfolio_card(state, cx))
    }

    fn render_accounts_card(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let text_secondary = Chrome::text_secondary(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let show_form = state.accounts.is_empty() || self.data_center_show_account_form;
        let current_kind = self
            .fields
            .value("form.account_kind", cx)
            .trim()
            .to_ascii_lowercase();
        let current_platform = self.fields.value("form.platform", cx);
        let hover_bg = Chrome::hover(cx);

        section_card(cx)
            .id("data-center-accounts-card")
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .w(px(3.))
                                    .h(px(14.))
                                    .rounded(px(2.))
                                    .bg(cx.theme().primary),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().foreground)
                                    .child("我的账户"),
                            )
                            .child(status_pill(
                                format!("{} 个账户", state.accounts.len()),
                                info_fg,
                                info_bg,
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(caption)
                                    .child("仅在本地建立账本标识，无需登录任何券商账号"),
                            )
                            .when(!state.accounts.is_empty(), |row| {
                                row.child(
                                    Button::new("data-center-toggle-account-form")
                                        .when(!show_form, |b| b.primary())
                                        .when(show_form, |b| b.secondary())
                                        .xsmall()
                                        .label(if show_form {
                                            "收起建账表单"
                                        } else {
                                            "+ 添加新账户"
                                        })
                                        .on_click(cx.listener(|panel, _, _, cx| {
                                            panel.data_center_show_account_form =
                                                !panel.data_center_show_account_form;
                                            cx.notify();
                                        })),
                                )
                            }),
                    ),
            )
            .when(!state.accounts.is_empty(), |card| {
                card.child(
                    h_flex()
                        .id("data-center-accounts-list")
                        .w_full()
                        .flex_wrap()
                        .gap_2p5()
                        .children(state.accounts.iter().map(|acc| {
                            let acc_id = acc.id.clone();
                            let acc_provider = acc.provider.clone();
                            let (status_label, status_fg, status_bg) =
                                account_status_display(&acc.status, cx);
                            let platform_label = platform_display_label(&acc.provider);
                            let kind_label = account_kind_display_label(&acc.account_type);
                            let display_name = if acc.name.trim().is_empty() {
                                acc.id.clone()
                            } else {
                                acc.name.clone()
                            };
                            v_flex()
                                .id(SharedString::from(format!("account-card-{}", acc.id)))
                                .flex_1()
                                .min_w(px(260.))
                                .p_3()
                                .gap_2()
                                .bg(Chrome::canvas(cx))
                                .border_1()
                                .border_color(cx.theme().border)
                                .rounded(cx.theme().radius_lg)
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_baseline()
                                                .flex_wrap()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .text_color(cx.theme().foreground)
                                                        .child(display_name),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(
                                                            cx.theme().mono_font_family.clone(),
                                                        )
                                                        .text_color(caption)
                                                        .child(acc.id.clone()),
                                                ),
                                        )
                                        .child(status_pill(status_label, status_fg, status_bg)),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .gap_1p5()
                                                .items_center()
                                                .child(status_pill(
                                                    platform_label,
                                                    info_fg,
                                                    info_bg,
                                                ))
                                                .child(status_pill(
                                                    kind_label, neutral_fg, neutral_bg,
                                                )),
                                        )
                                        .child(
                                            Button::new(SharedString::from(format!(
                                                "account-import-{}",
                                                acc.id
                                            )))
                                            .xsmall()
                                            .secondary()
                                            .label("导入账单")
                                            .on_click(cx.listener(move |panel, _, window, cx| {
                                                panel.fields.set(
                                                    "form.import_account",
                                                    acc_id.clone(),
                                                    window,
                                                    cx,
                                                );
                                                if let Some(preset) =
                                                    default_import_preset_for_provider(
                                                        &acc_provider,
                                                    )
                                                {
                                                    panel.fields.set(
                                                        "form.import_preset",
                                                        preset,
                                                        window,
                                                        cx,
                                                    );
                                                }
                                                cx.notify();
                                            })),
                                        ),
                                )
                        })),
                )
            })
            .when(show_form, |card| {
                card.child(
                    v_flex()
                        .id("data-center-account-form")
                        .w_full()
                        .gap_3()
                        .when(!state.accounts.is_empty(), |box_el| {
                            box_el
                                .pt_3()
                                .border_t_1()
                                .border_color(Chrome::border_subtle(cx))
                        })
                        .child(
                            // Step 1: 1-click Platform Preset grid
                            v_flex()
                                .w_full()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .flex_wrap()
                                        .child(status_pill("步骤 1", info_fg, info_bg))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child("选择常用平台"),
                                        )
                                        .child(
                                            div().text_xs().text_color(caption).child(
                                                "点击卡片自动预填账户类型、平台标识与账单格式",
                                            ),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .id("data-center-platform-presets")
                                        .w_full()
                                        .flex_wrap()
                                        .gap_2()
                                        .children(PLATFORM_PRESETS.iter().map(|preset| {
                                            let preset = *preset;
                                            let active =
                                                self.data_center_selected_platform == preset.key;
                                            preset_chip(
                                                SharedString::from(format!(
                                                    "platform-preset-{}",
                                                    preset.key
                                                )),
                                                preset.title,
                                                preset.subtitle,
                                                active,
                                                cx,
                                            )
                                            .min_w(px(136.))
                                            .flex_1()
                                            .on_click(
                                                cx.listener(move |panel, _, window, cx| {
                                                    let cur_id =
                                                        panel.fields.value("form.account_id", cx);
                                                    if is_auto_filled_account_id(&cur_id) {
                                                        panel.fields.set(
                                                            "form.account_id",
                                                            preset.default_id,
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                    let cur_name =
                                                        panel.fields.value("form.account_name", cx);
                                                    if is_auto_filled_account_name(&cur_name) {
                                                        panel.fields.set(
                                                            "form.account_name",
                                                            preset.default_name,
                                                            window,
                                                            cx,
                                                        );
                                                    }
                                                    panel.fields.set(
                                                        "form.account_kind",
                                                        preset.kind,
                                                        window,
                                                        cx,
                                                    );
                                                    panel.fields.set(
                                                        "form.platform",
                                                        preset.platform,
                                                        window,
                                                        cx,
                                                    );
                                                    panel.fields.set(
                                                        "form.import_preset",
                                                        preset.import_preset,
                                                        window,
                                                        cx,
                                                    );
                                                    panel.data_center_selected_platform =
                                                        preset.key.to_string();
                                                    cx.notify();
                                                }),
                                            )
                                        })),
                                ),
                        )
                        .child(
                            // Step 2: Account info + kind selector + actions
                            v_flex()
                                .w_full()
                                .gap_2p5()
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .flex_wrap()
                                        .child(status_pill("步骤 2", info_fg, info_bg))
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child("填写账户信息并创建"),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .gap_3()
                                        .items_start()
                                        .flex_wrap()
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w(px(200.))
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(text_secondary)
                                                        .child("账户名称"),
                                                )
                                                .child(
                                                    Input::new(
                                                        self.fields.get("form.account_name"),
                                                    )
                                                    .small()
                                                    .accessibility_id("form.account_name")
                                                    .aria_label(I18nCatalog::tr(
                                                        "form.account_name",
                                                    )),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(caption)
                                                        .child("用于在总览和筛选栏中直观识别账户"),
                                                ),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w(px(200.))
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(text_secondary)
                                                        .child("账户标识 ID"),
                                                )
                                                .child(
                                                    Input::new(self.fields.get("form.account_id"))
                                                        .small()
                                                        .accessibility_id("form.account_id")
                                                        .aria_label(I18nCatalog::tr(
                                                            "form.account_id",
                                                        )),
                                                )
                                                .child(
                                                    div().text_xs().text_color(caption).child(
                                                        "可直接使用预设生成的标识，也可自定义",
                                                    ),
                                                ),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .w_full()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(caption)
                                                .pr_1()
                                                .child("账户类型"),
                                        )
                                        .children(ACCOUNT_KIND_OPTIONS.iter().map(
                                            |(kind_val, label)| {
                                                let kind_val = *kind_val;
                                                let active = current_kind == kind_val;
                                                filter_pill(
                                                    SharedString::from(format!(
                                                        "account-kind-{kind_val}"
                                                    )),
                                                    *label,
                                                    active,
                                                    cx,
                                                )
                                                .on_click(cx.listener(
                                                    move |panel, _, window, cx| {
                                                        panel.fields.set(
                                                            "form.account_kind",
                                                            kind_val,
                                                            window,
                                                            cx,
                                                        );
                                                        cx.notify();
                                                    },
                                                ))
                                            },
                                        ))
                                        .child(div().flex_1())
                                        .child(
                                            h_flex()
                                                .id("data-center-advanced-platform-toggle")
                                                .test_support()
                                                .items_center()
                                                .gap_1()
                                                .px_2()
                                                .py_1()
                                                .rounded(cx.theme().radius)
                                                .cursor_pointer()
                                                .text_xs()
                                                .text_color(caption)
                                                .hover(move |el| el.bg(hover_bg))
                                                .on_click(cx.listener(|panel, _, _, cx| {
                                                    panel.data_center_show_advanced_id =
                                                        !panel.data_center_show_advanced_id;
                                                    cx.notify();
                                                }))
                                                .child(
                                                    Icon::new(
                                                        if self.data_center_show_advanced_id {
                                                            IconName::ChevronDown
                                                        } else {
                                                            IconName::ChevronRight
                                                        },
                                                    )
                                                    .xsmall(),
                                                )
                                                .child(format!(
                                                    "平台标识: {}",
                                                    if current_platform.trim().is_empty() {
                                                        "manual"
                                                    } else {
                                                        current_platform.trim()
                                                    }
                                                )),
                                        ),
                                )
                                .when(self.data_center_show_advanced_id, |form| {
                                    form.child(
                                        self.fields.row(&["form.account_kind", "form.platform"]),
                                    )
                                })
                                .child(
                                    h_flex()
                                        .w_full()
                                        .pt_1()
                                        .gap_2()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            Button::new("account-save")
                                                .primary()
                                                .small()
                                                .label("保存并创建账户")
                                                .on_click(cx.listener(|panel, _, window, cx| {
                                                    panel.dispatch(
                                                        Ok(UiAction::Account {
                                                            id: panel
                                                                .fields
                                                                .value("form.account_id", cx),
                                                            name: panel
                                                                .fields
                                                                .value("form.account_name", cx),
                                                            kind: panel
                                                                .fields
                                                                .value("form.account_kind", cx),
                                                            platform: panel
                                                                .fields
                                                                .value("form.platform", cx),
                                                            status: "active".into(),
                                                        }),
                                                        window,
                                                        cx,
                                                    );
                                                })),
                                        )
                                        .when(state.accounts.is_empty(), |row| {
                                            row.child(
                                                Button::new("load-offline-example")
                                                    .secondary()
                                                    .small()
                                                    .label("载入离线示例体验")
                                                    .on_click(cx.listener(
                                                        |panel, _, window, cx| {
                                                            panel.dispatch(
                                                                Ok(UiAction::SeedExample),
                                                                window,
                                                                cx,
                                                            );
                                                        },
                                                    )),
                                            )
                                        }),
                                ),
                        ),
                )
            })
    }

    fn render_import_card(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let preview = state.import_preview.as_ref();
        let caption = Chrome::caption(cx);
        let text_secondary = Chrome::text_secondary(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (success_fg, success_bg) = Chrome::badge_success(cx);
        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
        let (danger_fg, danger_bg) = Chrome::badge_danger(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let sim_accent = Chrome::sim_accent(cx);
        let sim_soft = Chrome::sim_accent_soft(cx);

        let current_import_acc = self.fields.value("form.import_account", cx);
        let current_preset_raw = self.fields.value("form.import_preset", cx);
        let current_preset = StatementPreset::parse(&current_preset_raw);
        let effective_import_acc = if !current_import_acc.trim().is_empty() {
            Some(current_import_acc.trim().to_string())
        } else if state.accounts.len() == 1 {
            Some(state.accounts[0].id.clone())
        } else {
            None
        };
        let effective_account_display = effective_import_acc.as_deref().map(|id| {
            state
                .accounts
                .iter()
                .find(|a| a.id == id)
                .map(|a| {
                    if a.name.trim().is_empty() {
                        a.id.clone()
                    } else {
                        format!("{} ({})", a.name, a.id)
                    }
                })
                .unwrap_or_else(|| id.to_string())
        });
        let is_friendly_preset = current_preset.is_some_and(|p| {
            IMPORT_PRESET_OPTIONS
                .iter()
                .any(|(_, _, _, expected)| *expected == p)
        });
        let preset_label = import_preset_friendly_label(current_preset, &current_preset_raw);
        let show_manual_import_ids =
            state.accounts.is_empty() || !is_friendly_preset || self.data_center_show_advanced_id;
        let hover_bg = Chrome::hover(cx);
        let has_preview = preview.is_some();
        let has_committed = state.last_import_receipt.is_some();

        let (step1_fg, step1_bg) = if effective_import_acc.is_some() && current_preset.is_some() {
            (success_fg, success_bg)
        } else {
            (info_fg, info_bg)
        };
        let (step2_fg, step2_bg) = if has_preview {
            (success_fg, success_bg)
        } else {
            (info_fg, info_bg)
        };
        let (step3_fg, step3_bg) = if has_committed {
            (success_fg, success_bg)
        } else if has_preview {
            (info_fg, info_bg)
        } else {
            (neutral_fg, neutral_bg)
        };

        section_card(cx)
            .id("data-center-import-card")
            .child(section_heading_with_subtitle(
                I18nCatalog::tr("form.import"),
                "先预览校验再确认入账，自动检测重复记录并保留原始行",
                cx,
            ))
            .child(
                // 3-step numbered guide bar
                h_flex()
                    .id("data-center-import-steps")
                    .w_full()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(status_pill("① 选账户与格式", step1_fg, step1_bg))
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .xsmall()
                            .text_color(caption),
                    )
                    .child(status_pill("② 选择文件并预览校验", step2_fg, step2_bg))
                    .child(
                        Icon::new(IconName::ChevronRight)
                            .xsmall()
                            .text_color(caption),
                    )
                    .child(status_pill("③ 确认入账", step3_fg, step3_bg)),
            )
            .when(!state.accounts.is_empty(), |card| {
                card.child(
                    h_flex()
                        .w_full()
                        .gap_1p5()
                        .items_center()
                        .flex_wrap()
                        .child(div().text_xs().text_color(caption).pr_1().child("目标账户"))
                        .children(state.accounts.iter().map(|acc| {
                            let acc_id = acc.id.clone();
                            let acc_provider = acc.provider.clone();
                            let active = effective_import_acc.as_deref() == Some(acc.id.as_str());
                            let label = if acc.name.trim().is_empty() {
                                acc.id.clone()
                            } else {
                                format!("{} ({})", acc.name, acc.id)
                            };
                            filter_pill(
                                SharedString::from(format!("import-target-{}", acc.id)),
                                label,
                                active,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |panel, _, window, cx| {
                                    panel.fields.set(
                                        "form.import_account",
                                        acc_id.clone(),
                                        window,
                                        cx,
                                    );
                                    if let Some(preset) =
                                        default_import_preset_for_provider(&acc_provider)
                                    {
                                        panel.fields.set("form.import_preset", preset, window, cx);
                                    }
                                    cx.notify();
                                },
                            ))
                        })),
                )
            })
            .child(
                // Friendly 1-click import preset pills
                h_flex()
                    .id("data-center-import-presets")
                    .w_full()
                    .gap_1p5()
                    .items_center()
                    .flex_wrap()
                    .child(div().text_xs().text_color(caption).pr_1().child("账单格式"))
                    .children(IMPORT_PRESET_OPTIONS.iter().map(
                        |(key, label, value, expected_preset)| {
                            let value = *value;
                            let active = current_preset == Some(*expected_preset);
                            filter_pill(
                                SharedString::from(format!("import-preset-{key}")),
                                *label,
                                active,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |panel, _, window, cx| {
                                    panel.fields.set("form.import_preset", value, window, cx);
                                    cx.notify();
                                },
                            ))
                        },
                    )),
            )
            .child(
                // Clean file path input + active target/format summary; raw identifier boxes stay
                // tucked away while a friendly preset pill & known account are selected.
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex().w_full().gap_3().items_end().flex_wrap().child(
                            v_flex()
                                .flex_1()
                                .min_w(px(260.))
                                .gap_1()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .flex_wrap()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(text_secondary)
                                                .child(I18nCatalog::tr("form.import_path")),
                                        )
                                        .child(
                                            h_flex()
                                                .id("import-active-summary")
                                                .test_support()
                                                .gap_1p5()
                                                .items_center()
                                                .flex_wrap()
                                                .child(match &effective_account_display {
                                                    Some(acc_label) => status_pill(
                                                        format!("导入至：{acc_label}"),
                                                        info_fg,
                                                        info_bg,
                                                    ),
                                                    None => status_pill(
                                                        if state.accounts.is_empty() {
                                                            "请先在上方创建账户"
                                                        } else {
                                                            "请点击上方选择目标账户"
                                                        },
                                                        warn_fg,
                                                        warn_bg,
                                                    ),
                                                })
                                                .child(status_pill(
                                                    format!("格式：{preset_label}"),
                                                    neutral_fg,
                                                    neutral_bg,
                                                ))
                                                .child(
                                                    h_flex()
                                                        .id("import-manual-fields-toggle")
                                                        .test_support()
                                                        .items_center()
                                                        .gap_0p5()
                                                        .px_1p5()
                                                        .py_0p5()
                                                        .rounded(cx.theme().radius)
                                                        .cursor_pointer()
                                                        .text_xs()
                                                        .text_color(caption)
                                                        .hover(move |el| el.bg(hover_bg))
                                                        .on_click(cx.listener(|panel, _, _, cx| {
                                                            panel.data_center_show_advanced_id =
                                                                !panel.data_center_show_advanced_id;
                                                            cx.notify();
                                                        }))
                                                        .child(
                                                            Icon::new(if show_manual_import_ids {
                                                                IconName::ChevronDown
                                                            } else {
                                                                IconName::ChevronRight
                                                            })
                                                            .xsmall(),
                                                        )
                                                        .child("自定义标识"),
                                                ),
                                        ),
                                )
                                .child(
                                    Input::new(self.fields.get("form.import_path"))
                                        .small()
                                        .accessibility_id("form.import_path")
                                        .aria_label(I18nCatalog::tr("form.import_path")),
                                ),
                        ),
                    )
                    .when(show_manual_import_ids, |col| {
                        col.child(
                            h_flex()
                                .id("import-manual-fields-row")
                                .test_support()
                                .w_full()
                                .gap_3()
                                .items_end()
                                .flex_wrap()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w(px(160.))
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(text_secondary)
                                                .child(I18nCatalog::tr("form.import_account")),
                                        )
                                        .child(
                                            Input::new(self.fields.get("form.import_account"))
                                                .small()
                                                .accessibility_id("form.import_account")
                                                .aria_label(I18nCatalog::tr("form.import_account")),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w(px(160.))
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(text_secondary)
                                                .child("账单格式标识"),
                                        )
                                        .child(
                                            Input::new(self.fields.get("form.import_preset"))
                                                .small()
                                                .accessibility_id("form.import_preset")
                                                .aria_label(I18nCatalog::tr("form.import_preset")),
                                        ),
                                ),
                        )
                    }),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        Button::new("import-preview")
                            .when(!has_preview, |b| b.primary())
                            .when(has_preview, |b| b.secondary())
                            .small()
                            .label(I18nCatalog::tr("action.preview_import"))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.import_action(false, window, cx)
                            })),
                    )
                    .child(
                        Button::new("import-commit")
                            .when(has_preview, |b| b.primary())
                            .when(!has_preview, |b| b.secondary())
                            .small()
                            .disabled(preview.is_none())
                            .label(I18nCatalog::tr("action.commit_import"))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.import_action(true, window, cx)
                            })),
                    )
                    .when_some(preview, |row, p| {
                        row.child(status_pill(
                            format!("可用 {} 条", p.valid_count),
                            success_fg,
                            success_bg,
                        ))
                        .when(p.error_count > 0, |row| {
                            row.child(status_pill(
                                format!("错误 {} 条", p.error_count),
                                danger_fg,
                                danger_bg,
                            ))
                        })
                        .when(p.suspected_duplicate_count > 0, |row| {
                            row.child(status_pill(
                                format!("疑似重复 {} 条", p.suspected_duplicate_count),
                                warn_fg,
                                warn_bg,
                            ))
                        })
                        .when(
                            p.already_imported_batch_id.is_some(),
                            |row| {
                                row.child(status_pill("该批次已导入（幂等保护）", info_fg, info_bg))
                            },
                        )
                    }),
            )
            .when_some(preview, |card, p| {
                card.child(
                    v_flex()
                        .w_full()
                        .gap_1p5()
                        .children(p.rows.iter().map(|row| {
                            let (state_fg, state_bg) = match row.validation_state.as_str() {
                                "valid" => (success_fg, success_bg),
                                "error" | "invalid" => (danger_fg, danger_bg),
                                _ => (warn_fg, warn_bg),
                            };
                            let normalized_text = row
                                .normalized
                                .as_ref()
                                .and_then(|v| serde_json::to_string(v).ok())
                                .unwrap_or_default();
                            v_flex()
                                .w_full()
                                .p_2p5()
                                .gap_1()
                                .bg(Chrome::canvas(cx))
                                .border_1()
                                .border_color(cx.theme().border)
                                .rounded(cx.theme().radius)
                                .child(
                                    h_flex()
                                        .w_full()
                                        .gap_2()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child(format!("#{}", row.row_no)),
                                        )
                                        .child(status_pill(
                                            row.validation_state.clone(),
                                            state_fg,
                                            state_bg,
                                        ))
                                        .when_some(row.error_reason.clone(), |r, err| {
                                            r.child(
                                                div().text_xs().text_color(danger_fg).child(err),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_color(text_secondary)
                                        .child(row.raw_payload.clone()),
                                )
                                .when(!normalized_text.is_empty(), |r| {
                                    r.child(
                                        div()
                                            .text_xs()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(caption)
                                            .child(normalized_text),
                                    )
                                })
                        })),
                )
            })
            .when(!state.held_import_rows.is_empty(), |card| {
                card.child(
                    v_flex()
                        .id("data-center-held-rows")
                        .w_full()
                        .pt_2()
                        .gap_2()
                        .border_t_1()
                        .border_color(Chrome::border_subtle(cx))
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .child(status_pill(
                                    format!("待核对疑似重复 {} 条", state.held_import_rows.len()),
                                    sim_accent,
                                    sim_soft,
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(caption)
                                        .child("请人工确认是否作为独立成交入账，或排除重复"),
                                ),
                        )
                        .children(state.held_import_rows.iter().map(|id| {
                            let include_id = id.clone();
                            let exclude_id = id.clone();
                            h_flex()
                                .w_full()
                                .justify_between()
                                .items_center()
                                .flex_wrap()
                                .gap_2()
                                .p_2p5()
                                .bg(sim_soft)
                                .border_1()
                                .border_color(sim_accent.opacity(0.35))
                                .rounded(cx.theme().radius)
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            Icon::new(IconName::TriangleAlert)
                                                .small()
                                                .text_color(sim_accent),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family(cx.theme().mono_font_family.clone())
                                                .text_color(cx.theme().foreground)
                                                .child(id.clone()),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            Button::new(format!("held-include-{id}"))
                                                .primary()
                                                .small()
                                                .label(I18nCatalog::tr("action.include_held"))
                                                .on_click(cx.listener(
                                                    move |panel, _, window, cx| {
                                                        panel.dispatch(
                                                            Ok(UiAction::ResolveHeld {
                                                                row: include_id.clone(),
                                                                include: true,
                                                            }),
                                                            window,
                                                            cx,
                                                        )
                                                    },
                                                )),
                                        )
                                        .child(
                                            Button::new(format!("held-exclude-{id}"))
                                                .secondary()
                                                .small()
                                                .label(I18nCatalog::tr("action.exclude_held"))
                                                .on_click(cx.listener(
                                                    move |panel, _, window, cx| {
                                                        panel.dispatch(
                                                            Ok(UiAction::ResolveHeld {
                                                                row: exclude_id.clone(),
                                                                include: false,
                                                            }),
                                                            window,
                                                            cx,
                                                        )
                                                    },
                                                )),
                                        ),
                                )
                        })),
                )
            })
    }

    fn render_sync_card(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let text_secondary = Chrome::text_secondary(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let syncing = state.active_sync_job.is_some();

        section_card(cx)
            .id("data-center-sync-card")
            .child(section_heading_with_subtitle(
                "行情数据同步",
                "从公开免费行情源自动拉取历史日线与汇率，支持断点增量更新",
                cx,
            ))
            .child(
                div()
                    .text_xs()
                    .text_color(text_secondary)
                    .child("留空标的 ID 时将自动同步当前持仓与自选组中的所有订阅标的，并按需拉取折算汇率；同步在后台运行，可随时安全取消。"),
            )
            .child(
                self.fields
                    .row(&["form.sync_symbols", "form.sync_start", "form.sync_end"]),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .flex_wrap()
                    .child(
                        Button::new("market-sync")
                            .primary()
                            .small()
                            .disabled(syncing)
                            .label(I18nCatalog::tr("action.sync"))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                let result = (|| {
                                    Ok(UiAction::Sync(SyncRequest {
                                        start: date(&panel.fields.value("form.sync_start", cx))?,
                                        end: date(&panel.fields.value("form.sync_end", cx))?,
                                        instruments: names(
                                            &panel.fields.value("form.sync_symbols", cx),
                                        ),
                                        fx_pairs: vec![],
                                        use_configured_credentials: true,
                                        base_urls: BTreeMap::new(),
                                    }))
                                })();
                                panel.dispatch(result, window, cx);
                            })),
                    )
                    .child(
                        Button::new("sync-cancel")
                            .secondary()
                            .small()
                            .disabled(!syncing)
                            .label(I18nCatalog::tr("action.cancel_sync"))
                            .on_click(cx.listener(|panel, _, _, cx| {
                                panel.controller.update(cx, |ctl, cx| ctl.cancel_sync(cx))
                            })),
                    )
                    .when(syncing, |row| {
                        row.child(status_pill("后台同步进行中…", info_fg, info_bg))
                    }),
            )
            .when_some(state.data_quality.as_ref(), |card, dq| {
                let quality_summary = format!(
                    "数据版本 {} · {}",
                    dq.value.dataset_version,
                    I18nCatalog::quality_label(Locale::ZhCn, dq.quality)
                );
                card.child(
                    v_flex()
                        .id("data-center-quality-summary")
                        .w_full()
                        .p_3()
                        .gap_2()
                        .bg(Chrome::canvas(cx))
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded(cx.theme().radius)
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .child(status_pill(
                                    format!("数据版本 v{}", dq.value.dataset_version),
                                    neutral_fg,
                                    neutral_bg,
                                ))
                                .child(MetricCard::render_quality_pill(
                                    dq.quality,
                                    Locale::ZhCn,
                                    cx,
                                ))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(caption)
                                        .child(format!(
                                            "同步水位线 {} 条",
                                            dq.value.checkpoints.len()
                                        )),
                                )
                                .test_text(quality_summary),
                        )
                        .when(!dq.missing_inputs.is_empty(), |box_el| {
                            box_el.child(
                                v_flex()
                                    .gap_1()
                                    .child(status_pill(
                                        format!("待补齐数据项 {} 个", dq.missing_inputs.len()),
                                        warn_fg,
                                        warn_bg,
                                    ))
                                    .children(dq.missing_inputs.iter().map(|item| {
                                        div()
                                            .text_xs()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(warn_fg)
                                            .child(item.clone())
                                    })),
                            )
                        })
                        .when(!dq.value.checkpoints.is_empty(), |box_el| {
                            box_el.child(v_flex().gap_0p5().children(
                                dq.value.checkpoints.iter().map(|cp| {
                                    div()
                                        .text_xs()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_color(caption)
                                        .child(format!(
                                            "{} · {} · {}",
                                            cp.provider, cp.resource_key, cp.last_committed_at
                                        ))
                                }),
                            ))
                        }),
                )
            })
    }

    fn render_portfolio_card(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let expanded = self.data_center_show_portfolios;
        let hover_bg = Chrome::hover(cx);

        section_card(cx)
            .id("data-center-portfolio-card")
            .child(
                h_flex()
                    .id("data-center-portfolios-toggle")
                    .test_support()
                    .aria_label("进阶：统计组合 (Portfolio)")
                    .w_full()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_2()
                    .px_1()
                    .py_1()
                    .rounded(cx.theme().radius)
                    .cursor_pointer()
                    .hover(move |el| el.bg(hover_bg))
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.data_center_show_portfolios = !panel.data_center_show_portfolios;
                        cx.notify();
                    }))
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                Icon::new(if expanded {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .small()
                                .text_color(caption),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(cx.theme().foreground)
                                    .child("进阶：统计组合 (Portfolio)"),
                            )
                            .when(!state.portfolios.is_empty(), |row| {
                                row.child(status_pill(
                                    format!("{} 个组合", state.portfolios.len()),
                                    neutral_fg,
                                    neutral_bg,
                                ))
                            }),
                    )
                    .child(div().text_xs().text_color(caption).child(if expanded {
                        "收起统计组合配置"
                    } else {
                        "将多个账户合并为一个统计视角（新手可暂不配置）"
                    })),
            )
            .when(expanded, |card| {
                card.child(
                    v_flex()
                        .id("data-center-portfolio-body")
                        .w_full()
                        .pt_2()
                        .gap_3()
                        .border_t_1()
                        .border_color(Chrome::border_subtle(cx))
                        .when(!state.portfolios.is_empty(), |body| {
                            body.child(v_flex().w_full().gap_1p5().children(
                                state.portfolios.iter().map(|pf| {
                                    h_flex()
                                        .w_full()
                                        .justify_between()
                                        .items_center()
                                        .flex_wrap()
                                        .gap_2()
                                        .p_2p5()
                                        .bg(Chrome::canvas(cx))
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .rounded(cx.theme().radius)
                                        .child(
                                            h_flex()
                                                .gap_2()
                                                .items_baseline()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_semibold()
                                                        .text_color(cx.theme().foreground)
                                                        .child(pf.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .font_family(
                                                            cx.theme().mono_font_family.clone(),
                                                        )
                                                        .text_color(caption)
                                                        .child(pf.id.clone()),
                                                ),
                                        )
                                        .child(div().text_xs().text_color(caption).child(format!(
                                            "账户: {} · 子组合: {}",
                                            if pf.member_accounts.is_empty() {
                                                "—".to_string()
                                            } else {
                                                pf.member_accounts.join(", ")
                                            },
                                            if pf.child_portfolios.is_empty() {
                                                "—".to_string()
                                            } else {
                                                pf.child_portfolios.join(", ")
                                            }
                                        )))
                                }),
                            ))
                        })
                        .child(self.fields.row(&[
                            "form.portfolio_id",
                            "form.portfolio_name",
                            "form.member_accounts",
                            "form.member_portfolios",
                        ]))
                        .child(
                            h_flex().w_full().items_center().gap_2().child(
                                Button::new("portfolio-save")
                                    .primary()
                                    .small()
                                    .label(I18nCatalog::tr("action.save_portfolio"))
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.dispatch(
                                            Ok(UiAction::Portfolio {
                                                id: panel.fields.value("form.portfolio_id", cx),
                                                name: panel.fields.value("form.portfolio_name", cx),
                                                accounts: names(
                                                    &panel.fields.value("form.member_accounts", cx),
                                                ),
                                                portfolios: names(
                                                    &panel
                                                        .fields
                                                        .value("form.member_portfolios", cx),
                                                ),
                                            }),
                                            window,
                                            cx,
                                        );
                                    })),
                            ),
                        ),
                )
            })
    }

    fn import_action(&self, commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let result = (|| {
            let preset = StatementPreset::parse(&self.fields.value("form.import_preset", cx))
                .ok_or_else(|| invalid("请选择支持的账单格式"))?;
            let typed_account = self.fields.value("form.import_account", cx);
            let account = if typed_account.trim().is_empty() {
                let guard = crate::lock_or_recover(&self.state);
                if guard.accounts.len() == 1 {
                    guard.accounts[0].id.clone()
                } else {
                    return Err(invalid("请先在上方选择导入目标账户"));
                }
            } else {
                typed_account
            };
            let file = non_empty_path(
                &self.fields.value("form.import_path", cx),
                "请填写账单文件路径",
            )?;
            Ok(if commit {
                UiAction::ImportCommit {
                    account,
                    preset,
                    file,
                }
            } else {
                UiAction::ImportPreview {
                    account,
                    preset,
                    file,
                }
            })
        })();
        self.dispatch(result, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use chrono::NaiveDate;
    use delta_app::{
        apply_process_quiet_guards, count_visible_windows_for_current_process, AppHost, AppService,
        StatementPreset,
    };
    use gpui_kit::{px, size, TestAppContext};

    use super::PLATFORM_PRESETS;
    use crate::controller::WorkbenchUpdated;
    use crate::test_support::{click_id, has_rendered_id, temp_test_dir};
    use crate::workbench::{verification_app_paths, DeltaWorkbench};

    #[test]
    fn all_platform_presets_map_to_valid_statement_presets() {
        for preset in PLATFORM_PRESETS {
            assert!(
                StatementPreset::parse(preset.import_preset).is_some(),
                "platform preset '{}' has unparseable import_preset '{}'",
                preset.key,
                preset.import_preset
            );
        }
    }

    #[gpui_kit::test]
    async fn guided_platform_presets_kind_pills_and_collapsible_portfolios_work(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("data_center_guided", "presets");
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
        cx.simulate_resize(size(px(1400.), px(1600.)));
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

        click_id(cx, "nav-btn-nav-data_center");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        // Empty library auto-expands the guided account form and collapses portfolios by default.
        assert!(has_rendered_id(cx, "account-save"));
        assert!(has_rendered_id(cx, "load-offline-example"));
        assert!(!has_rendered_id(cx, "portfolio-save"));

        // 1-click OKX preset fills account metadata + import preset.
        click_id(cx, "platform-preset-okx");
        cx.update(|_, cx| {
            let panel = center.read(cx);
            assert_eq!(panel.data_center_selected_platform, "okx");
            assert_eq!(panel.fields.value("form.account_id", cx), "OKX-1");
            assert_eq!(panel.fields.value("form.account_name", cx), "欧易 OKX 现货");
            assert_eq!(panel.fields.value("form.account_kind", cx), "exchange");
            assert_eq!(panel.fields.value("form.platform", cx), "okx");
            assert_eq!(panel.fields.value("form.import_preset", cx), "okx_csv");
        });

        // Switching to another preset updates auto-filled values cleanly.
        click_id(cx, "platform-preset-longbridge");
        cx.update(|_, cx| {
            let panel = center.read(cx);
            assert_eq!(panel.fields.value("form.account_id", cx), "LONGBRIDGE-1");
            assert_eq!(panel.fields.value("form.account_name", cx), "长桥证券");
            assert_eq!(
                panel.fields.value("form.import_preset", cx),
                "longbridge_csv"
            );
        });

        // User-customized ID and name are preserved when clicking another preset.
        cx.update(|window, cx| {
            center.update(cx, |panel, cx| {
                panel.fields.set("form.account_id", "MY-FUTU", window, cx);
                panel
                    .fields
                    .set("form.account_name", "我的主力港股", window, cx);
            });
        });
        click_id(cx, "platform-preset-futu");
        cx.update(|_, cx| {
            let panel = center.read(cx);
            assert_eq!(panel.fields.value("form.account_id", cx), "MY-FUTU");
            assert_eq!(panel.fields.value("form.account_name", cx), "我的主力港股");
            assert_eq!(panel.fields.value("form.platform", cx), "futu");
            assert_eq!(panel.fields.value("form.import_preset", cx), "futu_csv");
        });

        // Kind selector & import preset pills sync their form fields.
        click_id(cx, "account-kind-wallet");
        click_id(cx, "import-preset-ibkr");
        cx.update(|_, cx| {
            let panel = center.read(cx);
            assert_eq!(panel.fields.value("form.account_kind", cx), "wallet");
            assert_eq!(
                panel.fields.value("form.import_preset", cx),
                "ibkr_flex_xml"
            );
        });

        // Save account: with 1 account and a friendly preset selected, raw preset identifier input
        // stays tucked cleanly away while `#import-active-summary` shows the resolved account.
        click_id(cx, "account-save");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                ctl.is_idle() && !ctl.state.lock().unwrap().accounts.is_empty()
            })
            .await;
        assert_eq!(state.lock().unwrap().accounts[0].id, "MY-FUTU");
        assert!(has_rendered_id(cx, "import-active-summary"));
        assert!(
            !has_rendered_id(cx, "import-manual-fields-row"),
            "raw import_account/import_preset inputs should stay tucked when a friendly preset pill is selected"
        );
        click_id(cx, "import-manual-fields-toggle");
        assert!(has_rendered_id(cx, "import-manual-fields-row"));
        click_id(cx, "import-manual-fields-toggle");
        assert!(!has_rendered_id(cx, "import-manual-fields-row"));
        click_id(cx, "account-import-MY-FUTU");
        cx.update(|_, cx| {
            let panel = center.read(cx);
            assert_eq!(panel.fields.value("form.import_account", cx), "MY-FUTU");
            assert_eq!(panel.fields.value("form.import_preset", cx), "futu_csv");
        });

        // Collapsible Portfolio card expands on click to reveal `#portfolio-save`.
        click_id(cx, "data-center-portfolios-toggle");
        assert!(has_rendered_id(cx, "portfolio-save"));
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
