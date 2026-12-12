//! K-line query filters, date-range parsing/validation, online instrument loader, and the
//! collapsible left config pane (form + sticky download footer) of the Data workbench.

use chrono::{Duration as ChronoDuration, NaiveDate, TimeZone, Utc};
use delta_app::market_data::{
    normalize_and_validate_symbol, validate_base_url, DatasetKey, DateRangePreset, ExchangeId,
    InstrumentInfo, KlineQuery, MarketDataService, MarketType, Timeframe,
};
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, input, scroll_area, theme, theme::semantic, BadgeVariant, ButtonVariant,
    PressEvent as UiPressEvent, ScrollAreaOrientation, Size as UiSize,
};

use crate::data_page::download::render_download_status;
use crate::icons::icon_download;
use crate::state::WorkspaceState;
pub use crate::state::{format_count_with_commas, sanitize_ui_error};

const MAX_DISPLAYED_CHIPS: usize = 12;

/// User-selectable date-range mode for K-line downloads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DateRangeKind {
    Days7,
    #[default]
    Days30,
    Days90,
    Custom,
}

impl DateRangeKind {
    pub const ALL: [DateRangeKind; 4] = [Self::Days7, Self::Days30, Self::Days90, Self::Custom];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Days7 => "近7天",
            Self::Days30 => "近1个月",
            Self::Days90 => "近3个月",
            Self::Custom => "自定义",
        }
    }

    pub const fn test_id(self) -> &'static str {
        match self {
            Self::Days7 => "data-range-7d",
            Self::Days30 => "data-range-30d",
            Self::Days90 => "data-range-90d",
            Self::Custom => "data-range-custom",
        }
    }
}

/// Localized display label for market type badges and segmented buttons.
pub const fn market_type_label(market_type: MarketType) -> &'static str {
    match market_type {
        MarketType::Spot => "现货",
        MarketType::Swap => "永续",
    }
}

/// Deterministic `test_id` for each K-line timeframe pill button.
pub const fn timeframe_test_id(tf: Timeframe) -> &'static str {
    match tf {
        Timeframe::M1 => "data-tf-1m",
        Timeframe::M5 => "data-tf-5m",
        Timeframe::M15 => "data-tf-15m",
        Timeframe::M30 => "data-tf-30m",
        Timeframe::H1 => "data-tf-1h",
        Timeframe::H4 => "data-tf-4h",
        Timeframe::D1 => "data-tf-1d",
        Timeframe::W1 => "data-tf-1w",
    }
}

/// Convert an instrument symbol cleanly when switching between Spot (`BTC-USDT`) and Swap
/// (`BTC-USDT-SWAP`).
pub fn convert_symbol_for_market(symbol: &str, target: MarketType) -> String {
    let trimmed = symbol.trim().to_ascii_uppercase();
    if trimmed.is_empty() {
        return match target {
            MarketType::Spot => "BTC-USDT".to_string(),
            MarketType::Swap => "BTC-USDT-SWAP".to_string(),
        };
    }
    match target {
        MarketType::Spot => trimmed
            .strip_suffix("-SWAP")
            .unwrap_or(&trimmed)
            .to_string(),
        MarketType::Swap => {
            if trimmed.ends_with("-SWAP") {
                trimmed
            } else {
                format!("{trimmed}-SWAP")
            }
        }
    }
}

/// Compute relative default custom dates (`(today - 30d, today)` in UTC `YYYY-MM-DD`).
pub fn default_custom_dates(now_ms: i64) -> (String, String) {
    let now = Utc
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(Utc::now);
    let end_date = now.date_naive();
    let start_date = end_date - ChronoDuration::days(30);
    (
        start_date.format("%Y-%m-%d").to_string(),
        end_date.format("%Y-%m-%d").to_string(),
    )
}

