//! Right-hand collapsible AI assistant sidebar (`RightAiReviewPanel`).

use std::sync::{Arc, Mutex};

use delta_app::{AiReportVerificationStatus, ScopeTarget};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent},
    h_flex,
    input::{Textarea, TextareaState},
    text::TextView,
    v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
};

use crate::components::status_pill;
use crate::controller::{AiRunTarget, UiAction, WorkbenchController, WorkbenchUpdated};
use crate::i18n::I18nCatalog;
use crate::theme::{self, Chrome};
use crate::workbench::{SettingsTab, WorkbenchSharedState};

pub struct RightAiReviewPanel {
    focus_handle: FocusHandle,
    pub(crate) state: Arc<Mutex<WorkbenchSharedState>>,
    pub(crate) controller: Entity<WorkbenchController>,
    pub(crate) question: Entity<TextareaState>,
    pub(crate) session_id: String,
    show_saved_reports: bool,
    show_starter_prompts: bool,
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
            show_saved_reports: false,
            show_starter_prompts: false,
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

    fn apply_starter_prompt(
        &mut self,
        prompt: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.question.update(cx, |input, cx| {
            input.set_value(prompt.to_string(), window, cx);
        });
        let focus = self.question.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }
}

fn starter_prompts_for_nav(active_nav: &str) -> &'static [&'static str] {
    match active_nav {
        "nav.market" => &[
            "结合当前标的 K 线与历史成交帮我复盘",
            "帮我总结这个标的最近的波动特征与关键价位",
            "新手指南：复权和均线指标应该怎么看？",
        ],
        "nav.training" => &[
            "复盘本局模拟交易的买卖纪律与盈亏归因",
            "分析我在这局练习中的仓位控制与止损执行",
            "新手指南：如何用盲测训练提升交易纪律？",
        ],
        _ => &[
            "通俗解读我的当前收益与费用构成",
            "帮我检查有哪些缺失数据或待对账项",
            "新手指南：净资产和累计净投入有什么区别？",
        ],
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
        let active_nav = guard.layout.active_nav.clone();
        let configured_model_name = guard
            .model_connection_settings
            .as_ref()
            .filter(|conn| !conn.model_id.trim().is_empty())
            .map(|conn| conn.model_id.clone())
            .or_else(|| {
                guard
                    .pre_send_scope
                    .as_ref()
                    .map(|pre| pre.model_display.clone())
                    .filter(|display| {
                        let trimmed = display.trim();
                        !trimmed.is_empty() && !trimmed.contains("未配置")
                    })
            });
        let model_configured = configured_model_name.is_some();

        let account_display = if let Some(pre) = &guard.pre_send_scope {
            if pre.accounts.is_empty() {
                "暂无账户".to_string()
            } else if matches!(guard.scope.target, ScopeTarget::AllAccounts) {
                format!("全部账户 ({})", pre.accounts.len())
            } else {
                pre.accounts.join("、")
            }
        } else if guard.scope.resolved_accounts.is_empty() {
            "暂无账户".to_string()
        } else if matches!(guard.scope.target, ScopeTarget::AllAccounts) {
            format!("全部账户 ({})", guard.scope.resolved_accounts.len())
        } else {
            guard.scope.resolved_accounts.join("、")
        };

        let period_display = guard
            .pre_send_scope
            .as_ref()
            .map(|pre| pre.period_label.clone())
            .unwrap_or_else(|| {
                if let Some(start) = guard.scope.start_date {
                    format!("{start} 至 {}", guard.scope.as_of_date)
                } else {
                    format!("截至 {}", guard.scope.as_of_date)
                }
            });

        let pinned = guard.runtime.pinned_scope().is_some();
        let include_notes = guard.scope.include_notes;

        let scope_test_text = if let Some(pre) = &guard.pre_send_scope {
            format!(
                "模型: {} | 账户: {} | 期间: {} | 含笔记: {} | 锁定范围: {}",
                pre.model_display,
                pre.accounts.join(","),
                pre.period_label,
                pre.include_notes,
                pre.is_scope_pinned
            )
        } else {
            format!(
                "模型: 未配置 | 账户: {account_display} | 期间: {period_display} | 含笔记: {include_notes} | 锁定范围: {pinned}"
            )
        };

        let report_summary_text = if let Some(rep) = &guard.last_ai_report {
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
        let last_error = guard.last_ai_error.clone();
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

        let caption = Chrome::caption(cx);
        let text_secondary = Chrome::text_secondary(cx);
        let ai_accent = Chrome::ai_accent(cx);
        let ai_accent_soft = Chrome::ai_accent_soft(cx);
        let (success_fg, success_bg) = Chrome::badge_success(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let (warn_fg, warn_bg) = Chrome::badge_warning(cx);
        let (danger_fg, danger_bg) = Chrome::badge_danger(cx);
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let mono_font = cx.theme().mono_font_family.clone();

        let starters = starter_prompts_for_nav(&active_nav);
        let is_zero_state = report.is_none() && !running;
        let starters_expanded = is_zero_state || self.show_starter_prompts;
        let show_saved_reports = self.show_saved_reports;
        let saved_count = saved_reports.len();

        let (pin_fg, pin_bg, pin_border) = if pinned {
            (ai_accent, ai_accent_soft, ai_accent.opacity(0.45))
        } else {
            (text_secondary, Chrome::surface(cx), cx.theme().border)
        };
        let (notes_fg, notes_bg, notes_border) = if include_notes {
            (
                cx.theme().primary,
                Chrome::blue_soft(cx),
                cx.theme().primary.opacity(0.45),
            )
        } else {
            (text_secondary, Chrome::surface(cx), cx.theme().border)
        };
        let hover_bg = Chrome::hover(cx);
        let chip_hover_border = cx.theme().primary.opacity(0.5);

        v_flex()
            .id("ai-review-panel-root")
            .test_support()
            .size_full()
            .overflow_hidden()
            .bg(Chrome::surface(cx))
            .border_l_1()
            .border_color(cx.theme().border)
            .child(
                // 40px Header: Teal Bot icon + title + clickable model status pill + collapse button
                h_flex()
                    .h(px(theme::PANEL_HEADER_HEIGHT))
                    .flex_none()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(Icon::new(IconName::Bot).small().text_color(ai_accent))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(14.))
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child(I18nCatalog::tr("nav.ai_assistant")),
                    )
                    .child(if let Some(model_name) = configured_model_name {
                        let label = format!("{} · {model_name}", I18nCatalog::tr("ai.connected"));
                        h_flex()
                            .id("ai-open-settings")
                            .test_support()
                            .aria_label(label.clone())
                            .max_w(px(150.))
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded(px(999.))
                            .bg(ai_accent_soft)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ai_accent)
                            .cursor_pointer()
                            .hover(move |el| el.bg(success_bg))
                            .child(div().truncate().child(label.clone()).test_text(label))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.navigate_to_settings_tab(SettingsTab::AiModel, window, cx)
                                });
                            }))
                    } else {
                        let label = "未配置 · 去设置 →";
                        h_flex()
                            .id("ai-open-settings")
                            .test_support()
                            .aria_label(label)
                            .flex_none()
                            .items_center()
                            .px_2()
                            .py_0p5()
                            .rounded(px(999.))
                            .bg(info_bg)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(info_fg)
                            .cursor_pointer()
                            .hover(move |el| el.bg(hover_bg))
                            .child(div().child(label).test_text(label))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.navigate_to_settings_tab(SettingsTab::AiModel, window, cx)
                                });
                            }))
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("ai-collapse-btn")
                            .xsmall()
                            .ghost()
                            .icon(IconName::PanelRightClose)
                            .tooltip("收起 AI 助手")
                            .on_click(cx.listener(|panel, _, window, cx| {
                                {
                                    let mut state = crate::lock_or_recover(&panel.state);
                                    state.layout.right_ai_open = false;
                                }
                                panel.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(UiAction::SaveLayout, window, cx)
                                });
                            })),
                    ),
            )
            .child(
                // Context Scope Chips Strip: friendly Chinese scope metadata + interactive pills
                v_flex()
                    .id("ai-pre-send-scope-bar")
                    .test_support()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .gap_1p5()
                    .bg(Chrome::canvas(cx))
                    .border_b_1()
                    .border_color(Chrome::border_subtle(cx))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(status_pill(
                                format!("账户：{account_display}"),
                                neutral_fg,
                                neutral_bg,
                            ))
                            .child(status_pill(
                                format!("期间：{period_display}"),
                                neutral_fg,
                                neutral_bg,
                            )),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .gap_1p5()
                            .items_center()
                            .flex_wrap()
                            .child(
                                h_flex()
                                    .id("ai-pin-scope")
                                    .test_support()
                                    .aria_label(if pinned {
                                        "已锁定范围"
                                    } else {
                                        "跟随当前页"
                                    })
                                    .flex_none()
                                    .items_center()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(cx.theme().radius)
                                    .border_1()
                                    .border_color(pin_border)
                                    .bg(pin_bg)
                                    .text_xs()
                                    .when(pinned, |el| el.font_weight(FontWeight::SEMIBOLD))
                                    .text_color(pin_fg)
                                    .when(running, |el| el.opacity(0.55))
                                    .when(!running, |el| el.cursor_pointer())
                                    .child(if pinned {
                                        "已锁定范围"
                                    } else {
                                        "跟随当前页"
                                    })
                                    .on_click(cx.listener(move |panel, _, window, cx| {
                                        if running {
                                            return;
                                        }
                                        panel.controller.update(cx, |ctl, cx| {
                                            ctl.dispatch(
                                                UiAction::AiScope {
                                                    pinned: !pinned,
                                                    include_notes,
                                                },
                                                window,
                                                cx,
                                            )
                                        });
                                    })),
                            )
                            .child(
                                h_flex()
                                    .id("ai-include-notes")
                                    .test_support()
                                    .aria_label(if include_notes {
                                        "已纳入复盘笔记"
                                    } else {
                                        "不含笔记"
                                    })
                                    .flex_none()
                                    .items_center()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(cx.theme().radius)
                                    .border_1()
                                    .border_color(notes_border)
                                    .bg(notes_bg)
                                    .text_xs()
                                    .when(include_notes, |el| el.font_weight(FontWeight::SEMIBOLD))
                                    .text_color(notes_fg)
                                    .when(running, |el| el.opacity(0.55))
                                    .when(!running, |el| el.cursor_pointer())
                                    .child(if include_notes {
                                        "已纳入复盘笔记"
                                    } else {
                                        "不含笔记"
                                    })
                                    .on_click(cx.listener(move |panel, _, window, cx| {
                                        if running {
                                            return;
                                        }
                                        panel.controller.update(cx, |ctl, cx| {
                                            ctl.dispatch(
                                                UiAction::AiScope {
                                                    pinned,
                                                    include_notes: !include_notes,
                                                },
                                                window,
                                                cx,
                                            )
                                        });
                                    })),
                            ),
                    )
                    .test_text(scope_test_text),
            )
            .child(
                // Scrollable Assistant Feed
                v_flex()
                    .id("ai-assistant-feed")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_y_scroll()
                    .p_3()
                    .gap_3()
                    .when(!model_configured, |feed| {
                        feed.child(
                            v_flex()
                                .id("ai-setup-guide-card")
                                .w_full()
                                .p_3()
                                .gap_2()
                                .rounded(cx.theme().radius_lg)
                                .bg(ai_accent_soft)
                                .border_1()
                                .border_color(ai_accent.opacity(0.3))
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .child(
                                            Icon::new(IconName::Info)
                                                .small()
                                                .text_color(ai_accent),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_semibold()
                                                .text_color(cx.theme().foreground)
                                                .child("尚未配置 AI 模型"),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(text_secondary)
                                        .child("AI 助手可帮你解读资产变化、检查账本缺口和复盘交易；未配置模型不影响本地全部功能。"),
                                )
                                .child(
                                    h_flex().child(
                                        Button::new("ai-setup-card-btn")
                                            .small()
                                            .primary()
                                            .label("前往配置 AI 模型 →")
                                            .on_click(cx.listener(|panel, _, window, cx| {
                                                panel.controller.update(cx, |ctl, cx| {
                                                    ctl.navigate_to_settings_tab(
                                                        SettingsTab::AiModel,
                                                        window,
                                                        cx,
                                                    )
                                                });
                                            })),
                                    ),
                                ),
                        )
                    })
                    .child(
                        // Zero-State & Toggleable Beginner Starter Prompt Chips
                        v_flex()
                            .w_full()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .id("ai-toggle-starters")
                                    .w_full()
                                    .items_center()
                                    .justify_between()
                                    .when(!is_zero_state, |row| row.cursor_pointer())
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(caption)
                                            .child("快捷提问"),
                                    )
                                    .when(!is_zero_state, |row| {
                                        row.child(
                                            Icon::new(if starters_expanded {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .xsmall()
                                            .text_color(caption),
                                        )
                                        .on_click(cx.listener(|panel, _, _, cx| {
                                            panel.show_starter_prompts =
                                                !panel.show_starter_prompts;
                                            cx.notify();
                                        }))
                                    }),
                            )
                            .when(starters_expanded, |section| {
                                section.children(starters.iter().enumerate().map(|(idx, &prompt)| {
                                    h_flex()
                                        .id(SharedString::from(format!("ai-starter-{idx}")))
                                        .test_support()
                                        .aria_label(prompt)
                                        .w_full()
                                        .px_2p5()
                                        .py_2()
                                        .gap_2()
                                        .items_center()
                                        .justify_between()
                                        .rounded(cx.theme().radius)
                                        .bg(Chrome::canvas(cx))
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .text_xs()
                                        .text_color(cx.theme().foreground)
                                        .cursor_pointer()
                                        .hover(move |el| {
                                            el.border_color(chip_hover_border).bg(hover_bg)
                                        })
                                        .child(div().flex_1().child(prompt))
                                        .child(
                                            Icon::new(IconName::ChevronRight)
                                                .xsmall()
                                                .text_color(caption),
                                        )
                                        .on_click(cx.listener(move |panel, _, window, cx| {
                                            panel.apply_starter_prompt(prompt, window, cx);
                                        }))
                                }))
                            }),
                    )
                    .when(running, |feed| {
                        feed.child(
                            v_flex()
                                .id("ai-streaming-card")
                                .w_full()
                                .p_3()
                                .gap_2()
                                .rounded(cx.theme().radius_lg)
                                .bg(Chrome::canvas(cx))
                                .border_1()
                                .border_color(info_fg.opacity(0.4))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .child(status_pill(
                                            I18nCatalog::tr("form.ai_stream_unverified"),
                                            info_fg,
                                            info_bg,
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if stream.is_empty() {
                                            caption
                                        } else {
                                            cx.theme().foreground
                                        })
                                        .child(if stream.is_empty() {
                                            "正在读取已授权范围内的数据并组织回答…".to_string()
                                        } else {
                                            stream
                                        }),
                                ),
                        )
                    })
                    .when(report.is_none() && !running, |feed| {
                        feed.when_some(last_error.clone(), |feed, err| {
                            let is_unconfigured = err.code == "model_not_configured";
                            feed.child(
                                v_flex()
                                    .id("ai-error-card")
                                    .w_full()
                                    .p_3()
                                    .gap_1p5()
                                    .rounded(cx.theme().radius_lg)
                                    .bg(danger_bg)
                                    .border_1()
                                    .border_color(danger_fg.opacity(0.35))
                                    .child(
                                        h_flex()
                                            .gap_1p5()
                                            .items_center()
                                            .child(
                                                Icon::new(IconName::TriangleAlert)
                                                    .small()
                                                    .text_color(danger_fg),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_semibold()
                                                    .text_color(danger_fg)
                                                    .child("AI 复盘未完成"),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().foreground)
                                            .child(err.message),
                                    )
                                    .when(is_unconfigured, |card| {
                                        card.child(
                                            h_flex().pt_1().child(
                                                Button::new("ai-error-open-settings")
                                                    .xsmall()
                                                    .outline()
                                                    .label("前往配置 AI 模型 →")
                                                    .on_click(cx.listener(|panel, _, window, cx| {
                                                        panel.controller.update(cx, |ctl, cx| {
                                                            ctl.navigate_to_settings_tab(
                                                                SettingsTab::AiModel,
                                                                window,
                                                                cx,
                                                            )
                                                        });
                                                    })),
                                            ),
                                        )
                                    }),
                            )
                        })
                    })
                    .child(
                        // Structured Report Area (#ai-report-summary preserved for tests)
                        v_flex()
                            .id("ai-report-summary")
                            .test_support()
                            .w_full()
                            .gap_2()
                            .when_some(report.clone(), |container, rep| {
                                let (badge_label, badge_fg, badge_bg) =
                                    match rep.verification_status {
                                        AiReportVerificationStatus::Verified => {
                                            (I18nCatalog::tr("ai.verified"), success_fg, success_bg)
                                        }
                                        AiReportVerificationStatus::NeedsReview => (
                                            I18nCatalog::tr("ai.needs_review"),
                                            warn_fg,
                                            warn_bg,
                                        ),
                                    };
                                container.child(
                                    v_flex()
                                        .w_full()
                                        .p_3()
                                        .gap_2p5()
                                        .rounded(cx.theme().radius_lg)
                                        .bg(Chrome::canvas(cx))
                                        .border_1()
                                        .border_color(cx.theme().border)
                                        .child(
                                            h_flex()
                                                .w_full()
                                                .items_center()
                                                .justify_between()
                                                .gap_2()
                                                .child(status_pill(badge_label, badge_fg, badge_bg))
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(caption)
                                                        .truncate()
                                                        .child(format!(
                                                            "{} · {} 条证据",
                                                            rep.model_id,
                                                            rep.verified_evidence.len()
                                                        )),
                                                ),
                                        )
                                        .child(
                                            div().w_full().text_xs().child(TextView::markdown(
                                                SharedString::from(format!(
                                                    "ai-report-md-{}",
                                                    rep.run_id
                                                )),
                                                rep.summary.clone(),
                                            )),
                                        )
                                        .when(!rep.calculations.is_empty(), |card| {
                                            card.child(
                                                v_flex()
                                                    .w_full()
                                                    .p_2()
                                                    .gap_1()
                                                    .rounded(cx.theme().radius)
                                                    .bg(Chrome::surface(cx))
                                                    .border_1()
                                                    .border_color(Chrome::border_subtle(cx))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(caption)
                                                            .child("宿主核验数据"),
                                                    )
                                                    .children(rep.calculations.iter().map(
                                                        |(label, value, currency)| {
                                                            h_flex()
                                                                .w_full()
                                                                .justify_between()
                                                                .gap_2()
                                                                .text_xs()
                                                                .child(
                                                                    div()
                                                                        .text_color(text_secondary)
                                                                        .child(label.clone()),
                                                                )
                                                                .child(
                                                                    div()
                                                                        .font_family(
                                                                            mono_font.clone(),
                                                                        )
                                                                        .font_weight(
                                                                            FontWeight::MEDIUM,
                                                                        )
                                                                        .text_color(
                                                                            cx.theme().foreground,
                                                                        )
                                                                        .child(format!(
                                                                            "{value} {currency}"
                                                                        )),
                                                                )
                                                        },
                                                    )),
                                            )
                                        })
                                        .when_some(
                                            rep.newer_data_available_notice.clone(),
                                            |card, notice| {
                                                card.child(
                                                    div()
                                                        .px_2()
                                                        .py_1()
                                                        .rounded(cx.theme().radius)
                                                        .bg(warn_bg)
                                                        .text_xs()
                                                        .text_color(warn_fg)
                                                        .child(notice),
                                                )
                                            },
                                        )
                                        .when(!rep.limitations.is_empty(), |card| {
                                            card.child(
                                                v_flex()
                                                    .gap_0p5()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(caption)
                                                            .child("分析边界与局限"),
                                                    )
                                                    .children(rep.limitations.iter().map(|text| {
                                                        div()
                                                            .text_xs()
                                                            .text_color(text_secondary)
                                                            .child(format!("• {text}"))
                                                    })),
                                            )
                                        })
                                        .when(!rep.blocked_citations.is_empty(), |card| {
                                            card.child(
                                                div()
                                                    .px_2()
                                                    .py_1()
                                                    .rounded(cx.theme().radius)
                                                    .bg(warn_bg)
                                                    .text_xs()
                                                    .text_color(warn_fg)
                                                    .child(format!(
                                                        "已拦截 {} 条未核验引用",
                                                        rep.blocked_citations.len()
                                                    )),
                                            )
                                        })
                                        .when(!rep.verified_evidence.is_empty(), |card| {
                                            card.child(
                                                v_flex()
                                                    .gap_1p5()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(caption)
                                                            .child(I18nCatalog::tr("ai.evidence")),
                                                    )
                                                    .child(
                                                        h_flex().flex_wrap().gap_1p5().children(
                                                            rep.verified_evidence.iter().map(
                                                                |reference| {
                                                                    let reference =
                                                                        reference.clone();
                                                                    Button::new(format!(
                                                                        "ai-evidence:{}",
                                                                        reference.id
                                                                    ))
                                                                    .xsmall()
                                                                    .outline()
                                                                    .label(reference.label.clone())
                                                                    .on_click(cx.listener(
                                                                        move |panel,
                                                                              _,
                                                                              window,
                                                                              cx| {
                                                                            panel
                                                                                .controller
                                                                                .update(
                                                                                    cx,
                                                                                    |ctl, cx| {
                                                                                        ctl.dispatch(
                                                                                            UiAction::OpenEvidence(
                                                                                                reference.clone(),
                                                                                            ),
                                                                                            window,
                                                                                            cx,
                                                                                        )
                                                                                    },
                                                                                )
                                                                        },
                                                                    ))
                                                                },
                                                            ),
                                                        ),
                                                    ),
                                            )
                                        }),
                                )
                            })
                            .when(report.is_none() && !running && last_error.is_none(), |c| {
                                c.child(
                                    div()
                                        .text_xs()
                                        .text_color(caption)
                                        .child("点击上方快捷提问或在下方输入问题，发起带证据核验的复盘。"),
                                )
                            })
                            .test_text(report_summary_text),
                    )
                    .when_some(opened_evidence, |feed, evidence| {
                        feed.child(
                            v_flex()
                                .id("ai-opened-evidence-card")
                                .w_full()
                                .p_2p5()
                                .gap_1()
                                .rounded(cx.theme().radius)
                                .bg(Chrome::canvas(cx))
                                .border_1()
                                .border_color(cx.theme().border)
                                .child(
                                    div()
                                        .text_xs()
                                        .font_semibold()
                                        .text_color(caption)
                                        .child("证据回执详情"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family(mono_font.clone())
                                        .text_color(cx.theme().foreground)
                                        .child(
                                            serde_json::to_string_pretty(
                                                &evidence["receipt"]["value"],
                                            )
                                            .unwrap_or_default(),
                                        ),
                                ),
                        )
                    })
                    .child(
                        // Collapsible Saved Reports Drawer
                        v_flex()
                            .w_full()
                            .pt_1()
                            .gap_1p5()
                            .border_t_1()
                            .border_color(Chrome::border_subtle(cx))
                            .child(
                                h_flex()
                                    .id("ai-toggle-saved-reports")
                                    .test_support()
                                    .w_full()
                                    .py_1()
                                    .items_center()
                                    .justify_between()
                                    .cursor_pointer()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(caption)
                                            .child(format!("历史复盘记录 ({saved_count})")),
                                    )
                                    .child(
                                        Icon::new(if show_saved_reports {
                                            IconName::ChevronDown
                                        } else {
                                            IconName::ChevronRight
                                        })
                                        .xsmall()
                                        .text_color(caption),
                                    )
                                    .on_click(cx.listener(|panel, _, _, cx| {
                                        panel.show_saved_reports = !panel.show_saved_reports;
                                        cx.notify();
                                    })),
                            )
                            .when(show_saved_reports, |section| {
                                section
                                    .when(saved_reports.is_empty(), |s| {
                                        s.child(
                                            div()
                                                .text_xs()
                                                .text_color(caption)
                                                .child("当前范围暂无已保存的复盘记录"),
                                        )
                                    })
                                    .children(saved_reports.into_iter().map(|saved| {
                                        let run_id = saved.run_id.clone();
                                        Button::new(format!("ai-saved-report:{run_id}"))
                                            .xsmall()
                                            .ghost()
                                            .w_full()
                                            .label(format!(
                                                "{} · {} · {}",
                                                saved.model_id,
                                                saved.frozen_scope.as_of_date,
                                                saved.frozen_scope.resolved_accounts.join(",")
                                            ))
                                            .on_click(cx.listener(move |panel, _, window, cx| {
                                                panel.controller.update(cx, |ctl, cx| {
                                                    ctl.dispatch(
                                                        UiAction::OpenAiReport(run_id.clone()),
                                                        window,
                                                        cx,
                                                    )
                                                });
                                            }))
                                    }))
                            }),
                    ),
            )
            .child(
                // Bottom Pinned Composer
                v_flex()
                    .flex_none()
                    .p_3()
                    .gap_2()
                    .bg(Chrome::surface(cx))
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Textarea::new(&self.question)
                            .h(px(76.))
                            .accessibility_id("ai-question"),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                Button::new("ai-compact")
                                    .xsmall()
                                    .ghost()
                                    .label("压缩上下文")
                                    .disabled(running)
                                    .on_click(cx.listener(|panel, _, window, cx| {
                                        let session = panel.session_id.clone();
                                        panel.controller.update(cx, |ctl, cx| {
                                            ctl.dispatch(
                                                UiAction::CompactSession { session },
                                                window,
                                                cx,
                                            )
                                        });
                                    })),
                            )
                            .child(
                                h_flex()
                                    .gap_1p5()
                                    .items_center()
                                    .child(if running {
                                        Button::new("ai-cancel")
                                            .small()
                                            .danger()
                                            .label("停止")
                                            .on_click(cx.listener(|panel, _, _, cx| {
                                                panel
                                                    .controller
                                                    .update(cx, |ctl, cx| ctl.cancel_ai(cx))
                                            }))
                                    } else {
                                        Button::new("ai-cancel")
                                            .xsmall()
                                            .ghost()
                                            .label("取消")
                                            .disabled(true)
                                    })
                                    .child(
                                        Button::new("ai-send")
                                            .small()
                                            .primary()
                                            .label("发送")
                                            .disabled(running)
                                            .on_click(cx.listener(|panel, _, window, cx| {
                                                panel.send(window, cx)
                                            })),
                                    ),
                            ),
                    ),
            )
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

    use crate::controller::WorkbenchUpdated;
    use crate::test_support::{click_id, has_rendered_id, temp_test_dir};
    use crate::workbench::{verification_app_paths, DeltaWorkbench, SettingsTab};

    #[gpui_kit::test]
    async fn right_ai_sidebar_setup_cta_starters_scope_toggles_and_collapse_work(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("ai_sidebar_ux", "flow");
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
        let (controller, ai, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (
                view.controller.clone(),
                view.right_ai_panel.clone(),
                Arc::clone(view.shared_state()),
            )
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                ctl.is_idle() && ctl.state.lock().unwrap().overview.is_some()
            })
            .await;

        // Open right AI sidebar via top-bar toggle.
        click_id(cx, "dock-toggle-ai");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(has_rendered_id(cx, "ai-review-panel-root"));
        assert!(has_rendered_id(cx, "ai-open-settings"));
        assert!(has_rendered_id(cx, "ai-collapse-btn"));
        assert!(has_rendered_id(cx, "ai-pre-send-scope-bar"));
        assert!(has_rendered_id(cx, "ai-starter-0"));
        assert!(has_rendered_id(cx, "ai-report-summary"));

        // Clicking a starter prompt fills the question input cleanly.
        click_id(cx, "ai-starter-0");
        cx.update(|_, cx| {
            assert_eq!(
                ai.read(cx).question.read(cx).value().as_str(),
                "通俗解读我的当前收益与费用构成"
            );
        });

        // Scope toggles update pinned / include_notes state.
        assert!(state.lock().unwrap().scope.include_notes);
        click_id(cx, "ai-pin-scope");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(state.lock().unwrap().runtime.pinned_scope().is_some());

        click_id(cx, "ai-include-notes");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(!state.lock().unwrap().scope.include_notes);

        // Clicking the unconfigured model pill opens Settings directly on the AI Model tab.
        click_id(cx, "ai-open-settings");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        {
            let g = state.lock().unwrap();
            assert_eq!(g.layout.active_nav, "nav.settings");
            assert_eq!(g.layout.settings_tab, SettingsTab::AiModel);
        }

        // Collapse button closes the right AI sidebar.
        click_id(cx, "ai-collapse-btn");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(!state.lock().unwrap().layout.right_ai_open);
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
