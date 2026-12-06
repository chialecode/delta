//! Shared form field buffers, input synchronization, and parsing helpers for workbench pages.
//! Application mutations always run through [`crate::controller::WorkbenchController`].

use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use chrono::NaiveDate;
use delta_app::{AutosaveStatus, ErrorEnvelope, ModelConnection};
use gpui_kit::{
    component::{
        button::Button,
        h_flex,
        input::{Input, InputEvent, InputState},
        v_flex, Sizable as _,
    },
    div, px, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Styled as _,
    Window,
};

use crate::{controller::UiAction, i18n::I18nCatalog, workbench::CenterWorkspacePanel};

#[derive(Clone)]
pub(crate) struct FormFields(BTreeMap<&'static str, Entity<InputState>>);

impl FormFields {
    pub(crate) fn new<T: 'static>(
        specs: &[(&'static str, &str)],
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Self {
        Self(
            specs
                .iter()
                .map(|(key, value)| {
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(I18nCatalog::tr(key))
                            .default_value(value.to_string())
                            .masked(*key == "form.api_key")
                    });
                    (*key, input)
                })
                .collect(),
        )
    }

    pub(crate) fn get(&self, key: &str) -> &Entity<InputState> {
        self.0
            .get(key)
            .unwrap_or_else(|| panic!("unknown form field '{key}'"))
    }

    pub(crate) fn value(&self, key: &str, cx: &App) -> String {
        self.get(key).read(cx).value().to_string()
    }

    pub(crate) fn set(
        &self,
        key: &str,
        value: impl Into<String>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let value = value.into();
        if self.value(key, cx) != value {
            self.get(key)
                .update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }

    /// Renders a responsive row of labeled inputs aligned along their bottom edges so wrapped
    /// labels never shift sibling inputs out of alignment.
    pub(crate) fn row(&self, keys: &[&'static str]) -> impl IntoElement {
        h_flex()
            .w_full()
            .gap_3()
            .items_end()
            .flex_wrap()
            .children(keys.iter().map(|key| {
                v_flex()
                    .flex_1()
                    .min_w(px(140.))
                    .gap_1()
                    .child(div().text_xs().opacity(0.72).child(I18nCatalog::tr(key)))
                    .child(
                        Input::new(self.get(key))
                            .small()
                            .accessibility_id(*key)
                            .aria_label(I18nCatalog::tr(key)),
                    )
            }))
    }

    /// Label-less fixed-width input for dense toolbars; the placeholder carries the label.
    pub(crate) fn compact(&self, key: &'static str, width: f32) -> impl IntoElement {
        div().w(px(width)).flex_none().child(
            Input::new(self.get(key))
                .small()
                .accessibility_id(key)
                .aria_label(I18nCatalog::tr(key)),
        )
    }

    pub(crate) fn is_any_focused(&self, keys: &[&str], window: &Window, cx: &App) -> bool {
        use gpui_kit::Focusable as _;
        keys.iter().any(|k| {
            self.0
                .get(k)
                .is_some_and(|input| input.read(cx).focus_handle(cx).is_focused(window))
        })
    }
}

pub(crate) const CENTER_FIELDS: &[(&str, &str)] = &[
    ("form.account_id", ""),
    ("form.account_name", ""),
    ("form.account_kind", "broker"),
    ("form.platform", "manual"),
    ("form.portfolio_id", ""),
    ("form.portfolio_name", ""),
    ("form.member_accounts", ""),
    ("form.member_portfolios", ""),
    ("form.import_account", ""),
    ("form.import_preset", "generic"),
    ("form.import_path", ""),
    ("form.sync_symbols", ""),
    ("form.sync_start", "2026-01-01"),
    ("form.sync_end", ""),
    ("form.asset_account_id", ""),
    ("form.asset_id", ""),
    ("form.value", ""),
    ("form.currency", "USD"),
    ("form.valuation_date", ""),
    ("form.valuation_method", "manual"),
    ("form.balance_account", ""),
    ("form.balance_asset", ""),
    ("form.balance_qty", ""),
    ("form.balance_time", ""),
    ("form.amend_qty", ""),
    ("form.amend_price", ""),
    ("form.amend_fee", ""),
    ("form.transaction_search", ""),
    ("form.instrument_search", ""),
    ("form.jump_date", ""),
    ("form.watchlist_name", ""),
    (
        "form.indicators",
        "{\"sma_periods\":[5,20],\"ema_periods\":[12,26],\"macd\":[12,26,9],\"rsi_period\":14}",
    ),
    ("form.note_title", "新建复盘笔记"),
    ("form.note_tags", ""),
    ("form.notes_search", ""),
    ("form.thesis", ""),
    ("form.invalidation", ""),
    ("form.planned_risk", ""),
    ("form.execution", ""),
    ("form.emotion", ""),
    ("form.conclusion", ""),
    ("form.fill_event", ""),
    ("form.fill_qty", ""),
    ("form.attachment_path", ""),
    ("form.report_currency", "USD"),
    ("form.timezone", "UTC"),
    ("form.model_protocol", "openai-responses"),
    ("form.base_url", "https://api.openai.com/v1"),
    ("form.model_id", ""),
    ("form.api_key", ""),
    ("form.context_window", "128000"),
    ("form.output_tokens", "4096"),
    ("form.run_timeout", "120"),
    ("form.backup_path", ""),
    ("form.export_path", ""),
    ("form.restore_backup", ""),
    ("form.restore_target", ""),
    ("form.delete_confirm", ""),
    ("form.trn_instrument", ""),
    ("form.trn_start_date", ""),
    ("form.trn_end_date", ""),
    ("form.trn_history_bars", "120"),
    ("form.trn_training_bars", "250"),
    ("form.trn_reveal_bars", "60"),
    ("form.trn_warmup_bars", "200"),
    ("form.trn_seed", ""),
    ("form.trn_initial_cash", "100000"),
    ("form.trn_fee_key", "custom_fee"),
    ("form.trn_fee_name", "自定义场景费率"),
    ("form.trn_fee_rate", "0.001"),
    ("form.trn_fee_min", "1"),
    ("form.trn_fee_slippage_bps", "5"),
    ("form.trn_order_qty", "10"),
    ("form.trn_order_limit", ""),
    ("form.trn_order_stop", ""),
    ("form.trn_order_tp", ""),
    ("form.trn_order_sl", ""),
    ("form.trn_note_rationale", ""),
    ("form.trn_note_emotion", "专注"),
    ("form.trn_self_eval_summary", ""),
    (
        "form.trn_ai_question",
        "请基于本次模拟训练记录客观复盘执行纪律与盈亏归因",
    ),
];

pub(crate) fn invalid(message: impl Into<String>) -> ErrorEnvelope {
    ErrorEnvelope::new("INVALID_ARGUMENT", message, false)
}

pub(crate) fn non_empty_path(value: &str, message: &str) -> Result<PathBuf, ErrorEnvelope> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Err(invalid(message))
    } else {
        Ok(PathBuf::from(trimmed))
    }
}

pub(crate) fn date(value: &str) -> Result<NaiveDate, ErrorEnvelope> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .map_err(|_| invalid("日期请填写 YYYY-MM-DD"))
}

