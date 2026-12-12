//! Chart page top toolbar (symbol selector, timeframe switcher, zoom/reset controls),
//! missing-timeframe inline banner, OHLCV live readout strip, and empty state.

use delta_app::market_data::{
    ChartDrawing, DatasetKey, DatasetSummary, ExchangeId, MarketType, Timeframe,
};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use nsh_longbridge::{
    badge, button, select, separator,
    theme::{semantic, theme},
    tooltip, BadgeVariant, ButtonVariant, IconName, PressEvent as LbPressEvent, SelectItem,
    SelectValue, Size as UiSize,
};

use crate::chart_page::drawings::{DrawingAnchor, DrawingTool};
use crate::chart_page::indicators::{
    format_indicator_price, format_macd_value, format_optional_volume, format_rsi_value,
    IndicatorPalette, IndicatorReadout,
};
use crate::chart_page::renderer::{hex_to_hsla, KlineRenderTheme};
use crate::icons::{
    icon_candlestick, icon_cursor, icon_hline, icon_panel_left, icon_refresh, icon_ruler,
    icon_settings, icon_trash, icon_trendline, icon_undo,
};
use crate::settings::{ActivePage, RightSidebarTool, SubIndicator};
use crate::state::{
    format_price, format_utc_timestamp, format_volume, ChartReadoutSnapshot, WorkspaceState,
};

/// Concise Chinese timeframe label matching desktop candlestick quick-switchers.
pub const fn timeframe_zh_label(tf: Timeframe) -> &'static str {
    match tf {
        Timeframe::M1 => "1分",
        Timeframe::M5 => "5分",
        Timeframe::M15 => "15分",
        Timeframe::M30 => "30分",
        Timeframe::H1 => "1时",
        Timeframe::H4 => "4时",
        Timeframe::D1 => "1日",
        Timeframe::W1 => "1周",
    }
}

/// Concise Chinese market type label.
pub const fn market_type_zh_label(mt: MarketType) -> &'static str {
    match mt {
        MarketType::Spot => "现货",
        MarketType::Swap => "永续",
    }
}

/// Stable composite selector value identifying a unique downloaded `(exchange, market, symbol)`.
pub fn symbol_group_key(exchange: ExchangeId, market_type: MarketType, symbol: &str) -> String {
    format!("{}:{}:{symbol}", exchange.as_str(), market_type.as_str())
}

/// Parse a selector value built by [`symbol_group_key`].
pub fn parse_symbol_group_key(raw: &str) -> Option<(ExchangeId, MarketType, String)> {
    let mut parts = raw.splitn(3, ':');
    let exchange = ExchangeId::parse(parts.next()?)?;
    let market_type = MarketType::parse(parts.next()?)?;
    let symbol = parts.next()?.trim();
    if symbol.is_empty() {
        return None;
    }
    Some((exchange, market_type, symbol.to_string()))
}

/// Build deduplicated symbol options for the toolbar selector, grouped by exchange.
pub fn build_symbol_items(datasets: &[DatasetSummary]) -> Vec<SelectItem> {
    let mut seen = Vec::<String>::new();
    let mut items = Vec::new();
    for ds in datasets {
        let value = symbol_group_key(ds.key.exchange, ds.key.market_type, &ds.key.symbol);
        if seen.contains(&value) {
            continue;
        }
        seen.push(value.clone());
        let title = format!(
            "{} · {}",
            ds.key.symbol,
            market_type_zh_label(ds.key.market_type)
        );
        items.push(SelectItem::new(value, title).group(ds.key.exchange.display_name()));
    }
    items
}

