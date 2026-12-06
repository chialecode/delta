//! Right-hand collapsible AI assistant review panel (`RightAiReviewPanel`).

use std::sync::{Arc, Mutex};

use delta_app::AiReportVerificationStatus;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent},
    h_flex,
    input::{Textarea, TextareaState},
    v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
};

use crate::controller::{AiRunTarget, UiAction, WorkbenchController, WorkbenchUpdated};
use crate::i18n::I18nCatalog;
use crate::theme::{self, Chrome};
use crate::workbench::WorkbenchSharedState;

pub struct RightAiReviewPanel {
    focus_handle: FocusHandle,
    pub(crate) state: Arc<Mutex<WorkbenchSharedState>>,
    pub(crate) controller: Entity<WorkbenchController>,
    pub(crate) question: Entity<TextareaState>,
    pub(crate) session_id: String,
    _subscriptions: Vec<Subscription>,
}

impl RightAiReviewPanel {
    pub fn new(
        state: Arc<Mutex<WorkbenchSharedState>>,
        controller: Entity<WorkbenchController>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let question = cx.new(|cx| {
            TextareaState::new(window, cx).placeholder(I18nCatalog::tr("form.ai_question"))
        });
        let subscription = cx.subscribe(&controller, |_, _, _: &WorkbenchUpdated, cx| cx.notify());
        Self {
            focus_handle: cx.focus_handle(),
            state,
            controller,
            question,
            session_id: format!("session:{}", uuid::Uuid::new_v4()),
            _subscriptions: vec![subscription],
        }
    }

    pub(crate) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let question = self.question.read(cx).value().to_string();
        if question.trim().is_empty() {
            return;
        }
        let session = self.session_id.clone();
        self.controller.update(cx, |ctl, cx| {
            ctl.dispatch(UiAction::AiReview { session, question }, window, cx)
        });
    }
}

impl BasePanel for RightAiReviewPanel {
    fn panel_name(&self) -> &'static str {
        "RightAiReviewPanel"
    }

    fn closable(&self, _cx: &App) -> bool {
        false
    }
}

impl Panel for RightAiReviewPanel {
    fn title(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        I18nCatalog::tr("nav.ai_panel")
    }

    fn title_bar(&self, _cx: &App) -> bool {
        false
    }

    fn inner_padding(&self, _cx: &App) -> bool {
        false
    }
}

impl EventEmitter<PanelEvent> for RightAiReviewPanel {}