/// Parse a strict `YYYY-MM-DD` UTC date string into UTC midnight epoch milliseconds.
pub fn parse_utc_date_ms(raw: &str, field_name: &str) -> Result<i64, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("请填写{field_name}（格式 YYYY-MM-DD）"));
    }
    let date = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d")
        .map_err(|_| format!("{field_name}格式无效，请使用 YYYY-MM-DD（例如 2025-01-15）"))?;
    let Some(naive_dt) = date.and_hms_opt(0, 0, 0) else {
        return Err(format!("{field_name}无法解析为有效 UTC 日期"));
    };
    let ms = Utc.from_utc_datetime(&naive_dt).timestamp_millis();
    if ms <= 0 {
        return Err(format!("{field_name}须晚于 1970-01-01 UTC"));
    }
    Ok(ms)
}

/// Parse and validate a custom `[start, end)` UTC date pair (`YYYY-MM-DD`).
pub fn parse_custom_date_range(start_raw: &str, end_raw: &str) -> Result<(i64, i64), String> {
    let start_ms = parse_utc_date_ms(start_raw, "开始日期")?;
    let end_ms = parse_utc_date_ms(end_raw, "结束日期")?;
    if start_ms >= end_ms {
        return Err("结束日期必须晚于开始日期".to_string());
    }
    Ok((start_ms, end_ms))
}

/// Validate a user-entered symbol and return a localized error message on failure.
pub fn validate_symbol_input(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("请输入交易对（例如 BTC-USDT）".to_string());
    }
    normalize_and_validate_symbol(trimmed)
        .map_err(|_| "交易对格式无效，请使用连字符分隔的大写字母/数字（如 BTC-USDT）".to_string())
}

/// Human-readable range label shown in download summaries and right-sidebar activity entries.
pub fn format_range_label(
    range_kind: DateRangeKind,
    custom_start: &str,
    custom_end: &str,
) -> String {
    match range_kind {
        DateRangeKind::Days7 | DateRangeKind::Days30 | DateRangeKind::Days90 => {
            range_kind.label().to_string()
        }
        DateRangeKind::Custom => {
            let s = custom_start.trim();
            let e = custom_end.trim();
            if s.is_empty() && e.is_empty() {
                "自定义".to_string()
            } else {
                format!("{s} ~ {e}")
            }
        }
    }
}

/// Build and validate a [`KlineQuery`] from current filter values.
#[allow(clippy::too_many_arguments)]
pub fn build_kline_query(
    exchange: ExchangeId,
    market_type: MarketType,
    symbol_raw: &str,
    timeframe: Timeframe,
    range_kind: DateRangeKind,
    custom_start: &str,
    custom_end: &str,
    now_ms: i64,
    base_url_override: Option<String>,
) -> Result<KlineQuery, String> {
    let symbol = validate_symbol_input(symbol_raw)?;
    let preset = match range_kind {
        DateRangeKind::Days7 => DateRangePreset::Days7,
        DateRangeKind::Days30 => DateRangePreset::Days30,
        DateRangeKind::Days90 => DateRangePreset::Days90,
        DateRangeKind::Custom => {
            let (start_ms, end_ms) = parse_custom_date_range(custom_start, custom_end)?;
            DateRangePreset::Custom { start_ms, end_ms }
        }
    };
    let mut query =
        KlineQuery::for_preset(exchange, market_type, symbol, timeframe, preset, now_ms)
            .map_err(|err| sanitize_ui_error(&err.to_string()))?;
    if let Some(url) = base_url_override {
        let trimmed = url.trim().to_string();
        if !trimmed.is_empty() {
            validate_base_url(&trimmed).map_err(|err| sanitize_ui_error(&err.to_string()))?;
            query.base_url_override = Some(trimmed);
        }
    }
    Ok(query)
}