/// Pick the best downloaded [`DatasetKey`] when switching to a target symbol:
/// prefers `preferred_tf` if already downloaded for that symbol, else its first downloaded timeframe.
pub fn resolve_symbol_switch(
    datasets: &[DatasetSummary],
    exchange: ExchangeId,
    market_type: MarketType,
    symbol: &str,
    preferred_tf: Option<Timeframe>,
) -> Option<DatasetKey> {
    if let Some(tf) = preferred_tf {
        if let Some(exact) = datasets.iter().find(|ds| {
            ds.key.exchange == exchange
                && ds.key.market_type == market_type
                && ds.key.symbol == symbol
                && ds.key.timeframe == tf
        }) {
            return Some(exact.key.clone());
        }
    }
    datasets
        .iter()
        .find(|ds| {
            ds.key.exchange == exchange
                && ds.key.market_type == market_type
                && ds.key.symbol == symbol
        })
        .map(|ds| ds.key.clone())
}

/// Return whether the given `timeframe` is downloaded locally for the active symbol.
pub fn has_downloaded_timeframe(
    datasets: &[DatasetSummary],
    active: &DatasetKey,
    tf: Timeframe,
) -> Option<DatasetKey> {
    datasets
        .iter()
        .find(|ds| {
            ds.key.exchange == active.exchange
                && ds.key.market_type == active.market_type
                && ds.key.symbol == active.symbol
                && ds.key.timeframe == tf
        })
        .map(|ds| ds.key.clone())
}

