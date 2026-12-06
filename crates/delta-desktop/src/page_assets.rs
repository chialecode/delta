//! Assets page rendering (`nav.assets`): FIFO lots, reconciliation differences, transaction
//! flows, manual valuations, and transaction amendments.

use chrono::{DateTime, Utc};
use delta_app::{
    parse_decimal_lossless, to_canonical_text, AccountBalanceSnapshotDto, ManualValuation,
};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::Button, h_flex, table::DataTable, v_flex, ActiveTheme as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, App, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
    TestSupportExt as _, Window,
};

use crate::components::section_heading;
use crate::controller::UiAction;
use crate::i18n::I18nCatalog;
use crate::theme::Chrome;
use crate::ui_forms::{date, invalid};
use crate::workbench::{CenterWorkspacePanel, MarkerSelectionOutcome, WorkbenchSharedState};

impl CenterWorkspacePanel {
    pub(crate) fn render_assets(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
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
        let lot_rows: Vec<Vec<String>> = state
            .holdings_lots
            .as_ref()
            .map(|hl| {
                hl.value
                    .open_lots
                    .iter()
                    .map(|l| {
                        vec![
                            l.account_id.clone(),
                            l.asset_id.clone(),
                            to_canonical_text(l.remaining_quantity),
                            to_canonical_text(l.remaining_cost_book),
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default();
        let recon_rows: Vec<Vec<String>> = state
            .reconciliation_issues
            .as_ref()
            .map(|ri| {
                ri.value
                    .iter()
                    .map(|r| {
                        vec![
                            r.account_id.clone(),
                            r.asset_id.clone(),
                            r.expected.to_string(),
                            r.observed.to_string(),
                            r.difference.to_string(),
                        ]
                    })
                    .collect()
            })
            .unwrap_or_default();

        let table = |id: &'static str, headers: &[&'static str], rows: &[Vec<String>], cx: &App| {
            let cols = headers.len();
            v_flex()
                .id(id)
                .w_full()
                .bg(cx.theme().table)
                .border_1()
                .border_color(cx.theme().border)
                .rounded(cx.theme().radius_lg)
                .overflow_hidden()
                .child(
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .bg(cx.theme().table_head)
                        .text_xs()
                        .text_color(caption)
                        .children(headers.iter().enumerate().map(|(i, h)| {
                            div()
                                .flex_1()
                                .when(i >= 2, |cell| cell.text_right())
                                .child(I18nCatalog::tr(h))
                        })),
                )
                .when(rows.is_empty(), |t| {
                    t.child(
                        div()
                            .px_3()
                            .py_3()
                            .text_xs()
                            .text_color(caption)
                            .child(I18nCatalog::tr("assets.none")),
                    )
                })
                .children(rows.iter().map(|row| {
                    h_flex()
                        .px_3()
                        .py_1p5()
                        .border_t_1()
                        .border_color(cx.theme().table_row_border)
                        .text_sm()
                        .children(row.iter().take(cols).enumerate().map(|(i, v)| {
                            div()
                                .flex_1()
                                .when(i >= 2, |cell| {
                                    cell.text_right()
                                        .font_family(cx.theme().mono_font_family.clone())
                                })
                                .child(v.clone())
                        }))
                }))
        };

        v_flex()
            .w_full()
            .gap_3()
            .child(
                v_flex()
                    .id("assets-and-journal-section")
                    .test_support()
                    .w_full()
                    .gap_3()
                    .child(section_heading(I18nCatalog::tr("assets.lots_section"), cx))
                    .child(
                        div()
                            .id("fifo-lots-summary")
                            .test_support()
                            .w_full()
                            .child(table(
                                "fifo-lots-table",
                                &[
                                    "assets.account",
                                    "assets.asset",
                                    "assets.quantity",
                                    "assets.cost",
                                ],
                                &lot_rows,
                                cx,
                            ))
                            .test_text(lots_summary),
                    )
                    .child(section_heading(I18nCatalog::tr("assets.recon_section"), cx))
                    .child(
                        div()
                            .id("reconciliation-summary")
                            .test_support()
                            .w_full()
                            .child(table(
                                "reconciliation-table",
                                &[
                                    "assets.account",
                                    "assets.asset",
                                    "assets.expected",
                                    "assets.observed",
                                    "assets.difference",
                                ],
                                &recon_rows,
                                cx,
                            ))
                            .test_text(recon_summary),
                    )
                    .child(section_heading(I18nCatalog::tr("assets.flows_section"), cx))
                    .child(
                        div().h(px(240.0)).w_full().child(
                            DataTable::new(&self.flows_table)
                                .stripe(true)
                                .bordered(true),
                        ),
                    ),
            )
            .child(self.render_asset_controls(state, cx))
    }

    pub(crate) fn render_asset_controls(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = match &state.selected_marker_outcome {
            Some(MarkerSelectionOutcome::TradeFill(row)) => Some(row),
            _ => None,
        };
        v_flex()
            .id("assets-controls")
            .w_full()
            .gap_2()
            .child(self.fields.row(&["form.transaction_search"]))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.button(
                        "transaction-filter",
                        "action.search",
                        |panel, window, cx| {
                            let mut filter = crate::lock_or_recover(&panel.state)
                                .transaction_filter
                                .clone();
                            let id = panel.fields.value("form.transaction_search", cx);
                            filter.instrument_id =
                                if id.trim().is_empty() { None } else { Some(id) };
                            filter.offset = 0;
                            panel.dispatch(Ok(UiAction::PageTransactions(filter)), window, cx);
                        },
                        cx,
                    ))
                    .child(self.button(
                        "transaction-prev",
                        "action.previous_page",
                        |panel, window, cx| panel.page_transactions(false, window, cx),
                        cx,
                    ))
                    .child(self.button(
                        "transaction-next",
                        "action.next_page",
                        |panel, window, cx| panel.page_transactions(true, window, cx),
                        cx,
                    )),
            )
            .child(
                div()
                    .text_sm()
                    .child(I18nCatalog::tr("form.manual_valuation")),
            )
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
                    .child(self.button(
                        "manual-asset-save",
                        "action.save_asset",
                        |panel, window, cx| panel.manual_valuation(false, window, cx),
                        cx,
                    ))
                    .child(self.button(
                        "manual-liability-save",
                        "action.save_liability",
                        |panel, window, cx| panel.manual_valuation(true, window, cx),
                        cx,
                    )),
            )
            .children(state.manual_valuations.iter().map(|v| {
                div().text_xs().child(format!(
                    "{} · {} {} · {} · {}",
                    v.asset_or_liability_id,
                    to_canonical_text(v.value),
                    v.currency,
                    v.as_of,
                    v.method
                ))
            }))
            .child(
                div()
                    .text_sm()
                    .child(I18nCatalog::tr("form.balance_reconciliation")),
            )
            .child(self.fields.row(&[
                "form.balance_account",
                "form.balance_asset",
                "form.balance_qty",
                "form.balance_time",
            ]))
            .child(h_flex().gap_2().child(self.button(
                "balance-reconcile",
                "action.reconcile",
                |panel, window, cx| {
                    let result = (|| {
                        let time = DateTime::parse_from_rfc3339(
                            &panel.fields.value("form.balance_time", cx),
                        )
                        .map_err(|_| invalid("时间请使用含时区的 RFC3339 格式"))?
                        .with_timezone(&Utc);
                        let quantity =
                            parse_decimal_lossless(&panel.fields.value("form.balance_qty", cx))
                                .map_err(|e| invalid(e.to_string()))?;
                        Ok(UiAction::Reconcile {
                            account: panel.fields.value("form.balance_account", cx),
                            snapshots: vec![AccountBalanceSnapshotDto {
                                asset_id: panel.fields.value("form.balance_asset", cx),
                                quantity,
                                as_of: time,
                            }],
                        })
                    })();
                    panel.dispatch(result, window, cx);
                },
                cx,
            )))
            .children(selected.into_iter().map(|row| {
                let id = row.event_id.clone();
                v_flex()
                    .gap_2()
                    .child(div().text_xs().child(format!(
                        "{} · {} · {}\n{}",
                        row.event_id,
                        row.occurred_at,
                        row.account_id,
                        row.raw_payload.as_deref().unwrap_or_default()
                    )))
                    .child(self.fields.row(&[
                        "form.amend_qty",
                        "form.amend_price",
                        "form.amend_fee",
                    ]))
                    .child(
                        h_flex().gap_2().child(
                            Button::new("transaction-amend")
                                .small()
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
            }))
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
