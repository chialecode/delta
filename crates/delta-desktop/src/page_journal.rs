//! Journal page rendering (`nav.journal`): trade review notes, Markdown editor, structured
//! templates, fill/chart linking, attachments, and search.

use delta_app::{AutosaveStatus, ChartContextDto, ErrorEnvelope, NoteTemplateKind};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Textarea,
    v_flex, ActiveTheme as _, Disableable as _, Sizable as _,
};
use gpui_kit::{
    div, px, Context, InteractiveElement as _, IntoElement, ParentElement as _, Styled as _,
};

use crate::controller::UiAction;
use crate::i18n::I18nCatalog;
use crate::ui_forms::{invalid, non_empty_path};
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

impl CenterWorkspacePanel {
    pub(crate) fn render_journal(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let enabled = state.note_editor.allow_model_access;
        let save_status = match &state.note_editor.status {
            AutosaveStatus::Editing => I18nCatalog::tr("autosave.editing").to_string(),
            AutosaveStatus::Saving => I18nCatalog::tr("autosave.saving").to_string(),
            AutosaveStatus::Saved { saved_at, .. } => {
                format!("{} · {saved_at}", I18nCatalog::tr("autosave.saved"))
            }
            AutosaveStatus::SaveFailed { error, .. } => {
                format!("{} · {error}", I18nCatalog::tr("autosave.failed"))
            }
        };
        v_flex()
            .id("journal-editor-form")
            .w_full()
            .gap_2()
            .child(
                div()
                    .id("journal-autosave-status")
                    .text_xs()
                    .child(save_status),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(self.button(
                        "note-new-pre",
                        "action.note_pre",
                        |panel, window, cx| {
                            panel.dispatch(
                                Ok(UiAction::NewNote(NoteTemplateKind::PreTrade)),
                                window,
                                cx,
                            )
                        },
                        cx,
                    ))
                    .child(self.button(
                        "note-new-during",
                        "action.note_during",
                        |panel, window, cx| {
                            panel.dispatch(
                                Ok(UiAction::NewNote(NoteTemplateKind::DuringTrade)),
                                window,
                                cx,
                            )
                        },
                        cx,
                    ))
                    .child(self.button(
                        "note-new-post",
                        "action.note_post",
                        |panel, window, cx| {
                            panel.dispatch(
                                Ok(UiAction::NewNote(NoteTemplateKind::PostTrade)),
                                window,
                                cx,
                            )
                        },
                        cx,
                    ))
                    .child(self.button(
                        "note-save",
                        "action.retry_save",
                        |panel, window, cx| panel.save_note(window, cx),
                        cx,
                    ))
                    .child(self.button(
                        "note-model-access",
                        if enabled {
                            "action.disallow_model"
                        } else {
                            "action.allow_model"
                        },
                        |panel, window, cx| {
                            {
                                let mut state = crate::lock_or_recover(&panel.state);
                                state.note_editor.allow_model_access =
                                    !state.note_editor.allow_model_access;
                                state.note_editor.status = AutosaveStatus::Editing;
                            }
                            panel.save_note(window, cx);
                        },
                        cx,
                    )),
            )
            .child(self.fields.row(&["form.note_title", "form.note_tags"]))
            .child(
                Textarea::new(&self.note_body)
                    .h(px(190.))
                    .accessibility_id("note-body")
                    .aria_label(I18nCatalog::tr("form.note_body")),
            )
            .child(
                self.fields
                    .row(&["form.thesis", "form.invalidation", "form.planned_risk"]),
            )
            .child(
                self.fields
                    .row(&["form.execution", "form.emotion", "form.conclusion"]),
            )
            .child(
                div()
                    .text_sm()
                    .child(I18nCatalog::tr("form.markdown_preview")),
            )
            .child(gpui_kit::component::text::TextView::markdown(
                "note-preview",
                state.note_editor.body_buffer.clone(),
            ))
            .child(self.fields.row(&["form.fill_event", "form.fill_qty"]))
            .child(
                h_flex()
                    .gap_2()
                    .child(self.button(
                        "note-link-fill",
                        "action.link_fill",
                        |panel, window, cx| {
                            panel.dispatch(
                                Ok(UiAction::LinkFill {
                                    event: panel.fields.value("form.fill_event", cx),
                                    quantity: panel.fields.value("form.fill_qty", cx),
                                }),
                                window,
                                cx,
                            )
                        },
                        cx,
                    ))
                    .child(self.button(
                        "note-link-chart",
                        "action.link_chart",
                        |panel, window, cx| {
                            let result = panel.current_chart_context().map(UiAction::LinkChart);
                            panel.dispatch(result, window, cx);
                        },
                        cx,
                    )),
            )
            .child(self.fields.row(&["form.attachment_path"]))
            .child(h_flex().gap_2().child(self.button(
                "note-add-attachment",
                "action.attach",
                |panel, window, cx| {
                    let result = non_empty_path(
                        &panel.fields.value("form.attachment_path", cx),
                        "请填写附件文件路径",
                    )
                    .map(UiAction::Attachment);
                    panel.dispatch(result, window, cx);
                },
                cx,
            )))
            .child(self.fields.row(&["form.notes_search"]))
            .child(h_flex().gap_2().child(self.button(
                "notes-search",
                "action.search",
                |panel, window, cx| {
                    panel.dispatch(
                        Ok(UiAction::SearchNotes(
                            panel.fields.value("form.notes_search", cx),
                        )),
                        window,
                        cx,
                    )
                },
                cx,
            )))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().warning)
                    .child(state.notes_result_notice.clone()),
            )
            .children(state.notes_results.iter().map(|note| {
                let id = note.id.clone();
                v_flex()
                    .gap_1()
                    .child(
                        Button::new(format!("open-note-{}", note.id))
                            .small()
                            .ghost()
                            .label(note.title.clone())
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.dispatch(Ok(UiAction::OpenNote(id.clone())), window, cx)
                            })),
                    )
                    .children(note.links.iter().map(|link| {
                        let target = link.target_id.clone();
                        let is_chart = link.target_type == "chart_context";
                        Button::new(format!("note-link-{}", link.id))
                            .small()
                            .label(format!(
                                "{} · {}{}",
                                if link.target_type == "review_date" {
                                    I18nCatalog::tr("form.review_date")
                                } else {
                                    &link.target_type
                                },
                                link.target_id,
                                if link.is_target_amended {
                                    " · 已更正"
                                } else {
                                    ""
                                }
                            ))
                            .disabled(!matches!(
                                link.target_type.as_str(),
                                "chart_context" | "event"
                            ))
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                let action = if is_chart {
                                    UiAction::ChartContext(target.clone())
                                } else {
                                    UiAction::SelectTransaction(target.clone())
                                };
                                panel.dispatch(Ok(action), window, cx);
                            }))
                    }))
            }))
    }

    fn current_chart_context(&self) -> Result<ChartContextDto, ErrorEnvelope> {
        let state = crate::lock_or_recover(&self.state);
        let slice = state
            .kline_slice
            .as_ref()
            .ok_or_else(|| invalid("请先打开有行情的图表"))?;
        let first = slice
            .bars
            .first()
            .ok_or_else(|| invalid("当前图表没有 K 线"))?;
        let last = slice
            .bars
            .last()
            .ok_or_else(|| invalid("当前图表没有 K 线"))?;
        Ok(ChartContextDto {
            id: format!("chart:{}", uuid::Uuid::new_v4()),
            instrument_id: state.active_instrument.clone(),
            venue: slice.venue.clone(),
            timeframe: state.active_timeframe.clone(),
            visible_start_date: first.session_date,
            visible_end_date: last.session_date,
            anchor_date: state
                .kline_viewport
                .crosshair_index
                .and_then(|index| index.checked_sub(slice.visible_start_index))
                .and_then(|index| slice.bars.get(index))
                .map(|b| b.session_date),
            adjustment: state.active_adjustment,
            indicators_json: serde_json::to_string(&state.kline_viewport.indicator_config)
                .map_err(|e| invalid(e.to_string()))?,
            dataset_version: state
                .pinned_chart_version
                .or(Some(state.latest_dataset_version)),
            latest_dataset_version: state.latest_dataset_version,
            has_newer_dataset_version: false,
        })
    }
}
