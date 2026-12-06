//! Workbench shell chrome (`DeltaWorkbench` top bar, left navigation rail, bottom status bar)
//! and the bottom background task status panel (`BottomTaskStatusPanel`).

use std::sync::{Arc, Mutex};

use chrono::NaiveDate;
use delta_app::{AnalysisScope, ErrorEnvelope, JobState, ScopeTarget};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent},
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _,
    Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, App, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, Window,
};

use crate::components::ObservedStatefulDiv;
use crate::controller::{UiAction, WorkbenchController, WorkbenchUpdated};
use crate::i18n::{I18nCatalog, PRIMARY_NAV_KEYS};
use crate::theme::{self, Chrome};
use crate::workbench::{DeltaWorkbench, WorkbenchSharedState};

pub struct BottomTaskStatusPanel {
    focus_handle: FocusHandle,
    state: Arc<Mutex<WorkbenchSharedState>>,
    controller: Entity<WorkbenchController>,
    _subscription: Subscription,
}

impl BottomTaskStatusPanel {
    pub fn new(
        state: Arc<Mutex<WorkbenchSharedState>>,
        controller: Entity<WorkbenchController>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.subscribe(&controller, |_, _, _: &WorkbenchUpdated, cx| cx.notify());
        Self {
            focus_handle: cx.focus_handle(),
            state,
            controller,
            _subscription: subscription,
        }
    }
}

impl BasePanel for BottomTaskStatusPanel {
    fn panel_name(&self) -> &'static str {
        "BottomTaskStatusPanel"
    }

    fn closable(&self, _cx: &App) -> bool {
        false
    }
}

impl Panel for BottomTaskStatusPanel {
    fn title(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        I18nCatalog::tr("nav.tasks")
    }

    fn title_bar(&self, _cx: &App) -> bool {
        false
    }

    fn inner_padding(&self, _cx: &App) -> bool {
        false
    }
}

impl EventEmitter<PanelEvent> for BottomTaskStatusPanel {}

impl Focusable for BottomTaskStatusPanel {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for BottomTaskStatusPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let guard = crate::lock_or_recover(&self.state);
        let job_text = if let Some(snap) = &guard.last_job_snapshot {
            let status = match &snap.state {
                JobState::Running => "执行中",
                JobState::Succeeded if snap.worker_finished => "已完成",
                JobState::Succeeded => "已提交，正在收尾",
                JobState::Failed(_) => "失败",
                JobState::Cancelled(_) => "已取消",
                JobState::TimedOut(_) => "超时",
            };
            format!(
                "任务: {} | {} · {} | 已准备 {} 条 · 已发布 {} 条",
                snap.name,
                status,
                snap.progress.phase,
                snap.progress.records_prepared,
                snap.progress.records_published
            )
        } else {
            "后台任务空闲".to_string()
        };
        let has_active_sync = guard.active_sync_job.is_some();
        let notice = guard.ui_notice.clone();
        let error = guard
            .ui_error
            .as_ref()
            .map(|error| format!("{} · {}", error.message, error.trace_id));
        drop(guard);

        let has_error = error.is_some();
        h_flex()
            .id("bottom-task-panel-root")
            .test_support()
            .size_full()
            .px_3()
            .pt_2()
            .gap_3()
            .items_start()
            .text_xs()
            .bg(cx.theme().background)
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .flex_none()
                    .gap_1()
                    .items_center()
                    .child(Icon::new(IconName::PanelBottom).xsmall())
                    .child(div().font_semibold().child(I18nCatalog::tr("nav.tasks"))),
            )
            .child(div().w(px(1.)).h(px(12.)).bg(cx.theme().border))
            .child(
                div()
                    .text_color(Chrome::caption(cx))
                    .child(job_text.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .when(has_error, |text| text.text_color(cx.theme().danger))
                    .child(error.unwrap_or(notice)),
            )
            .child(
                Button::new("bottom-cancel-sync")
                    .small()
                    .disabled(!has_active_sync)
                    .label(I18nCatalog::tr("action.cancel_sync"))
                    .on_click(cx.listener(|panel, _, _, cx| {
                        panel.controller.update(cx, |ctl, cx| ctl.cancel_sync(cx))
                    })),
            )
            .test_text(job_text)
    }
}

