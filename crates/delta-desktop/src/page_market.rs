//! Market page rendering (`nav.market`): watchlist sidebar, elevated quote header, clean chart
//! toolbar with 1-click indicator toggles, interactive K-line viewport canvas, and markers.

use std::sync::Arc;

use delta_app::{to_canonical_text, AdjustmentKind};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    v_flex, ActiveTheme as _, Icon, IconName, Sizable as _, StyledExt as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::components::{filter_pill, status_pill, KlineChartView};
use crate::controller::UiAction;
use crate::i18n::I18nCatalog;
use crate::theme::{self, Chrome};
use crate::ui_forms::date;
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

#[derive(Clone, Copy)]
enum QuickIndicatorToggle {
    Sma,
    Ema,
    Macd,
    Rsi,
}

impl CenterWorkspacePanel {
    pub(crate) fn render_market(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let conv = state.layout.color_convention;
        let chart_element = state.kline_slice.as_ref().map(|slice| {
            KlineChartView::new("kline-main-chart", Arc::clone(slice), conv)
                .with_crosshair(state.kline_viewport.crosshair_index)
                .with_crosshair_price(state.kline_viewport.crosshair_price)
                .with_dataset_versions(
                    state.pinned_chart_version,
                    Some(state.latest_dataset_version),
                )
                .render_chart_with_bounds(Arc::clone(&self.plot_bounds), cx)
                .track_focus(&self.focus_handle)
                .on_mouse_move(cx.listener(
                    |panel, event: &gpui_kit::MouseMoveEvent, window, cx| {
                        if event.dragging() {
                            if let (Some((start, mut viewport)), Some(bounds)) = (
                                panel.chart_drag.clone(),
                                *crate::lock_or_recover(&panel.plot_bounds),
                            ) {
                                if bounds.size.width > px(0.) {
                                    let bars = -((event.position.x - start.x) / bounds.size.width
                                        * viewport.visible_len() as f32)
                                        .round()
                                        as isize;
                                    if bars != 0 {
                                        viewport.pan(bars);
                                        crate::lock_or_recover(&panel.state).kline_viewport =
                                            viewport.clone();
                                        panel.dispatch(
                                            Ok(UiAction::ChartViewport(viewport)),
                                            window,
                                            cx,
                                        );
                                    }
                                }
                            }
                        } else {
                            panel.chart_pointer(event.position, false, None, cx);
                        }
                    },
                ))
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|panel, event: &gpui_kit::MouseDownEvent, window, cx| {
                        panel.focus_handle.focus(window, cx);
                        panel.chart_pointer(event.position, true, Some(window), cx);
                    }),
                )
                .on_mouse_up(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|panel, _, _, _| panel.chart_drag = None),
                )
                .on_mouse_up_out(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|panel, _, _, _| panel.chart_drag = None),
                )
                .on_scroll(
                    cx.listener(|panel, event: &gpui_kit::ScrollEvent, window, cx| {
                        let Some(bounds) = *crate::lock_or_recover(&panel.plot_bounds) else {
                            return;
                        };
                        let Some((x, _)) =
                            crate::chart_canvas::pointer_ratio(event.position, bounds)
                        else {
                            return;
                        };
                        let delta = event.delta.pixel_delta(px(16.));
                        let viewport = {
                            let mut state = crate::lock_or_recover(&panel.state);
                            state.kline_viewport.zoom(
                                (-f64::from(delta.y) / 600.).exp().clamp(0.5, 2.),
                                f64::from(x),
                            );
                            state.kline_viewport.clone()
                        };
                        panel.dispatch(Ok(UiAction::ChartViewport(viewport)), window, cx);
                        cx.stop_propagation();
                    }),
                )
                .on_key_down(
                    cx.listener(|panel, event: &gpui_kit::KeyDownEvent, window, cx| {
                        let mods = &event.keystroke.modifiers;
                        if mods.control || mods.alt || mods.platform {
                            return;
                        }
                        match event.keystroke.key.as_str() {
                            "left" => panel.change_viewport(-20, 1., window, cx),
                            "right" => panel.change_viewport(20, 1., window, cx),
                            "+" | "=" => panel.change_viewport(0, 0.7, window, cx),
                            "-" => panel.change_viewport(0, 1.4, window, cx),
                            "escape" => {
                                crate::lock_or_recover(&panel.state)
                                    .kline_viewport
                                    .move_crosshair(None, None);
                                cx.notify();
                            }
                            _ => {}
                        }
                    }),
                )
        });

        let has_markers = state
            .kline_slice
            .as_ref()
            .is_some_and(|slice| !slice.markers.is_empty());

        h_flex()
            .id("market-workspace")
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .items_start()
            .bg(Chrome::canvas(cx))
            .child(self.render_market_sidebar(state, cx))
            .child(
                v_flex()
                    .id("market-main")
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .overflow_y_scroll()
                    .p_2p5()
                    .gap_2()
                    .child(self.render_quote_header(state, cx))
                    .child(
                        v_flex()
                            .id("market-chart-card")
                            .flex_none()
                            .w_full()
                            .bg(Chrome::surface(cx))
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius_lg)
                            .overflow_hidden()
                            .child(self.render_chart_toolbar(state, cx))
                            .child(if let Some(chart) = chart_element {
                                div().w_full().p_2().child(chart).into_any_element()
                            } else {
                                v_flex()
                                    .w_full()
                                    .h(px(360.))
                                    .items_center()
                                    .justify_center()
                                    .gap_2()
                                    .p_4()
                                    .child(
                                        Icon::new(IconName::Globe)
                                            .size_6()
                                            .text_color(Chrome::caption(cx)),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .text_color(cx.theme().foreground)
                                            .child(I18nCatalog::tr("market.no_bars")),
                                    )
                                    .child(
                                        div().text_xs().text_color(Chrome::caption(cx)).child(
                                            "请前往数据中心同步公开行情或载入离线示例数据。",
                                        ),
                                    )
                                    .child(
                                        Button::new("market-empty-open-data-center")
                                            .small()
                                            .primary()
                                            .label("前往数据中心 →")
                                            .on_click(cx.listener(|panel, _, window, cx| {
                                                panel.controller.update(cx, |ctl, cx| {
                                                    ctl.navigate("nav.data_center", window, cx)
                                                });
                                            })),
                                    )
                                    .into_any_element()
                            }),
                    )
                    .when(has_markers, |column| {
                        column.child(self.render_chart_markers(state, cx))
                    }),
            )
            .into_any_element()
    }

    pub(crate) fn chart_pointer(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        click: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some(bounds) = *crate::lock_or_recover(&self.plot_bounds) else {
            return;
        };
        let Some((x, y)) = crate::chart_canvas::pointer_ratio(position, bounds) else {
            return;
        };
        let mut state = crate::lock_or_recover(&self.state);
        let (index, price) = state
            .kline_slice
            .as_deref()
            .and_then(|slice| crate::chart_canvas::pointer_bar_price(position, bounds, slice))
            .map(|(i, p)| (Some(i), Some(p)))
            .unwrap_or((None, None));
        if index != state.kline_viewport.crosshair_index
            || price != state.kline_viewport.crosshair_price
        {
            state.kline_viewport.move_crosshair(index, price);
            cx.notify();
        }
        let target = click
            .then(|| {
                state.kline_slice.as_ref().and_then(|slice| {
                    slice
                        .markers
                        .iter()
                        .filter_map(|marker| {
                            let dx = (marker.x_ratio - x) * f32::from(bounds.size.width);
                            let dy = (marker.y_ratio - y) * f32::from(bounds.size.height);
                            let distance = dx.hypot(dy);
                            (distance <= 9.).then_some((distance, marker.marker.id.clone()))
                        })
                        .min_by(|left, right| left.0.total_cmp(&right.0))
                        .map(|(_, id)| id)
                })
            })
            .flatten();
        if click && target.is_none() {
            self.chart_drag = Some((position, state.kline_viewport.clone()));
        }
        drop(state);
        if let (Some(id), Some(window)) = (target, window) {
            self.dispatch(Ok(UiAction::SelectMarker(id)), window, cx);
        }
    }

    /// Left 220px Watchlist sidebar: search, results, watchlist groups, and compact add-to-watchlist footer.
    pub(crate) fn render_market_sidebar(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let blue_soft = Chrome::blue_soft(cx);
        let hover_bg = Chrome::hover(cx);
        let primary = cx.theme().primary;
        let row_border = Chrome::border_subtle(cx);
        let active = state.active_instrument.as_str();

        let row = |id: SharedString,
                   symbol: String,
                   detail: String,
                   selected: bool,
                   cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .relative()
                .w_full()
                .px_3()
                .py_2()
                .gap_2()
                .items_center()
                .cursor_pointer()
                .border_b_1()
                .border_color(row_border)
                .when(selected, |row| row.bg(blue_soft))
                .hover(move |row| row.bg(if selected { blue_soft } else { hover_bg }))
                .when(selected, |row| {
                    row.child(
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
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_0p5()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_sm()
                                .font_weight(if selected {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::MEDIUM
                                })
                                .text_color(if selected {
                                    primary
                                } else {
                                    cx.theme().foreground
                                })
                                .truncate()
                                .child(symbol),
                        )
                        .when(!detail.is_empty(), |col| {
                            col.child(div().text_xs().text_color(caption).truncate().child(detail))
                        }),
                )
        };

        let mut groups: Vec<(String, Vec<String>)> = state
            .watchlist_groups
            .iter()
            .map(|group| (group.name.clone(), group.instruments.clone()))
            .collect();
        if groups.is_empty() && !active.is_empty() {
            groups.push((
                I18nCatalog::tr("market.current").to_string(),
                vec![active.to_string()],
            ));
        }
        let total_symbols: usize = groups.iter().map(|group| group.1.len()).sum();

        v_flex()
            .id("market-controls")
            .w(px(220.))
            .flex_none()
            .h_full()
            .overflow_hidden()
            .bg(Chrome::surface(cx))
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .px_3()
                    .h(px(theme::PANEL_HEADER_HEIGHT))
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(Chrome::border_subtle(cx))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(I18nCatalog::tr("market.watchlist")),
                    )
                    .child(status_pill(
                        format!("{total_symbols} {}", I18nCatalog::tr("market.symbols")),
                        neutral_fg,
                        neutral_bg,
                    )),
            )
            .child(
                h_flex()
                    .px_2p5()
                    .py_2()
                    .gap_1()
                    .flex_none()
                    .border_b_1()
                    .border_color(Chrome::border_subtle(cx))
                    .child(
                        div().flex_1().min_w(px(0.)).child(
                            Input::new(self.fields.get("form.instrument_search"))
                                .small()
                                .accessibility_id("form.instrument_search")
                                .aria_label(I18nCatalog::tr("form.instrument_search")),
                        ),
                    )
                    .child(
                        Button::new("instrument-search")
                            .small()
                            .ghost()
                            .icon(IconName::Search)
                            .tooltip(I18nCatalog::tr("action.search"))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.dispatch(
                                    Ok(UiAction::SearchInstrument(
                                        panel.fields.value("form.instrument_search", cx),
                                    )),
                                    window,
                                    cx,
                                )
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("market-watchlist-scroll")
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .overflow_y_scroll()
                    .when(!state.search_hits.is_empty(), |column| {
                        column
                            .child(
                                div()
                                    .px_3()
                                    .py_1()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(caption)
                                    .bg(Chrome::canvas(cx))
                                    .child(I18nCatalog::tr("market.search_results")),
                            )
                            .children(state.search_hits.iter().map(|hit| {
                                let id = hit.instrument_id.clone();
                                row(
                                    SharedString::from(format!("instrument-hit-{id}")),
                                    hit.symbol.clone(),
                                    format!("{} · {}", hit.venue, id),
                                    id == active,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |panel, _, window, cx| {
                                        panel.dispatch(
                                            Ok(UiAction::SelectInstrument(id.clone())),
                                            window,
                                            cx,
                                        )
                                    },
                                ))
                            }))
                    })
                    .children(groups.into_iter().enumerate().map(
                        |(group_index, (name, items))| {
                            v_flex()
                                .w_full()
                                .child(
                                    h_flex()
                                        .px_3()
                                        .py_1()
                                        .gap_2()
                                        .bg(Chrome::canvas(cx))
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(caption)
                                        .child(name)
                                        .child(div().flex_1())
                                        .child(I18nCatalog::tr("market.name_code")),
                                )
                                .children(items.into_iter().enumerate().map(|(index, id)| {
                                    let (venue, symbol) = id
                                        .split_once(':')
                                        .map(|(venue, symbol)| {
                                            (venue.to_string(), symbol.to_string())
                                        })
                                        .unwrap_or_else(|| (String::new(), id.clone()));
                                    let target = id.clone();
                                    row(
                                        SharedString::from(format!(
                                            "watchlist-item-{group_index}-{index}"
                                        )),
                                        symbol,
                                        venue,
                                        id == active,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        move |panel, _, window, cx| {
                                            panel.dispatch(
                                                Ok(UiAction::SelectInstrument(target.clone())),
                                                window,
                                                cx,
                                            )
                                        },
                                    ))
                                }))
                        },
                    )),
            )
            .child(
                // Compact single-row add-to-watchlist footer
                h_flex()
                    .flex_none()
                    .px_2p5()
                    .py_2()
                    .gap_1()
                    .items_center()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .bg(Chrome::canvas(cx))
                    .child(
                        div().flex_1().min_w(px(0.)).child(
                            Input::new(self.fields.get("form.watchlist_name"))
                                .small()
                                .accessibility_id("form.watchlist_name")
                                .aria_label(I18nCatalog::tr("form.watchlist_name")),
                        ),
                    )
                    .child(
                        Button::new("watchlist-add")
                            .small()
                            .outline()
                            .icon(IconName::Star)
                            .tooltip(I18nCatalog::tr("action.add_watchlist"))
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.dispatch(
                                    Ok(UiAction::Watchlist {
                                        name: panel.fields.value("form.watchlist_name", cx),
                                        instrument: crate::lock_or_recover(&panel.state)
                                            .active_instrument
                                            .clone(),
                                    }),
                                    window,
                                    cx,
                                )
                            })),
                    ),
            )
    }

    /// Elevated quote header card: symbol + venue badge, large mono price + soft tinted P&L pill,
    /// and compact right-aligned OHLCV stats grid in tabular monospace.
    pub(crate) fn render_quote_header(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let (neutral_fg, neutral_bg) = Chrome::badge_neutral(cx);
        let convention = state.layout.color_convention;
        let slice = state.kline_slice.as_deref();
        let (venue, symbol) = state
            .active_instrument
            .split_once(':')
            .map(|(venue, symbol)| (venue.to_string(), symbol.to_string()))
            .unwrap_or_else(|| (String::new(), state.active_instrument.clone()));

        let change = slice.and_then(|slice| slice.last_close_change());
        let signed = convention.format_signed_change(change.as_ref().and_then(|c| c.change), "");
        let (change_fg, change_bg) = convention.colors(signed.direction, cx);
        let close_text = change
            .as_ref()
            .map(|c| to_canonical_text(c.close))
            .unwrap_or_else(|| "—".into());
        let pct_text = change
            .as_ref()
            .and_then(|c| c.change_pct)
            .map(|pct| {
                let text = to_canonical_text(pct);
                if pct.is_sign_positive() && !pct.is_zero() {
                    format!("+{text}%")
                } else {
                    format!("{text}%")
                }
            })
            .unwrap_or_default();

        let pnl_pill_text = match (
            change.as_ref().and_then(|c| c.change),
            change.as_ref().and_then(|c| c.change_pct),
        ) {
            (Some(diff), Some(_)) => {
                let diff_str = if diff > rust_decimal::Decimal::ZERO {
                    format!("+{}", to_canonical_text(diff))
                } else {
                    to_canonical_text(diff)
                };
                format!("{diff_str} ({pct_text}) {}", signed.direction_word)
            }
            (Some(_), None) => signed.text.clone(),
            _ => "— (暂无涨跌)".to_string(),
        };

        let last_bar = slice.and_then(|slice| slice.bars.last());
        let stat = |label: &'static str, value: String| {
            h_flex()
                .w(px(96.))
                .justify_between()
                .items_center()
                .gap_1p5()
                .child(div().text_xs().text_color(caption).child(label))
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().foreground)
                        .child(value),
                )
        };
        let bar_val = |pick: fn(&delta_app::BarRecord) -> rust_decimal::Decimal| {
            last_bar
                .map(|bar| to_canonical_text(pick(bar)))
                .unwrap_or_else(|| "—".into())
        };

        h_flex()
            .id("market-quote-header")
            .w_full()
            .px_3()
            .py_2()
            .gap_3()
            .items_center()
            .justify_between()
            .flex_wrap()
            .flex_none()
            .bg(Chrome::surface(cx))
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(cx.theme().foreground)
                                    .child(symbol),
                            )
                            .when(!venue.is_empty(), |row| {
                                row.child(status_pill(venue, neutral_fg, neutral_bg))
                            })
                            .child(
                                div().text_xs().text_color(caption).child(
                                    change
                                        .as_ref()
                                        .map(|c| {
                                            format!(
                                                "{} {}",
                                                I18nCatalog::tr("market.close_of"),
                                                c.session_date
                                            )
                                        })
                                        .unwrap_or_else(|| {
                                            I18nCatalog::tr("market.no_bars").to_string()
                                        }),
                                ),
                            ),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(change_fg)
                                    .child(close_text),
                            )
                            .child(
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .px_2()
                                    .py_0p5()
                                    .rounded(px(999.))
                                    .bg(change_bg)
                                    .font_family(mono_font.clone())
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(change_fg)
                                    .child(pnl_pill_text),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .items_end()
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_x_3()
                            .gap_y_1()
                            .child(stat(
                                I18nCatalog::tr("market.open"),
                                bar_val(|bar| bar.open),
                            ))
                            .child(stat(
                                I18nCatalog::tr("market.high"),
                                bar_val(|bar| bar.high),
                            ))
                            .child(stat(I18nCatalog::tr("market.low"), bar_val(|bar| bar.low))),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_x_3()
                            .gap_y_1()
                            .child(stat(
                                I18nCatalog::tr("market.volume"),
                                bar_val(|bar| bar.volume),
                            ))
                            .child(stat(
                                I18nCatalog::tr("market.prev_close"),
                                change
                                    .as_ref()
                                    .and_then(|c| c.previous_close)
                                    .map(to_canonical_text)
                                    .unwrap_or_else(|| "—".into()),
                            ))
                            .child(stat(
                                I18nCatalog::tr("market.bars"),
                                slice
                                    .map(|slice| slice.total_visible_bars.to_string())
                                    .unwrap_or_else(|| "—".into()),
                            )),
                    ),
            )
    }

    /// Clean chart toolbar: daily pill, zoom/pan, adjustment, 1-click indicator pills, compact date jump,
    /// and a collapsed-by-default `"高级参数"` toggle for custom indicator JSON.
    pub(crate) fn render_chart_toolbar(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let adjustment = state.active_adjustment;
        let adj_label = match adjustment {
            AdjustmentKind::Raw => "不复权",
            AdjustmentKind::SplitAdjusted => "前复权",
            AdjustmentKind::TotalReturnAdjusted => "全收益复权",
        };
        let ind = &state.kline_viewport.indicator_config;
        let sma_active = !ind.sma_periods.is_empty();
        let ema_active = !ind.ema_periods.is_empty();
        let macd_active = ind.macd.is_some();
        let rsi_active = ind.rsi_period.is_some();
        let show_raw = self.market_show_raw_indicators;
        let caption = Chrome::caption(cx);

        let tool =
            |id: &'static str, label: &'static str| Button::new(id).xsmall().ghost().label(label);

        v_flex()
            .id("market-chart-toolbar")
            .w_full()
            .flex_none()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(Chrome::canvas(cx))
            .child(
                h_flex()
                    .w_full()
                    .px_2p5()
                    .py_1()
                    .gap_1()
                    .flex_wrap()
                    .items_center()
                    .child(filter_pill(
                        "chart-period-1d",
                        I18nCatalog::tr("market.daily"),
                        true,
                        cx,
                    ))
                    .child(div().w(px(1.)).h(px(14.)).bg(cx.theme().border))
                    .child(tool("chart-zoom-in", "放大").on_click(cx.listener(
                        |panel, _, window, cx| panel.change_viewport(0, 0.7, window, cx),
                    )))
                    .child(tool("chart-zoom-out", "缩小").on_click(cx.listener(
                        |panel, _, window, cx| panel.change_viewport(0, 1.4, window, cx),
                    )))
                    .child(tool("chart-pan-left", "前移").on_click(cx.listener(
                        |panel, _, window, cx| panel.change_viewport(-20, 1., window, cx),
                    )))
                    .child(tool("chart-pan-right", "后移").on_click(cx.listener(
                        |panel, _, window, cx| panel.change_viewport(20, 1., window, cx),
                    )))
                    .child(div().w(px(1.)).h(px(14.)).bg(cx.theme().border))
                    .child(
                        filter_pill(
                            "chart-adjustment",
                            adj_label,
                            adjustment != AdjustmentKind::Raw,
                            cx,
                        )
                        .on_click(cx.listener(|panel, _, window, cx| {
                            let next = match crate::lock_or_recover(&panel.state).active_adjustment
                            {
                                AdjustmentKind::Raw => AdjustmentKind::SplitAdjusted,
                                AdjustmentKind::SplitAdjusted => {
                                    AdjustmentKind::TotalReturnAdjusted
                                }
                                _ => AdjustmentKind::Raw,
                            };
                            panel.dispatch(Ok(UiAction::ChartAdjustment(next)), window, cx);
                        })),
                    )
                    .child(div().w(px(1.)).h(px(14.)).bg(cx.theme().border))
                    .child(
                        filter_pill("chart-ind-sma", "SMA 5/20", sma_active, cx).on_click(
                            cx.listener(|panel, _, window, cx| {
                                panel.toggle_quick_indicator(QuickIndicatorToggle::Sma, window, cx);
                            }),
                        ),
                    )
                    .child(
                        filter_pill("chart-ind-ema", "EMA 12/26", ema_active, cx).on_click(
                            cx.listener(|panel, _, window, cx| {
                                panel.toggle_quick_indicator(QuickIndicatorToggle::Ema, window, cx);
                            }),
                        ),
                    )
                    .child(
                        filter_pill("chart-ind-macd", "MACD", macd_active, cx).on_click(
                            cx.listener(|panel, _, window, cx| {
                                panel.toggle_quick_indicator(
                                    QuickIndicatorToggle::Macd,
                                    window,
                                    cx,
                                );
                            }),
                        ),
                    )
                    .child(
                        filter_pill("chart-ind-rsi", "RSI", rsi_active, cx).on_click(cx.listener(
                            |panel, _, window, cx| {
                                panel.toggle_quick_indicator(QuickIndicatorToggle::Rsi, window, cx);
                            },
                        )),
                    )
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(self.fields.compact("form.jump_date", 104.))
                            .child(
                                tool("chart-jump", I18nCatalog::tr("action.jump_date")).on_click(
                                    cx.listener(|panel, _, window, cx| {
                                        panel.dispatch(
                                            date(&panel.fields.value("form.jump_date", cx))
                                                .map(UiAction::ChartJumpDate),
                                            window,
                                            cx,
                                        );
                                    }),
                                ),
                            )
                            .child(
                                filter_pill(
                                    "market-indicators-advanced-toggle",
                                    if show_raw {
                                        "高级参数 ▾"
                                    } else {
                                        "高级参数 ▸"
                                    },
                                    show_raw,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    |panel, _, _, cx| {
                                        panel.market_show_raw_indicators =
                                            !panel.market_show_raw_indicators;
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .when(show_raw, |toolbar| {
                toolbar.child(
                    h_flex()
                        .id("market-indicators-advanced-row")
                        .w_full()
                        .px_3()
                        .py_1p5()
                        .gap_2()
                        .items_center()
                        .flex_wrap()
                        .border_t_1()
                        .border_color(Chrome::border_subtle(cx))
                        .child(
                            div()
                                .text_xs()
                                .text_color(caption)
                                .child("自定义指标参数 (JSON)"),
                        )
                        .child(
                            div().flex_1().min_w(px(200.)).max_w(px(420.)).child(
                                Input::new(self.fields.get("form.indicators"))
                                    .small()
                                    .accessibility_id("form.indicators")
                                    .aria_label(I18nCatalog::tr("form.indicators")),
                            ),
                        )
                        .child(
                            Button::new("indicators-save")
                                .xsmall()
                                .primary()
                                .label(I18nCatalog::tr("action.apply_indicators"))
                                .on_click(cx.listener(|panel, _, window, cx| {
                                    panel.dispatch(
                                        Ok(UiAction::Indicators(
                                            panel.fields.value("form.indicators", cx),
                                        )),
                                        window,
                                        cx,
                                    )
                                })),
                        ),
                )
            })
    }

    fn toggle_quick_indicator(
        &self,
        toggle: QuickIndicatorToggle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut cfg = crate::lock_or_recover(&self.state)
            .kline_viewport
            .indicator_config
            .clone();
        match toggle {
            QuickIndicatorToggle::Sma => {
                if cfg.sma_periods.is_empty() {
                    cfg.sma_periods = vec![5, 20];
                } else {
                    cfg.sma_periods.clear();
                }
            }
            QuickIndicatorToggle::Ema => {
                if cfg.ema_periods.is_empty() {
                    cfg.ema_periods = vec![12, 26];
                } else {
                    cfg.ema_periods.clear();
                }
            }
            QuickIndicatorToggle::Macd => {
                cfg.macd = if cfg.macd.is_some() {
                    None
                } else {
                    Some((12, 26, 9))
                };
            }
            QuickIndicatorToggle::Rsi => {
                cfg.rsi_period = if cfg.rsi_period.is_some() {
                    None
                } else {
                    Some(14)
                };
            }
        }
        if let Ok(json) = serde_json::to_string(&cfg) {
            self.fields.set("form.indicators", json.clone(), window, cx);
            self.dispatch(Ok(UiAction::Indicators(json)), window, cx);
        }
    }

    /// Clickable trade/note markers strip under the chart card.
    pub(crate) fn render_chart_markers(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .flex_none()
            .w_full()
            .px_3()
            .py_1p5()
            .gap_1p5()
            .flex_wrap()
            .items_center()
            .bg(Chrome::surface(cx))
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius_lg)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(Chrome::caption(cx))
                    .child(I18nCatalog::tr("market.markers")),
            )
            .children(
                state
                    .kline_slice
                    .iter()
                    .flat_map(|slice| slice.markers.iter())
                    .map(|marker| {
                        let id = marker.marker.id.clone();
                        Button::new(format!("open-chart-marker-{id}"))
                            .xsmall()
                            .outline()
                            .label(marker.marker.label.clone())
                            .on_click(cx.listener(move |panel, _, window, cx| {
                                panel.dispatch(Ok(UiAction::SelectMarker(id.clone())), window, cx)
                            }))
                    }),
            )
    }

    pub(crate) fn change_viewport(
        &self,
        pan: i64,
        zoom: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let viewport = {
            let mut state = crate::lock_or_recover(&self.state);
            if pan != 0 {
                state.kline_viewport.pan(pan as isize);
            }
            if zoom != 1. {
                state.kline_viewport.zoom(zoom, 0.5);
            }
            state.kline_viewport.clone()
        };
        self.dispatch(Ok(UiAction::ChartViewport(viewport)), window, cx);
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
    use crate::workbench::{verification_app_paths, DeltaWorkbench};

    #[gpui_kit::test]
    async fn market_toolbar_hides_raw_json_by_default_and_toggles_visual_indicators(
        cx: &mut TestAppContext,
    ) {
        apply_process_quiet_guards();
        let tmp = temp_test_dir("market_ux", "indicators");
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
        cx.simulate_resize(size(px(920.), px(600.)));
        let (controller, center, state) = cx.update(|_, cx| {
            let view = workbench.read(cx);
            (
                view.controller.clone(),
                view.center_panel.clone(),
                Arc::clone(view.shared_state()),
            )
        });
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| {
                ctl.is_idle() && ctl.state.lock().unwrap().kline_slice.is_some()
            })
            .await;

        click_id(cx, "nav-btn-nav-market");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;

        // Verify K-line chart is never crushed by flexbox shrinking even at 150% DPI (~920x600 logical px).
        cx.update(|window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            window.render_frame(cx);
            let chart_bounds = window.find("kline-main-chart").bounds();
            assert!(
                chart_bounds.size.height >= px(440.),
                "KlineChartView must keep uncrushed full height (got {:?})",
                chart_bounds.size.height
            );
            let plot_bounds = center.read(cx).plot_bounds.lock().unwrap().unwrap();
            assert!(
                plot_bounds.size.height >= px(210.),
                "candlestick plot must not be clipped (got {:?})",
                plot_bounds.size.height
            );
        });

        assert!(has_rendered_id(cx, "chart-ind-sma"));
        assert!(has_rendered_id(cx, "chart-ind-ema"));
        assert!(has_rendered_id(cx, "chart-ind-macd"));
        assert!(has_rendered_id(cx, "chart-ind-rsi"));
        assert!(
            !has_rendered_id(cx, "indicators-save"),
            "raw indicator JSON controls must be collapsed by default"
        );

        // 1-click toggle disables SMA without exposing raw JSON.
        assert!(!state
            .lock()
            .unwrap()
            .kline_viewport
            .indicator_config
            .sma_periods
            .is_empty());
        click_id(cx, "chart-ind-sma");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert!(state
            .lock()
            .unwrap()
            .kline_viewport
            .indicator_config
            .sma_periods
            .is_empty());

        // Clicking again restores default SMA 5/20.
        click_id(cx, "chart-ind-sma");
        controller
            .condition::<WorkbenchUpdated>(cx, |ctl, _| ctl.is_idle())
            .await;
        assert_eq!(
            state
                .lock()
                .unwrap()
                .kline_viewport
                .indicator_config
                .sma_periods,
            vec![5, 20]
        );

        // Expanding advanced toggle exposes raw JSON apply button.
        click_id(cx, "market-indicators-advanced-toggle");
        assert!(has_rendered_id(cx, "indicators-save"));
        assert_eq!(count_visible_windows_for_current_process(), 0);

        cx.update(|window, _| window.remove_window());
        host.shutdown().unwrap();
        fs::remove_dir_all(&tmp).unwrap();
    }
}