/// Build the dynamic download summary line displayed next to the Download action button.
#[allow(clippy::too_many_arguments)]
pub fn format_download_summary(
    exchange: ExchangeId,
    market_type: MarketType,
    symbol_raw: &str,
    timeframe: Timeframe,
    range_kind: DateRangeKind,
    custom_start: &str,
    custom_end: &str,
    now_ms: i64,
) -> String {
    match build_kline_query(
        exchange,
        market_type,
        symbol_raw,
        timeframe,
        range_kind,
        custom_start,
        custom_end,
        now_ms,
        None,
    ) {
        Ok(query) => {
            let range_label = format_range_label(range_kind, custom_start, custom_end);
            let est = format_count_with_commas(query.estimated_candle_count());
            format!(
                "{} · {} · {} · {} · {}（预计约 {} 根 K 线）",
                query.exchange.display_name(),
                market_type_label(query.market_type),
                query.symbol,
                query.timeframe.display_label(),
                range_label,
                est
            )
        }
        Err(err) => format!("请修正筛选条件：{err}"),
    }
}

/// Reactive state for the Data page filter controls (`Copy` handle of NSH signals).
#[derive(Clone, Copy)]
pub struct FilterFormState {
    pub exchange: Signal<ExchangeId>,
    pub market_type: Signal<MarketType>,
    pub symbol: Signal<String>,
    pub timeframe: Signal<Timeframe>,
    pub range_kind: Signal<DateRangeKind>,
    pub custom_start: Signal<String>,
    pub custom_end: Signal<String>,
    pub online_instruments: Signal<Option<Vec<InstrumentInfo>>>,
    pub loading_instruments: Signal<bool>,
    pub instruments_status: Signal<Option<Result<usize, String>>>,
    pub instruments_fetch_gen: Signal<u64>,
}

impl FilterFormState {
    pub fn new() -> Self {
        let (start_str, end_str) = default_custom_dates(Utc::now().timestamp_millis());
        Self {
            exchange: signal(ExchangeId::Okx),
            market_type: signal(MarketType::Spot),
            symbol: signal("BTC-USDT".to_string()),
            timeframe: signal(Timeframe::M15),
            range_kind: signal(DateRangeKind::Days30),
            custom_start: signal(start_str),
            custom_end: signal(end_str),
            online_instruments: signal(None),
            loading_instruments: signal(false),
            instruments_status: signal(None),
            instruments_fetch_gen: signal(0),
        }
    }

    /// Switch Spot/Swap, converting the active symbol cleanly and resetting market-specific
    /// online catalog state.
    pub fn set_market_type(&self, next: MarketType) {
        if self.market_type.get_untracked() == next {
            return;
        }
        let current_sym = self.symbol.get_untracked();
        let converted = convert_symbol_for_market(&current_sym, next);
        self.market_type.set(next);
        self.symbol.set(converted);
        self.online_instruments.set(None);
        self.instruments_status.set(None);
        self.loading_instruments.set(false);
        self.instruments_fetch_gen
            .update(|g| *g = g.saturating_add(1));
    }

    /// Populate exchange/market/symbol/timeframe from an existing local dataset key.
    pub fn apply_dataset_key(&self, key: &DatasetKey) {
        self.exchange.set(key.exchange);
        self.market_type.set(key.market_type);
        self.symbol.set(key.symbol.clone());
        self.timeframe.set(key.timeframe);
        self.online_instruments.set(None);
        self.instruments_status.set(None);
    }

    /// Build a validated [`KlineQuery`] using current form values and `workspace.okx_base_url_override`.
    pub fn build_query(&self, workspace: WorkspaceState) -> Result<KlineQuery, String> {
        build_kline_query(
            self.exchange.get_untracked(),
            self.market_type.get_untracked(),
            &self.symbol.get_untracked(),
            self.timeframe.get_untracked(),
            self.range_kind.get_untracked(),
            &self.custom_start.get_untracked(),
            &self.custom_end.get_untracked(),
            Utc::now().timestamp_millis(),
            workspace.okx_base_url_override.get_untracked(),
        )
    }

