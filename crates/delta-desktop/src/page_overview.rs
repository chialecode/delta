//! Overview page rendering (`nav.overview`) on [`CenterWorkspacePanel`].
//!
//! Renders a welcoming, beginner-friendly onboarding hero when the local library has no accounts
//! yet, and an elevated net-worth hero, 4-card KPI grid, and plain-language period P&L breakdown
//! once accounts exist.

use delta_app::QualityStatus;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex, v_flex, ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _,
};

use crate::components::{section_card, section_heading_with_subtitle, status_pill, MetricCard};
use crate::controller::UiAction;
use crate::i18n::{I18nCatalog, Locale};
use crate::theme::Chrome;
use crate::workbench::{AssetsSubTab, CenterWorkspacePanel, WorkbenchSharedState};

fn localize_coverage_summary(
    raw: &str,
    dataset_version: i64,
    ledger_revision: i64,
    excluded_items: &[String],
) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "尚未加载".to_string();
    }
    if trimmed.starts_with("complete") {
        let parsed_dsv = trimmed
            .split("dataset v")
            .nth(1)
            .and_then(|s| s.split([',', ')']).next())
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(dataset_version);
        let parsed_rev = trimmed
            .split("ledger r")
            .nth(1)
            .and_then(|s| s.split([',', ')']).next())
            .and_then(|s| s.trim().parse::<i64>().ok())
            .unwrap_or(ledger_revision);
        return match (parsed_dsv > 0, parsed_rev > 0) {
            (true, true) => format!("数据完整 · 数据 v{parsed_dsv} / 账本 r{parsed_rev}"),
            (true, false) => format!("数据完整 · 数据 v{parsed_dsv}"),
            (false, true) => format!("数据完整 · 账本 r{parsed_rev}"),
            (false, false) => "数据完整".to_string(),
        };
    }
    if trimmed.starts_with("partial") {
        if let Some(rest) = trimmed.split("missing inputs:").nth(1) {
            let items = rest.trim().trim_end_matches(')').trim();
            if !items.is_empty() {
                let count = items.split(',').filter(|s| !s.trim().is_empty()).count();
                return format!("局部数据 · 缺失 {count} 项 ({items})");
            }
        }
        if !excluded_items.is_empty() {
            return format!(
                "局部数据 · 缺失 {} 项 ({})",
                excluded_items.len(),
                excluded_items.join("、")
            );
        }
        return "局部数据 · 存在缺失行情或成本".to_string();
    }
    trimmed.to_string()
}

impl CenterWorkspacePanel {
    pub(crate) fn render_overview(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if state.accounts.is_empty() {
            return self.render_overview_onboarding(cx);
        }
        self.render_overview_populated(state, cx)
    }

