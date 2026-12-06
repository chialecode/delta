//! Settings page rendering (`nav.settings`): theme, preferences, window/tray, AI model
//! connection, library backup/export/restore/delete, and software updates.

use delta_app::{ModelConnection, ModelProtocol};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex, v_flex, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
};

use crate::components::section_heading;
use crate::controller::UiAction;
use crate::i18n::{I18nCatalog, MarketColorConvention};
use crate::ui_forms::{invalid, non_empty_path};
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

impl CenterWorkspacePanel {
    pub(crate) fn render_settings(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let update = crate::lifecycle::update_state();
        let update_text = update
            .as_ref()
            .map(crate::lifecycle::describe_update)
            .unwrap_or_else(|| "此构建不提供在线更新（源码运行）".into());
        let update_ready = update
            .as_ref()
            .is_some_and(|u| matches!(u.status, crate::lifecycle::UpdateStatus::Ready { .. }));
        let update_busy = update.as_ref().is_some_and(|u| {
            matches!(u.status, crate::lifecycle::UpdateStatus::BusyConfirm { .. })
        });
        let update_available = update.as_ref().is_some_and(|u| {
            !matches!(u.status, crate::lifecycle::UpdateStatus::Unavailable { .. })
        });
        let auto_check = update.as_ref().is_some_and(|u| u.auto_check);
        let identity = delta_app::InstallIdentity::current();
        let about = format!(
            "{} {} · 通道 {} · 源码指纹 {} · {}: {}",
            identity
                .map(delta_app::InstallIdentity::display_name)
                .unwrap_or("DELTA (源码运行)"),
            delta_app::app_version(),
            identity
                .map(delta_app::InstallIdentity::name)
                .unwrap_or("source"),
            &delta_app::build_source_fingerprint()
                [..delta_app::build_source_fingerprint().len().min(12)],
            I18nCatalog::tr("form.data_directory"),
            state.data_dir.display()
        );
        let data_dir = state.data_dir.clone();
        let data_dir_toggle = state.data_dir.clone();
        let close_action = state.layout.close_action;
        let close_to_tray_btn = {
            let btn = Button::new("settings-close-to-tray")
                .small()
                .label(I18nCatalog::tr("action.close_to_tray"));
            let btn = if close_action == crate::tray::CloseAction::MinimizeToTray {
                btn.primary()
            } else {
                btn
            };
            btn.on_click(cx.listener(|panel, _, window, cx| {
                {
                    let mut state = crate::lock_or_recover(&panel.state);
                    state.layout.close_action = crate::tray::CloseAction::MinimizeToTray;
                }
                panel.dispatch(Ok(UiAction::SaveLayout), window, cx);
                cx.notify();
            }))
        };
        let close_quit_btn = {
            let btn = Button::new("settings-close-quit")
                .small()
                .label(I18nCatalog::tr("action.close_quit"));
            let btn = if close_action == crate::tray::CloseAction::Quit {
                btn.primary()
            } else {
                btn
            };
            btn.on_click(cx.listener(|panel, _, window, cx| {
                {
                    let mut state = crate::lock_or_recover(&panel.state);
                    state.layout.close_action = crate::tray::CloseAction::Quit;
                }
                panel.dispatch(Ok(UiAction::SaveLayout), window, cx);
                cx.notify();
            }))
        };
        v_flex()
            .id("settings-form")
            .w_full()
            .gap_3()
            .child(section_heading(I18nCatalog::tr("settings.about"), cx))
            .child(div().id("settings-about").text_xs().child(about))
            .child(section_heading(I18nCatalog::tr("settings.update"), cx))
            .child(
                div()
                    .id("settings-update-status")
                    .text_xs()
                    .child(update_text),
            )
            .when(update_available, |form| {
                form.child(
                    h_flex()
                        .gap_2()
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
                                        crate::lifecycle::APPLY_REQUESTED
                                            .store(true, std::sync::atomic::Ordering::SeqCst)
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
                                        crate::lifecycle::APPLY_CONFIRMED_BUSY
                                            .store(true, std::sync::atomic::Ordering::SeqCst);
                                        crate::lifecycle::APPLY_REQUESTED
                                            .store(true, std::sync::atomic::Ordering::SeqCst);
                                    }),
                            )
                        }),
                )
            })
            .child(section_heading(I18nCatalog::tr("settings.window"), cx))
            .child(
                div()
                    .id("settings-close-action-hint")
                    .text_xs()
                    .child(I18nCatalog::tr("settings.close_action_hint")),
            )
            .child(h_flex().gap_2().child(close_to_tray_btn).child(close_quit_btn))
            .child(self.fields.row(&["form.report_currency", "form.timezone"]))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.button(
                        "settings-save",
                        "action.save_settings",
                        |panel, window, cx| {
                            panel.dispatch(
                                Ok(UiAction::Settings {
                                    currency: panel.fields.value("form.report_currency", cx),
                                    timezone: panel.fields.value("form.timezone", cx),
                                }),
                                window,
                                cx,
                            );
                        },
                        cx,
                    ))
                    .child(self.button(
                        "settings-colors",
                        "action.change_colors",
                        |panel, window, cx| {
                            {
                                let mut state = crate::lock_or_recover(&panel.state);
                                state.layout.color_convention = match state.layout.color_convention
                                {
                                    MarketColorConvention::RedUpGreenDown => {
                                        MarketColorConvention::GreenUpRedDown
                                    }
                                    MarketColorConvention::GreenUpRedDown => {
                                        MarketColorConvention::RedUpGreenDown
                                    }
                                };
                            }
                            panel.dispatch(Ok(UiAction::SaveLayout), window, cx);
                        },
                        cx,
                    )),
            )
            .child(section_heading(I18nCatalog::tr("form.model_connection"), cx))
            .child(self.fields.row(&[
                "form.model_protocol",
                "form.base_url",
                "form.model_id",
            ]))
            .child(self.fields.row(&[
                "form.api_key",
                "form.context_window",
                "form.output_tokens",
                "form.run_timeout",
            ]))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.button(
                        "model-configure",
                        "action.save_connection",
                        |panel, window, cx| {
                            let result = (|| {
                                let protocol = ModelProtocol::parse(
                                    &panel.fields.value("form.model_protocol", cx),
                                )
                                .map_err(|e| invalid(e.safe_message))?;
                                let saved = crate::lock_or_recover(&panel.state)
                                    .model_connection_settings
                                    .clone();
                                let id = saved
                                    .as_ref()
                                    .map(|connection| connection.id.clone())
                                    .unwrap_or_else(|| panel.draft_model_connection_id.clone());
                                let mut connection = saved.unwrap_or_else(|| {
                                    ModelConnection::loopback(id, protocol, "", "")
                                });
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
                                connection.timeouts.total_ms =
                                    connection.budget.max_run_duration_ms;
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
                        },
                        cx,
                    ))
                    .child(self.button(
                        "model-probe",
                        "action.probe_model",
                        |panel, window, cx| panel.dispatch(Ok(UiAction::ProbeModel), window, cx),
                        cx,
                    )),
            )
            .child(section_heading(
                I18nCatalog::tr("form.library_operations"),
                cx,
            ))
            .child(self.fields.row(&["form.backup_path", "form.export_path"]))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.button(
                        "library-backup",
                        "action.backup",
                        |panel, window, cx| {
                            let result = non_empty_path(
                                &panel.fields.value("form.backup_path", cx),
                                "请填写备份路径",
                            )
                            .map(UiAction::Backup);
                            panel.dispatch(result, window, cx);
                        },
                        cx,
                    ))
                    .child(self.button(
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
                    )),
            )
            .child(
                self.fields
                    .row(&["form.restore_backup", "form.restore_target"]),
            )
            .child(h_flex().gap_2().child(self.button(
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
            )))
            .child(h_flex().gap_2().child(self.button(
                "library-delete-preview",
                "action.delete_preview",
                |panel, window, cx| panel.dispatch(Ok(UiAction::DeletePreview), window, cx),
                cx,
            )))
            .children(state.deletion_preview.as_ref().into_iter().map(|preview| {
                let preview_for_click = preview.clone();
                v_flex()
                    .gap_2()
                    .child(div().text_sm().child(format!(
                        "{} · {} · {} 个账户 · {} 篇笔记 · {} 个附件 · {} 个会话 · {} 个文件 · {} 字节",
                        preview.library_id,
                        preview.target_data_dir.display(),
                        preview.accounts,
                        preview.notes,
                        preview.attachments,
                        preview.ai_sessions,
                        preview.file_count,
                        preview.total_bytes
                    )))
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
            }))
    }
}