    pub fn current_range_label(&self) -> String {
        format_range_label(
            self.range_kind.get_untracked(),
            &self.custom_start.get_untracked(),
            &self.custom_end.get_untracked(),
        )
    }

    /// Trigger an asynchronous non-blocking fetch of online tradable instruments via `spawn` +
    /// `blocking` (`MarketDataService::fetch_instruments_blocking`).
    pub fn load_online_instruments(&self, workspace: WorkspaceState) {
        if self.loading_instruments.get_untracked() {
            return;
        }
        let Some(service) = workspace.market_service() else {
            self.instruments_status.set(Some(Err(
                "未配置本地数据目录，无法初始化行情服务。".to_string()
            )));
            return;
        };

        let exchange = self.exchange.get_untracked();
        let market_type = self.market_type.get_untracked();
        let base_url = workspace.okx_base_url_override.get_untracked();

        let mut next_gen = 0u64;
        self.instruments_fetch_gen.update(|g| {
            *g = g.saturating_add(1);
            next_gen = *g;
        });
        self.loading_instruments.set(true);
        self.instruments_status.set(None);

        let form = *self;
        let _task = spawn(async move {
            let result = blocking(move || {
                service.fetch_instruments_blocking(exchange, market_type, base_url.as_deref())
            })
            .await;

            // Ignore stale results if user switched market type or component unmounted.
            if untracked(|| form.instruments_fetch_gen.try_get()) != Some(next_gen) {
                return;
            }
            let _ = form.loading_instruments.try_set(false);
            match result {
                Ok(Ok(list)) => {
                    let count = list.len();
                    let _ = form.online_instruments.try_set(Some(list));
                    let _ = form.instruments_status.try_set(Some(Ok(count)));
                }
                Ok(Err(err)) => {
                    let _ = form
                        .instruments_status
                        .try_set(Some(Err(sanitize_ui_error(&err.to_string()))));
                }
                Err(join_err) => {
                    let _ = form.instruments_status.try_set(Some(Err(format!(
                        "加载在线标的列表中断：{}",
                        sanitize_ui_error(&join_err.to_string())
                    ))));
                }
            }
        });
    }
}

impl Default for FilterFormState {
    fn default() -> Self {
        Self::new()
    }
}

/// Pick quick-select symbol chips combining curated defaults and (when fetched) matching online
/// symbols, capped cleanly so the chip bar stays compact and readable.
///
/// When `typed_filter` is empty or already an exact match to a curated symbol (such as the
/// prefilled default `"BTC-USDT"`), all curated symbols remain visible alongside top online
/// extras. Otherwise, both curated and online instruments are filtered by `typed_filter` so users
/// can narrow quick-pick chips naturally as they type.
pub(crate) fn quick_pick_symbols(
    exchange: ExchangeId,
    market_type: MarketType,
    online: Option<&[InstrumentInfo]>,
    typed_filter: &str,
) -> Vec<String> {
    let curated: Vec<String> = MarketDataService::curated_instruments(exchange, market_type)
        .into_iter()
        .map(|item| item.symbol)
        .collect();
    let query = typed_filter.trim().to_ascii_uppercase();
    let is_unfiltered = query.is_empty() || curated.iter().any(|sym| sym == &query);

    let mut out: Vec<String> = if is_unfiltered {
        curated
    } else {
        curated
            .into_iter()
            .filter(|sym| sym.contains(&query))
            .collect()
    };

    if let Some(online_list) = online {
        let mut extras: Vec<String> = online_list
            .iter()
            .filter(|item| {
                !out.iter().any(|existing| existing == &item.symbol)
                    && (is_unfiltered
                        || item.symbol.contains(&query)
                        || item.base_ccy.to_ascii_uppercase().contains(&query))
            })
            .map(|item| item.symbol.clone())
            .collect();
        let remaining = MAX_DISPLAYED_CHIPS.saturating_sub(out.len());
        extras.truncate(remaining);
        out.extend(extras);
    }
    out.truncate(MAX_DISPLAYED_CHIPS);
    out
}

