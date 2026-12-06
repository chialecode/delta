//! Market page rendering (`nav.market`): watchlist sidebar, quote header, chart toolbar,
//! interactive K-line viewport canvas, and trade/note markers.

use std::sync::Arc;

use delta_app::{to_canonical_text, AdjustmentKind};
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::Input,
    v_flex, ActiveTheme as _, IconName, Selectable as _, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    div, px, AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use crate::components::KlineChartView;
use crate::controller::UiAction;
use crate::i18n::I18nCatalog;
use crate::theme::{self, Chrome};
use crate::ui_forms::date;
use crate::workbench::{CenterWorkspacePanel, WorkbenchSharedState};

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

        h_flex()
            .id("market-workspace")
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .items_start()
            .bg(cx.theme().background)
            .child(self.render_market_sidebar(state, cx))
            .child(
                v_flex()
                    .id("market-main")
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .overflow_y_scroll()
                    .child(self.render_quote_header(state, cx))
                    .child(self.render_chart_toolbar(state, cx))
                    .when_some(chart_element, |column, chart| {
                        column.child(div().px_3().pt_2().child(chart))
                    })
                    .child(self.render_chart_markers(state, cx)),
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

    /// Left market column: search, results and watchlist groups.
    pub(crate) fn render_market_sidebar(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let active = state.active_instrument.as_str();
        let row = |id: SharedString,
                   symbol: String,
                   detail: String,
                   selected: bool,
                   cx: &mut Context<Self>| {
            h_flex()
                .id(id)
                .w_full()
                .px_3()
                .py_1p5()
                .gap_2()
                .items_center()
                .cursor_pointer()
                .border_b_1()
                .border_color(cx.theme().table_row_border)
                .when(selected, |row| row.bg(cx.theme().table_active))
                .hover(|row| row.bg(cx.theme().table_hover))
                .child(
                    v_flex()
                        .min_w(px(0.))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(symbol),
                        )
                        .child(div().text_xs().text_color(caption).truncate().child(detail)),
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
        v_flex()
            .id("market-controls")
            .w(px(230.))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .px_3()
                    .h(px(theme::PANEL_HEADER_HEIGHT))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(I18nCatalog::tr("market.watchlist")),
                    )
                    .child(div().text_xs().text_color(caption).child(format!(
                        "{} {}",
                        groups.iter().map(|group| group.1.len()).sum::<usize>(),
                        I18nCatalog::tr("market.symbols")
                    ))),
            )
            .child(
                h_flex()
                    .px_3()
                    .pb_2()
                    .gap_1()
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
            .when(!state.search_hits.is_empty(), |column| {
                column
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .text_xs()
                            .text_color(caption)
                            .bg(cx.theme().table_head)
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
            .children(
                groups
                    .into_iter()
                    .enumerate()
                    .map(|(group_index, (name, items))| {
                        v_flex()
                            .w_full()
                            .child(
                                h_flex()
                                    .px_3()
                                    .py_1()
                                    .gap_2()
                                    .bg(cx.theme().table_head)
                                    .text_xs()
                                    .text_color(caption)
                                    .child(name)
                                    .child(div().flex_1())
                                    .child(I18nCatalog::tr("market.name_code")),
                            )
                            .children(items.into_iter().enumerate().map(|(index, id)| {
                                let (venue, symbol) = id
                                    .split_once(':')
                                    .map(|(venue, symbol)| (venue.to_string(), symbol.to_string()))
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
                    }),
            )
            .child(div().flex_1())
            .child(
                v_flex()
                    .p_3()
                    .gap_1p5()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Input::new(self.fields.get("form.watchlist_name"))
                            .small()
                            .accessibility_id("form.watchlist_name")
                            .aria_label(I18nCatalog::tr("form.watchlist_name")),
                    )
                    .child(
                        Button::new("watchlist-add")
                            .small()
                            .w_full()
                            .icon(IconName::Star)
                            .label(I18nCatalog::tr("action.add_watchlist"))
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

    /// Quote header above the chart: symbol, last close and host-computed change, OHLCV grid.
    pub(crate) fn render_quote_header(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let caption = Chrome::caption(cx);
        let mono_font = cx.theme().mono_font_family.clone();
        let convention = state.layout.color_convention;
        let slice = state.kline_slice.as_deref();
        let (venue, symbol) = state
            .active_instrument
            .split_once(':')
            .map(|(venue, symbol)| (venue.to_string(), symbol.to_string()))
            .unwrap_or_else(|| (String::new(), state.active_instrument.clone()));
        let change = slice.and_then(|slice| slice.last_close_change());
        let signed = convention.format_signed_change(change.as_ref().and_then(|c| c.change), "");
        let (change_fg, _) = convention.colors(signed.direction, cx);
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
        let last_bar = slice.and_then(|slice| slice.bars.last());
        let stat = |label: &'static str, value: String| {
            h_flex()
                .w(px(132.))
                .justify_between()
                .gap_2()
                .child(div().text_xs().text_color(caption).child(label))
                .child(div().font_family(mono_font.clone()).text_xs().child(value))
        };
        let value = |pick: fn(&delta_app::BarRecord) -> rust_decimal::Decimal| {
            last_bar
                .map(|bar| to_canonical_text(pick(bar)))
                .unwrap_or_else(|| "—".into())
        };
        h_flex()
            .id("market-quote-header")
            .w_full()
            .px_4()
            .py_2()
            .gap_6()
            .items_center()
            .flex_none()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_baseline()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(symbol),
                            )
                            .child(div().text_xs().text_color(caption).child(venue)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_baseline()
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(26.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(change_fg)
                                    .child(close_text),
                            )
                            .child(
                                v_flex()
                                    .font_family(mono_font.clone())
                                    .text_xs()
                                    .text_color(change_fg)
                                    .child(signed.text)
                                    .child(pct_text),
                            ),
                    )
                    .child(
                        div().text_xs().text_color(caption).child(
                            change
                                .as_ref()
                                .map(|c| {
                                    format!(
                                        "{} {} · {}",
                                        I18nCatalog::tr("market.close_of"),
                                        c.session_date,
                                        I18nCatalog::tr("market.vs_previous")
                                    )
                                })
                                .unwrap_or_else(|| I18nCatalog::tr("market.no_bars").to_string()),
                        ),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .flex_wrap()
                    .gap_x_5()
                    .gap_y_1()
                    .child(stat(I18nCatalog::tr("market.open"), value(|bar| bar.open)))
                    .child(stat(I18nCatalog::tr("market.high"), value(|bar| bar.high)))
                    .child(stat(I18nCatalog::tr("market.low"), value(|bar| bar.low)))
                    .child(stat(
                        I18nCatalog::tr("market.volume"),
                        value(|bar| bar.volume),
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
            )
    }

    /// Chart toolbar under the quote header: jump-to-date, zoom/pan, adjustment and indicators.
    pub(crate) fn render_chart_toolbar(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let adjustment = state.active_adjustment;
        let tool = |id: &'static str, label: &'static str| {
            Button::new(id)
                .xsmall()
                .ghost()
                .label(I18nCatalog::tr(label))
        };
        h_flex()
            .id("market-chart-toolbar")
            .w_full()
            .px_3()
            .py_1()
            .gap_1()
            .flex_wrap()
            .items_center()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().table_head)
            .child(
                Button::new("chart-period-1d")
                    .xsmall()
                    .ghost()
                    .selected(true)
                    .label(I18nCatalog::tr("market.daily")),
            )
            .child(div().w(px(1.)).h(px(14.)).mx_1().bg(cx.theme().border))
            .child(tool("chart-zoom-in", "action.zoom_in").on_click(
                cx.listener(|panel, _, window, cx| panel.change_viewport(0, 0.7, window, cx)),
            ))
            .child(tool("chart-zoom-out", "action.zoom_out").on_click(
                cx.listener(|panel, _, window, cx| panel.change_viewport(0, 1.4, window, cx)),
            ))
            .child(tool("chart-pan-left", "action.pan_left").on_click(
                cx.listener(|panel, _, window, cx| panel.change_viewport(-20, 1., window, cx)),
            ))
            .child(tool("chart-pan-right", "action.pan_right").on_click(
                cx.listener(|panel, _, window, cx| panel.change_viewport(20, 1., window, cx)),
            ))
            .child(
                Button::new("chart-adjustment")
                    .xsmall()
                    .ghost()
                    .selected(adjustment != AdjustmentKind::Raw)
                    .label(I18nCatalog::tr("action.adjustment"))
                    .on_click(cx.listener(|panel, _, window, cx| {
                        let adjustment = match crate::lock_or_recover(&panel.state)
                            .active_adjustment
                        {
                            AdjustmentKind::Raw => AdjustmentKind::SplitAdjusted,
                            AdjustmentKind::SplitAdjusted => AdjustmentKind::TotalReturnAdjusted,
                            _ => AdjustmentKind::Raw,
                        };
                        panel.dispatch(Ok(UiAction::ChartAdjustment(adjustment)), window, cx);
                    })),
            )
            .child(div().flex_1())
            .child(self.fields.compact("form.jump_date", 110.))
            .child(tool("chart-jump", "action.jump_date").on_click(cx.listener(
                |panel, _, window, cx| {
                    panel.dispatch(
                        date(&panel.fields.value("form.jump_date", cx))
                            .map(UiAction::ChartJumpDate),
                        window,
                        cx,
                    );
                },
            )))
            .child(self.fields.compact("form.indicators", 170.))
            .child(
                tool("indicators-save", "action.apply_indicators").on_click(cx.listener(
                    |panel, _, window, cx| {
                        panel.dispatch(
                            Ok(UiAction::Indicators(
                                panel.fields.value("form.indicators", cx),
                            )),
                            window,
                            cx,
                        )
                    },
                )),
            )
    }

    /// Clickable trade/note markers under the chart.
    pub(crate) fn render_chart_markers(
        &self,
        state: &WorkbenchSharedState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex()
            .px_3()
            .py_1()
            .gap_1()
            .flex_wrap()
            .items_center()
            .child(
                div()
                    .text_xs()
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