    fn render_overview_onboarding(&self, cx: &mut Context<Self>) -> AnyElement {
        let caption = Chrome::caption(cx);
        let text_secondary = Chrome::text_secondary(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (success_fg, success_bg) = Chrome::badge_success(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let primary_hover = cx.theme().primary.opacity(0.65);
        let sim_accent = Chrome::sim_accent(cx);
        let sim_soft = Chrome::sim_accent_soft(cx);
        let sim_border = sim_accent.opacity(0.45);
        let ai_accent = Chrome::ai_accent(cx);
        let ai_soft = Chrome::ai_accent_soft(cx);
        let ai_hover = ai_accent.opacity(0.6);

        let headline = "欢迎来到 DELTA · 轻松开启投资复盘与模拟训练";
        let subtitle = "所有账本、历史行情与复盘笔记都安全保存在本机，无需登录或授权任何券商账号。无论你是第一次整理投资记录，还是想先在真实历史 K 线上零风险练手，都可以从下方任一入口开始。";
        let growth_strip_text =
            "① 建账或模拟练手 → ② 导入券商账单 / 同步行情 → ③ 看图复盘与 AI 问答";

        let add_account_card = section_card(cx)
            .id("onboarding-card-add-account")
            .test_support()
            .flex_1()
            .min_w(px(220.))
            .justify_between()
            .hover(move |card| card.border_color(primary_hover))
            .child(
                v_flex()
                    .w_full()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .size(px(34.))
                                    .items_center()
                                    .justify_center()
                                    .rounded(cx.theme().radius_lg)
                                    .bg(Chrome::blue_soft(cx))
                                    .child(
                                        Icon::new(IconName::Plus)
                                            .small()
                                            .text_color(cx.theme().primary),
                                    ),
                            )
                            .child(status_pill("真实复盘", neutral_fg, neutral_bg)),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child("添加我的第一个账户"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(text_secondary)
                            .child("支持富途牛牛、欧易 OKX、币安、盈透等平台预设，1 分钟完成建账"),
                    ),
            )
            .child(
                h_flex().w_full().pt_1().child(
                    Button::new("onboarding-add-account")
                        .primary()
                        .small()
                        .label("添加我的第一个账户")
                        .on_click(cx.listener(|panel, _, window, cx| {
                            panel.data_center_show_account_form = true;
                            panel
                                .controller
                                .update(cx, |ctl, cx| ctl.navigate("nav.data_center", window, cx));
                        })),
                ),
            );

        let training_card = section_card(cx)
            .id("onboarding-card-start-training")
            .test_support()
            .flex_1()
            .min_w(px(220.))
            .border_color(sim_border)
            .justify_between()
            .hover(move |card| card.border_color(sim_accent))
            .child(
                v_flex()
                    .w_full()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .size(px(34.))
                                    .items_center()
                                    .justify_center()
                                    .rounded(cx.theme().radius_lg)
                                    .bg(sim_soft)
                                    .child(
                                        Icon::new(IconName::Play).small().text_color(sim_accent),
                                    ),
                            )
                            .child(status_pill("新手最推荐", sim_accent, sim_soft)),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child("免费开始比特币模拟训练"),
                    )
                    .child(
                        div().text_xs().text_color(text_secondary).child(
                            "使用 100,000 USDT 虚拟资金在真实历史 K 线上练习交易，零资金风险",
                        ),
                    ),
            )
            .child(
                h_flex().w_full().pt_1().child(
                    Button::new("onboarding-start-training")
                        .warning()
                        .small()
                        .label("免费开始比特币模拟训练")
                        .on_click(cx.listener(|panel, _, window, cx| {
                            panel
                                .controller
                                .update(cx, |ctl, cx| ctl.navigate("nav.training", window, cx));
                        })),
                ),
            );