pub(crate) fn names(value: &str) -> Vec<String> {
    value
        .split([',', '，', ';'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

pub(crate) fn model_form_values(connection: &ModelConnection) -> [(&'static str, String); 7] {
    [
        (
            "form.model_protocol",
            connection.protocol.as_str().to_string(),
        ),
        ("form.base_url", connection.base_url.clone()),
        ("form.model_id", connection.model_id.clone()),
        ("form.context_window", connection.context_window.to_string()),
        (
            "form.output_tokens",
            connection.budget.max_output_tokens.to_string(),
        ),
        (
            "form.run_timeout",
            (connection.budget.max_run_duration_ms / 1000).to_string(),
        ),
        // Secrets are never restored from the credential store into the form.
        ("form.api_key", String::new()),
    ]
}

impl CenterWorkspacePanel {
    pub(crate) fn dispatch(
        &self,
        action: Result<UiAction, ErrorEnvelope>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Ok(action) => self
                .controller
                .update(cx, |ctl, cx| ctl.dispatch(action, window, cx)),
            Err(error) => {
                crate::lock_or_recover(&self.state).ui_error = Some(error);
                cx.notify();
            }
        }
    }

    pub(crate) fn button(
        &self,
        id: &'static str,
        label: &'static str,
        callback: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id)
            .small()
            .label(I18nCatalog::tr(label))
            .on_click(cx.listener(move |panel, _, window, cx| callback(panel, window, cx)))
    }

    pub(crate) fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Snapshot & drop the state mutex before mutating any InputState entity so synchronous
        // GPUI InputEvent listeners can never re-enter `self.state.lock()` (`UI-B08`).
        let (editor, settings, model_settings, clear_trn_note) = {
            let mut state = crate::lock_or_recover(&self.state);
            let clear_trn_note = std::mem::take(&mut state.training.clear_note_rationale_pending);
            (
                state.note_editor.clone(),
                (
                    state.layout.report_currency.clone(),
                    state.layout.display_timezone.clone(),
                ),
                state.model_connection_settings.clone(),
                clear_trn_note,
            )
        };
        self.fields
            .set("form.note_title", &editor.title_buffer, window, cx);
        let keep_tags_draft = self.fields.is_any_focused(&["form.note_tags"], window, cx)
            && names(&self.fields.value("form.note_tags", cx)) == editor.tags_buffer;
        if !keep_tags_draft {
            self.fields
                .set("form.note_tags", editor.tags_buffer.join(", "), window, cx);
        }
        for (key, value) in [
            ("form.thesis", &editor.structured_buffer.thesis),
            ("form.invalidation", &editor.structured_buffer.invalidation),
            ("form.planned_risk", &editor.structured_buffer.planned_risk),
            ("form.execution", &editor.structured_buffer.actual_execution),
            ("form.emotion", &editor.structured_buffer.emotion),
            ("form.conclusion", &editor.structured_buffer.conclusion),
        ] {
            self.fields.set(key, value, window, cx);
        }
        if self.note_body.read(cx).value().as_str() != editor.body_buffer {
            self.note_body.update(cx, |input, cx| {
                input.set_value(editor.body_buffer, window, cx)
            });
        }
        if self.applied_settings.as_ref() != Some(&settings) {
            self.fields
                .set("form.report_currency", &settings.0, window, cx);
            self.fields.set("form.timezone", &settings.1, window, cx);
            self.applied_settings = Some(settings);
        }
        if let Some(settings) = model_settings {
            if self.applied_model_settings.as_ref() != Some(&settings) {
                let previous = self.applied_model_settings.as_ref().map(model_form_values);
                for (key, value) in model_form_values(&settings) {
                    // First load restores persisted settings. Later updates only touch
                    // fields that still equal the last applied value, preserving drafts.
                    if previous.as_ref().is_none_or(|old| {
                        old.iter().any(|(old_key, old_value)| {
                            *old_key == key && self.fields.value(key, cx) == *old_value
                        })
                    }) {
                        self.fields.set(key, value, window, cx);
                    }
                }
                self.applied_model_settings = Some(settings);
            }
        }
        if clear_trn_note {
            self.fields.set("form.trn_note_rationale", "", window, cx);
        }
    }

    pub(crate) fn note_input_event(
        &mut self,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                let mut state = crate::lock_or_recover(&self.state);
                let mut editor = state.note_editor.clone();
                editor.title_buffer = self.fields.value("form.note_title", cx);
                editor.tags_buffer = names(&self.fields.value("form.note_tags", cx));
                editor.body_buffer = self.note_body.read(cx).value().to_string();
                editor.structured_buffer.thesis = self.fields.value("form.thesis", cx);
                editor.structured_buffer.invalidation = self.fields.value("form.invalidation", cx);
                editor.structured_buffer.planned_risk = self.fields.value("form.planned_risk", cx);
                editor.structured_buffer.actual_execution = self.fields.value("form.execution", cx);
                editor.structured_buffer.emotion = self.fields.value("form.emotion", cx);
                editor.structured_buffer.conclusion = self.fields.value("form.conclusion", cx);
                if editor == state.note_editor {
                    return;
                }
                editor.status = AutosaveStatus::Editing;
                state.note_editor = editor;
                drop(state);
                let timer = cx.background_executor().timer(Duration::from_secs(1));
                self.autosave_task = Some(cx.spawn_in(window, async move |panel, cx| {
                    timer.await;
                    let _ = panel.update_in(cx, |panel, window, cx| panel.save_note(window, cx));
                }));
                cx.notify();
            }
            InputEvent::Blur => self.save_note(window, cx),
            _ => {}
        }
    }

    pub(crate) fn save_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editor = crate::lock_or_recover(&self.state).note_editor.clone();
        if matches!(
            editor.status,
            AutosaveStatus::Editing | AutosaveStatus::SaveFailed { .. }
        ) {
            self.dispatch(Ok(UiAction::SaveNote(editor)), window, cx);
        }
    }
}