/// Top compact toolbar (`min_h(40px)` with responsive wrapping): watchlist toggle, symbol
/// selector, timeframe quick switcher, zoom/reset controls, incremental update, and quick jump
/// to the Data page.
pub fn chart_toolbar(
    state: WorkspaceState,
    missing_tf_notice: Signal<Option<Timeframe>>,
    on_zoom_in: impl Fn() + 'static,
    on_zoom_out: impl Fn() + 'static,
    on_reset_view: impl Fn() + 'static,
    on_incremental_update: impl Fn() + 'static,
) -> impl IntoElement {
    let t = theme();

    let watchlist_toggle = button()
        .test_id("chart-toggle-watchlist")
        .variant(move || {
            if state.chart_display.get().show_watchlist {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            }
        })
        .size(UiSize::Xs)
        .icon_only(true)
        .selected(move || state.chart_display.get().show_watchlist)
        .accessibility_label("显示/隐藏本地标的列表")
        .tooltip(tooltip().placement(Placement::Bottom).child("本地标的列表"))
        .on_press(move |_: &LbPressEvent| {
            state.update_chart_display(|p| p.show_watchlist = !p.show_watchlist);
        })
        .child(icon_panel_left(14.0));

    let symbol_selector = select()
        .trigger_test_id("chart-symbol-select")
        .size(UiSize::Sm)
        .placeholder("选择标的")
        .items(move || build_symbol_items(&state.datasets.get()))
        .value(move || -> SelectValue {
            state
                .selected_dataset
                .get()
                .map(|k| SharedString::from(symbol_group_key(k.exchange, k.market_type, &k.symbol)))
                .into()
        })
        .disabled(move || state.datasets.get().is_empty())
        .on_change(move |selected: &Option<SharedString>| {
            let Some(raw) = selected.as_deref() else {
                return;
            };
            let Some((exchange, market_type, symbol)) = parse_symbol_group_key(raw) else {
                return;
            };
            let preferred_tf = state.selected_dataset.get_untracked().map(|k| k.timeframe);
            let datasets = state.datasets.get_untracked();
            if let Some(next_key) =
                resolve_symbol_switch(&datasets, exchange, market_type, &symbol, preferred_tf)
            {
                state.selected_dataset.set(Some(next_key));
                missing_tf_notice.set(None);
            }
        });

    let mut tf_row = view()
        .test_id("chart-timeframe-switcher")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .min_w(px(0.0))
        .gap(px(2.0));

    for tf in Timeframe::ALL {
        let tf_test_id = format!("chart-tf-{}", tf.as_str());
        let btn = button()
            .test_id(&tf_test_id)
            .size(UiSize::Xs)
            .variant(move || {
                let is_active = state
                    .selected_dataset
                    .get()
                    .is_some_and(|k| k.timeframe == tf);
                if is_active {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                }
            })
            .selected(move || {
                state
                    .selected_dataset
                    .get()
                    .is_some_and(|k| k.timeframe == tf)
            })
            .on_press(move |_: &LbPressEvent| {
                let Some(active) = state.selected_dataset.get_untracked() else {
                    missing_tf_notice.set(Some(tf));
                    return;
                };
                if active.timeframe == tf {
                    missing_tf_notice.set(None);
                    return;
                }
                let datasets = state.datasets.get_untracked();
                if let Some(target) = has_downloaded_timeframe(&datasets, &active, tf) {
                    state.selected_dataset.set(Some(target));
                    missing_tf_notice.set(None);
                } else {
                    missing_tf_notice.set(Some(tf));
                }
            })
            .child(
                text(timeframe_zh_label(tf))
                    .text_xs()
                    .text_color(move || {
                        let sel = state.selected_dataset.get();
                        let datasets = state.datasets.get();
                        match sel {
                            Some(ref active) if active.timeframe == tf => {
                                t.color(semantic::FOREGROUND)
                            }
                            Some(ref active)
                                if has_downloaded_timeframe(&datasets, active, tf).is_some() =>
                            {
                                t.color(semantic::FOREGROUND)
                            }
                            _ => t.color(semantic::MUTED_FOREGROUND),
                        }
                    })
                    .opacity(move || {
                        let sel = state.selected_dataset.get();
                        let datasets = state.datasets.get();
                        match sel {
                            Some(ref active)
                                if active.timeframe == tf
                                    || has_downloaded_timeframe(&datasets, active, tf)
                                        .is_some() =>
                            {
                                1.0_f32
                            }
                            _ => 0.48_f32,
                        }
                    }),
            );
        tf_row = tf_row.child(btn);
    }

    let zoom_in_btn = button()
        .test_id("chart-zoom-in")
        .variant(ButtonVariant::Ghost)
        .size(UiSize::Xs)
        .icon_only(true)
        .icon(Some(IconName::Plus))
        .accessibility_label("放大")
        .tooltip(tooltip().placement(Placement::Bottom).child("放大 (+)"))
        .on_press(move |_: &LbPressEvent| on_zoom_in());

    let zoom_out_btn = button()
        .test_id("chart-zoom-out")
        .variant(ButtonVariant::Ghost)
        .size(UiSize::Xs)
        .icon_only(true)
        .icon(Some(IconName::Minus))
        .accessibility_label("缩小")
        .tooltip(tooltip().placement(Placement::Bottom).child("缩小 (-)"))
        .on_press(move |_: &LbPressEvent| on_zoom_out());

    let reset_btn = button()
        .test_id("chart-reset-view")
        .variant(ButtonVariant::Ghost)
        .size(UiSize::Xs)
        .tooltip(tooltip().placement(Placement::Bottom).child("重置视图 (0)"))
        .on_press(move |_: &LbPressEvent| on_reset_view())
        .child("重置");

    let incremental_btn = button()
        .test_id("chart-incremental-update")
        .variant(ButtonVariant::Ghost)
        .size(UiSize::Xs)
        .icon_only(true)
        .disabled(move || state.is_downloading.get() || state.selected_dataset.get().is_none())
        .accessibility_label("增量更新")
        .tooltip(
            tooltip()
                .placement(Placement::Bottom)
                .child("增量更新至最新 K 线"),
        )
        .on_press(move |_: &LbPressEvent| on_incremental_update())
        .child(icon_refresh(13.0));

    let goto_data_btn = button()
        .test_id("chart-goto-data")
        .variant(ButtonVariant::Outline)
        .size(UiSize::Xs)
        .on_press(move |_: &LbPressEvent| state.select_page(ActivePage::Data))
        .child("数据管理");

    view()
        .test_id("chart-toolbar")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .flex_shrink_0()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(40.0))
        .px_3()
        .py_1()
        .gap(px(8.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(6.0))
                .min_w(px(0.0))
                .child(watchlist_toggle)
                .child(view().w(px(140.0)).flex_shrink_0().child(symbol_selector))
                .child(
                    view()
                        .h(px(16.0))
                        .flex_shrink_0()
                        .child(separator().orientation(Axis::Vertical)),
                )
                .child(tf_row),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .flex_shrink_0()
                .gap(px(4.0))
                .child(zoom_in_btn)
                .child(zoom_out_btn)
                .child(reset_btn)
                .child(incremental_btn)
                .child(
                    view()
                        .h(px(16.0))
                        .mx_1()
                        .child(separator().orientation(Axis::Vertical)),
                )
                .child(goto_data_btn),
        )
}

