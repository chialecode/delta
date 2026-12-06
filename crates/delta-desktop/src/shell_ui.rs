//! Workbench shell chrome (`DeltaWorkbench` clean top bar, left navigation rail, bottom status
//! bar), contextual Scope & Period Filter Bar (shown only on data-scoped pages), and the unified
//! bottom background task panel (`BottomTaskStatusPanel`).

use std::sync::{Arc, Mutex};

use chrono::{Datelike as _, Duration as ChronoDuration, NaiveDate};
use delta_app::{
    AnalysisScope, ErrorEnvelope, JobSnapshot, JobState, ScopeTarget, SIMULATED_TRAINING_BADGE,
};
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    dock::{BasePanel, Panel, PanelEvent},
    h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, IconName, Selectable as _,
    Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
};

use crate::components::{filter_pill, status_pill, ObservedStatefulDiv};
use crate::controller::{UiAction, WorkbenchController, WorkbenchUpdated};
use crate::i18n::{I18nCatalog, MarketColorConvention, PRIMARY_NAV_KEYS};
use crate::theme::{self, Chrome};
use crate::workbench::{CenterWorkspacePanel, DeltaWorkbench, WorkbenchSharedState};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveBackgroundJobKind {
    Sync,
    TrainingPrepare,
}

fn format_job_snapshot(snap: &JobSnapshot, is_prepare: bool) -> String {
    let status = match &snap.state {
        JobState::Running => "执行中",
        JobState::Succeeded if snap.worker_finished => "已完成",
        JobState::Succeeded => "已提交，正在收尾",
        JobState::Failed(_) => "失败",
        JobState::Cancelled(_) => "已取消",
        JobState::TimedOut(_) => "超时",
    };
    let title = if is_prepare {
        "比特币训练数据准备"
    } else {
        snap.name.as_str()
    };
    let pct = snap
        .progress
        .percent
        .map(|p| format!(" {p}%"))
        .unwrap_or_default();
    let detail = if !snap.progress.detail.is_empty() {
        snap.progress.detail.as_str()
    } else if !snap.progress.phase.is_empty() {
        snap.progress.phase.as_str()
    } else {
        ""
    };
    if detail.is_empty() {
        format!(
            "任务: {title} | {status}{pct} | 已准备 {} 条 · 已发布 {} 条",
            snap.progress.records_prepared, snap.progress.records_published
        )
    } else {
        format!(
            "任务: {title} | {status}{pct} · {detail} | 已准备 {} 条 · 已发布 {} 条",
            snap.progress.records_prepared, snap.progress.records_published
        )
    }
}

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
        let active_kind = if guard.active_sync_job.is_some() {
            Some(ActiveBackgroundJobKind::Sync)
        } else if guard.training.prepare_job.is_some() {
            Some(ActiveBackgroundJobKind::TrainingPrepare)
        } else {
            None
        };
        let job_text = match active_kind {
            Some(ActiveBackgroundJobKind::Sync) => guard
                .last_job_snapshot
                .as_ref()
                .map(|snap| format_job_snapshot(snap, false))
                .unwrap_or_else(|| "正在同步行情与汇率…".to_string()),
            Some(ActiveBackgroundJobKind::TrainingPrepare) => guard
                .training
                .prepare_snapshot
                .as_ref()
                .map(|snap| format_job_snapshot(snap, true))
                .unwrap_or_else(|| "正在准备比特币训练数据…".to_string()),
            None => {
                if let Some(snap) = &guard.last_job_snapshot {
                    format_job_snapshot(snap, false)
                } else if let Some(snap) = &guard.training.prepare_snapshot {
                    format_job_snapshot(snap, true)
                } else {
                    "后台任务空闲".to_string()
                }
            }
        };
        let cancel_label = match active_kind {
            Some(ActiveBackgroundJobKind::TrainingPrepare) => "取消准备",
            _ => I18nCatalog::tr("action.cancel_sync"),
        };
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
                    .disabled(active_kind.is_none())
                    .label(cancel_label)
                    .on_click(cx.listener(move |panel, _, _, cx| match active_kind {
                        Some(ActiveBackgroundJobKind::Sync) => {
                            panel.controller.update(cx, |ctl, cx| ctl.cancel_sync(cx));
                        }
                        Some(ActiveBackgroundJobKind::TrainingPrepare) => {
                            panel
                                .controller
                                .update(cx, |ctl, cx| ctl.cancel_prepare(cx));
                        }
                        None => {}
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

/// One entry of the left icon rail: active `3px` blue accent bar + soft pill + icon over label.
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
        .relative()
        .w(px(theme::NAV_RAIL_WIDTH - 10.))
        .py_1p5()
        .px_1()
        .items_center()
        .justify_center()
        .rounded(cx.theme().radius_lg)
        .cursor_pointer()
        .when(active, |item| item.bg(Chrome::blue_soft(cx)))
        .hover(move |item| item.bg(hover_bg))
        .when(active, |item| {
            item.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .w(px(3.))
                    .h(px(22.))
                    .rounded(px(2.))
                    .bg(cx.theme().primary),
            )
        })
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

impl CenterWorkspacePanel {
    /// Contextual Scope & Period Filter Bar rendered ONLY on data-scoped pages (`nav.overview`,
    /// `nav.assets`, `nav.journal`), replacing the cryptic global top-bar inputs.
    pub(crate) fn render_contextual_scope_bar(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let nav = state.layout.active_nav.as_str();
        if !matches!(nav, "nav.overview" | "nav.assets" | "nav.journal") {
            return None;
        }
        if nav == "nav.overview" && state.accounts.is_empty() {
            return None;
        }

        let caption = Chrome::caption(cx);
        let as_of = state.scope.as_of_date;
        let start_date = state.scope.start_date;
        let is_all_accounts = matches!(state.scope.target, ScopeTarget::AllAccounts);

        let one_month_start = as_of - ChronoDuration::days(30);
        let three_month_start = as_of - ChronoDuration::days(90);
        let ytd_start = NaiveDate::from_ymd_opt(as_of.year(), 1, 1).unwrap_or(as_of);

        let preset_all = start_date.is_none();
        let preset_1m = start_date == Some(one_month_start);
        let preset_3m = start_date == Some(three_month_start);
        let preset_ytd = start_date == Some(ytd_start);
        let custom_active =
            self.scope_show_custom || (!preset_all && !preset_1m && !preset_3m && !preset_ytd);

        let mut account_pills: Vec<AnyElement> = Vec::new();
        account_pills.push(
            filter_pill(
                "scope-acc-all",
                I18nCatalog::tr("scope.all_accounts"),
                is_all_accounts,
                cx,
            )
            .on_click(cx.listener(|panel, _, window, cx| {
                panel.apply_quick_scope_target(ScopeTarget::AllAccounts, window, cx);
            }))
            .into_any_element(),
        );
        for acc in state.accounts.iter().take(4) {
            let acc_id = acc.id.clone();
            let display_name = if acc.name.trim().is_empty() {
                acc.id.clone()
            } else {
                acc.name.clone()
            };
            let selected = matches!(
                &state.scope.target,
                ScopeTarget::Accounts(ids) if ids.len() == 1 && ids[0] == acc.id
            );
            account_pills.push(
                filter_pill(
                    SharedString::from(format!("scope-acc-{}", acc.id)),
                    display_name,
                    selected,
                    cx,
                )
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel.apply_quick_scope_target(
                        ScopeTarget::Accounts(vec![acc_id.clone()]),
                        window,
                        cx,
                    );
                }))
                .into_any_element(),
            );
        }
        for pf in state.portfolios.iter().take(2) {
            let pf_id = pf.id.clone();
            let selected = matches!(
                &state.scope.target,
                ScopeTarget::Portfolio(id) if id == &pf.id
            );
            account_pills.push(
                filter_pill(
                    SharedString::from(format!("scope-pf-{}", pf.id)),
                    format!("组合: {}", pf.name),
                    selected,
                    cx,
                )
                .on_click(cx.listener(move |panel, _, window, cx| {
                    panel.apply_quick_scope_target(
                        ScopeTarget::Portfolio(pf_id.clone()),
                        window,
                        cx,
                    );
                }))
                .into_any_element(),
            );
        }

        Some(
            div()
                .px_4()
                .pt_3()
                .flex_none()
                .child(
                    v_flex()
                        .id("contextual-scope-bar")
                        .test_support()
                        .aria_label(I18nCatalog::tr("scope.tooltip"))
                        .w_full()
                        .px_3()
                        .py_2()
                        .gap_2()
                        .bg(cx.theme().background)
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded(cx.theme().radius_lg)
                        .child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .flex_wrap()
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(caption)
                                                .child(I18nCatalog::tr("scope.account_label")),
                                        )
                                        .children(account_pills),
                                )
                                .child(div().w(px(1.)).h(px(14.)).bg(cx.theme().border))
                                .child(
                                    h_flex()
                                        .gap_1p5()
                                        .items_center()
                                        .flex_wrap()
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(caption)
                                                .child(I18nCatalog::tr("scope.period_label")),
                                        )
                                        .child(
                                            filter_pill(
                                                "scope-preset-all",
                                                I18nCatalog::tr("scope.preset.all"),
                                                preset_all && !self.scope_show_custom,
                                                cx,
                                            )
                                            .on_click(
                                                cx.listener(|panel, _, window, cx| {
                                                    panel.scope_show_custom = false;
                                                    panel.apply_quick_period(None, window, cx);
                                                }),
                                            ),
                                        )
                                        .child(
                                            filter_pill(
                                                "scope-preset-1m",
                                                I18nCatalog::tr("scope.preset.1m"),
                                                preset_1m && !self.scope_show_custom,
                                                cx,
                                            )
                                            .on_click(
                                                cx.listener(move |panel, _, window, cx| {
                                                    panel.scope_show_custom = false;
                                                    panel.apply_quick_period(
                                                        Some(one_month_start),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        )
                                        .child(
                                            filter_pill(
                                                "scope-preset-3m",
                                                I18nCatalog::tr("scope.preset.3m"),
                                                preset_3m && !self.scope_show_custom,
                                                cx,
                                            )
                                            .on_click(
                                                cx.listener(move |panel, _, window, cx| {
                                                    panel.scope_show_custom = false;
                                                    panel.apply_quick_period(
                                                        Some(three_month_start),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        )
                                        .child(
                                            filter_pill(
                                                "scope-preset-ytd",
                                                I18nCatalog::tr("scope.preset.ytd"),
                                                preset_ytd && !self.scope_show_custom,
                                                cx,
                                            )
                                            .on_click(
                                                cx.listener(move |panel, _, window, cx| {
                                                    panel.scope_show_custom = false;
                                                    panel.apply_quick_period(
                                                        Some(ytd_start),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        )
                                        .child(
                                            filter_pill(
                                                "scope-custom-toggle",
                                                I18nCatalog::tr("scope.preset.custom"),
                                                custom_active,
                                                cx,
                                            )
                                            .on_click(
                                                cx.listener(|panel, _, _, cx| {
                                                    panel.scope_show_custom =
                                                        !panel.scope_show_custom;
                                                    cx.notify();
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .when(self.scope_show_custom, |bar| {
                            bar.child(
                                h_flex()
                                    .id("contextual-scope-custom-row")
                                    .w_full()
                                    .pt_2()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .border_t_1()
                                    .border_color(Chrome::border_subtle(cx))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(caption)
                                            .child("账户/组合表达式"),
                                    )
                                    .child(self.scope_fields.compact("form.scope_target", 150.))
                                    .child(div().text_xs().text_color(caption).child("起始日期"))
                                    .child(self.scope_fields.compact("form.scope_start", 118.))
                                    .child(div().text_xs().text_color(caption).child("→"))
                                    .child(div().text_xs().text_color(caption).child("截止日期"))
                                    .child(self.scope_fields.compact("form.scope_end", 118.))
                                    .child(
                                        Button::new("scope-apply")
                                            .small()
                                            .primary()
                                            .label(I18nCatalog::tr("action.apply_scope"))
                                            .on_click(cx.listener(|panel, _, window, cx| {
                                                panel.apply_scope_controls(window, cx);
                                            })),
                                    ),
                            )
                        }),
                )
                .into_any_element(),
        )
    }

    fn apply_quick_scope_target(
        &mut self,
        target: ScopeTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut scope = crate::lock_or_recover(&self.state).scope.clone();
        scope.target = target;
        self.controller
            .update(cx, |ctl, cx| ctl.change_scope(scope, window, cx));
    }

    fn apply_quick_period(
        &mut self,
        start_date: Option<NaiveDate>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut scope = crate::lock_or_recover(&self.state).scope.clone();
        scope.start_date = start_date;
        self.controller
            .update(cx, |ctl, cx| ctl.change_scope(scope, window, cx));
    }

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
}

impl DeltaWorkbench {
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
            top_context_badge,
            ai_open,
            tasks_open,
            theme_mode,
            active_job_pill,
            right_status_text,
        ) = {
            let state = crate::lock_or_recover(&self.state);
            let active_nav = state.layout.active_nav.clone();
            let account_summary = if state.scope.resolved_accounts.is_empty() {
                "暂无账户".to_string()
            } else if matches!(state.scope.target, ScopeTarget::AllAccounts) {
                format!("全部账户 ({})", state.scope.resolved_accounts.len())
            } else {
                state.scope.resolved_accounts.join(", ")
            };
            let scope_text = format!(
                "{} · {} · {}{} · {} · 数据 v{} / 账本 r{}",
                I18nCatalog::tr(&active_nav),
                if state.scope.resolved_accounts.is_empty() {
                    "暂无账户".to_string()
                } else {
                    state.scope.resolved_accounts.join(", ")
                },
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
            let top_context_badge: Option<(String, bool)> = match active_nav.as_str() {
                "nav.training" => Some((SIMULATED_TRAINING_BADGE.to_string(), true)),
                "nav.market" if !state.active_instrument.is_empty() => {
                    Some((state.active_instrument.clone(), false))
                }
                "nav.overview" | "nav.assets" => Some((account_summary, false)),
                _ => None,
            };
            let active_job_pill = if state.active_sync_job.is_some() {
                Some(
                    state
                        .last_job_snapshot
                        .as_ref()
                        .and_then(|s| s.progress.percent)
                        .map(|p| format!("行情同步 {p}%"))
                        .unwrap_or_else(|| "行情同步中".to_string()),
                )
            } else if state.training.prepare_job.is_some() {
                Some(
                    state
                        .training
                        .prepare_snapshot
                        .as_ref()
                        .and_then(|s| s.progress.percent)
                        .map(|p| format!("训练准备 {p}%"))
                        .unwrap_or_else(|| "训练数据准备中".to_string()),
                )
            } else {
                None
            };
            let color_short = match state.layout.color_convention {
                MarketColorConvention::RedUpGreenDown => "红涨绿跌",
                MarketColorConvention::GreenUpRedDown => "绿涨红跌",
            };
            let right_status_text = format!(
                "截至 {} · {} · {}",
                state.scope.as_of_date, state.scope.report_currency, color_short
            );
            (
                active_nav,
                scope_text,
                top_context_badge,
                state.layout.right_ai_open,
                state.layout.bottom_tasks_open,
                state.layout.theme_mode,
                active_job_pill,
                right_status_text,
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
        let theme_icon = if theme_mode.is_dark() {
            IconName::Sun
        } else {
            IconName::Moon
        };
        let (ai_fg, ai_bg, ai_border) = if ai_open {
            (
                Chrome::ai_accent(cx),
                Chrome::ai_accent_soft(cx),
                Chrome::ai_accent(cx).opacity(0.5),
            )
        } else {
            (
                Chrome::text_secondary(cx),
                cx.theme().background,
                cx.theme().border,
            )
        };
        let ai_hover_bg = if ai_open {
            Chrome::ai_accent_soft(cx)
        } else {
            Chrome::hover(cx)
        };
        let (sim_fg, sim_bg) = (Chrome::sim_accent(cx), Chrome::sim_accent_soft(cx));
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let (info_fg, info_bg) = Chrome::badge_info(cx);
        let has_running_job = active_job_pill.is_some();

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
                // Calm global top bar: brand, page title, contextual pill, theme switch, AI pill, tasks toggle.
                h_flex()
                    .id("workbench-top-bar")
                    .w_full()
                    .h(px(theme::TOOLBAR_HEIGHT))
                    .flex_none()
                    .pr_3()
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
                            .items_center()
                            .child(
                                div()
                                    .size(px(28.))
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
                    .when_some(top_context_badge, |bar, (label, is_sim)| {
                        let (fg, bg) = if is_sim {
                            (sim_fg, sim_bg)
                        } else {
                            (neutral_fg, neutral_bg)
                        };
                        bar.child(status_pill(label, fg, bg))
                    })
                    .child(div().flex_1())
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
                        h_flex()
                            .id("dock-toggle-ai")
                            .test_support()
                            .aria_label(I18nCatalog::tr("nav.ai_assistant"))
                            .flex_none()
                            .items_center()
                            .gap_1p5()
                            .px_2p5()
                            .py_1()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(ai_border)
                            .bg(ai_bg)
                            .text_xs()
                            .when(ai_open, |el| el.font_semibold())
                            .text_color(ai_fg)
                            .cursor_pointer()
                            .hover(move |el| el.bg(ai_hover_bg))
                            .child(
                                Icon::new(IconName::Bot)
                                    .xsmall()
                                    .text_color(Chrome::ai_accent(cx)),
                            )
                            .child(I18nCatalog::tr("nav.ai_assistant"))
                            .on_click(cx.listener(|workbench, _, window, cx| {
                                {
                                    let mut state = crate::lock_or_recover(&workbench.state);
                                    state.layout.right_ai_open = !state.layout.right_ai_open;
                                }
                                workbench.controller.update(cx, |ctl, cx| {
                                    ctl.dispatch(UiAction::SaveLayout, window, cx)
                                });
                            })),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .when_some(active_job_pill.clone(), |row, pill| {
                                row.child(status_pill(pill, info_fg, info_bg))
                            })
                            .child(
                                Button::new("dock-toggle-tasks")
                                    .icon(IconName::PanelBottom)
                                    .ghost()
                                    .small()
                                    .tooltip(I18nCatalog::tr("nav.tasks"))
                                    .selected(tasks_open || has_running_job)
                                    .on_click(cx.listener(|workbench, _, window, cx| {
                                        {
                                            let mut state =
                                                crate::lock_or_recover(&workbench.state);
                                            state.layout.bottom_tasks_open =
                                                !state.layout.bottom_tasks_open;
                                        }
                                        workbench.controller.update(cx, |ctl, cx| {
                                            ctl.dispatch(UiAction::SaveLayout, window, cx)
                                        });
                                    })),
                            ),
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
                            .child(div().w(px(32.)).h(px(1.)).my_1().bg(cx.theme().border))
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
                // Calm status bar: provenance + active job cue on left, date/currency/convention on right.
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
                    .when_some(active_job_pill, |bar, pill| {
                        bar.child(
                            div()
                                .id("status-active-job-pill")
                                .cursor_pointer()
                                .child(status_pill(pill, info_fg, info_bg))
                                .on_click(cx.listener(|workbench, _, window, cx| {
                                    {
                                        let mut state = crate::lock_or_recover(&workbench.state);
                                        state.layout.bottom_tasks_open =
                                            !state.layout.bottom_tasks_open;
                                    }
                                    workbench.controller.update(cx, |ctl, cx| {
                                        ctl.dispatch(UiAction::SaveLayout, window, cx)
                                    });
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_1()
                            .items_center()
                            .child(Icon::new(IconName::Calendar).xsmall())
                            .child(right_status_text),
                    ),
            )
    }
}
