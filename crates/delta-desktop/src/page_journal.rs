//! Journal page rendering (`nav.journal`): two-pane note list & search on left, Markdown
//! editor with collapsed-by-default structured fields and live preview card on right.

use chrono::DateTime;
use delta_app::{AutosaveStatus, ChartContextDto, ErrorEnvelope, NoteTemplateKind};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, Textarea},
    text::TextView,
    v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
};

use crate::components::{filter_pill, section_card, section_heading_with_subtitle, status_pill};
use crate::controller::UiAction;
use crate::i18n::I18nCatalog;
use crate::theme::Chrome;
use crate::ui_forms::{invalid, non_empty_path};
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

fn format_short_saved_at(raw: &str) -> String {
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

fn friendly_template_label(kind: &str) -> &'static str {
    match kind {
        "pre_trade" => "交易前",
        "during_trade" => "交易中",
        "post_trade" => "交易后",
        _ => "复盘",
    }
}

impl CenterWorkspacePanel {
    pub(crate) fn render_journal(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let allow_model = state.note_editor.allow_model_access;
        let active_note_id = state.note_editor.note_id.as_str();
        let show_structured = self.journal_show_structured;

        let caption = Chrome::caption(cx);
        let text_secondary = Chrome::text_secondary(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let ai_accent = Chrome::ai_accent(cx);
        let ai_accent_soft = Chrome::ai_accent_soft(cx);
        let blue_soft = Chrome::blue_soft(cx);
        let hover_bg = Chrome::hover(cx);
        let primary = cx.theme().primary;
        let row_border = Chrome::border_subtle(cx);
        let (success_fg, success_bg) = Chrome::badge_success(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
        let (danger_fg, danger_bg) = Chrome::badge_danger(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);

        let save_failed_error = match &state.note_editor.status {
            AutosaveStatus::SaveFailed { error, .. } => Some(error.clone()),
            _ => None,
        };
        let is_save_failed = save_failed_error.is_some();

        let save_status_text = match &state.note_editor.status {
            AutosaveStatus::Editing => I18nCatalog::tr("autosave.editing").to_string(),
            AutosaveStatus::Saving => I18nCatalog::tr("autosave.saving").to_string(),
            AutosaveStatus::Saved { saved_at, .. } => {
                format!(
                    "{} · {}",
                    I18nCatalog::tr("autosave.saved"),
                    format_short_saved_at(saved_at)
                )
            }
            AutosaveStatus::SaveFailed { error, .. } => {
                format!("{} · {error}", I18nCatalog::tr("autosave.failed"))
            }
        };

        let structured = &state.note_editor.structured_buffer;
        let filled_structured_count = [
            &structured.thesis,
            &structured.invalidation,
            &structured.planned_risk,
            &structured.actual_execution,
            &structured.emotion,
            &structured.conclusion,
        ]
        .iter()
        .filter(|field| !field.trim().is_empty())
        .count();

        let (model_fg, model_bg, model_border) = if allow_model {
            (ai_accent, ai_accent_soft, ai_accent.opacity(0.45))
        } else {
            (text_secondary, Chrome::surface(cx), cx.theme().border)
        };

        let body_markdown = state.note_editor.body_buffer.clone();
        let body_is_empty = body_markdown.trim().is_empty();

        h_flex()
            .id("journal-workspace")
            .w_full()
            .gap_3()
            .items_start()
            .child(
                // Left Pane (236px): Note list, search bar, and template creation
                v_flex()
                    .id("journal-note-list-pane")
                    .w(px(236.))
                    .flex_none()
                    .p_3()
                    .gap_2p5()
                    .bg(Chrome::surface(cx))
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius_lg)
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
                                    .child(
                                        Icon::new(IconName::BookOpen).small().text_color(primary),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .child("复盘笔记"),
                                    ),
                            )
                            .child(status_pill(
                                format!("{} 篇", state.notes_results.len()),
                                neutral_fg,
                                neutral_bg,
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .items_center()
                            .child(
                                div().flex_1().min_w(px(0.)).child(
                                    Input::new(self.fields.get("form.notes_search"))
                                        .small()
                                        .accessibility_id("form.notes_search")
                                        .aria_label(I18nCatalog::tr("form.notes_search")),
                                ),
                            )
                            .child(
                                Button::new("notes-search")
                                    .small()
                                    .ghost()
                                    .icon(IconName::Search)
                                    .tooltip(I18nCatalog::tr("action.search"))
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.dispatch(
                                            Ok(UiAction::SearchNotes(
                                                panel.fields.value("form.notes_search", cx),
                                            )),
                                            window,
                                            cx,
                                        )
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                Button::new("note-new-pre")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::Plus)
                                    .label("交易前")
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.dispatch(
                                            Ok(UiAction::NewNote(NoteTemplateKind::PreTrade)),
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new("note-new-during")
                                    .xsmall()
                                    .outline()
                                    .icon(IconName::Plus)
                                    .label("交易中")
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.dispatch(
                                            Ok(UiAction::NewNote(NoteTemplateKind::DuringTrade)),
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new("note-new-post")
                                    .xsmall()
                                    .primary()
                                    .icon(IconName::Plus)
                                    .label("交易后")
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        panel.dispatch(
                                            Ok(UiAction::NewNote(NoteTemplateKind::PostTrade)),
                                            window,
                                            cx,
                                        )
                                    })),
                            ),
                    )
                    .when(!state.notes_result_notice.is_empty(), |pane| {
                        pane.child(
                            div()
                                .px_2()
                                .py_1()
                                .rounded(cx.theme().radius)
                                .bg(warn_bg)
                                .text_xs()
                                .text_color(warn_fg)
                                .child(state.notes_result_notice.clone()),
                        )
                    })
                    .child(
                        v_flex()
                            .id("journal-note-list-scroll")
                            .w_full()
                            .max_h(px(520.))
                            .overflow_y_scroll()
                            .gap_1()
                            .when(state.notes_results.is_empty(), |list| {
                                list.child(
                                    v_flex()
                                        .w_full()
                                        .py_6()
                                        .px_2()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            Icon::new(IconName::FileText)
                                                .small()
                                                .text_color(caption),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(caption)
                                                .child("暂无笔记，点击上方按钮新建"),
                                        ),
                                )
                            })
                            .children(state.notes_results.iter().map(|note| {
                                let id = note.id.clone();
                                let is_active = note.id == active_note_id;
                                let tpl = friendly_template_label(&note.template_kind);
                                let saved_short = format_short_saved_at(&note.saved_at);
                                v_flex()
                                    .w_full()
                                    .gap_1()
                                    .child(
                                        v_flex()
                                            .id(SharedString::from(format!(
                                                "open-note-{}",
                                                note.id
                                            )))
                                            .test_support()
                                            .aria_label(note.title.clone())
                                            .relative()
                                            .w_full()
                                            .px_2p5()
                                            .py_2()
                                            .gap_1()
                                            .rounded(cx.theme().radius)
                                            .border_1()
                                            .border_color(if is_active {
                                                primary.opacity(0.45)
                                            } else {
                                                row_border
                                            })
                                            .bg(if is_active {
                                                blue_soft
                                            } else {
                                                Chrome::canvas(cx)
                                            })
                                            .cursor_pointer()
                                            .hover(move |el| {
                                                el.bg(if is_active { blue_soft } else { hover_bg })
                                            })
                                            .when(is_active, |el| {
                                                el.child(
                                                    div()
                                                        .absolute()
                                                        .left(px(0.))
                                                        .top(px(6.))
                                                        .bottom(px(6.))
                                                        .w(px(3.))
                                                        .rounded(px(2.))
                                                        .bg(primary),
                                                )
                                            })
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(if is_active {
                                                        FontWeight::SEMIBOLD
                                                    } else {
                                                        FontWeight::MEDIUM
                                                    })
                                                    .text_color(if is_active {
                                                        primary
                                                    } else {
                                                        cx.theme().foreground
                                                    })
                                                    .truncate()
                                                    .child(note.title.clone()),
                                            )
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_1()
                                                    .child(
                                                        h_flex()
                                                            .gap_1()
                                                            .items_center()
                                                            .child(status_pill(
                                                                tpl, neutral_fg, neutral_bg,
                                                            ))
                                                            .when(note.allow_model_access, |r| {
                                                                r.child(status_pill(
                                                                    "AI",
                                                                    ai_accent,
                                                                    ai_accent_soft,
                                                                ))
                                                            }),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(mono_font.clone())
                                                            .text_size(px(10.))
                                                            .text_color(caption)
                                                            .truncate()
                                                            .child(saved_short),
                                                    ),
                                            )
                                            .on_click(cx.listener(move |panel, _, window, cx| {
                                                panel.dispatch(
                                                    Ok(UiAction::OpenNote(id.clone())),
                                                    window,
                                                    cx,
                                                )
                                            })),
                                    )
                                    .when(!note.links.is_empty(), |item| {
                                        item.child(h_flex().px_1().flex_wrap().gap_1().children(
                                            note.links.iter().map(|link| {
                                                let target = link.target_id.clone();
                                                let is_chart = link.target_type == "chart_context";
                                                Button::new(format!("note-link-{}", link.id))
                                                    .xsmall()
                                                    .outline()
                                                    .label(format!(
                                                        "{} · {}{}",
                                                        match link.target_type.as_str() {
                                                            "review_date" => {
                                                                I18nCatalog::tr("form.review_date")
                                                            }
                                                            "chart_context" => "图表",
                                                            "event" => "成交",
                                                            other => other,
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
                                                    .on_click(cx.listener(
                                                        move |panel, _, window, cx| {
                                                            let action = if is_chart {
                                                                UiAction::ChartContext(
                                                                    target.clone(),
                                                                )
                                                            } else {
                                                                UiAction::SelectTransaction(
                                                                    target.clone(),
                                                                )
                                                            };
                                                            panel.dispatch(Ok(action), window, cx);
                                                        },
                                                    ))
                                            }),
                                        ))
                                    })
                            })),
                    ),
            )
            .child(
                // Right Pane: Markdown Editor Card + Live Preview Card
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_3()
                    .child(
                        section_card(cx)
                            .id("journal-editor-form")
                            .child(
                                // Top bar: calm save-status pill (retry button ONLY when SaveFailed) + AI permission toggle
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
                                            .child(
                                                div()
                                                    .id("journal-autosave-status")
                                                    .test_support()
                                                    .child(match &state.note_editor.status {
                                                        AutosaveStatus::Saved {
                                                            saved_at, ..
                                                        } => status_pill(
                                                            format!(
                                                                "已保存 · {}",
                                                                format_short_saved_at(saved_at)
                                                            ),
                                                            success_fg,
                                                            success_bg,
                                                        ),
                                                        AutosaveStatus::Saving => {
                                                            status_pill("保存中…", info_fg, info_bg)
                                                        }
                                                        AutosaveStatus::Editing => status_pill(
                                                            "编辑中 · 自动保存",
                                                            neutral_fg,
                                                            neutral_bg,
                                                        ),
                                                        AutosaveStatus::SaveFailed { .. } => {
                                                            status_pill(
                                                                "保存失败",
                                                                danger_fg,
                                                                danger_bg,
                                                            )
                                                        }
                                                    })
                                                    .test_text(save_status_text),
                                            )
                                            .when(is_save_failed, |bar| {
                                                bar.child(
                                                    Button::new("note-save")
                                                        .xsmall()
                                                        .danger()
                                                        .label("保存失败 · 重试")
                                                        .on_click(cx.listener(
                                                            |panel, _, window, cx| {
                                                                panel.save_note(window, cx)
                                                            },
                                                        )),
                                                )
                                            }),
                                    )
                                    .child(
                                        h_flex()
                                            .id("note-model-access")
                                            .test_support()
                                            .aria_label(if allow_model {
                                                "AI 可读取此笔记"
                                            } else {
                                                "仅本地可见"
                                            })
                                            .flex_none()
                                            .items_center()
                                            .gap_1()
                                            .px_2p5()
                                            .py_1()
                                            .rounded(cx.theme().radius)
                                            .border_1()
                                            .border_color(model_border)
                                            .bg(model_bg)
                                            .text_xs()
                                            .when(allow_model, |el| {
                                                el.font_weight(FontWeight::SEMIBOLD)
                                            })
                                            .text_color(model_fg)
                                            .cursor_pointer()
                                            .child(
                                                Icon::new(IconName::Bot)
                                                    .xsmall()
                                                    .text_color(model_fg),
                                            )
                                            .child(if allow_model {
                                                "已授权 AI 读取"
                                            } else {
                                                "仅本地（点击授权 AI）"
                                            })
                                            .on_click(cx.listener(|panel, _, window, cx| {
                                                {
                                                    let mut state =
                                                        crate::lock_or_recover(&panel.state);
                                                    state.note_editor.allow_model_access =
                                                        !state.note_editor.allow_model_access;
                                                    state.note_editor.status =
                                                        AutosaveStatus::Editing;
                                                }
                                                panel.save_note(window, cx);
                                            })),
                                    ),
                            )
                            .when_some(save_failed_error, |card, error| {
                                card.child(
                                    h_flex()
                                        .w_full()
                                        .px_3()
                                        .py_1p5()
                                        .gap_2()
                                        .items_center()
                                        .rounded(cx.theme().radius)
                                        .bg(danger_bg)
                                        .border_1()
                                        .border_color(danger_fg.opacity(0.35))
                                        .child(
                                            Icon::new(IconName::TriangleAlert)
                                                .xsmall()
                                                .text_color(danger_fg),
                                        )
                                        .child(div().text_xs().text_color(danger_fg).child(
                                            format!("本地缓冲已保留，未覆盖已存修订：{error}"),
                                        )),
                                )
                            })
                            .child(self.fields.row(&["form.note_title", "form.note_tags"]))
                            .child(
                                Textarea::new(&self.note_body)
                                    .h(px(220.))
                                    .accessibility_id("note-body")
                                    .aria_label(I18nCatalog::tr("form.note_body")),
                            )
                            .child(
                                // Collapsed-by-default structured fields & fill/chart linking drawer
                                v_flex()
                                    .w_full()
                                    .pt_1()
                                    .gap_2p5()
                                    .border_t_1()
                                    .border_color(row_border)
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                filter_pill(
                                                    "journal-structured-toggle",
                                                    if show_structured {
                                                        "关联标的 / 成交 / 计划字段 ▾"
                                                    } else {
                                                        "关联标的 / 成交 / 计划字段 ▸"
                                                    },
                                                    show_structured,
                                                    cx,
                                                )
                                                .on_click(cx.listener(|panel, _, _, cx| {
                                                    panel.journal_show_structured =
                                                        !panel.journal_show_structured;
                                                    cx.notify();
                                                })),
                                            )
                                            .when(filled_structured_count > 0, |row| {
                                                row.child(status_pill(
                                                    format!("已填 {filled_structured_count}/6 项"),
                                                    info_fg,
                                                    info_bg,
                                                ))
                                            }),
                                    )
                                    .when(show_structured, |drawer| {
                                        drawer
                                            .child(self.fields.row(&[
                                                "form.thesis",
                                                "form.invalidation",
                                                "form.planned_risk",
                                            ]))
                                            .child(self.fields.row(&[
                                                "form.execution",
                                                "form.emotion",
                                                "form.conclusion",
                                            ]))
                                            .child(
                                                v_flex()
                                                    .w_full()
                                                    .pt_2()
                                                    .gap_2()
                                                    .border_t_1()
                                                    .border_color(row_border)
                                                    .child(
                                                        self.fields.row(&[
                                                            "form.fill_event",
                                                            "form.fill_qty",
                                                        ]),
                                                    )
                                                    .child(
                                                        h_flex()
                                                            .gap_2()
                                                            .flex_wrap()
                                                            .child(self.button(
                                                                "note-link-fill",
                                                                "action.link_fill",
                                                                |panel, window, cx| {
                                                                    panel.dispatch(
                                                                        Ok(UiAction::LinkFill {
                                                                            event: panel
                                                                                .fields
                                                                                .value(
                                                                                "form.fill_event",
                                                                                cx,
                                                                            ),
                                                                            quantity: panel
                                                                                .fields
                                                                                .value(
                                                                                    "form.fill_qty",
                                                                                    cx,
                                                                                ),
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
                                                                    let result = panel
                                                                        .current_chart_context()
                                                                        .map(UiAction::LinkChart);
                                                                    panel.dispatch(
                                                                        result, window, cx,
                                                                    );
                                                                },
                                                                cx,
                                                            )),
                                                    )
                                                    .child(
                                                        self.fields.row(&["form.attachment_path"]),
                                                    )
                                                    .child(h_flex().gap_2().child(self.button(
                                                        "note-add-attachment",
                                                        "action.attach",
                                                        |panel, window, cx| {
                                                            let result = non_empty_path(
                                                                &panel.fields.value(
                                                                    "form.attachment_path",
                                                                    cx,
                                                                ),
                                                                "请填写附件文件路径",
                                                            )
                                                            .map(UiAction::Attachment);
                                                            panel.dispatch(result, window, cx);
                                                        },
                                                        cx,
                                                    ))),
                                            )
                                    }),
                            ),
                    )
                    .child(
                        section_card(cx)
                            .child(section_heading_with_subtitle(
                                I18nCatalog::tr("form.markdown_preview"),
                                "停止输入 1 秒或失焦后自动保存，实时预览排版",
                                cx,
                            ))
                            .child(if body_is_empty {
                                div()
                                    .py_3()
                                    .text_xs()
                                    .text_color(caption)
                                    .child("在上方输入 Markdown 正文后，此处将实时展示排版预览…")
                                    .into_any_element()
                            } else {
                                div()
                                    .w_full()
                                    .text_sm()
                                    .child(TextView::markdown("note-preview", body_markdown))
                                    .into_any_element()
                            }),
                    ),
            )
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

#[cfg(test)]
mod tests {
    use std::fs;