        let example_card = section_card(cx)
            .id("onboarding-card-load-example")
            .test_support()
            .flex_1()
            .min_w(px(220.))
            .justify_between()
            .hover(move |card| card.border_color(ai_hover))
            .child(
                v_flex()
                    .w_full()
                    .gap_2p5()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .size(px(34.))
                                    .items_center()
                                    .justify_center()
                                    .rounded(cx.theme().radius_lg)
                                    .bg(ai_soft)
                                    .child(
                                        Icon::new(IconName::LayoutDashboard)
                                            .small()
                                            .text_color(ai_accent),
                                    ),
                            )
                            .child(status_pill("离线体验", neutral_fg, neutral_bg)),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child("载入离线示例体验"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(text_secondary)
                            .child("一键生成演示账户与行情，立刻体验总览、K 线图表和复盘笔记"),
                    ),
            )
            .child(
                h_flex().w_full().pt_1().child(
                    Button::new("onboarding-load-example")
                        .secondary()
                        .small()
                        .label("载入离线示例体验")
                        .on_click(cx.listener(|panel, _, window, cx| {
                            panel.dispatch(Ok(UiAction::SeedExample), window, cx);
                        })),
                ),
            );

        v_flex()
            .id("overview-onboarding-hero")
            .test_support()
            .aria_label(headline)
            .w_full()
            .gap_4()
            .child(
                section_card(cx)
                    .p_5()
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(status_pill("本地优先 · 无需登录券商", info_fg, info_bg))
                            .child(status_pill("金融新手友好", success_fg, success_bg)),
                    )
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_bold()
                            .text_color(cx.theme().foreground)
                            .child(headline)
                            .test_text(headline),
                    )
                    .child(div().text_sm().text_color(text_secondary).child(subtitle)),
            )
            .child(
                h_flex()
                    .id("overview-onboarding-cards")
                    .w_full()
                    .flex_wrap()
                    .gap_3()
                    .items_stretch()
                    .child(add_account_card)
                    .child(training_card)
                    .child(example_card),
            )
            .child(
                section_card(cx)
                    .id("overview-onboarding-steps")
                    .test_support()
                    .aria_label(growth_strip_text)
                    .px_4()
                    .py_3()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .flex_wrap()
                            .gap_3()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(status_pill("上手路线", info_fg, info_bg))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().foreground)
                                            .child("① 建账或模拟练手"),
                                    )
                                    .child(
                                        Icon::new(IconName::ChevronRight)
                                            .xsmall()
                                            .text_color(caption),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().foreground)
                                            .child("② 导入券商账单 / 同步行情"),
                                    )
                                    .child(
                                        Icon::new(IconName::ChevronRight)
                                            .xsmall()
                                            .text_color(caption),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().foreground)
                                            .child("③ 看图复盘与 AI 问答"),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(caption)
                                    .child("所有本地核心功能均可在无 AI 模型时完整运行"),
                            )
                            .test_text(growth_strip_text),
                    ),
            )
            .into_any_element()
    }

    fn render_overview_populated(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let caption = Chrome::caption(cx);
        let text_secondary = Chrome::text_secondary(cx);
        let ccy = state.scope.report_currency.clone();
        let conv = state.layout.color_convention;
        let dsv = if state.scope.dataset_version > 0 {
            state.scope.dataset_version
        } else {
            state.latest_dataset_version
        };
        let (cash_opt, nav_opt, pnl_opt, inv_opt, qual, cov_note, recon_cnt) =
            if let Some(ov) = &state.overview {
                let is_partial = ov.quality == QualityStatus::Partial;
                (
                    Some(ov.value.cash_value),
                    if is_partial {
                        Some(ov.value.known_partial_net_worth)
                    } else {
                        Some(ov.value.net_worth)
                    },
                    ov.value.total_pnl,
                    Some(ov.value.net_invested),
                    ov.quality,
                    localize_coverage_summary(
                        &ov.value.coverage_summary,
                        dsv,
                        state.scope.ledger_revision,
                        &ov.value.excluded_items,
                    ),
                    ov.value.pending_reconciliation_count,
                )
            } else {
                (
                    None,
                    None,
                    None,
                    None,
                    QualityStatus::Unavailable,
                    "尚未加载".to_string(),
                    0,
                )
            };

        let cash_card = MetricCard::new(
            "card-cash",
            I18nCatalog::tr("card.cash"),
            cash_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv)
        .with_note("账户可用现金与外币折算")
        .with_drilldown("assets.flows");

        let nav_card = MetricCard::new(
            "card-nav",
            I18nCatalog::tr("card.nav"),
            nav_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv)
        .with_note(cov_note.clone())
        .with_drilldown("assets.holdings");

        let pnl_card = MetricCard::new(
            "card-total-pnl",
            I18nCatalog::tr("card.total_pnl"),
            pnl_opt,
            ccy.clone(),
            qual,
        )
        .with_signed_pnl(true)
        .with_color_convention(conv)
        .with_note("已实现 + 未实现总盈亏")
        .with_drilldown("assets.flows");

        let inv_note = if recon_cnt == 0 {
            "累计净入出金 · 对账无差异".to_string()
        } else {
            format!("累计净入出金 · 待核对差异 {recon_cnt} 项")
        };
        let inv_card = MetricCard::new(
            "card-net-invested",
            I18nCatalog::tr("card.net_invested"),
            inv_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv)
        .with_note(inv_note)
        .with_drilldown(if recon_cnt > 0 {
            "assets.reconciliation"
        } else {
            "assets.flows"
        });

        let (real_opt, unreal_opt, div_opt, fee_val, fx_opt) = if let Some(bd) = &state.breakdown {
            (
                bd.value.realized_pnl,
                bd.value.unrealized_pnl,
                bd.value.dividend_and_interest_income,
                Some(bd.value.explanatory_total_fees),
                bd.value.fx_impact,
            )
        } else {
            (None, None, None, None, None)
        };

        let realized_card = MetricCard::new(
            "card-realized-pnl",
            I18nCatalog::tr("card.realized_pnl"),
            real_opt,
            ccy.clone(),
            qual,
        )
        .with_signed_pnl(true)
        .with_color_convention(conv)
        .with_note("已卖出落袋盈亏（按 FIFO 先进先出）")
        .with_drilldown("assets.flows");

        let unrealized_card = MetricCard::new(
            "card-unrealized-pnl",
            I18nCatalog::tr("card.unrealized_pnl"),
            unreal_opt,
            ccy.clone(),
            qual,
        )
        .with_signed_pnl(true)
        .with_color_convention(conv)
        .with_note("当前持仓的浮动盈亏")
        .with_drilldown("assets.holdings");

        let div_card = MetricCard::new(
            "card-dividend",
            I18nCatalog::tr("card.dividend_interest"),
            div_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv)
        .with_note("现金分红、派息与利息收入")
        .with_drilldown("assets.flows");

        let fee_note = match fx_opt {
            Some(fx) => {
                let fx_disp = conv.format_signed_change(Some(fx), &ccy);
                format!("费用与汇率 · 汇率影响 {}", fx_disp.text)
            }
            None => "费用与汇率 · 佣金、税费与资金费用".to_string(),
        };
        let fee_card = MetricCard::new(
            "card-fee",
            I18nCatalog::tr("card.fee_total"),
            fee_val,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv)
        .with_note(fee_note)
        .with_drilldown("assets.flows");

        let hero_nav = MetricCard::new(
            "hero-nav",
            I18nCatalog::tr("overview.hero"),
            nav_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv);
        let hero_pnl = conv.format_signed_change(pnl_opt, &ccy);
        let (hero_pnl_fg, hero_pnl_bg) = conv.colors(hero_pnl.direction, cx);

        let accounts_part = if state.scope.resolved_accounts.is_empty() {
            "全部账户".to_string()
        } else {
            state.scope.resolved_accounts.join(", ")
        };
        let date_part = match state.scope.start_date {
            Some(start) => format!("{start} → {}", state.scope.as_of_date),
            None => format!("截至 {}", state.scope.as_of_date),
        };
        let provenance_line = format!("{accounts_part} · {date_part} · {ccy}");
        let show_hero_quality_pill = qual != QualityStatus::Exact;
        let hover_bg = Chrome::hover(cx);

        v_flex()
            .w_full()
            .gap_4()
            .child(
                section_card(cx)
                    .id("overview-hero")
                    .test_support()
                    .p_5()
                    .gap_3()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_6()
                            .items_end()
                            .justify_between()
                            .flex_wrap()
                            .child(
                                v_flex()
                                    .gap_1()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(text_secondary)
                                                    .child(I18nCatalog::tr("overview.hero")),
                                            )
                                            .when(show_hero_quality_pill, |row| {
                                                row.child(MetricCard::render_quality_pill(
                                                    qual,
                                                    Locale::ZhCn,
                                                    cx,
                                                ))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_size(px(28.))
                                            .font_bold()
                                            .text_color(cx.theme().foreground)
                                            .child(hero_nav.formatted_display_line()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .pb_0p5()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(caption)
                                            .child(I18nCatalog::tr("card.total_pnl")),
                                    )
                                    .child(
                                        h_flex()
                                            .flex_none()
                                            .items_center()
                                            .px_2p5()
                                            .py_1()
                                            .rounded(cx.theme().radius)
                                            .bg(hero_pnl_bg)
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(hero_pnl_fg)
                                            .child(hero_pnl.text),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .pt_2()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .border_t_1()
                            .border_color(Chrome::border_subtle(cx))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_color(caption)
                                    .child(provenance_line),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(caption)
                                    .child(cov_note.clone())
                                    .test_text(cov_note),
                            ),
                    ),
            )
            .child(section_heading_with_subtitle(
                I18nCatalog::tr("overview.assets_section"),
                "点击卡片可下钻查看对应持仓、批次与流水明细",
                cx,
            ))
            .child(
                // Pair-grouped responsive grid: renders 4-up on wide displays and a balanced 2x2
                // grid at 150% DPI without an awkward 3+1 orphan card.
                h_flex()
                    .id("overview-cards-grid")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(415.))
                            .flex_wrap()
                            .gap_3()
                            .child(cash_card.render_card(cx).on_click(cx.listener(
                                |panel, _, window, cx| {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(AssetsSubTab::Flows, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            )))
                            .child(nav_card.render_card(cx).on_click(cx.listener(
                                |panel, _, window, cx| {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(AssetsSubTab::Holdings, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            ))),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(415.))
                            .flex_wrap()
                            .gap_3()
                            .child(pnl_card.render_card(cx).on_click(cx.listener(
                                |panel, _, window, cx| {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(AssetsSubTab::Flows, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            )))
                            .child(inv_card.render_card(cx).on_click(cx.listener(
                                move |panel, _, window, cx| {
                                    let tab = if recon_cnt > 0 {
                                        AssetsSubTab::Reconciliation
                                    } else {
                                        AssetsSubTab::Flows
                                    };
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(tab, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            ))),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().flex_1().child(section_heading_with_subtitle(
                        I18nCatalog::tr("overview.breakdown_section"),
                        "已实现损益 · 未实现损益 · 分红与利息 · 费用与汇率",
                        cx,
                    )))
                    .child(
                        h_flex()
                            .id("overview-breakdown-drilldown")
                            .test_support()
                            .aria_label("查看明细流水 →")
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .px_2()
                            .py_1()
                            .rounded(cx.theme().radius)
                            .cursor_pointer()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().link)
                            .hover(move |el| el.bg(hover_bg))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.set_assets_tab(AssetsSubTab::Flows, cx);
                                    ctl.navigate("nav.assets", window, cx);
                                });
                            }))
                            .child(SharedString::from("查看明细流水 →")),
                    ),
            )
            .child(
                h_flex()
                    .id("breakdown-cards-grid")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(415.))
                            .flex_wrap()
                            .gap_3()
                            .child(realized_card.render_card(cx).on_click(cx.listener(
                                |panel, _, window, cx| {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(AssetsSubTab::Flows, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            )))
                            .child(unrealized_card.render_card(cx).on_click(cx.listener(
                                |panel, _, window, cx| {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(AssetsSubTab::Holdings, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            ))),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(415.))
                            .flex_wrap()
                            .gap_3()
                            .child(div_card.render_card(cx).on_click(cx.listener(
                                |panel, _, window, cx| {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(AssetsSubTab::Flows, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            )))
                            .child(fee_card.render_card(cx).on_click(cx.listener(
                                |panel, _, window, cx| {
                                    panel.controller.update(cx, |ctl, cx| {
                                        ctl.set_assets_tab(AssetsSubTab::Flows, cx);
                                        ctl.navigate("nav.assets", window, cx);
                                    });
                                },
                            ))),
                    ),
            )
            .into_any_element()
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

    use super::localize_coverage_summary;
    use crate::controller::WorkbenchUpdated;
    use crate::test_support::{click_id, has_rendered_id, temp_test_dir};
    use crate::workbench::{verification_app_paths, DeltaWorkbench};

    #[test]
    fn localize_coverage_summary_translates_complete_and_partial_to_chinese() {
        assert_eq!(
            localize_coverage_summary("complete (dataset v1, ledger r2)", 1, 2, &[]),
            "数据完整 · 数据 v1 / 账本 r2"
        );
        assert_eq!(
            localize_coverage_summary("partial (2 missing inputs: AAPL, USD/HKD)", 1, 2, &[]),
            "局部数据 · 缺失 2 项 (AAPL, USD/HKD)"
        );
        assert_eq!(localize_coverage_summary("尚未加载", 0, 0, &[]), "尚未加载");
    }

    #[gpui_kit::test]
    async fn empty_overview_shows_onboarding_hero_and_entry_actions_work(cx: &mut TestAppContext) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("overview_onboarding", "empty");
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

        assert!(has_rendered_id(cx, "overview-onboarding-hero"));
        assert!(has_rendered_id(cx, "onboarding-add-account"));
        assert!(has_rendered_id(cx, "onboarding-start-training"));
        assert!(has_rendered_id(cx, "onboarding-load-example"));
        assert!(
            !has_rendered_id(cx, "overview-cards-grid"),
            "empty library should show onboarding instead of Unavailable KPI cards"
        );

        // 1. Clicking "添加我的第一个账户" opens Data Center with the account form expanded.
        click_id(cx, "onboarding-add-account");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(state.lock().unwrap().layout.active_nav, "nav.data_center");
        cx.update(|_, cx| assert!(center.read(cx).data_center_show_account_form));

        // 2. Navigate back to Overview and click "免费开始比特币模拟训练" -> nav.training.
        click_id(cx, "nav-btn-nav-overview");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        click_id(cx, "onboarding-start-training");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(state.lock().unwrap().layout.active_nav, "nav.training");

        // 3. Navigate back to Overview and click "载入离线示例体验" -> populated overview cards appear.
        click_id(cx, "nav-btn-nav-overview");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        click_id(cx, "onboarding-load-example");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                ctl.is_idle() && !ctl.state.lock().unwrap().accounts.is_empty()
            })
            .await;
        assert!(!has_rendered_id(cx, "overview-onboarding-hero"));
        assert!(has_rendered_id(cx, "overview-hero"));
        assert!(has_rendered_id(cx, "overview-cards-grid"));
        assert!(has_rendered_id(cx, "breakdown-cards-grid"));
        assert!(has_rendered_id(cx, "overview-breakdown-drilldown"));
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