/// Render the 288px collapsible left config pane (`test_id("data-filter-panel")`): header with
/// market toggle, scrollable form, and a sticky footer holding the download action and status.
pub fn render_filter_and_download_panel(
    workspace: WorkspaceState,
    form: FilterFormState,
) -> impl IntoElement {
    let t = theme();

    let symbol_err = computed(move || validate_symbol_input(&form.symbol.get()).err());
    let custom_date_err = computed(move || {
        if form.range_kind.get() == DateRangeKind::Custom {
            parse_custom_date_range(&form.custom_start.get(), &form.custom_end.get()).err()
        } else {
            None
        }
    });
    let form_has_error =
        computed(move || symbol_err.get().is_some() || custom_date_err.get().is_some());

    let form_body = view()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .p(px(12.0))
        .w_full()
        .child(section(
            "标的 / 交易对",
            view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(render_symbol_row(workspace, form, symbol_err))
                .child(when(
                    move || symbol_err.get().is_some(),
                    move || {
                        view().test_id("data-symbol-error").child(
                            text(move || symbol_err.get().unwrap_or_default())
                                .text_xs()
                                .text_color(move || t.color(semantic::DESTRUCTIVE)),
                        )
                    },
                ))
                .child(render_quick_pick_chips(form)),
        ))
        .child(section("K 线周期", render_timeframe_grid(form)))
        .child(section(
            "时间范围",
            view()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(render_date_range_grid(form))
                .child(when(
                    move || form.range_kind.get() == DateRangeKind::Custom,
                    move || render_custom_date_inputs(form, custom_date_err),
                )),
        ));

    view()
        .test_id("data-filter-panel")
        .flex()
        .flex_col()
        .w(px(288.0))
        .flex_shrink_0()
        .h_full()
        .min_h(px(0.0))
        .bg(move || t.color(semantic::CARD))
        .border_r(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        // Header: title + exchange badge + Spot/Swap segmented toggle
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .flex_shrink_0()
                .px(px(12.0))
                .py(px(10.0))
                .border_b(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(text("下载配置").text_sm().font_weight(FontWeight::SEMIBOLD))
                        .child(
                            badge()
                                .variant(BadgeVariant::Outline)
                                .child(text(move || form.exchange.get().display_name())),
                        ),
                )
                .child(render_market_type_toggle(form)),
        )
        // Scrollable middle form
        .child(
            scroll_area()
                .orientation(ScrollAreaOrientation::Vertical)
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .child(form_body),
        )
        // Sticky footer: summary, primary download action, live progress & outcome
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .flex_shrink_0()
                .p(px(12.0))
                .border_t(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
                .child(
                    view().test_id("data-download-summary").child(
                        text(move || {
                            format_download_summary(
                                form.exchange.get(),
                                form.market_type.get(),
                                &form.symbol.get(),
                                form.timeframe.get(),
                                form.range_kind.get(),
                                &form.custom_start.get(),
                                &form.custom_end.get(),
                                Utc::now().timestamp_millis(),
                            )
                        })
                        .text_xs()
                        .text_color(move || {
                            if form_has_error.get() {
                                t.color(semantic::DESTRUCTIVE)
                            } else {
                                t.color(semantic::MUTED_FOREGROUND)
                            }
                        }),
                    ),
                )
                .child(
                    view().flex().flex_col().w_full().child(
                        button()
                            .test_id("data-download-btn")
                            .variant(ButtonVariant::Default)
                            .size(UiSize::Sm)
                            .disabled(move || {
                                workspace.is_downloading.get() || form_has_error.get()
                            })
                            .on_press(move |_e: &UiPressEvent| {
                                if workspace.is_downloading.get_untracked() {
                                    return;
                                }
                                // Inline validation already explains why an invalid form is blocked.
                                if let Ok(query) = form.build_query(workspace) {
                                    workspace
                                        .start_kline_download(query, form.current_range_label());
                                }
                            })
                            .child(
                                view()
                                    .flex()
                                    .flex_row()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(6.0))
                                    .child(icon_download(14.0))
                                    .child(text(move || {
                                        if workspace.is_downloading.get() {
                                            "正在下载..."
                                        } else {
                                            "下载 K 线数据"
                                        }
                                    })),
                            ),
                    ),
                )
                .child(render_download_status(workspace)),
        )
}