    use chrono::NaiveDate;
    use delta_app::{
        apply_process_quiet_guards, count_visible_windows_for_current_process,
        seed_ac02_fixture_in_service, AppHost, AppService,
    };
    use gpui_kit::{px, size, TestAppContext};

    use crate::controller::WorkbenchUpdated;
    use crate::test_support::{click_id, has_rendered_id, temp_test_dir};
    use crate::workbench::{verification_app_paths, DeltaWorkbench};

    #[gpui_kit::test]
    async fn journal_hides_retry_button_until_failed_and_collapses_structured_fields(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("journal_ux", "split");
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
        let (controller, center) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (view.controller.clone(), view.center_panel.clone())
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                ctl.is_idle() && ctl.state.lock().unwrap().overview.is_some()
            })
            .await;

        click_id(cx, "nav-btn-nav-journal");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        assert!(has_rendered_id(cx, "journal-autosave-status"));
        assert!(has_rendered_id(cx, "note-model-access"));
        assert!(has_rendered_id(cx, "journal-structured-toggle"));
        assert!(
            !has_rendered_id(cx, "note-save"),
            "retry save button must stay hidden unless save actually failed"
        );
        assert!(
            !has_rendered_id(cx, "note-link-fill"),
            "structured metadata & link fields must be collapsed by default"
        );

        // Expanding the structured fields toggle reveals linking controls.
        click_id(cx, "journal-structured-toggle");
        cx.update(|_, cx| assert!(center.read(cx).journal_show_structured));
        assert!(has_rendered_id(cx, "note-link-fill"));
        assert!(has_rendered_id(cx, "note-link-chart"));
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