/// Gentle inline notice displayed when the user clicks an un-downloaded timeframe.
pub fn chart_missing_timeframe_banner(
    state: WorkspaceState,
    missing_tf_notice: Signal<Option<Timeframe>>,
) -> impl IntoElement {
    let t = theme();
    when(
        move || missing_tf_notice.get().is_some(),
        move || {
            let notice_text = move || {
                let tf_label = missing_tf_notice
                    .get()
                    .map(timeframe_zh_label)
                    .unwrap_or("-");
                let sym = state
                    .selected_dataset
                    .get()
                    .map(|k| format!("{} {}", k.symbol, market_type_zh_label(k.market_type)))
                    .unwrap_or_else(|| "当前标的".to_string());
                format!("{sym} 尚未下载 {tf_label} 周期本地 K 线数据。")
            };

            view()
                .test_id("chart-missing-tf-notice")
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_shrink_0()
                .w_full()
                .px_3()
                .py_1()
                .gap(px(8.0))
                .bg(move || t.color(semantic::MUTED))
                .border_b(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(notice_text)
                                .text_xs()
                                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                        )
                        .child(
                            button()
                                .test_id("chart-missing-tf-goto-data")
                                .variant(ButtonVariant::Outline)
                                .size(UiSize::Xs)
                                .on_press(move |_: &LbPressEvent| {
                                    missing_tf_notice.set(None);
                                    state.select_page(ActivePage::Data);
                                })
                                .child("去数据页下载"),
                        ),
                )
                .child(
                    button()
                        .test_id("chart-missing-tf-dismiss")
                        .variant(ButtonVariant::Ghost)
                        .size(UiSize::Xs)
                        .icon_only(true)
                        .icon(Some(IconName::X))
                        .accessibility_label("关闭提示")
                        .on_press(move |_: &LbPressEvent| missing_tf_notice.set(None)),
                )
        },
    )
}

/// Live OHLCV readout strip displaying the hovered (or latest) candle metrics colored
/// with the active [`CandleColorScheme`].
pub fn chart_ohlcv_bar(state: WorkspaceState) -> impl IntoElement {
    let t = theme();

    let metric_color = move |snap: &ChartReadoutSnapshot| {
        let scheme = state.chart_display.get().candle_colors;
        let (up, down) = KlineRenderTheme::candle_colors(scheme);
        if snap.close >= snap.open {
            up
        } else {
            down
        }
    };

    view()
        .test_id("chart-ohlcv-bar")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .flex_shrink_0()
        .w_full()
        .min_h(px(30.0))
        .px_3()
        .py_1()
        .gap(px(10.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(dynamic(move || match state.chart_readout.get() {
            Some(snap) => {
                let accent = metric_color(&snap);
                let title = format!(
                    "{} {}",
                    snap.key.symbol,
                    market_type_zh_label(snap.key.market_type)
                );
                let ts_str = format_utc_timestamp(snap.time_ms);
                let open_str = format_price(snap.open);
                let high_str = format_price(snap.high);
                let low_str = format_price(snap.low);
                let close_str = format_price(snap.close);
                let change_str = format!("{:+.2}%", snap.change_pct);
                let amp_str = format!("{:.2}%", snap.amplitude_pct);
                let vol_str = format_volume(snap.volume);

                view()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(
                        text(title)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || t.color(semantic::FOREGROUND)),
                    )
                    .child(
                        badge()
                            .variant(BadgeVariant::Outline)
                            .child(if snap.is_hovered { "悬停" } else { "最新" }),
                    )
                    .child(
                        text(ts_str)
                            .text_xs()
                            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                    )
                    .child(ohlcv_pair("开", open_str, accent))
                    .child(ohlcv_pair("高", high_str, accent))
                    .child(ohlcv_pair("低", low_str, accent))
                    .child(ohlcv_pair("收", close_str, accent))
                    .child(ohlcv_pair("涨幅", change_str, accent))
                    .child(ohlcv_pair(
                        "振幅",
                        amp_str,
                        color(t.color(semantic::FOREGROUND)),
                    ))
                    .child(ohlcv_pair(
                        "量",
                        vol_str,
                        color(t.color(semantic::FOREGROUND)),
                    ))
                    .into_element()
            }
            None => text("未加载 K 线行情")
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND))
                .into_element(),
        }))
}