pub(crate) fn nav_icon(key: &str) -> IconName {
    match key {
        "nav.overview" => IconName::LayoutDashboard,
        "nav.market" => IconName::Globe,
        "nav.assets" => IconName::ChartPie,
        "nav.journal" => IconName::BookOpen,
        "nav.training" => IconName::Play,
        "nav.data_center" => IconName::HardDrive,
        "nav.settings" => IconName::Settings,
        "nav.ai_panel" => IconName::Bot,
        _ => IconName::PanelBottom,
    }
}

/// One entry of the left icon rail: icon over a short label with active accent bar.
pub(crate) fn rail_item(
    id: SharedString,
    key: &'static str,
    active: bool,
    cx: &App,
) -> ObservedStatefulDiv {
    let label = I18nCatalog::tr(key);
    let fg = if active {
        cx.theme().primary
    } else {
        Chrome::caption(cx)
    };
    let hover_bg = if active {
        Chrome::blue_soft(cx)
    } else {
        Chrome::hover(cx)
    };
    h_flex()
        .id(id)
        .test_support()
        .aria_label(label)
        .w(px(theme::NAV_RAIL_WIDTH - 10.))
        .py_1p5()
        .px_1()
        .gap_0p5()
        .items_center()
        .justify_center()
        .rounded(cx.theme().radius_lg)
        .cursor_pointer()
        .when(active, |item| item.bg(Chrome::blue_soft(cx)))
        .hover(move |item| item.bg(hover_bg))
        .child(
            v_flex()
                .gap_0p5()
                .items_center()
                .child(Icon::new(nav_icon(key)).size_5().text_color(fg))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(fg)
                        .when(active, |label| label.font_semibold())
                        .child(label),
                ),
        )
}

impl DeltaWorkbench {
    pub(crate) fn apply_scope_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let result = (|| {
            let target = self.scope_fields.value("form.scope_target", cx);
            let start = self.scope_fields.value("form.scope_start", cx);
            let end = self.scope_fields.value("form.scope_end", cx);
            let date = |value: &str| {
                NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
                    .map_err(|_| ErrorEnvelope::new("INVALID_DATE", "日期请填写 YYYY-MM-DD", false))
            };
            let mut scope = AnalysisScope::all_accounts(
                date(&end)?,
                crate::lock_or_recover(&self.state)
                    .scope
                    .report_currency
                    .clone(),
            );
            scope.start_date = if start.trim().is_empty() {
                None
            } else {
                Some(date(&start)?)
            };
            if scope
                .start_date
                .is_some_and(|start| start > scope.as_of_date)
            {
                return Err(ErrorEnvelope::new(
                    "INVALID_RANGE",
                    "开始日期须早于或等于截止日期",
                    false,
                ));
            }
            scope.target = if target.trim() == "all" {
                ScopeTarget::AllAccounts
            } else if let Some(id) = target.trim().strip_prefix("portfolio:") {
                ScopeTarget::Portfolio(id.to_string())
            } else {
                ScopeTarget::Accounts(
                    target
                        .split([',', '，'])
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                        .collect(),
                )
            };
            scope.include_notes = crate::lock_or_recover(&self.state).scope.include_notes;
            Ok(scope)
        })();
        match result {
            Ok(scope) => self
                .controller
                .update(cx, |ctl, cx| ctl.change_scope(scope, window, cx)),
            Err(error) => {
                crate::lock_or_recover(&self.state).ui_error = Some(error);
                cx.notify();
            }
        }
    }

    pub(crate) fn rail_button(
        &self,
        key: &'static str,
        active_nav: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        rail_item(
            SharedString::from(format!("nav-btn-{}", key.replace('.', "-"))),
            key,
            active_nav == key,
            cx,
        )
        .on_click(cx.listener(move |workbench, _, window, cx| {
            workbench
                .controller
                .update(cx, |ctl, cx| ctl.navigate(key, window, cx))
        }))
    }
}

