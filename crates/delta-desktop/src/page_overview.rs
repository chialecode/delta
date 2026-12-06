//! Overview page rendering (`nav.overview`) on [`CenterWorkspacePanel`].

use delta_app::QualityStatus;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, StyledExt as _};
use gpui_kit::{
    div, px, Context, InteractiveElement as _, IntoElement, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
};

use crate::components::{section_heading, MetricCard};
use crate::i18n::{I18nCatalog, Locale};
use crate::theme::Chrome;
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

impl CenterWorkspacePanel {
    pub(crate) fn render_overview(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let ccy = state.scope.report_currency.clone();
        let conv = state.layout.color_convention;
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
                    ov.value.coverage_summary.clone(),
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
        .with_note("可用现金与外币折算")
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
        .with_note("已实现 + 未实现损益")
        .with_drilldown("assets.flows");
        let inv_card = MetricCard::new(
            "card-net-invested",
            I18nCatalog::tr("card.net_invested"),
            inv_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv)
        .with_note(format!("待对账差异: {recon_cnt}"));

        let (real_opt, unreal_opt, div_opt, fee_val) = if let Some(bd) = &state.breakdown {
            (
                bd.value.realized_pnl,
                bd.value.unrealized_pnl,
                bd.value.dividend_and_interest_income,
                Some(bd.value.explanatory_total_fees),
            )
        } else {
            (None, None, None, None)
        };
        let realized_card = MetricCard::new(
            "card-realized-pnl",
            I18nCatalog::tr("card.realized_pnl"),
            real_opt,
            ccy.clone(),
            qual,
        )
        .with_signed_pnl(true)
        .with_color_convention(conv);
        let unrealized_card = MetricCard::new(
            "card-unrealized-pnl",
            I18nCatalog::tr("card.unrealized_pnl"),
            unreal_opt,
            ccy.clone(),
            qual,
        )
        .with_signed_pnl(true)
        .with_color_convention(conv);
        let div_card = MetricCard::new(
            "card-dividend",
            I18nCatalog::tr("card.dividend_interest"),
            div_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv);
        let fee_card = MetricCard::new(
            "card-fee",
            I18nCatalog::tr("card.fee_total"),
            fee_val,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv);

        let hero_nav = MetricCard::new(
            "hero-nav",
            I18nCatalog::tr("overview.hero"),
            nav_opt,
            ccy.clone(),
            qual,
        )
        .with_color_convention(conv);
        let hero_pnl = conv.format_signed_change(pnl_opt, &ccy);
        let (hero_pnl_fg, _) = conv.colors(hero_pnl.direction, cx);
        let scope_caption = format!(
            "{} · {}{} · {}",
            if state.scope.resolved_accounts.is_empty() {
                "—".to_string()
            } else {
                state.scope.resolved_accounts.join(", ")
            },
            state
                .scope
                .start_date
                .map(|date| format!("{date} → "))
                .unwrap_or_default(),
            state.scope.as_of_date,
            ccy
        );

        v_flex()
            .w_full()
            .gap_3()
            .child(
                h_flex()
                    .id("overview-hero")
                    .w_full()
                    .p_4()
                    .gap_6()
                    .items_end()
                    .flex_wrap()
                    .bg(cx.theme().background)
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius_lg)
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
                                            .text_color(caption)
                                            .child(I18nCatalog::tr("overview.hero")),
                                    )
                                    .child(MetricCard::render_quality_pill(qual, Locale::ZhCn, cx)),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_size(px(28.))
                                    .font_bold()
                                    .child(hero_nav.formatted_display_line()),
                            ),
                    )
                    .child(
                        v_flex()
                            .pb_1()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(caption)
                                    .child(I18nCatalog::tr("card.total_pnl")),
                            )
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_base()
                                    .font_semibold()
                                    .text_color(hero_pnl_fg)
                                    .child(hero_pnl.text),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        v_flex()
                            .pb_1()
                            .items_end()
                            .text_xs()
                            .text_color(caption)
                            .child(scope_caption)
                            .child(cov_note),
                    ),
            )
            .child(section_heading(
                I18nCatalog::tr("overview.assets_section"),
                cx,
            ))
            .child(
                h_flex()
                    .id("overview-cards-grid")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .gap_3()
                    .child(cash_card.render_card(cx).on_click(cx.listener(
                        |panel, _, window, cx| {
                            panel
                                .controller
                                .update(cx, |ctl, cx| ctl.navigate("nav.assets", window, cx))
                        },
                    )))
                    .child(nav_card.render_card(cx).on_click(cx.listener(
                        |panel, _, window, cx| {
                            panel
                                .controller
                                .update(cx, |ctl, cx| ctl.navigate("nav.assets", window, cx))
                        },
                    )))
                    .child(pnl_card.render_card(cx).on_click(cx.listener(
                        |panel, _, window, cx| {
                            panel
                                .controller
                                .update(cx, |ctl, cx| ctl.navigate("nav.assets", window, cx))
                        },
                    )))
                    .child(inv_card.render_card(cx)),
            )
            .child(section_heading(
                I18nCatalog::tr("overview.breakdown_section"),
                cx,
            ))
            .child(
                h_flex()
                    .id("breakdown-cards-grid")
                    .test_support()
                    .w_full()
                    .flex_wrap()
                    .gap_3()
                    .child(realized_card.render_card(cx))
                    .child(unrealized_card.render_card(cx))
                    .child(div_card.render_card(cx))
                    .child(fee_card.render_card(cx)),
            )
    }
}