fn ohlcv_pair(label: &'static str, value: String, value_color: Hsla) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(3.0))
        .child(
            text(label)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            text(value)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(value_color),
        )
}

/// Serene centered empty state shown when no local dataset is downloaded or candle list is empty.
pub fn chart_empty_state(
    state: WorkspaceState,
    error_msg: Signal<Option<String>>,
) -> impl IntoElement {
    let t = theme();
    view()
        .test_id("chart-empty-state")
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .p_6()
        .bg(move || t.color(semantic::BACKGROUND))
        .child(
            view()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.0))
                .max_w(px(380.0))
                .p_6()
                .rounded(px(12.0))
                .bg(move || t.color(semantic::CARD))
                .border(px(1.0))
                .border_color(move || t.color(semantic::BORDER))
                .child(
                    view()
                        .w(px(56.0))
                        .h(px(56.0))
                        .rounded(px(28.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(move || t.color(semantic::MUTED))
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND))
                        .child(icon_candlestick(28.0)),
                )
                .child(
                    text("暂无本地 K 线数据")
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || t.color(semantic::CARD_FOREGROUND)),
                )
                .child(
                    text(move || {
                        error_msg.get().unwrap_or_else(|| {
                            "当前未加载可展示的本地 K 线数据集。前往数据页面下载 OKX 历史 K 线后，即可在此交互浏览。".to_string()
                        })
                    })
                    .text_sm()
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                )
                .child(
                    button()
                        .test_id("chart-empty-goto-data")
                        .variant(ButtonVariant::Default)
                        .size(UiSize::Md)
                        .on_press(move |_: &LbPressEvent| state.select_page(ActivePage::Data))
                        .child("前往数据页面下载 K 线"),
                ),
        )
}

/// Apply a sub-pane indicator selection while keeping the legacy `show_volume` flag in sync.
pub fn apply_sub_indicator(prefs: &mut crate::settings::ChartDisplayPrefs, sub: SubIndicator) {
    prefs.sub_indicator = sub;
    prefs.show_volume = sub == SubIndicator::Volume;
}

/// Selector-safe `test_id` for a sub-pane indicator tab.
pub const fn sub_indicator_test_id(sub: SubIndicator) -> &'static str {
    match sub {
        SubIndicator::Volume => "chart-sub-volume",
        SubIndicator::Macd => "chart-sub-macd",
        SubIndicator::Rsi => "chart-sub-rsi",
        SubIndicator::None => "chart-sub-none",
    }
}

/// Short placement hint for the active drawing tool and pending anchor state.
pub fn drawing_hint(tool: DrawingTool, has_pending: bool) -> &'static str {
    match (tool, has_pending) {
        (DrawingTool::Cursor, _) => "",
        (DrawingTool::HorizontalLine, _) => "点击画布放置水平线 · Esc 退出",
        (DrawingTool::TrendLine, false) => "点击起点 · Esc 退出",
        (DrawingTool::TrendLine, true) => "点击终点完成趋势线 · Esc 取消",
        (DrawingTool::MeasureRange, false) => "点击测量起点 · Esc 退出",
        (DrawingTool::MeasureRange, true) => "点击测量终点 · Esc 取消",
    }
}

