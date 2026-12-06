//! Assets page rendering (`nav.assets`): segmented sub-tabs for holdings & FIFO lots,
//! formatted transaction flows, balance reconciliation, manual valuations, and fill amendments.

use chrono::{DateTime, Utc};
use delta_app::{
    parse_decimal_lossless, to_canonical_text, AccountBalanceSnapshotDto, ManualValuation,
    TransactionRowDto,
};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, Context, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window,
};

use crate::components::{filter_pill, section_card, section_heading_with_subtitle, status_pill};
use crate::controller::UiAction;
use crate::i18n::I18nCatalog;
use crate::theme::Chrome;
use crate::ui_forms::{date, invalid};
use crate::workbench::{
    AssetsSubTab, CenterWorkspacePanel, MarkerSelectionOutcome, WorkbenchSharedState,
};

fn format_short_timestamp(raw: &str) -> String {
    if let Ok(dt) = DateTime::parse_from_rfc3339(raw) {
        return dt.format("%Y-%m-%d %H:%M").to_string();
    }
    let normalized = raw.replace('T', " ");
    if normalized.len() >= 16 && normalized.is_char_boundary(16) {
        normalized[..16].to_string()
    } else {
        normalized
    }
}

fn friendly_event_type(raw: &str, cx: &App) -> (String, Hsla, Hsla) {
    let (info_fg, info_bg) = Chrome::badge_info(cx);
    let (success_fg, success_bg) = Chrome::badge_success(cx);
    let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
    let (danger_fg, danger_bg) = Chrome::badge_danger(cx);
    let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
    match raw.trim().to_ascii_lowercase().as_str() {
        "opening_balance" => ("期初余额".into(), neutral_fg, neutral_bg),
        "buy" => ("买入".into(), info_fg, info_bg),
        "sell" => ("卖出".into(), warn_fg, warn_bg),
        "cash_exchange" => ("换汇".into(), info_fg, info_bg),
        "deposit" => ("入金".into(), success_fg, success_bg),
        "withdrawal" | "withdraw" => ("出金".into(), neutral_fg, neutral_bg),
        "transfer_in" => ("转入".into(), success_fg, success_bg),
        "transfer_out" => ("转出".into(), neutral_fg, neutral_bg),
        "position_transfer_in" => ("持仓转入".into(), info_fg, info_bg),
        "position_transfer_out" => ("持仓转出".into(), warn_fg, warn_bg),
        "cash_dividend" | "dividend" => ("分红".into(), success_fg, success_bg),
        "interest" => ("利息".into(), success_fg, success_bg),
        "split" => ("拆股".into(), info_fg, info_bg),
        "fee_only" | "fee" => ("费用".into(), danger_fg, danger_bg),
        "reversal" => ("冲正".into(), danger_fg, danger_bg),
        other => (other.to_string(), neutral_fg, neutral_bg),
    }
}

impl CenterWorkspacePanel {
    pub(crate) fn render_assets(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_tab = state.assets_sub_tab;
        let lots_count = state
            .holdings_lots
            .as_ref()
            .map(|hl| hl.value.open_lots.len())
            .unwrap_or(0);
        let flows_count = state
            .transactions
            .as_ref()
            .map(|txs| txs.value.len())
            .unwrap_or(0);
        let recon_count = state
            .reconciliation_issues
            .as_ref()
            .map(|ri| ri.value.len())
            .unwrap_or(0);
        let manual_count = state.manual_valuations.len();

        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);

        let is_holdings_tab = matches!(active_tab, AssetsSubTab::Holdings | AssetsSubTab::FifoLots);
        let is_flows_tab = active_tab == AssetsSubTab::Flows;
        let is_recon_tab = active_tab == AssetsSubTab::Reconciliation;
        let is_manual_tab = active_tab == AssetsSubTab::ManualValuations;

        let recon_tab_label = if recon_count > 0 {
            format!("对账与差异 ({recon_count})")
        } else {
            "对账与差异".to_string()
        };

        let selected_fill = match &state.selected_marker_outcome {
            Some(MarkerSelectionOutcome::TradeFill(row)) => Some(row),
            _ => None,
        };

        let tab_body: AnyElement = match active_tab {
            AssetsSubTab::Holdings | AssetsSubTab::FifoLots => self
                .render_assets_holdings_tab(state, cx)
                .into_any_element(),
            AssetsSubTab::Flows => self.render_assets_flows_tab(state, cx).into_any_element(),
            AssetsSubTab::Reconciliation => self
                .render_assets_reconciliation_tab(state, cx)
                .into_any_element(),
            AssetsSubTab::ManualValuations => {
                self.render_assets_manual_tab(state, cx).into_any_element()
            }
        };