fn section(label: &'static str, body: impl IntoElement) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            text(label)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(body)
}

/// Equal-width grid cell so buttons stretch to fill their column.
fn cell(child: impl IntoElement) -> impl IntoElement {
    view()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .child(child)
}

fn render_symbol_row(
    workspace: WorkspaceState,
    form: FilterFormState,
    symbol_err: Memo<Option<String>>,
) -> impl IntoElement {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .w_full()
        .child(
            view().flex_1().min_w(px(0.0)).child(
                input()
                    .test_id("data-symbol-input")
                    .size(UiSize::Sm)
                    .value(move || Some(SharedString::from(form.symbol.get())))
                    .placeholder(Some(SharedString::from("例如 BTC-USDT")))
                    .accessibility_label(Some(SharedString::from("交易对")))
                    .invalid(move || symbol_err.get().is_some())
                    .on_change(move |val: &String| form.symbol.set(val.clone())),
            ),
        )
        .child(
            button()
                .test_id("data-load-instruments-btn")
                .variant(ButtonVariant::Outline)
                .size(UiSize::Sm)
                .loading(move || form.loading_instruments.get())
                .disabled(move || form.loading_instruments.get())
                .accessibility_label(Some(SharedString::from("加载在线标的列表")))
                .on_press(move |_e: &UiPressEvent| form.load_online_instruments(workspace))
                .child(text(move || {
                    if form.loading_instruments.get() {
                        "加载中"
                    } else {
                        "在线列表"
                    }
                })),
        )
}

