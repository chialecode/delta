//! Data Center page rendering (`nav.data_center`): accounts, portfolios, statement import, and
//! public market/FX synchronization.

use std::collections::BTreeMap;

use delta_app::{StatementPreset, SyncRequest};
use gpui_kit::component::{
    button::Button, h_flex, v_flex, ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::{
    div, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _, Window,
};

use crate::components::section_heading;
use crate::controller::UiAction;
use crate::i18n::I18nCatalog;
use crate::ui_forms::{date, invalid, names, non_empty_path};
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

impl CenterWorkspacePanel {
    pub(crate) fn render_data_center(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let preview = state.import_preview.as_ref();
        v_flex()
            .id("data-center-form")
            .w_full()
            .gap_3()
            .child(section_heading(I18nCatalog::tr("form.accounts"), cx))
            .children(state.accounts.iter().map(|a| {
                div().text_sm().child(format!(
                    "{} · {} · {} · {}",
                    a.id, a.name, a.account_type, a.status
                ))
            }))
            .child(self.fields.row(&[
                "form.account_id",
                "form.account_name",
                "form.account_kind",
                "form.platform",
            ]))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.button(
                        "account-save",
                        "action.save_account",
                        |panel, window, cx| {
                            panel.dispatch(
                                Ok(UiAction::Account {
                                    id: panel.fields.value("form.account_id", cx),
                                    name: panel.fields.value("form.account_name", cx),
                                    kind: panel.fields.value("form.account_kind", cx),
                                    platform: panel.fields.value("form.platform", cx),
                                    status: "active".into(),
                                }),
                                window,
                                cx,
                            );
                        },
                        cx,
                    ))
                    .child(self.button(
                        "load-offline-example",
                        "action.load_example",
                        |panel, window, cx| {
                            panel.dispatch(Ok(UiAction::SeedExample), window, cx);
                        },
                        cx,
                    )),
            )
            .child(self.fields.row(&[
                "form.portfolio_id",
                "form.portfolio_name",
                "form.member_accounts",
                "form.member_portfolios",
            ]))
            .child(h_flex().gap_2().child(self.button(
                "portfolio-save",
                "action.save_portfolio",
                |panel, window, cx| {
                    panel.dispatch(
                        Ok(UiAction::Portfolio {
                            id: panel.fields.value("form.portfolio_id", cx),
                            name: panel.fields.value("form.portfolio_name", cx),
                            accounts: names(&panel.fields.value("form.member_accounts", cx)),
                            portfolios: names(&panel.fields.value("form.member_portfolios", cx)),
                        }),
                        window,
                        cx,
                    );
                },
                cx,
            )))
            .child(section_heading(I18nCatalog::tr("form.import"), cx))
            .child(self.fields.row(&[
                "form.import_account",
                "form.import_preset",
                "form.import_path",
            ]))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.button(
                        "import-preview",
                        "action.preview_import",
                        |panel, window, cx| panel.import_action(false, window, cx),
                        cx,
                    ))
                    .child(
                        self.button(
                            "import-commit",
                            "action.commit_import",
                            |panel, window, cx| panel.import_action(true, window, cx),
                            cx,
                        )
                        .disabled(preview.is_none()),
                    ),
            )
            .children(preview.into_iter().flat_map(|p| {
                p.rows.iter().map(|row| {
                    div()
                        .text_xs()
                        .p_2()
                        .bg(cx.theme().background)
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded(cx.theme().radius)
                        .child(format!(
                            "#{} · {} · {}\n{}\n{}",
                            row.row_no,
                            row.validation_state,
                            row.error_reason.as_deref().unwrap_or_default(),
                            row.raw_payload,
                            row.normalized
                                .as_ref()
                                .and_then(|v| serde_json::to_string(v).ok())
                                .unwrap_or_default()
                        ))
                })
            }))
            .children(state.held_import_rows.iter().map(|id| {
                let include_id = id.clone();
                let exclude_id = id.clone();
                h_flex()
                    .gap_2()
                    .child(div().text_xs().child(id.clone()))
                    .child(
                        Button::new(format!("held-include-{id}"))
                            .small()
                            .label(I18nCatalog::tr("action.include_held"))
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.dispatch(
                                    Ok(UiAction::ResolveHeld {
                                        row: include_id.clone(),
                                        include: true,
                                    }),
                                    window,
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Button::new(format!("held-exclude-{id}"))
                            .small()
                            .label(I18nCatalog::tr("action.exclude_held"))
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.dispatch(
                                    Ok(UiAction::ResolveHeld {
                                        row: exclude_id.clone(),
                                        include: false,
                                    }),
                                    window,
                                    cx,
                                )
                            })),
                    )
            }))
            .child(section_heading(I18nCatalog::tr("form.sync"), cx))
            .child(
                self.fields
                    .row(&["form.sync_symbols", "form.sync_start", "form.sync_end"]),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        self.button(
                            "market-sync",
                            "action.sync",
                            |panel, window, cx| {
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
                            },
                            cx,
                        )
                        .disabled(state.active_sync_job.is_some()),
                    )
                    .child(
                        self.button(
                            "sync-cancel",
                            "action.cancel_sync",
                            |panel, _, cx| {
                                panel.controller.update(cx, |ctl, cx| ctl.cancel_sync(cx))
                            },
                            cx,
                        )
                        .disabled(state.active_sync_job.is_none()),
                    ),
            )
            .child(
                div().text_xs().child(
                    state
                        .data_quality
                        .as_ref()
                        .map(|v| {
                            format!(
                                "数据版本 {} · {}\n{}\n{}",
                                v.value.dataset_version,
                                I18nCatalog::quality_label(crate::Locale::ZhCn, v.quality),
                                v.missing_inputs.join("\n"),
                                v.value
                                    .checkpoints
                                    .iter()
                                    .map(|cp| format!(
                                        "{} · {} · {}",
                                        cp.provider, cp.resource_key, cp.last_committed_at
                                    ))
                                    .collect::<Vec<_>>()
                                    .join("\n")
                            )
                        })
                        .unwrap_or_default(),
                ),
            )
    }

    fn import_action(&self, commit: bool, window: &mut Window, cx: &mut Context<Self>) {
        let result = (|| {
            let preset = StatementPreset::parse(&self.fields.value("form.import_preset", cx))
                .ok_or_else(|| invalid("请选择支持的账单格式"))?;
            let account = self.fields.value("form.import_account", cx);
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