        v_flex()
            .id("assets-and-journal-section")
            .test_support()
            .w_full()
            .gap_3()
            .child(
                // Sleek segmented sub-tab bar
                h_flex()
                    .id("assets-subtab-bar")
                    .w_full()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .bg(Chrome::surface(cx))
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius_lg)
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(
                                filter_pill(
                                    "assets-tab-holdings",
                                    "持仓与批次",
                                    is_holdings_tab,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        panel.controller.update(cx, |ctl, cx| {
                                            ctl.set_assets_tab(AssetsSubTab::Holdings, cx)
                                        });
                                    },
                                )),
                            )
                            .child(
                                filter_pill("assets-tab-flows", "成交流水", is_flows_tab, cx)
                                    .on_click(cx.listener(|panel, _, _, cx| {
                                        panel.controller.update(cx, |ctl, cx| {
                                            ctl.set_assets_tab(AssetsSubTab::Flows, cx)
                                        });
                                    })),
                            )
                            .child(
                                filter_pill(
                                    "assets-tab-reconciliation",
                                    recon_tab_label,
                                    is_recon_tab,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        panel.controller.update(cx, |ctl, cx| {
                                            ctl.set_assets_tab(AssetsSubTab::Reconciliation, cx)
                                        });
                                    },
                                )),
                            )
                            .child(
                                filter_pill("assets-tab-manual", "手工资产估值", is_manual_tab, cx)
                                    .on_click(cx.listener(|panel, _, _, cx| {
                                        panel.controller.update(cx, |ctl, cx| {
                                            ctl.set_assets_tab(AssetsSubTab::ManualValuations, cx)
                                        });
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(status_pill(
                                format!(
                                    "批次 {lots_count} · 流水 {flows_count} · 手工 {manual_count}"
                                ),
                                neutral_fg,
                                neutral_bg,
                            ))
                            .when(recon_count > 0, |row| {
                                row.child(status_pill(
                                    format!("待核对 {recon_count}"),
                                    warn_fg,
                                    warn_bg,
                                ))
                            }),
                    ),
            )
            .when_some(selected_fill, |root, row| {
                root.child(self.render_selected_fill_card(row, cx))
            })
            .child(tab_body)
    }

    fn render_assets_holdings_tab(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let (success_fg, success_bg) = Chrome::badge_success(cx);
        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);

        let lots_summary = state
            .holdings_lots
            .as_ref()
            .map(|hl| {
                hl.value
                    .open_lots
                    .iter()
                    .map(|l| {
                        format!(
                            "LOT:{}:{}:qty={}:cost={}",
                            l.account_id,
                            l.asset_id,
                            to_canonical_text(l.remaining_quantity),
                            to_canonical_text(l.remaining_cost_book)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();

        let cash_balances = state
            .holdings_lots
            .as_ref()
            .map(|hl| hl.value.cash_balances.clone())
            .unwrap_or_default();
        let holdings = state
            .holdings_lots
            .as_ref()
            .map(|hl| hl.value.holdings.clone())
            .unwrap_or_default();
        let open_lots = state
            .holdings_lots
            .as_ref()
            .map(|hl| hl.value.open_lots.clone())
            .unwrap_or_default();

        v_flex()
            .w_full()
            .gap_3()
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "现金与当前持仓",
                        "按所选范围汇总各账户现金余额与持仓成本",
                        cx,
                    ))
                    .when(!cash_balances.is_empty(), |card| {
                        card.child(h_flex().w_full().gap_2().flex_wrap().children(
                            cash_balances.into_iter().map(|(acct, ccy, qty, _cost)| {
                                h_flex()
                                    .px_3()
                                    .py_1p5()
                                    .gap_2()
                                    .items_center()
                                    .rounded(cx.theme().radius)
                                    .bg(Chrome::canvas(cx))
                                    .border_1()
                                    .border_color(Chrome::border_subtle(cx))
                                    .child(status_pill(acct, neutral_fg, neutral_bg))
                                    .child(
                                        div()
                                            .font_family(mono_font.clone())
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .child(format!("{} {ccy}", to_canonical_text(qty))),
                                    )
                            }),
                        ))
                    })
                    .child(
                        v_flex()
                            .id("holdings-summary-table")
                            .w_full()
                            .bg(cx.theme().table)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius)
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .px_3()
                                    .py_2()
                                    .gap_2()
                                    .bg(cx.theme().table_head)
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(caption)
                                    .child(
                                        div().w(px(110.)).child(I18nCatalog::tr("assets.account")),
                                    )
                                    .child(div().flex_1().child(I18nCatalog::tr("assets.asset")))
                                    .child(div().w(px(120.)).text_right().child("持仓数量"))
                                    .child(div().w(px(130.)).text_right().child("账面成本"))
                                    .child(div().w(px(100.)).text_right().child("成本口径")),
                            )
                            .when(holdings.is_empty(), |t| {
                                t.child(
                                    div()
                                        .px_3()
                                        .py_4()
                                        .text_xs()
                                        .text_color(caption)
                                        .child("当前范围暂无持仓记录"),
                                )
                            })
                            .children(holdings.into_iter().enumerate().map(|(idx, h)| {
                                let cost_text = if h.cost_known {
                                    to_canonical_text(h.carrying_cost)
                                } else {
                                    "—".to_string()
                                };
                                h_flex()
                                    .px_3()
                                    .py_2()
                                    .gap_2()
                                    .items_center()
                                    .border_t_1()
                                    .border_color(cx.theme().table_row_border)
                                    .when(idx % 2 == 1, |r| r.bg(cx.theme().table_even))
                                    .text_sm()
                                    .child(
                                        div()
                                            .w(px(110.))
                                            .truncate()
                                            .text_color(Chrome::text_secondary(cx))
                                            .child(h.account_id),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .font_family(mono_font.clone())
                                            .font_weight(FontWeight::MEDIUM)
                                            .truncate()
                                            .child(h.asset_id),
                                    )
                                    .child(
                                        div()
                                            .w(px(120.))
                                            .text_right()
                                            .font_family(mono_font.clone())
                                            .child(to_canonical_text(h.quantity)),
                                    )
                                    .child(
                                        div()
                                            .w(px(130.))
                                            .text_right()
                                            .font_family(mono_font.clone())
                                            .child(cost_text),
                                    )
                                    .child(h_flex().w(px(100.)).justify_end().child(
                                        if h.cost_known {
                                            status_pill("完整", success_fg, success_bg)
                                        } else {
                                            status_pill("缺失", warn_fg, warn_bg)
                                        },
                                    ))
                            })),
                    ),
            )
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        I18nCatalog::tr("assets.lots_section"),
                        "按先进先出 (FIFO) 逐笔追踪剩余数量、账面成本与单位成本",
                        cx,
                    ))
                    .child(
                        div()
                            .id("fifo-lots-summary")
                            .test_support()
                            .w_full()
                            .child(
                                v_flex()
                                    .id("fifo-lots-table")
                                    .w_full()
                                    .bg(cx.theme().table)
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded(cx.theme().radius)
                                    .overflow_hidden()
                                    .child(
                                        h_flex()
                                            .px_3()
                                            .py_2()
                                            .gap_2()
                                            .bg(cx.theme().table_head)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(caption)
                                            .child(
                                                div()
                                                    .w(px(110.))
                                                    .child(I18nCatalog::tr("assets.account")),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .child(I18nCatalog::tr("assets.asset")),
                                            )
                                            .child(
                                                div()
                                                    .w(px(120.))
                                                    .text_right()
                                                    .child(I18nCatalog::tr("assets.quantity")),
                                            )
                                            .child(
                                                div()
                                                    .w(px(130.))
                                                    .text_right()
                                                    .child(I18nCatalog::tr("assets.cost")),
                                            )
                                            .child(
                                                div().w(px(120.)).text_right().child("单位成本"),
                                            ),
                                    )
                                    .when(open_lots.is_empty(), |t| {
                                        t.child(
                                            div()
                                                .px_3()
                                                .py_4()
                                                .text_xs()
                                                .text_color(caption)
                                                .child(I18nCatalog::tr("assets.none")),
                                        )
                                    })
                                    .children(open_lots.into_iter().enumerate().map(
                                        |(idx, lot)| {
                                            let unit = lot
                                                .unit_cost()
                                                .map(to_canonical_text)
                                                .unwrap_or_else(|| "—".to_string());
                                            let cost = if lot.cost_known {
                                                to_canonical_text(lot.remaining_cost_book)
                                            } else {
                                                "—".to_string()
                                            };
                                            h_flex()
                                                .px_3()
                                                .py_2()
                                                .gap_2()
                                                .items_center()
                                                .border_t_1()
                                                .border_color(cx.theme().table_row_border)
                                                .when(idx % 2 == 1, |r| r.bg(cx.theme().table_even))
                                                .text_sm()
                                                .child(
                                                    div()
                                                        .w(px(110.))
                                                        .truncate()
                                                        .text_color(Chrome::text_secondary(cx))
                                                        .child(lot.account_id),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .font_family(mono_font.clone())
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .truncate()
                                                        .child(lot.asset_id),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(120.))
                                                        .text_right()
                                                        .font_family(mono_font.clone())
                                                        .child(to_canonical_text(
                                                            lot.remaining_quantity,
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(130.))
                                                        .text_right()
                                                        .font_family(mono_font.clone())
                                                        .child(cost),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(120.))
                                                        .text_right()
                                                        .font_family(mono_font.clone())
                                                        .text_color(Chrome::text_secondary(cx))
                                                        .child(unit),
                                                )
                                        },
                                    )),
                            )
                            .test_text(lots_summary),
                    ),
            )
    }

    fn render_assets_flows_tab(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let hover_bg = cx.theme().table_hover;
        let active_bg = cx.theme().table_active;

        let rows: Vec<TransactionRowDto> = state
            .transactions
            .as_ref()
            .map(|txs| txs.value.clone())
            .unwrap_or_default();
        let offset = state.transaction_filter.offset;
        let limit = state.transaction_filter.limit;
        let active_filter_symbol = state.transaction_filter.instrument_id.clone();
        let selected_event_id = match &state.selected_marker_outcome {
            Some(MarkerSelectionOutcome::TradeFill(row)) => Some(row.event_id.as_str()),
            _ => None,
        };
        let range_label = if rows.is_empty() {
            "0 条记录".to_string()
        } else {
            format!("第 {}–{} 条", offset + 1, offset + rows.len())
        };
        let can_prev = offset > 0;
        let can_next = rows.len() >= limit;

        section_card(cx)
            .child(section_heading_with_subtitle(
                I18nCatalog::tr("assets.flows_section"),
                "点击任意流水行可查看原始回执并进行非破坏性更正",
                cx,
            ))
            .child(
                h_flex()
                    .id("assets-controls")
                    .w_full()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(self.fields.compact("form.transaction_search", 210.))
                            .child(
                                Button::new("transaction-filter")
                                    .small()
                                    .primary()
                                    .icon(IconName::Search)
                                    .label(I18nCatalog::tr("action.search"))
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        let mut filter = crate::lock_or_recover(&panel.state)
                                            .transaction_filter
                                            .clone();
                                        let id = panel.fields.value("form.transaction_search", cx);
                                        filter.instrument_id = if id.trim().is_empty() {
                                            None
                                        } else {
                                            Some(id.trim().to_string())
                                        };
                                        filter.offset = 0;
                                        panel.dispatch(
                                            Ok(UiAction::PageTransactions(filter)),
                                            window,
                                            cx,
                                        );
                                    })),
                            )
                            .when_some(active_filter_symbol, |row, symbol| {
                                row.child(status_pill(
                                    format!("已筛选：{symbol}"),
                                    info_fg,
                                    info_bg,
                                ))
                                .child(
                                    Button::new("transaction-clear-filter")
                                        .xsmall()
                                        .ghost()
                                        .label("清除筛选")
                                        .on_click(cx.listener(|panel, _, window, cx| {
                                            panel.fields.set(
                                                "form.transaction_search",
                                                "",
                                                window,
                                                cx,
                                            );
                                            let mut filter = crate::lock_or_recover(&panel.state)
                                                .transaction_filter
                                                .clone();
                                            filter.instrument_id = None;
                                            filter.offset = 0;
                                            panel.dispatch(
                                                Ok(UiAction::PageTransactions(filter)),
                                                window,
                                                cx,
                                            );
                                        })),
                                )
                            }),
                    )
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(div().text_xs().text_color(caption).child(range_label))
                            .child(
                                Button::new("transaction-prev")
                                    .xsmall()
                                    .outline()
                                    .disabled(!can_prev)
                                    .label("上一页")
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.page_transactions(false, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("transaction-next")
                                    .xsmall()
                                    .outline()
                                    .disabled(!can_next)
                                    .label("下一页")
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.page_transactions(true, window, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                // Spacious readable flows table with short timestamps, Chinese event pills, and tabular mono numbers
                v_flex()
                    .id("flows-readable-table")
                    .w_full()
                    .bg(cx.theme().table)
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius)
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .w_full()
                            .px_3()
                            .py_2()
                            .gap_2()
                            .bg(cx.theme().table_head)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(caption)
                            .child(div().w(px(136.)).flex_none().child("时间 (UTC)"))
                            .child(div().w(px(86.)).flex_none().child("账户"))
                            .child(div().w(px(84.)).flex_none().child("类型"))
                            .child(div().flex_1().min_w(px(110.)).child("标的 / 币种"))
                            .child(div().w(px(96.)).flex_none().text_right().child("数量"))
                            .child(div().w(px(116.)).flex_none().text_right().child("成交价"))
                            .child(div().w(px(96.)).flex_none().text_right().child("费用"))
                            .child(div().w(px(108.)).flex_none().child("来源批次")),
                    )
                    .when(rows.is_empty(), |table| {
                        table.child(
                            div()
                                .px_3()
                                .py_6()
                                .text_xs()
                                .text_color(caption)
                                .child("当前筛选条件下暂无成交流水记录"),
                        )
                    })
                    .when(!rows.is_empty(), |table| {
                        table.child(
                            v_flex()
                                .id("flows-readable-scroll")
                                .w_full()
                                .max_h(px(460.))
                                .overflow_y_scroll()
                                .children(rows.into_iter().enumerate().map(|(idx, row)| {
                                    let is_selected =
                                        selected_event_id == Some(row.event_id.as_str());
                                    let event_id = row.event_id.clone();
                                    let (ev_label, ev_fg, ev_bg) =
                                        friendly_event_type(&row.event_type, cx);
                                    let asset = row
                                        .instrument_id
                                        .clone()
                                        .unwrap_or_else(|| row.asset_id.clone());
                                    let price_text = row
                                        .price
                                        .map(|p| {
                                            format!(
                                                "{} {}",
                                                to_canonical_text(p),
                                                row.quote_currency
                                            )
                                        })
                                        .unwrap_or_else(|| "—".to_string());
                                    let fee_text = format!(
                                        "{} {}",
                                        to_canonical_text(row.fee_amount),
                                        row.fee_currency
                                    );
                                    let source_text =
                                        row.source_ref.unwrap_or_else(|| "—".to_string());
                                    let ts_text = format_short_timestamp(&row.occurred_at);
                                    h_flex()
                                        .id(SharedString::from(format!("flow-row-{idx}")))
                                        .w_full()
                                        .px_3()
                                        .py_2()
                                        .gap_2()
                                        .items_center()
                                        .border_t_1()
                                        .border_color(cx.theme().table_row_border)
                                        .when(is_selected, |el| el.bg(active_bg))
                                        .when(!is_selected && idx % 2 == 1, |el| {
                                            el.bg(cx.theme().table_even)
                                        })
                                        .cursor_pointer()
                                        .hover(move |el| {
                                            el.bg(if is_selected { active_bg } else { hover_bg })
                                        })
                                        .text_xs()
                                        .child(
                                            div()
                                                .w(px(136.))
                                                .flex_none()
                                                .font_family(mono_font.clone())
                                                .text_color(Chrome::text_secondary(cx))
                                                .child(ts_text),
                                        )
                                        .child(
                                            div()
                                                .w(px(86.))
                                                .flex_none()
                                                .truncate()
                                                .text_color(Chrome::text_secondary(cx))
                                                .child(row.account_id),
                                        )
                                        .child(
                                            h_flex()
                                                .w(px(84.))
                                                .flex_none()
                                                .child(status_pill(ev_label, ev_fg, ev_bg)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(110.))
                                                .font_family(mono_font.clone())
                                                .font_weight(FontWeight::MEDIUM)
                                                .truncate()
                                                .child(asset),
                                        )
                                        .child(
                                            div()
                                                .w(px(96.))
                                                .flex_none()
                                                .text_right()
                                                .font_family(mono_font.clone())
                                                .child(to_canonical_text(row.quantity)),
                                        )
                                        .child(
                                            div()
                                                .w(px(116.))
                                                .flex_none()
                                                .text_right()
                                                .font_family(mono_font.clone())
                                                .child(price_text),
                                        )
                                        .child(
                                            div()
                                                .w(px(96.))
                                                .flex_none()
                                                .text_right()
                                                .font_family(mono_font.clone())
                                                .text_color(Chrome::text_secondary(cx))
                                                .child(fee_text),
                                        )
                                        .child(
                                            div()
                                                .w(px(108.))
                                                .flex_none()
                                                .truncate()
                                                .text_color(caption)
                                                .child(source_text),
                                        )
                                        .on_click(cx.listener(move |panel, _, window, cx| {
                                            panel.dispatch(
                                                Ok(UiAction::SelectTransaction(event_id.clone())),
                                                window,
                                                cx,
                                            );
                                        }))
                                })),
                        )
                    }),
            )
    }

    fn render_assets_reconciliation_tab(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let (success_fg, success_bg) = Chrome::badge_success(cx);
        let (warn_fg, _warn_bg) = Chrome::badge_warning(cx);

        let recon_summary = state
            .reconciliation_issues
            .as_ref()
            .map(|ri| {
                ri.value
                    .iter()
                    .map(|r| {
                        format!(
                            "RECON:{}:{}:exp={}:obs={}:diff={}",
                            r.account_id, r.asset_id, r.expected, r.observed, r.difference
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            })
            .unwrap_or_default();

        let recon_rows = state
            .reconciliation_issues
            .as_ref()
            .map(|ri| ri.value.clone())
            .unwrap_or_default();

        v_flex()
            .w_full()
            .gap_3()
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        I18nCatalog::tr("assets.recon_section"),
                        "仅展示账本计算值与实测快照差异，绝不自动篡改原始持仓",
                        cx,
                    ))
                    .child(
                        div()
                            .id("reconciliation-summary")
                            .test_support()
                            .w_full()
                            .child(
                                v_flex()
                                    .id("reconciliation-table")
                                    .w_full()
                                    .bg(cx.theme().table)
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded(cx.theme().radius)
                                    .overflow_hidden()
                                    .child(
                                        h_flex()
                                            .px_3()
                                            .py_2()
                                            .gap_2()
                                            .bg(cx.theme().table_head)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(caption)
                                            .child(
                                                div()
                                                    .w(px(110.))
                                                    .child(I18nCatalog::tr("assets.account")),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .child(I18nCatalog::tr("assets.asset")),
                                            )
                                            .child(
                                                div()
                                                    .w(px(120.))
                                                    .text_right()
                                                    .child(I18nCatalog::tr("assets.expected")),
                                            )
                                            .child(
                                                div()
                                                    .w(px(120.))
                                                    .text_right()
                                                    .child(I18nCatalog::tr("assets.observed")),
                                            )
                                            .child(
                                                div()
                                                    .w(px(120.))
                                                    .text_right()
                                                    .child(I18nCatalog::tr("assets.difference")),
                                            ),
                                    )
                                    .when(recon_rows.is_empty(), |t| {
                                        t.child(
                                            h_flex()
                                                .px_3()
                                                .py_4()
                                                .gap_2()
                                                .items_center()
                                                .child(
                                                    Icon::new(IconName::CircleCheck)
                                                        .small()
                                                        .text_color(success_fg),
                                                )
                                                .child(status_pill(
                                                    "账实一致 · 暂无未解决差异",
                                                    success_fg,
                                                    success_bg,
                                                )),
                                        )
                                    })
                                    .children(recon_rows.into_iter().enumerate().map(
                                        |(idx, r)| {
                                            h_flex()
                                                .px_3()
                                                .py_2()
                                                .gap_2()
                                                .items_center()
                                                .border_t_1()
                                                .border_color(cx.theme().table_row_border)
                                                .when(idx % 2 == 1, |row| {
                                                    row.bg(cx.theme().table_even)
                                                })
                                                .text_sm()
                                                .child(
                                                    div()
                                                        .w(px(110.))
                                                        .truncate()
                                                        .text_color(Chrome::text_secondary(cx))
                                                        .child(r.account_id),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .font_family(mono_font.clone())
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .truncate()
                                                        .child(r.asset_id),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(120.))
                                                        .text_right()
                                                        .font_family(mono_font.clone())
                                                        .child(r.expected),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(120.))
                                                        .text_right()
                                                        .font_family(mono_font.clone())
                                                        .child(r.observed),
                                                )
                                                .child(
                                                    div()
                                                        .w(px(120.))
                                                        .text_right()
                                                        .font_family(mono_font.clone())
                                                        .font_semibold()
                                                        .text_color(warn_fg)
                                                        .child(r.difference),
                                                )
                                        },
                                    )),
                            )
                            .test_text(recon_summary),
                    ),
            )
            .child(
                section_card(cx)
                    .id("assets-controls")
                    .child(section_heading_with_subtitle(
                        I18nCatalog::tr("form.balance_reconciliation"),
                        "录入券商或交易所实测快照以检查账本差异",
                        cx,
                    ))
                    .child(self.fields.row(&[
                        "form.balance_account",
                        "form.balance_asset",
                        "form.balance_qty",
                        "form.balance_time",
                    ]))
                    .child(
                        h_flex().gap_2().child(
                            Button::new("balance-reconcile")
                                .small()
                                .primary()
                                .label(I18nCatalog::tr("action.reconcile"))
                                .on_click(cx.listener(|panel, _, window, cx| {
                                    let result = (|| {
                                        let time = DateTime::parse_from_rfc3339(
                                            &panel.fields.value("form.balance_time", cx),
                                        )
                                        .map_err(|_| invalid("时间请使用含时区的 RFC3339 格式"))?
                                        .with_timezone(&Utc);
                                        let quantity = parse_decimal_lossless(
                                            &panel.fields.value("form.balance_qty", cx),
                                        )
                                        .map_err(|e| invalid(e.to_string()))?;
                                        Ok(UiAction::Reconcile {
                                            account: panel.fields.value("form.balance_account", cx),
                                            snapshots: vec![AccountBalanceSnapshotDto {
                                                asset_id: panel
                                                    .fields
                                                    .value("form.balance_asset", cx),
                                                quantity,
                                                as_of: time,
                                            }],
                                        })
                                    })();
                                    panel.dispatch(result, window, cx);
                                })),
                        ),
                    ),
            )
    }

    fn render_assets_manual_tab(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);

        v_flex()
            .w_full()
            .gap_3()
            .child(
                section_card(cx)
                    .child(section_heading_with_subtitle(
                        "已登记手工资产与负债",
                        "适用于银行定期、场外理财或未自动同步的资产负债项目",
                        cx,
                    ))
                    .child(
                        v_flex()
                            .id("manual-valuations-table")
                            .w_full()
                            .bg(cx.theme().table)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius)
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .px_3()
                                    .py_2()
                                    .gap_2()
                                    .bg(cx.theme().table_head)
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(caption)
                                    .child(div().w(px(100.)).child("账户"))
                                    .child(div().flex_1().child("资产 / 负债名称"))
                                    .child(div().w(px(76.)).child("分类"))
                                    .child(div().w(px(140.)).text_right().child("估值金额"))
                                    .child(div().w(px(110.)).child("估值日期"))
                                    .child(div().w(px(100.)).child("估值方式")),
                            )
                            .when(state.manual_valuations.is_empty(), |t| {
                                t.child(
                                    div()
                                        .px_3()
                                        .py_4()
                                        .text_xs()
                                        .text_color(caption)
                                        .child("尚未登记手工资产或负债估值，可在下方表单新增。"),
                                )
                            })
                            .children(state.manual_valuations.iter().enumerate().map(
                                |(idx, v)| {
                                    h_flex()
                                        .px_3()
                                        .py_2()
                                        .gap_2()
                                        .items_center()
                                        .border_t_1()
                                        .border_color(cx.theme().table_row_border)
                                        .when(idx % 2 == 1, |r| r.bg(cx.theme().table_even))
                                        .text_sm()
                                        .child(
                                            div()
                                                .w(px(100.))
                                                .truncate()
                                                .text_color(Chrome::text_secondary(cx))
                                                .child(v.account_id.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .font_weight(FontWeight::MEDIUM)
                                                .truncate()
                                                .child(v.asset_or_liability_id.clone()),
                                        )
                                        .child(h_flex().w(px(76.)).child(if v.is_liability {
                                            status_pill("负债", warn_fg, warn_bg)
                                        } else {
                                            status_pill("资产", info_fg, info_bg)
                                        }))
                                        .child(
                                            div()
                                                .w(px(140.))
                                                .text_right()
                                                .font_family(mono_font.clone())
                                                .child(format!(
                                                    "{} {}",
                                                    to_canonical_text(v.value),
                                                    v.currency
                                                )),
                                        )
                                        .child(
                                            div()
                                                .w(px(110.))
                                                .font_family(mono_font.clone())
                                                .text_xs()
                                                .text_color(Chrome::text_secondary(cx))
                                                .child(v.as_of.to_string()),
                                        )
                                        .child(
                                            div()
                                                .w(px(100.))
                                                .text_xs()
                                                .text_color(caption)
                                                .truncate()
                                                .child(v.method.clone()),
                                        )
                                },
                            )),
                    ),
            )
            .child(
                section_card(cx)
                    .id("assets-controls")
                    .child(section_heading_with_subtitle(
                        I18nCatalog::tr("form.manual_valuation"),
                        "保存后将按估值日期纳入对应账户资产或负债统计",
                        cx,
                    ))
                    .child(self.fields.row(&[
                        "form.asset_account_id",
                        "form.asset_id",
                        "form.value",
                        "form.currency",
                    ]))
                    .child(
                        self.fields
                            .row(&["form.valuation_date", "form.valuation_method"]),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("manual-asset-save")
                                    .small()
                                    .primary()
                                    .label(I18nCatalog::tr("action.save_asset"))
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.manual_valuation(false, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("manual-liability-save")
                                    .small()
                                    .outline()
                                    .label(I18nCatalog::tr("action.save_liability"))
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.manual_valuation(true, window, cx)
                                    })),
                            ),
                    ),
            )
    }

    fn render_selected_fill_card(
        &self,
        row: &TransactionRowDto,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let (ev_label, ev_fg, ev_bg) = friendly_event_type(&row.event_type, cx);
        let id = row.event_id.clone();
        let asset = row
            .instrument_id
            .clone()
            .unwrap_or_else(|| row.asset_id.clone());
        let raw_payload = row.raw_payload.clone().unwrap_or_default();

        section_card(cx)
            .id("selected-transaction-card")
            .border_color(cx.theme().primary.opacity(0.45))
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
                            .flex_wrap()
                            .child(status_pill(ev_label, ev_fg, ev_bg))
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_sm()
                                    .font_semibold()
                                    .child(asset),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_xs()
                                    .text_color(caption)
                                    .child(format!(
                                        "{} · {} · {}",
                                        row.account_id,
                                        format_short_timestamp(&row.occurred_at),
                                        row.event_id
                                    )),
                            ),
                    )
                    .child(
                        Button::new("transaction-clear-selection")
                            .xsmall()
                            .ghost()
                            .label("收起详情")
                            .on_click(cx.listener(|panel, _, _, cx| {
                                crate::lock_or_recover(&panel.state).selected_marker_outcome = None;
                                cx.notify();
                            })),
                    ),
            )
            .when(!raw_payload.is_empty(), |card| {
                card.child(
                    div()
                        .p_2()
                        .rounded(cx.theme().radius)
                        .bg(Chrome::canvas(cx))
                        .font_family(mono_font.clone())
                        .text_xs()
                        .text_color(Chrome::text_secondary(cx))
                        .child(raw_payload),
                )
            })
            .child(
                self.fields
                    .row(&["form.amend_qty", "form.amend_price", "form.amend_fee"]),
            )
            .child(
                h_flex().gap_2().child(
                    Button::new("transaction-amend")
                        .small()
                        .primary()
                        .label(I18nCatalog::tr("action.amend"))
                        .on_click(cx.listener(move |panel, _, window, cx| {
                            let result = (|| {
                                let price = panel.fields.value("form.amend_price", cx);
                                Ok(UiAction::Amend {
                                    event: id.clone(),
                                    quantity: parse_decimal_lossless(
                                        &panel.fields.value("form.amend_qty", cx),
                                    )
                                    .map_err(|e| invalid(e.to_string()))?,
                                    price: if price.trim().is_empty() {
                                        None
                                    } else {
                                        Some(
                                            parse_decimal_lossless(&price)
                                                .map_err(|e| invalid(e.to_string()))?,
                                        )
                                    },
                                    fee: parse_decimal_lossless(
                                        &panel.fields.value("form.amend_fee", cx),
                                    )
                                    .map_err(|e| invalid(e.to_string()))?,
                                })
                            })();
                            panel.dispatch(result, window, cx);
                        })),
                ),
            )
    }

    fn page_transactions(&self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let mut filter = crate::lock_or_recover(&self.state)
            .transaction_filter
            .clone();
        filter.offset = if next {
            filter.offset.saturating_add(filter.limit)
        } else {
            filter.offset.saturating_sub(filter.limit)
        };
        self.dispatch(Ok(UiAction::PageTransactions(filter)), window, cx);
    }

    fn manual_valuation(&self, liability: bool, window: &mut Window, cx: &mut Context<Self>) {
        let result = (|| {
            let account = self.fields.value("form.asset_account_id", cx);
            let asset = self.fields.value("form.asset_id", cx);
            Ok(UiAction::ManualValuation(ManualValuation {
                id: format!("manual:{account}:{asset}"),
                account_id: account,
                asset_or_liability_id: asset,
                is_liability: liability,
                value: parse_decimal_lossless(&self.fields.value("form.value", cx))
                    .map_err(|e| invalid(e.to_string()))?,
                currency: self.fields.value("form.currency", cx),
                as_of: date(&self.fields.value("form.valuation_date", cx))?,
                method: self.fields.value("form.valuation_method", cx),
            }))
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
        apply_process_quiet_guards, count_visible_windows_for_current_process,
        seed_ac02_fixture_in_service, AppHost, AppService,
    };
    use gpui_kit::{px, size, TestAppContext};

    use super::format_short_timestamp;
    use crate::controller::WorkbenchUpdated;
    use crate::test_support::{click_id, has_rendered_id, temp_test_dir};
    use crate::workbench::{verification_app_paths, AssetsSubTab, DeltaWorkbench};

    #[test]
    fn short_timestamp_formats_iso_and_rfc3339_readably() {
        assert_eq!(
            format_short_timestamp("2026-01-02T10:00:00Z"),
            "2026-01-02 10:00"
        );
        assert_eq!(
            format_short_timestamp("2026-01-05T15:30:45+00:00"),
            "2026-01-05 15:30"
        );
    }

    #[gpui_kit::test]
    async fn assets_sub_tabs_switch_views_and_render_formatted_flows(cx: &mut TestAppContext) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("assets_subtabs", "flow");
        let mut svc =
            AppService::open(verification_app_paths(&tmp), "USD", "USD", "UTC", true).unwrap();
        seed_ac02_fixture_in_service(&mut svc).unwrap();
        let host = AppHost::from_service(svc);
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
        let (controller, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (view.controller.clone(), Arc::clone(view.shared_state()))
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                ctl.is_idle() && ctl.state.lock().unwrap().holdings_lots.is_some()
            })
            .await;

        click_id(cx, "nav-btn-nav-assets");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        // Default tab is Holdings -> shows FIFO lots summary.
        assert_eq!(state.lock().unwrap().assets_sub_tab, AssetsSubTab::Holdings);
        assert!(has_rendered_id(cx, "fifo-lots-summary"));
        assert!(!has_rendered_id(cx, "reconciliation-summary"));

        // Switch to Flows -> shows search & pagination & formatted flows rows.
        click_id(cx, "assets-tab-flows");
        assert_eq!(state.lock().unwrap().assets_sub_tab, AssetsSubTab::Flows);
        assert!(has_rendered_id(cx, "transaction-filter"));
        assert!(!has_rendered_id(cx, "fifo-lots-summary"));

        // Switch to Reconciliation -> shows reconciliation table & reconcile button.
        click_id(cx, "assets-tab-reconciliation");
        assert_eq!(
            state.lock().unwrap().assets_sub_tab,
            AssetsSubTab::Reconciliation
        );
        assert!(has_rendered_id(cx, "reconciliation-summary"));
        assert!(has_rendered_id(cx, "balance-reconcile"));

        // Switch to Manual Valuations -> shows manual asset save button.
        click_id(cx, "assets-tab-manual");
        assert_eq!(
            state.lock().unwrap().assets_sub_tab,
            AssetsSubTab::ManualValuations
        );
        assert!(has_rendered_id(cx, "manual-asset-save"));
        assert!(has_rendered_id(cx, "manual-liability-save"));

        // Switch back to Holdings.
        click_id(cx, "assets-tab-holdings");
        assert_eq!(state.lock().unwrap().assets_sub_tab, AssetsSubTab::Holdings);
        assert!(has_rendered_id(cx, "fifo-lots-summary"));
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