impl Render for DeltaWorkbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Read only the header/status-bar metadata under the lock: zero `WorkbenchSharedState::clone()` (`UI-Q01`).
        let (
            active_nav,
            scope_text,
            accounts_text,
            ai_open,
            tasks_open,
            theme_mode,
            as_of_currency,
        ) = {
            let state = crate::lock_or_recover(&self.state);
            let active_nav = state.layout.active_nav.clone();
            let scope_text = format!(
                "{} · {} · {}{} · {} · 数据 v{} / 账本 r{}",
                I18nCatalog::tr(&active_nav),
                state.scope.resolved_accounts.join(", "),
                state
                    .scope
                    .start_date
                    .map(|date| format!("{date} 至 "))
                    .unwrap_or_default(),
                state.scope.as_of_date,
                state.scope.report_currency,
                state.scope.dataset_version,
                state.scope.ledger_revision
            );
            let accounts_text = if state.scope.resolved_accounts.is_empty() {
                "无账户".to_string()
            } else {
                format!("账户 {}", state.scope.resolved_accounts.join(", "))
            };
            let as_of_currency = format!(
                "截至 {} · {}",
                state.scope.as_of_date, state.scope.report_currency
            );
            (
                active_nav,
                scope_text,
                accounts_text,
                state.layout.right_ai_open,
                state.layout.bottom_tasks_open,
                state.layout.theme_mode,
                as_of_currency,
            )
        };
        let update_badge =
            crate::lifecycle::update_state().and_then(|update| match update.status {
                crate::lifecycle::UpdateStatus::Ready { version } => Some((
                    format!("{} {version}", I18nCatalog::tr("update.ready")),
                    false,
                )),
                crate::lifecycle::UpdateStatus::BusyConfirm { .. } => {
                    Some((I18nCatalog::tr("update.busy_confirm").to_string(), true))
                }
                _ => None,
            });
        let toggle = |id: &'static str, icon: IconName, tip: &'static str, on: bool| {
            Button::new(id)
                .icon(icon)
                .ghost()
                .small()
                .tooltip(I18nCatalog::tr(tip))
                .selected(on)
        };
        let theme_icon = if theme_mode.is_dark() {
            IconName::Sun
        } else {
            IconName::Moon
        };
        v_flex()
            .id("delta-workbench-root")
            .test_support()
            .on_key_down(
                cx.listener(|workbench, event: &gpui_kit::KeyDownEvent, window, cx| {
                    let is_training_ws = {
                        let g = crate::lock_or_recover(&workbench.state);
                        g.layout.active_nav == "nav.training"
                            && g.training.mode == crate::training_ui::TrainingViewMode::Workspace
                    };
                    if !is_training_ws {
                        return;
                    }
                    let (global_focused, trn_focused) =
                        workbench.is_any_non_workspace_or_training_input_focused(window, cx);
                    if global_focused || trn_focused {
                        return;
                    }
                    workbench.center_panel.update(cx, |panel, cx| {
                        panel.handle_training_workspace_key_down(event, window, cx);
                    });
                }),
            )
            .size_full()
            .bg(Chrome::canvas(cx))
            .text_color(cx.theme().foreground)
            .child(
                // Toolbar: brand, active page, scope controls, theme switcher, and dock toggles.
                h_flex()
                    .id("workbench-top-bar")
                    .w_full()
                    .h(px(theme::TOOLBAR_HEIGHT))
                    .flex_none()
                    .pr_2()
                    .gap_2()
                    .items_center()
                    .bg(Chrome::shell(cx))
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .w(px(theme::NAV_RAIL_WIDTH))
                            .h_full()
                            .flex_none()
                            .justify_center()
                            .child(
                                div()
                                    .size(px(26.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(cx.theme().radius)
                                    .bg(cx.theme().primary)
                                    .text_color(cx.theme().primary_foreground)
                                    .text_sm()
                                    .font_bold()
                                    .child("Δ"),
                            ),
                    )
                    .child(
                        div()
                            .text_base()
                            .font_semibold()
                            .flex_none()
                            .child(I18nCatalog::tr(&active_nav)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(Chrome::caption(cx))
                            .truncate()
                            .min_w(px(0.))
                            .child(accounts_text),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_1()
                            .items_center()
                            .child(self.scope_fields.compact("form.scope_target", 140.))
                            .child(self.scope_fields.compact("form.scope_start", 100.))
                            .child(div().text_xs().text_color(Chrome::caption(cx)).child("→"))
                            .child(self.scope_fields.compact("form.scope_end", 100.))
                            .child(
                                Button::new("scope-apply")
                                    .small()
                                    .primary()
                                    .label(I18nCatalog::tr("action.apply_scope"))
                                    .on_click(cx.listener(|workbench, _, window, cx| {
                                        workbench.apply_scope_controls(window, cx)
                                    })),
                            ),
                    )
                    .when_some(update_badge, |bar, (label, warning)| {
                        bar.child(
                            Button::new("update-ready-badge")
                                .small()
                                .when(!warning, |button| button.primary())
                                .when(warning, |button| button.warning())
                                .label(label)
                                .on_click(cx.listener(|workbench, _, window, cx| {
                                    workbench.controller.update(cx, |ctl, cx| {
                                        ctl.navigate("nav.settings", window, cx)
                                    })
                                })),
                        )
                    })
                    .child(div().w(px(1.)).h(px(18.)).bg(cx.theme().border))
                    .child(
                        Button::new("theme-toggle")
                            .icon(theme_icon)
                            .ghost()
                            .small()
                            .tooltip(I18nCatalog::tr("theme.toggle"))
                            .on_click(cx.listener(|workbench, _, window, cx| {
                                workbench
                                    .controller
                                    .update(cx, |ctl, cx| ctl.toggle_theme_mode(window, cx));
                            })),
                    )
                    .child(
                        toggle("dock-toggle-ai", IconName::Bot, "nav.ai_panel", ai_open).on_click(
                            cx.listener(|workbench, _, window, cx| {
                                {
                                    let mut state = crate::lock_or_recover(&workbench.state);
                                    state.layout.right_ai_open = !state.layout.right_ai_open;
                                }
                                workbench.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(UiAction::SaveLayout, window, cx)
                                });
                            }),
                        ),
                    )
                    .child(
                        toggle(
                            "dock-toggle-tasks",
                            IconName::PanelBottom,
                            "nav.tasks",
                            tasks_open,
                        )
                        .on_click(cx.listener(
                            |workbench, _, window, cx| {
                                {
                                    let mut state = crate::lock_or_recover(&workbench.state);
                                    state.layout.bottom_tasks_open =
                                        !state.layout.bottom_tasks_open;
                                }
                                workbench.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(UiAction::SaveLayout, window, cx)
                                });
                            },
                        )),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(
                        v_flex()
                            .id("workbench-nav-rail")
                            .test_support()
                            .w(px(theme::NAV_RAIL_WIDTH))
                            .flex_none()
                            .h_full()
                            .py_2()
                            .gap_1()
                            .items_center()
                            .bg(Chrome::shell(cx))
                            .border_r_1()
                            .border_color(cx.theme().border)
                            .children(
                                PRIMARY_NAV_KEYS
                                    .iter()
                                    .filter(|key| **key != "nav.settings")
                                    .map(|&key| self.rail_button(key, &active_nav, cx)),
                            )
                            .child(div().flex_1())
                            .child(self.rail_button("nav.settings", &active_nav, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .h_full()
                            .child(self.dock_area.clone()),
                    ),
            )
            .child(
                // Status bar: scope/version on the left, as-of and currency on the right.
                h_flex()
                    .id("workbench-status-bar")
                    .w_full()
                    .h(px(theme::STATUS_BAR_HEIGHT))
                    .flex_none()
                    .px_3()
                    .gap_3()
                    .items_center()
                    .bg(Chrome::shell(cx))
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .text_xs()
                    .text_color(Chrome::caption(cx))
                    .child(
                        div()
                            .id("workbench-scope-badge")
                            .test_support()
                            .truncate()
                            .min_w(px(0.))
                            .child(scope_text.clone())
                            .test_text(scope_text),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_1()
                            .items_center()
                            .child(Icon::new(IconName::Calendar).xsmall())
                            .child(as_of_currency),
                    ),
            )
    }
}