fn render_market_type_toggle(form: FilterFormState) -> impl IntoElement {
    let t = theme();
    let seg = |market: MarketType, tid: &'static str, label: &'static str| {
        cell(
            button()
                .test_id(tid)
                .size(UiSize::Xs)
                .variant(move || {
                    if form.market_type.get() == market {
                        ButtonVariant::Default
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .selected(move || form.market_type.get() == market)
                .on_press(move |_e: &UiPressEvent| form.set_market_type(market))
                .child(label),
        )
    };
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(2.0))
        .p(px(2.0))
        .rounded(px(8.0))
        .bg(move || t.color(semantic::MUTED))
        .child(seg(MarketType::Spot, "data-market-spot", "现货 (SPOT)"))
        .child(seg(MarketType::Swap, "data-market-swap", "永续 (SWAP)"))
}

fn render_quick_pick_chips(form: FilterFormState) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(dynamic(move || {
            let online = form.online_instruments.get();
            let current_symbol = form.symbol.get();
            let chips = quick_pick_symbols(
                form.exchange.get(),
                form.market_type.get(),
                online.as_deref(),
                &current_symbol,
            );
            let active_upper = current_symbol.trim().to_ascii_uppercase();
            let mut row = view().flex().flex_row().flex_wrap().gap(px(4.0));
            if chips.is_empty() {
                row = row.child(
                    text("无匹配快捷标的（可直接输入任意有效 OKX 交易对）")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                );
            }
            for sym in chips {
                let is_selected = active_upper == sym;
                let sym_for_press = sym.clone();
                let tid = format!("data-chip-{}", sym.to_ascii_lowercase());
                row = row.child(
                    button()
                        .test_id(&tid)
                        .size(UiSize::Xs)
                        .variant(if is_selected {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .selected(is_selected)
                        .on_press(move |_e: &UiPressEvent| form.symbol.set(sym_for_press.clone()))
                        .child(sym),
                );
            }
            row.into_element()
        }))
        .child(dynamic(move || match form.instruments_status.get() {
            Some(Ok(count)) => view()
                .test_id("data-instruments-status")
                .child(
                    text(format!("已加载 {count} 个在线可交易标的"))
                        .text_xs()
                        .text_color(move || t.color(semantic::SUCCESS)),
                )
                .into_element(),
            Some(Err(err)) => view()
                .test_id("data-instruments-error")
                .child(
                    text(format!("在线列表加载失败（仍可使用内置常用标的）：{err}"))
                        .text_xs()
                        .text_color(move || t.color(semantic::DESTRUCTIVE)),
                )
                .into_element(),
            None => view().into_element(),
        }))
}

fn grid_button<T: Copy + PartialEq + 'static>(
    current: Signal<T>,
    value: T,
    tid: &'static str,
    label: &'static str,
) -> impl IntoElement {
    cell(
        button()
            .test_id(tid)
            .size(UiSize::Xs)
            .variant(move || {
                if current.get() == value {
                    ButtonVariant::Default
                } else {
                    ButtonVariant::Outline
                }
            })
            .selected(move || current.get() == value)
            .on_press(move |_e: &UiPressEvent| current.set(value))
            .child(label),
    )
}

fn render_timeframe_grid(form: FilterFormState) -> impl IntoElement {
    let mut grid = view().flex().flex_col().gap(px(4.0));
    for chunk in Timeframe::ALL.chunks(4) {
        let mut row = view().flex().flex_row().gap(px(4.0));
        for &tf in chunk {
            row = row.child(grid_button(
                form.timeframe,
                tf,
                timeframe_test_id(tf),
                tf.display_label(),
            ));
        }
        grid = grid.child(row);
    }
    grid
}

fn render_date_range_grid(form: FilterFormState) -> impl IntoElement {
    let mut grid = view().flex().flex_col().gap(px(4.0));
    for chunk in DateRangeKind::ALL.chunks(2) {
        let mut row = view().flex().flex_row().gap(px(4.0));
        for &kind in chunk {
            row = row.child(grid_button(
                form.range_kind,
                kind,
                kind.test_id(),
                kind.label(),
            ));
        }
        grid = grid.child(row);
    }
    grid
}

fn render_custom_date_inputs(
    form: FilterFormState,
    custom_date_err: Memo<Option<String>>,
) -> impl IntoElement {
    let t = theme();
    let date_field = |label: &'static str, tid: &'static str, value: Signal<String>| {
        view()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                text(label)
                    .text_xs()
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
            )
            .child(
                input()
                    .test_id(tid)
                    .size(UiSize::Sm)
                    .value(move || Some(SharedString::from(value.get())))
                    .placeholder(Some(SharedString::from("YYYY-MM-DD")))
                    .accessibility_label(Some(SharedString::from(label)))
                    .invalid(move || custom_date_err.get().is_some())
                    .on_change(move |val: &String| value.set(val.clone())),
            )
    };
    view()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .p(px(10.0))
        .rounded(px(8.0))
        .bg(move || t.color(semantic::MUTED))
        .child(date_field(
            "开始日期",
            "data-start-date-input",
            form.custom_start,
        ))
        .child(date_field(
            "结束日期",
            "data-end-date-input",
            form.custom_end,
        ))
        .child(
            text("按 UTC 00:00 计算（[开始日期, 结束日期)）")
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(when(
            move || custom_date_err.get().is_some(),
            move || {
                view().test_id("data-date-range-error").child(
                    text(move || custom_date_err.get().unwrap_or_default())
                        .text_xs()
                        .text_color(move || t.color(semantic::DESTRUCTIVE)),
                )
            },
        ))
}