impl Focusable for RightAiReviewPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for RightAiReviewPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let guard = crate::lock_or_recover(&self.state);
        let scope_text = if let Some(pre) = &guard.pre_send_scope {
            format!(
                "模型: {} | 账户: {} | 期间: {} | 含笔记: {} | 锁定范围: {}",
                pre.model_display,
                pre.accounts.join(","),
                pre.period_label,
                pre.include_notes,
                pre.is_scope_pinned
            )
        } else {
            "模型: 未配置模型".to_string()
        };

        let report_summary = if let Some(rep) = &guard.last_ai_report {
            format!(
                "AI状态:{:?} | 摘要:{} | 证据数:{} | 拦截引用:{:?}",
                rep.verification_status,
                rep.summary,
                rep.verified_evidence.len(),
                rep.blocked_citations
            )
        } else if let Some(err) = &guard.last_ai_error {
            format!("AI不可用:{} ({})", err.code, err.message)
        } else {
            "等待发起证据化复盘".to_string()
        };
        let report = guard.last_ai_report.clone();
        let pinned = guard.runtime.pinned_scope().is_some();
        let include_notes = guard.scope.include_notes;
        let saved_reports = guard.saved_ai_reports.clone();
        let opened_evidence = guard.opened_ai_evidence.clone();
        drop(guard);
        let ctl = self.controller.read(cx);
        let running = ctl.ai_target == Some(AiRunTarget::Portfolio);
        let stream = if running {
            crate::lock_or_recover(&ctl.stream_text).clone()
        } else {
            String::new()
        };

        v_flex()
            .id("ai-review-panel-root")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .px_3()
            .pb_3()
            .gap_2()
            .bg(cx.theme().background)
            .border_l_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .h(px(theme::PANEL_HEADER_HEIGHT))
                    .flex_none()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Icon::new(IconName::Bot)
                            .small()
                            .text_color(Chrome::ai_accent(cx)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .child(I18nCatalog::tr("ai.header")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::caption(cx))
                            .child(I18nCatalog::tr("ai.offline_hint")),
                    ),
            )
            .child(
                div()
                    .id("ai-pre-send-scope-bar")
                    .test_support()
                    .text_xs()
                    .p_2()
                    .bg(Chrome::canvas(cx))
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius)
                    .child(scope_text.clone())
                    .test_text(scope_text),
            )
            .child(
                Textarea::new(&self.question)
                    .h(px(110.))
                    .accessibility_id("ai-question"),
            )
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        Button::new("ai-pin-scope")
                            .small()
                            .label(I18nCatalog::tr(if pinned {
                                "action.unpin_scope"
                            } else {
                                "action.pin_scope"
                            }))
                            .disabled(running)
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(
                                        UiAction::AiScope {
                                            pinned: !pinned,
                                            include_notes,
                                        },
                                        window,
                                        cx,
                                    )
                                })
                            })),
                    )
                    .child(
                        Button::new("ai-include-notes")
                            .small()
                            .label(I18nCatalog::tr(if include_notes {
                                "action.exclude_notes"
                            } else {
                                "action.include_notes"
                            }))
                            .disabled(running)
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(
                                        UiAction::AiScope {
                                            pinned,
                                            include_notes: !include_notes,
                                        },
                                        window,
                                        cx,
                                    )
                                })
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("ai-send")
                            .small()
                            .primary()
                            .label(I18nCatalog::tr("action.ai_send"))
                            .disabled(running)
                            .on_click(cx.listener(|panel, _, window, cx| panel.send(window, cx))),
                    )
                    .child(
                        Button::new("ai-cancel")
                            .small()
                            .label(I18nCatalog::tr("action.ai_cancel"))
                            .disabled(!running)
                            .on_click(cx.listener(|panel, _, _, cx| {
                                panel.controller.update(cx, |ctl, cx| ctl.cancel_ai(cx))
                            })),
                    )
                    .child(
                        Button::new("ai-compact")
                            .small()
                            .label(I18nCatalog::tr("action.compact"))
                            .disabled(running)
                            .on_click(cx.listener(|panel, _, window, cx| {
                                let session = panel.session_id.clone();
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(UiAction::CompactSession { session }, window, cx)
                                });
                            })),
                    ),
            )
            .when(running, |root| {
                root.child(
                    div()
                        .text_xs()
                        .child(I18nCatalog::tr("form.ai_stream_unverified")),
                )
                .child(div().text_sm().child(stream))
            })
            .children(report.iter().flat_map(|report| {
                report.calculations.iter().map(|(label, value, currency)| {
                    div()
                        .text_sm()
                        .child(format!("{label}: {value} {currency}"))
                })
            }))
            .child(
                div()
                    .id("ai-report-summary")
                    .test_support()
                    .text_xs()
                    .child(report_summary.clone())
                    .test_text(report_summary),
            )
            .children(report.iter().map(|report| {
                let status = match report.verification_status {
                    AiReportVerificationStatus::Verified => "ai.verified",
                    AiReportVerificationStatus::NeedsReview => "ai.needs_review",
                };
                v_flex()
                    .gap_1()
                    .child(div().text_sm().child(I18nCatalog::tr(status)))
                    .children(
                        report
                            .limitations
                            .iter()
                            .map(|text| div().text_xs().child(text.clone())),
                    )
                    .children(
                        report
                            .newer_data_available_notice
                            .iter()
                            .map(|text| div().text_xs().child(text.clone())),
                    )
                    .child(div().text_sm().child(I18nCatalog::tr("ai.evidence")))
                    .children(report.verified_evidence.iter().map(|reference| {
                        let reference = reference.clone();
                        Button::new(format!("ai-evidence:{}", reference.id))
                            .small()
                            .label(reference.label.clone())
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(
                                        UiAction::OpenEvidence(reference.clone()),
                                        window,
                                        cx,
                                    )
                                })
                            }))
                    }))
            }))
            .children(opened_evidence.iter().map(|evidence| {
                div()
                    .text_xs()
                    .font_family(cx.theme().mono_font_family.clone())
                    .child(
                        serde_json::to_string_pretty(&evidence["receipt"]["value"])
                            .unwrap_or_default(),
                    )
            }))
            .child(div().text_sm().child(I18nCatalog::tr("ai.saved_reports")))
            .children(saved_reports.into_iter().map(|report| {
                let run_id = report.run_id.clone();
                Button::new(format!("ai-saved-report:{run_id}"))
                    .small()
                    .label(format!(
                        "{} · {} · {}",
                        report.model_id,
                        report.frozen_scope.as_of_date,
                        report.frozen_scope.resolved_accounts.join(",")
                    ))
                    .on_click(cx.listener(move |panel, _, window, cx| {
                        panel.controller.update(cx, |ctl, cx| {
                            ctl.dispatch(UiAction::OpenAiReport(run_id.clone()), window, cx)
                        })
                    }))
            }))
    }
}