fn overlay_pill(
    state: WorkspaceState,
    test_id: &'static str,
    label: &'static str,
    is_on: fn(&crate::settings::ChartDisplayPrefs) -> bool,
    toggle: fn(&mut crate::settings::ChartDisplayPrefs),
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .size(UiSize::Xs)
        .variant(move || {
            if is_on(&state.chart_display.get()) {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            }
        })
        .selected(move || is_on(&state.chart_display.get()))
        .on_press(move |_: &LbPressEvent| state.update_chart_display(toggle))
        .child(text(label).text_xs())
}

fn drawing_tool_icon(tool: DrawingTool) -> AnyElement {
    match tool {
        DrawingTool::Cursor => icon_cursor(13.0).into_element(),
        DrawingTool::HorizontalLine => icon_hline(13.0).into_element(),
        DrawingTool::TrendLine => icon_trendline(13.0).into_element(),
        DrawingTool::MeasureRange => icon_ruler(13.0).into_element(),
    }
}

/// Secondary tools row: overlay indicator pills (`MA` / `EMA` / `BOLL`) and the compact drawing
/// toolbar (cursor, horizontal line, trendline, measure ruler, undo, clear, count badge).
pub fn chart_tools_row(
    state: WorkspaceState,
    active_tool: Signal<DrawingTool>,
    pending_anchor: Signal<Option<DrawingAnchor>>,
    drawings: Signal<Vec<ChartDrawing>>,
    on_undo: impl Fn() + 'static,
    on_clear: impl Fn() + 'static,
) -> impl IntoElement {
    let t = theme();

    let pills = view()
        .test_id("chart-indicator-pills")
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink_0()
        .gap(px(2.0))
        .child(
            view()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND))
                .mr_1()
                .child(crate::icons::icon_indicator(13.0)),
        )
        .child(overlay_pill(
            state,
            "chart-toggle-ma",
            "MA",
            |p| p.show_ma,
            |p| p.show_ma = !p.show_ma,
        ))
        .child(overlay_pill(
            state,
            "chart-toggle-ema",
            "EMA",
            |p| p.show_ema,
            |p| p.show_ema = !p.show_ema,
        ))
        .child(overlay_pill(
            state,
            "chart-toggle-boll",
            "BOLL",
            |p| p.show_boll,
            |p| p.show_boll = !p.show_boll,
        ))
        .child(
            button()
                .test_id("chart-open-indicator-settings")
                .variant(ButtonVariant::Ghost)
                .size(UiSize::Xs)
                .icon_only(true)
                .accessibility_label("指标参数设置")
                .tooltip(
                    tooltip()
                        .placement(Placement::Bottom)
                        .child("指标参数、颜色与线宽"),
                )
                .on_press(move |_: &LbPressEvent| {
                    let already_open = state.right_sidebar_open.get_untracked()
                        && state.right_sidebar_tool.get_untracked()
                            == RightSidebarTool::ChartDisplay;
                    if !already_open {
                        state.toggle_right_tool(RightSidebarTool::ChartDisplay);
                    }
                })
                .child(icon_settings(12.0)),
        );

    let mut tools = view()
        .test_id("chart-drawing-toolbar")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .min_w(px(0.0))
        .gap(px(2.0));
    for tool in DrawingTool::ALL {
        tools = tools.child(
            button()
                .test_id(tool.test_id())
                .size(UiSize::Xs)
                .icon_only(true)
                .variant(move || {
                    if active_tool.get() == tool {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .selected(move || active_tool.get() == tool)
                .accessibility_label(tool.label())
                .tooltip(tooltip().placement(Placement::Bottom).child(tool.tooltip()))
                .on_press(move |_: &LbPressEvent| {
                    pending_anchor.set(None);
                    active_tool.set(tool);
                })
                .child(drawing_tool_icon(tool)),
        );
    }
    tools = tools
        .child(
            view()
                .h(px(14.0))
                .mx_1()
                .child(separator().orientation(Axis::Vertical)),
        )
        .child(
            button()
                .test_id("chart-draw-undo")
                .variant(ButtonVariant::Ghost)
                .size(UiSize::Xs)
                .icon_only(true)
                .disabled(move || {
                    pending_anchor.get().is_none() && drawings.with(|list| list.is_empty())
                })
                .accessibility_label("撤销画线")
                .tooltip(
                    tooltip()
                        .placement(Placement::Bottom)
                        .child("撤销上一条画线"),
                )
                .on_press(move |_: &LbPressEvent| on_undo())
                .child(icon_undo(13.0)),
        )
        .child(
            button()
                .test_id("chart-draw-clear")
                .variant(ButtonVariant::Ghost)
                .size(UiSize::Xs)
                .icon_only(true)
                .disabled(move || {
                    pending_anchor.get().is_none() && drawings.with(|list| list.is_empty())
                })
                .accessibility_label("清空画线")
                .tooltip(
                    tooltip()
                        .placement(Placement::Bottom)
                        .child("清空当前标的全部画线"),
                )
                .on_press(move |_: &LbPressEvent| on_clear())
                .child(icon_trash(13.0)),
        )
        .child(
            badge()
                .test_id("chart-drawing-count")
                .variant(BadgeVariant::Outline)
                .child(text(move || {
                    format!("画线 {}", drawings.with(|list| list.len()))
                })),
        );

    view()
        .test_id("chart-tools-row")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .flex_shrink_0()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(32.0))
        .px_3()
        .py_1()
        .gap(px(6.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .border_b(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(pills)
        .child(
            view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .min_w(px(0.0))
                .gap(px(6.0))
                .child(
                    text(move || drawing_hint(active_tool.get(), pending_anchor.get().is_some()))
                        .test_id("chart-drawing-hint")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                )
                .child(tools),
        )
}

fn readout_item(label: String, value_color: Hsla) -> AnyElement {
    text(label)
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(value_color)
        .into_element()
}

/// Build the ordered `(text, color)` entries of the live indicator readout line.
pub fn indicator_readout_entries(
    prefs: &crate::settings::ChartDisplayPrefs,
    readout: &IndicatorReadout,
    palette: &IndicatorPalette,
) -> Vec<(String, Hsla)> {
    let mut entries = Vec::new();
    let cfg = &prefs.indicators;
    let fallback = palette.rsi_guide;
    if prefs.show_ma {
        for line in &readout.ma {
            entries.push((
                format!("{} {}", line.label, format_indicator_price(line.value)),
                hex_to_hsla(&line.color, fallback),
            ));
        }
    }
    if prefs.show_ema {
        for line in &readout.ema {
            entries.push((
                format!("{} {}", line.label, format_indicator_price(line.value)),
                hex_to_hsla(&line.color, fallback),
            ));
        }
    }
    if prefs.show_boll {
        entries.push((
            format!(
                "BOLL({},{:.1}) 上 {} 中 {} 下 {}",
                cfg.boll.clamped_period(),
                cfg.boll.std_dev(),
                format_indicator_price(readout.boll_upper),
                format_indicator_price(readout.boll_mid),
                format_indicator_price(readout.boll_lower)
            ),
            hex_to_hsla(&cfg.boll.middle.color, fallback),
        ));
    }
    match prefs.effective_sub_indicator() {
        SubIndicator::Volume => entries.push((
            format!("VOL {}", format_optional_volume(readout.volume)),
            palette.rsi_guide,
        )),
        SubIndicator::Macd => {
            entries.push((
                format!("DIF {}", format_macd_value(readout.macd_dif)),
                hex_to_hsla(&cfg.macd.dif.color, fallback),
            ));
            entries.push((
                format!("DEA {}", format_macd_value(readout.macd_dea)),
                hex_to_hsla(&cfg.macd.dea.color, fallback),
            ));
            entries.push((
                format!("MACD柱 {}", format_macd_value(readout.macd_hist)),
                hex_to_hsla(&cfg.macd.hist.color, fallback),
            ));
        }
        SubIndicator::Rsi => entries.push((
            format!(
                "RSI{} {}",
                cfg.rsi.clamped_period(),
                format_rsi_value(readout.rsi)
            ),
            hex_to_hsla(&cfg.rsi.line.color, fallback),
        )),
        SubIndicator::None => {}
    }
    entries
}

/// Live indicator readout line showing hovered (or latest) MA / EMA / BOLL and active sub-pane
/// values, colored to match the canvas overlay palette.
pub fn chart_indicator_readout(
    state: WorkspaceState,
    readout: Signal<Option<IndicatorReadout>>,
) -> impl IntoElement {
    let t = theme();
    view()
        .test_id("chart-indicator-readout")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .flex_shrink_0()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(22.0))
        .px_3()
        .gap(px(10.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .child(dynamic(move || {
            let prefs = state.chart_display.get();
            let is_dark = color(t.color(semantic::BACKGROUND)).l < 0.5;
            let palette = IndicatorPalette::for_mode(is_dark);
            let Some(values) = readout.get() else {
                return view().into_element();
            };
            let entries = indicator_readout_entries(&prefs, &values, &palette);
            if entries.is_empty() {
                return text("未启用技术指标")
                    .text_xs()
                    .text_color(move || t.color(semantic::MUTED_FOREGROUND))
                    .into_element();
            }
            view()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(10.0))
                .children(
                    entries
                        .into_iter()
                        .map(|(label, value_color)| readout_item(label, value_color)),
                )
                .into_element()
        }))
}

/// Bottom sub-pane indicator tabs strip (`成交量` / `MACD` / `RSI` / `隐藏`).
pub fn chart_sub_indicator_bar(state: WorkspaceState) -> impl IntoElement {
    let t = theme();
    let mut tabs = view()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .min_w(px(0.0))
        .gap(px(2.0));
    for sub in SubIndicator::ALL {
        tabs = tabs.child(
            button()
                .test_id(sub_indicator_test_id(sub))
                .size(UiSize::Xs)
                .variant(move || {
                    if state.chart_display.get().effective_sub_indicator() == sub {
                        ButtonVariant::Secondary
                    } else {
                        ButtonVariant::Ghost
                    }
                })
                .selected(move || state.chart_display.get().effective_sub_indicator() == sub)
                .on_press(move |_: &LbPressEvent| {
                    state.update_chart_display(|p| apply_sub_indicator(p, sub));
                })
                .child(text(sub.label()).text_xs()),
        );
    }

    view()
        .test_id("chart-sub-indicator-bar")
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .flex_shrink_0()
        .w_full()
        .min_w(px(0.0))
        .min_h(px(30.0))
        .px_3()
        .gap(px(8.0))
        .bg(move || t.color(semantic::BACKGROUND))
        .border_t(px(1.0))
        .border_color(move || t.color(semantic::BORDER))
        .child(
            text("副图")
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(tabs)
}

/// Subtle inline status for the incremental update action (`Ok` info or `Err` failure).
pub fn chart_update_status_banner(
    status: Signal<Option<Result<String, String>>>,
) -> impl IntoElement {
    let t = theme();
    when(
        move || status.get().is_some(),
        move || {
            view()
                .test_id("chart-update-status")
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_shrink_0()
                .w_full()
                .px_3()
                .py_1()
                .gap(px(8.0))
                .bg(move || t.color(semantic::MUTED))
                .border_b(px(1.0))
                .border_color(move || match status.get() {
                    Some(Err(_)) => t.color(semantic::DESTRUCTIVE),
                    _ => t.color(semantic::BORDER),
                })
                .child(
                    text(move || match status.get() {
                        Some(Ok(msg)) | Some(Err(msg)) => msg,
                        None => String::new(),
                    })
                    .text_xs()
                    .text_color(move || match status.get() {
                        Some(Err(_)) => t.color(semantic::DESTRUCTIVE),
                        _ => t.color(semantic::MUTED_FOREGROUND),
                    }),
                )
                .child(
                    button()
                        .test_id("chart-update-status-dismiss")
                        .variant(ButtonVariant::Ghost)
                        .size(UiSize::Xs)
                        .icon_only(true)
                        .icon(Some(IconName::X))
                        .accessibility_label("关闭提示")
                        .on_press(move |_: &LbPressEvent| status.set(None)),
                )
        },
    )
}
