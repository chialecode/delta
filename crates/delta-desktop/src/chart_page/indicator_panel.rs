//! `ChartRightTool(ChartDisplay)` panel: chart layer toggles, overlay / sub-pane indicator
//! switches, and per-indicator drill-down editors (styles: visibility, color, line width;
//! parameters: periods, standard deviation, RSI bounds; add / delete MA & EMA entries).

use std::collections::BTreeMap;
use std::rc::Rc;

use nsh_core::geometry::Axis;
use nsh_core::prelude::*;
use nsh_longbridge::{
    button, input, separator, switch,
    theme::{semantic, theme},
    ButtonVariant, PressEvent as LbPressEvent, Size as UiSize,
};

use crate::chart_page::drawing_toolbar::{color_palette_picker, width_token};
use crate::chart_page::header::apply_sub_indicator;
use crate::chart_page::renderer::hex_to_hsla;
use crate::icons::{
    icon_chevron_down, icon_chevron_left, icon_line_width_preview, icon_plus, icon_rotate_ccw,
    icon_trash,
};
use crate::settings::{
    BollConfig, ChartIndicatorsConfig, EmaConfig, IndicatorLineStyle, MaConfig, MaLineConfig,
    MacdConfig, RsiConfig, SubIndicator, DEFAULT_INDICATOR_WIDTH_TENTHS, INDICATOR_COLOR_PALETTE,
    INDICATOR_WIDTH_CHOICES_TENTHS,
};
use crate::state::WorkspaceState;

/// Maximum number of MA (or EMA) entries a user can configure.
pub const MAX_MA_LINES: usize = 12;
/// Preferred periods offered (in order) when adding a new MA / EMA entry.
pub const SUGGESTED_MA_PERIODS: [usize; 7] = [5, 10, 20, 30, 60, 120, 250];

/// Indicators with a dedicated drill-down editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndicatorKind {
    Ma,
    Ema,
    Boll,
    Macd,
    Rsi,
}

impl IndicatorKind {
    pub const ALL: [IndicatorKind; 5] = [Self::Ma, Self::Ema, Self::Boll, Self::Macd, Self::Rsi];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ma => "ma",
            Self::Ema => "ema",
            Self::Boll => "boll",
            Self::Macd => "macd",
            Self::Rsi => "rsi",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ma => "MA",
            Self::Ema => "EMA",
            Self::Boll => "BOLL",
            Self::Macd => "MACD",
            Self::Rsi => "RSI",
        }
    }

    /// Line-style slots edited in the 样式 section for single-series indicators.
    pub const fn style_slots(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Ma | Self::Ema => &[],
            Self::Boll => &[("upper", "UPPER"), ("middle", "MID"), ("lower", "LOWER")],
            Self::Macd => &[("dif", "DIF"), ("dea", "DEA"), ("hist", "HIST")],
            Self::Rsi => &[("line", "RSI")],
        }
    }
}

/// Mutable access to the MA or EMA line list (`None` for other kinds).
pub fn ma_lines_mut(
    cfg: &mut ChartIndicatorsConfig,
    kind: IndicatorKind,
) -> Option<&mut Vec<MaLineConfig>> {
    match kind {
        IndicatorKind::Ma => Some(&mut cfg.ma.lines),
        IndicatorKind::Ema => Some(&mut cfg.ema.lines),
        _ => None,
    }
}

/// Shared access to the MA or EMA line list (empty for other kinds).
pub fn ma_lines(cfg: &ChartIndicatorsConfig, kind: IndicatorKind) -> &[MaLineConfig] {
    match kind {
        IndicatorKind::Ma => &cfg.ma.lines,
        IndicatorKind::Ema => &cfg.ema.lines,
        _ => &[],
    }
}

/// Mutable access to a named line-style slot of BOLL / MACD / RSI.
pub fn style_slot_mut<'a>(
    cfg: &'a mut ChartIndicatorsConfig,
    kind: IndicatorKind,
    slot: &str,
) -> Option<&'a mut IndicatorLineStyle> {
    match (kind, slot) {
        (IndicatorKind::Boll, "upper") => Some(&mut cfg.boll.upper),
        (IndicatorKind::Boll, "middle") => Some(&mut cfg.boll.middle),
        (IndicatorKind::Boll, "lower") => Some(&mut cfg.boll.lower),
        (IndicatorKind::Macd, "dif") => Some(&mut cfg.macd.dif),
        (IndicatorKind::Macd, "dea") => Some(&mut cfg.macd.dea),
        (IndicatorKind::Macd, "hist") => Some(&mut cfg.macd.hist),
        (IndicatorKind::Rsi, "line") => Some(&mut cfg.rsi.line),
        _ => None,
    }
}

/// Shared access to a named line-style slot of BOLL / MACD / RSI.
pub fn style_slot(
    cfg: &ChartIndicatorsConfig,
    kind: IndicatorKind,
    slot: &str,
) -> Option<IndicatorLineStyle> {
    let mut copy = cfg.clone();
    style_slot_mut(&mut copy, kind, slot).map(|s| s.clone())
}

/// Build the next MA / EMA entry to append: the first unused suggested period (else the largest
/// existing period + 10) with the next palette color. `None` once [`MAX_MA_LINES`] is reached.
pub fn next_ma_line(lines: &[MaLineConfig]) -> Option<MaLineConfig> {
    if lines.len() >= MAX_MA_LINES {
        return None;
    }
    let used: Vec<usize> = lines.iter().map(|l| l.clamped_period()).collect();
    let period = SUGGESTED_MA_PERIODS
        .iter()
        .copied()
        .find(|p| !used.contains(p))
        .unwrap_or_else(|| {
            let max = used.iter().copied().max().unwrap_or(0);
            (max + 10).min(MaLineConfig::MAX_PERIOD)
        });
    let color = INDICATOR_COLOR_PALETTE[lines.len() % INDICATOR_COLOR_PALETTE.len()];
    Some(MaLineConfig::new(
        period,
        color,
        DEFAULT_INDICATOR_WIDTH_TENTHS,
    ))
}

/// Restore `kind`'s parameters and styles to defaults, leaving other indicators untouched.
pub fn reset_indicator(cfg: &mut ChartIndicatorsConfig, kind: IndicatorKind) {
    match kind {
        IndicatorKind::Ma => cfg.ma = MaConfig::default(),
        IndicatorKind::Ema => cfg.ema = EmaConfig::default(),
        IndicatorKind::Boll => cfg.boll = BollConfig::default(),
        IndicatorKind::Macd => cfg.macd = MacdConfig::default(),
        IndicatorKind::Rsi => cfg.rsi = RsiConfig::default(),
    }
}

/// Parse an integer period typed by the user, accepting only `min..=max`.
pub fn parse_period(raw: &str, min: usize, max: usize) -> Option<usize> {
    raw.trim()
        .parse::<usize>()
        .ok()
        .filter(|v| (min..=max).contains(v))
}

/// Parse a BOLL standard-deviation multiplier (`0.5..=5.0`) into tenths (`2.0 -> 20`).
pub fn parse_std_dev_tenths(raw: &str) -> Option<u16> {
    let v = raw.trim().parse::<f64>().ok()?;
    if !v.is_finite() || !(0.5..=5.0).contains(&v) {
        return None;
    }
    Some((v * 10.0).round() as u16)
}

/// Next stroke width (tenths of px) in [`INDICATOR_WIDTH_CHOICES_TENTHS`] after `current`.
pub fn cycle_width_tenths(current: u8) -> u8 {
    let choices = INDICATOR_WIDTH_CHOICES_TENTHS;
    match choices.iter().position(|w| *w == current) {
        Some(i) => choices[(i + 1) % choices.len()],
        None => choices[0],
    }
}

fn width_label(width_tenths: u8) -> String {
    format!("{}px", width_token(f32::from(width_tenths) / 10.0))
}

/// One-line parameter summary shown under each indicator in the overview.
pub fn indicator_summary(cfg: &ChartIndicatorsConfig, kind: IndicatorKind) -> String {
    match kind {
        IndicatorKind::Ma | IndicatorKind::Ema => {
            let names: Vec<String> = ma_lines(cfg, kind)
                .iter()
                .filter(|l| l.enabled)
                .map(|l| format!("{}{}", kind.label(), l.clamped_period()))
                .collect();
            if names.is_empty() {
                "未启用任何均线".to_string()
            } else {
                names.join(" / ")
            }
        }
        IndicatorKind::Boll => format!(
            "BOLL({}, {:.1}) 上中下轨",
            cfg.boll.clamped_period(),
            cfg.boll.std_dev()
        ),
        IndicatorKind::Macd => {
            let (f, s, g) = cfg.macd.clamped_periods();
            format!("MACD({f}, {s}, {g})")
        }
        IndicatorKind::Rsi => {
            let (os, ob) = cfg.rsi.clamped_bounds();
            format!("RSI({}) 超买 {ob} / 超卖 {os}", cfg.rsi.clamped_period())
        }
    }
}

/// Panel-local UI state of the drill-down editors (all `Copy`).
#[derive(Clone, Copy)]
struct EditorCtx {
    state: WorkspaceState,
    kind: IndicatorKind,
    /// Text drafts of numeric inputs while the user is typing, keyed by input test id.
    drafts: Signal<BTreeMap<String, String>>,
    /// Key of the row whose inline color palette is open.
    color_open: Signal<Option<String>>,
}

impl EditorCtx {
    fn update(&self, mutate: impl FnOnce(&mut ChartIndicatorsConfig)) {
        self.state
            .update_chart_display(|prefs| mutate(&mut prefs.indicators));
    }

    fn clear_drafts(&self) {
        self.drafts.set(BTreeMap::new());
        self.color_open.set(None);
    }
}

/// `ChartDisplay` right-sidebar panel: overview toggles or one indicator's detail editor.
pub fn chart_display_panel(state: WorkspaceState) -> impl IntoElement {
    let editor: Signal<Option<IndicatorKind>> = signal(None);
    view()
        .test_id("chart-right-display")
        .flex()
        .flex_col()
        .w_full()
        .child(dynamic(move || match editor.get() {
            Some(kind) => untracked(|| indicator_editor(state, kind, editor)).into_element(),
            None => untracked(|| display_overview(state, editor)).into_element(),
        }))
}

fn section_heading(title: &'static str) -> impl IntoElement {
    let t = theme();
    text(title)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || t.color(semantic::MUTED_FOREGROUND))
}

fn row_titles(title: &'static str, subtitle: impl Fn() -> String + 'static) -> impl IntoElement {
    let t = theme();
    view()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(px(2.0))
        .child(
            text(title)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || t.color(semantic::FOREGROUND)),
        )
        .child(
            text(subtitle)
                .text_xs()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
}

fn toggle_switch(
    test_id: &'static str,
    label: &'static str,
    checked: impl Fn() -> bool + 'static,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    switch()
        .test_id(test_id)
        .size(UiSize::Sm)
        .checked(checked)
        .accessibility_label(label)
        .on_change(move |v: &bool| on_toggle(*v))
}

fn toggle_row(
    title: &'static str,
    subtitle: &'static str,
    test_id: &'static str,
    checked: impl Fn() -> bool + 'static,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .child(row_titles(title, move || subtitle.to_string()))
        .child(toggle_switch(test_id, title, checked, on_toggle))
}

fn config_button(kind: IndicatorKind, editor: Signal<Option<IndicatorKind>>) -> impl IntoElement {
    button()
        .test_id(&format!("chart-config-{}", kind.as_str()))
        .variant(ButtonVariant::Ghost)
        .size(UiSize::Xs)
        .accessibility_label(format!("{} 参数设置", kind.label()))
        .on_press(move |_: &LbPressEvent| editor.set(Some(kind)))
        .child(text("参数设置 ›").text_xs())
}

/// Overlay indicator row: titles, `参数设置 ›` drill-down and visibility switch.
fn overlay_indicator_row(
    state: WorkspaceState,
    kind: IndicatorKind,
    title: &'static str,
    test_id: &'static str,
    editor: Signal<Option<IndicatorKind>>,
    checked: impl Fn() -> bool + 'static,
    on_toggle: impl Fn(bool) + 'static,
) -> impl IntoElement {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(row_titles(title, move || {
            state
                .chart_display
                .with(|p| indicator_summary(&p.indicators, kind))
        }))
        .child(config_button(kind, editor))
        .child(toggle_switch(test_id, title, checked, on_toggle))
}

fn sub_indicator_param_row(
    state: WorkspaceState,
    kind: IndicatorKind,
    title: &'static str,
    editor: Signal<Option<IndicatorKind>>,
) -> impl IntoElement {
    view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(row_titles(title, move || {
            state
                .chart_display
                .with(|p| indicator_summary(&p.indicators, kind))
        }))
        .child(config_button(kind, editor))
}

fn display_overview(
    state: WorkspaceState,
    editor: Signal<Option<IndicatorKind>>,
) -> impl IntoElement {
    let t = theme();

    let mut sub_buttons = view().flex().flex_row().flex_wrap().gap(px(4.0));
    for sub in SubIndicator::ALL {
        sub_buttons = sub_buttons.child(
            button()
                .test_id(&format!("chart-right-sub-{}", sub.as_str()))
                .size(UiSize::Xs)
                .variant(move || {
                    if state.chart_display.get().effective_sub_indicator() == sub {
                        ButtonVariant::Default
                    } else {
                        ButtonVariant::Outline
                    }
                })
                .selected(move || state.chart_display.get().effective_sub_indicator() == sub)
                .on_press(move |_: &LbPressEvent| {
                    state.update_chart_display(|prefs| apply_sub_indicator(prefs, sub));
                })
                .child(sub.label()),
        );
    }

    let layers = view()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(section_heading("图表图层"))
        .child(toggle_row(
            "网格线",
            "显示背景价格与时间辅助线",
            "chart-toggle-grid",
            move || state.chart_display.get().show_grid,
            move |checked| state.update_chart_display(|prefs| prefs.show_grid = checked),
        ))
        .child(toggle_row(
            "成交量副图",
            "在主图下方显示成交量柱状图",
            "chart-toggle-volume",
            move || state.chart_display.get().effective_sub_indicator() == SubIndicator::Volume,
            move |checked| {
                state.update_chart_display(|prefs| {
                    let next = if checked {
                        SubIndicator::Volume
                    } else {
                        SubIndicator::None
                    };
                    apply_sub_indicator(prefs, next);
                });
            },
        ))
        .child(toggle_row(
            "高低点标注",
            "标出当前视口最高价与最低价",
            "chart-toggle-high-low",
            move || state.chart_display.get().show_high_low_markers,
            move |checked| {
                state.update_chart_display(|prefs| prefs.show_high_low_markers = checked);
            },
        ))
        .child(toggle_row(
            "最新价虚线",
            "横跨主图的最新收盘价参考线与标签",
            "chart-toggle-last-price",
            move || state.chart_display.get().show_last_price_line,
            move |checked| {
                state.update_chart_display(|prefs| prefs.show_last_price_line = checked);
            },
        ));

    let indicators = view()
        .test_id("chart-right-indicators")
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(section_heading("指标与面板"))
        .child(toggle_row(
            "本地标的列表",
            "在图表左侧显示已下载标的",
            "chart-right-toggle-watchlist",
            move || state.chart_display.get().show_watchlist,
            move |checked| state.update_chart_display(|prefs| prefs.show_watchlist = checked),
        ))
        .child(overlay_indicator_row(
            state,
            IndicatorKind::Ma,
            "MA 均线",
            "chart-right-toggle-ma",
            editor,
            move || state.chart_display.get().show_ma,
            move |checked| state.update_chart_display(|prefs| prefs.show_ma = checked),
        ))
        .child(overlay_indicator_row(
            state,
            IndicatorKind::Ema,
            "EMA 均线",
            "chart-right-toggle-ema",
            editor,
            move || state.chart_display.get().show_ema,
            move |checked| state.update_chart_display(|prefs| prefs.show_ema = checked),
        ))
        .child(overlay_indicator_row(
            state,
            IndicatorKind::Boll,
            "BOLL 布林带",
            "chart-right-toggle-boll",
            editor,
            move || state.chart_display.get().show_boll,
            move |checked| state.update_chart_display(|prefs| prefs.show_boll = checked),
        ))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(text("副图指标").text_xs().font_weight(FontWeight::MEDIUM))
                .child(sub_buttons),
        )
        .child(sub_indicator_param_row(
            state,
            IndicatorKind::Macd,
            "MACD",
            editor,
        ))
        .child(sub_indicator_param_row(
            state,
            IndicatorKind::Rsi,
            "RSI",
            editor,
        ));

    view()
        .test_id("chart-display-overview")
        .flex()
        .flex_col()
        .w_full()
        .gap(px(14.0))
        .child(layers)
        .child(separator().orientation(Axis::Horizontal))
        .child(indicators)
        .child(separator().orientation(Axis::Horizontal))
        .child(
            view()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(section_heading("交互提示"))
                .child(
                    text("指针模式下拖拽画布平移历史，滚轮按指针位置缩放；点击画线可选中并拖动、改色、锁定或同步到所有周期，Delete 删除。涨跌配色请在设置窗口中调整。")
                        .text_xs()
                        .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
                ),
        )
}

fn color_swatch_button(
    ctx: EditorCtx,
    test_id: String,
    open_key: String,
    color_of: Rc<dyn Fn() -> String>,
) -> impl IntoElement {
    let t = theme();
    let key_for_sel = open_key.clone();
    button()
        .test_id(&test_id)
        .variant(ButtonVariant::Ghost)
        .size(UiSize::Xs)
        .selected(move || ctx.color_open.get().as_deref() == Some(key_for_sel.as_str()))
        .accessibility_label("线条颜色")
        .on_press(move |_: &LbPressEvent| {
            let next = if ctx.color_open.get_untracked().as_deref() == Some(open_key.as_str()) {
                None
            } else {
                Some(open_key.clone())
            };
            ctx.color_open.set(next);
        })
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(2.0))
                .child(
                    view()
                        .w(px(14.0))
                        .h(px(14.0))
                        .rounded(px(3.0))
                        .border(px(1.0))
                        .border_color(move || t.color(semantic::BORDER))
                        .bg(move || hex_to_hsla(&color_of(), color(t.color(semantic::PRIMARY)))),
                )
                .child(icon_chevron_down(10.0)),
        )
}

fn inline_palette(
    ctx: EditorCtx,
    open_key: String,
    prefix: String,
    current: Rc<dyn Fn() -> String>,
    on_pick: Rc<dyn Fn(String)>,
) -> impl IntoElement {
    let key = open_key.clone();
    when(
        move || ctx.color_open.get().as_deref() == Some(key.as_str()),
        move || {
            view().pl(px(28.0)).pb(px(4.0)).child(color_palette_picker(
                &prefix,
                current.clone(),
                on_pick.clone(),
            ))
        },
    )
}

/// One 样式 row: enable switch, label, color swatch, width cycler, optional delete.
#[allow(clippy::too_many_arguments)]
fn style_row(
    ctx: EditorCtx,
    id_base: String,
    label: Rc<dyn Fn() -> String>,
    enabled: Rc<dyn Fn() -> bool>,
    set_enabled: Rc<dyn Fn(bool)>,
    color_of: Rc<dyn Fn() -> String>,
    set_color: Rc<dyn Fn(String)>,
    width_of: Rc<dyn Fn() -> u8>,
    set_width: Rc<dyn Fn(u8)>,
    on_delete: Option<(String, Rc<dyn Fn()>)>,
) -> impl IntoElement {
    let t = theme();
    let (enabled_id, color_id, width_id, open_key) = (
        format!("{id_base}-enabled"),
        format!("{id_base}-color"),
        format!("{id_base}-width"),
        id_base.clone(),
    );
    let width_for_label = width_of.clone();
    let width_for_preview = width_of.clone();
    let mut row = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .child(
            switch()
                .test_id(&enabled_id)
                .size(UiSize::Sm)
                .checked(move || enabled())
                .accessibility_label("显示")
                .on_change(move |v: &bool| set_enabled(*v)),
        )
        .child(
            text(move || label())
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .flex_1()
                .min_w(px(0.0))
                .text_color(move || t.color(semantic::FOREGROUND)),
        )
        .child(color_swatch_button(
            ctx,
            color_id,
            open_key.clone(),
            color_of.clone(),
        ))
        .child(
            button()
                .test_id(&width_id)
                .variant(ButtonVariant::Outline)
                .size(UiSize::Xs)
                .accessibility_label("线宽")
                .on_press(move |_: &LbPressEvent| set_width(cycle_width_tenths(width_of())))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(dynamic(move || {
                            let w_px = f32::from(width_for_preview()) / 10.0;
                            icon_line_width_preview(w_px, 18.0).into_element()
                        }))
                        .child(text(move || width_label(width_for_label())).text_xs())
                        .child(icon_chevron_down(10.0)),
                ),
        );
    if let Some((delete_id, delete)) = on_delete {
        row = row.child(
            button()
                .test_id(&delete_id)
                .variant(ButtonVariant::Ghost)
                .size(UiSize::Xs)
                .icon_only(true)
                .accessibility_label("删除条目")
                .on_press(move |_: &LbPressEvent| delete())
                .child(icon_trash(13.0)),
        );
    }
    view()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(row)
        .child(inline_palette(
            ctx,
            open_key,
            format!("{id_base}-palette"),
            color_of,
            set_color,
        ))
}

/// Numeric parameter input with a typing draft; `apply` returns whether the text was valid.
fn param_input(
    ctx: EditorCtx,
    label: &'static str,
    test_id: String,
    canonical: Rc<dyn Fn() -> String>,
    apply: Rc<dyn Fn(&str) -> bool>,
) -> impl IntoElement {
    let t = theme();
    let invalid: Signal<bool> = signal(false);
    let key_value = test_id.clone();
    let key_change = test_id.clone();
    let key_blur = test_id.clone();
    let key_submit = test_id.clone();
    let clear_draft = move |key: &str| {
        ctx.drafts.update(|m| {
            m.remove(key);
        });
        invalid.set(false);
    };
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .child(
            text(label)
                .text_xs()
                .w(px(96.0))
                .flex_shrink_0()
                .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(
            view().flex_1().min_w(px(0.0)).child(
                input()
                    .test_id(&test_id)
                    .size(UiSize::Sm)
                    .value(move || {
                        let draft = ctx.drafts.with(|m| m.get(&key_value).cloned());
                        Some(SharedString::from(draft.unwrap_or_else(|| canonical())))
                    })
                    .invalid(move || invalid.get())
                    .accessibility_label(Some(SharedString::from(label)))
                    .on_change(move |val: &String| {
                        ctx.drafts.update(|m| {
                            m.insert(key_change.clone(), val.clone());
                        });
                        invalid.set(!apply(val));
                    })
                    .on_submit(move |_val: &String| clear_draft(&key_submit))
                    .on_blur(move || clear_draft(&key_blur)),
            ),
        )
}

fn ma_editor_sections(ctx: EditorCtx) -> AnyElement {
    let kind = ctx.kind;
    let state = ctx.state;
    let prefix = kind.as_str();
    let len = computed(move || {
        state
            .chart_display
            .with(|p| ma_lines(&p.indicators, kind).len())
    });
    let line_at = move |idx: usize| -> Option<MaLineConfig> {
        state
            .chart_display
            .with(|p| ma_lines(&p.indicators, kind).get(idx).cloned())
    };
    let edit_line = move |idx: usize, f: &dyn Fn(&mut MaLineConfig)| {
        ctx.update(|cfg| {
            if let Some(line) = ma_lines_mut(cfg, kind).and_then(|l| l.get_mut(idx)) {
                f(line);
            }
        });
    };

    let styles = dynamic(move || {
        let n = len.get();
        untracked(|| {
            let mut col = view().flex().flex_col().gap(px(8.0));
            for idx in 0..n {
                let label: Rc<dyn Fn() -> String> = Rc::new(move || {
                    line_at(idx)
                        .map(|l| format!("{}{}", kind.label(), l.clamped_period()))
                        .unwrap_or_default()
                });
                let delete: Rc<dyn Fn()> = Rc::new(move || {
                    ctx.update(|cfg| {
                        if let Some(lines) = ma_lines_mut(cfg, kind) {
                            if idx < lines.len() {
                                lines.remove(idx);
                            }
                        }
                    });
                    ctx.clear_drafts();
                });
                col = col.child(style_row(
                    ctx,
                    format!("ind-{prefix}-{idx}"),
                    label,
                    Rc::new(move || line_at(idx).is_some_and(|l| l.enabled)),
                    Rc::new(move |v| edit_line(idx, &|l| l.enabled = v)),
                    Rc::new(move || line_at(idx).map(|l| l.color).unwrap_or_default()),
                    Rc::new(move |hex: String| edit_line(idx, &|l| l.color = hex.clone())),
                    Rc::new(move || {
                        line_at(idx)
                            .map(|l| l.width_tenths)
                            .unwrap_or(DEFAULT_INDICATOR_WIDTH_TENTHS)
                    }),
                    Rc::new(move |w| edit_line(idx, &|l| l.width_tenths = w)),
                    Some((format!("ind-{prefix}-delete-{idx}"), delete)),
                ));
            }
            if n == 0 {
                col = col.child(text("暂无条目，点击下方添加。").text_xs());
            }
            col.into_element()
        })
    });

    let params = dynamic(move || {
        let n = len.get();
        untracked(|| {
            let mut col = view().flex().flex_col().gap(px(6.0));
            for idx in 0..n {
                col = col.child(param_input(
                    ctx,
                    "移动平均周期",
                    format!("ind-{prefix}-period-{idx}"),
                    Rc::new(move || {
                        line_at(idx)
                            .map(|l| l.clamped_period().to_string())
                            .unwrap_or_default()
                    }),
                    Rc::new(move |raw: &str| {
                        match parse_period(raw, MaLineConfig::MIN_PERIOD, MaLineConfig::MAX_PERIOD)
                        {
                            Some(p) => {
                                edit_line(idx, &|l| l.period = p);
                                true
                            }
                            None => false,
                        }
                    }),
                ));
            }
            col.into_element()
        })
    });

    let add_btn = button()
        .test_id(&format!("ind-{prefix}-add"))
        .variant(ButtonVariant::Outline)
        .size(UiSize::Sm)
        .w_full()
        .disabled(move || len.get() >= MAX_MA_LINES)
        .on_press(move |_: &LbPressEvent| {
            ctx.update(|cfg| {
                if let Some(lines) = ma_lines_mut(cfg, kind) {
                    if let Some(next) = next_ma_line(lines) {
                        lines.push(next);
                    }
                }
            });
            ctx.clear_drafts();
        })
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(4.0))
                .child(icon_plus(13.0))
                .child(text("添加条目").text_xs()),
        );

    view()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(section_heading("样式"))
        .child(styles)
        .child(separator().orientation(Axis::Horizontal))
        .child(section_heading("参数"))
        .child(params)
        .child(add_btn)
        .into_element()
}

fn slot_editor_styles(ctx: EditorCtx) -> AnyElement {
    let kind = ctx.kind;
    let state = ctx.state;
    let mut col = view().flex().flex_col().gap(px(8.0));
    for (slot, label) in kind.style_slots().iter().copied() {
        let read = move || -> IndicatorLineStyle {
            state
                .chart_display
                .with(|p| style_slot(&p.indicators, kind, slot))
                .unwrap_or_default()
        };
        let edit = move |f: &dyn Fn(&mut IndicatorLineStyle)| {
            ctx.update(|cfg| {
                if let Some(style) = style_slot_mut(cfg, kind, slot) {
                    f(style);
                }
            });
        };
        col = col.child(style_row(
            ctx,
            format!("ind-{}-{slot}", kind.as_str()),
            Rc::new(move || label.to_string()),
            Rc::new(move || read().enabled),
            Rc::new(move |v| edit(&|s| s.enabled = v)),
            Rc::new(move || read().color),
            Rc::new(move |hex: String| edit(&|s| s.color = hex.clone())),
            Rc::new(move || read().width_tenths),
            Rc::new(move |w| edit(&|s| s.width_tenths = w)),
            None,
        ));
    }
    col.into_element()
}

type ParamSpec = (
    &'static str,
    &'static str,
    Rc<dyn Fn(&ChartIndicatorsConfig) -> String>,
    Rc<dyn Fn(&mut ChartIndicatorsConfig, &str) -> bool>,
);

fn slot_editor_params(ctx: EditorCtx) -> AnyElement {
    let state = ctx.state;
    let specs: Vec<ParamSpec> = match ctx.kind {
        IndicatorKind::Boll => vec![
            (
                "计算周期",
                "ind-boll-period",
                Rc::new(|c| c.boll.clamped_period().to_string()),
                Rc::new(|c, raw| {
                    parse_period(raw, 2, 500)
                        .map(|p| c.boll.period = p)
                        .is_some()
                }),
            ),
            (
                "标准差倍数",
                "ind-boll-stddev",
                Rc::new(|c| format!("{:.1}", c.boll.std_dev())),
                Rc::new(|c, raw| {
                    parse_std_dev_tenths(raw)
                        .map(|v| c.boll.std_dev_tenths = v)
                        .is_some()
                }),
            ),
        ],
        IndicatorKind::Macd => vec![
            (
                "快线周期",
                "ind-macd-fast",
                Rc::new(|c| c.macd.clamped_periods().0.to_string()),
                Rc::new(|c, raw| {
                    parse_period(raw, 1, 500)
                        .map(|p| c.macd.fast_period = p)
                        .is_some()
                }),
            ),
            (
                "慢线周期",
                "ind-macd-slow",
                Rc::new(|c| c.macd.clamped_periods().1.to_string()),
                Rc::new(|c, raw| {
                    parse_period(raw, 1, 500)
                        .map(|p| c.macd.slow_period = p)
                        .is_some()
                }),
            ),
            (
                "信号周期",
                "ind-macd-signal",
                Rc::new(|c| c.macd.clamped_periods().2.to_string()),
                Rc::new(|c, raw| {
                    parse_period(raw, 1, 500)
                        .map(|p| c.macd.signal_period = p)
                        .is_some()
                }),
            ),
        ],
        IndicatorKind::Rsi => vec![
            (
                "计算周期",
                "ind-rsi-period",
                Rc::new(|c| c.rsi.clamped_period().to_string()),
                Rc::new(|c, raw| {
                    parse_period(raw, 2, 500)
                        .map(|p| c.rsi.period = p)
                        .is_some()
                }),
            ),
            (
                "超买线",
                "ind-rsi-overbought",
                Rc::new(|c| c.rsi.clamped_bounds().1.to_string()),
                Rc::new(|c, raw| match parse_period(raw, 2, 99) {
                    Some(v) if v as u8 > c.rsi.clamped_bounds().0 => {
                        c.rsi.overbought = v as u8;
                        true
                    }
                    _ => false,
                }),
            ),
            (
                "超卖线",
                "ind-rsi-oversold",
                Rc::new(|c| c.rsi.clamped_bounds().0.to_string()),
                Rc::new(|c, raw| match parse_period(raw, 1, 98) {
                    Some(v) if (v as u8) < c.rsi.clamped_bounds().1 => {
                        c.rsi.oversold = v as u8;
                        true
                    }
                    _ => false,
                }),
            ),
        ],
        IndicatorKind::Ma | IndicatorKind::Ema => Vec::new(),
    };

    let mut col = view().flex().flex_col().gap(px(6.0));
    for (label, test_id, read, write) in specs {
        let read_now: Rc<dyn Fn() -> String> =
            Rc::new(move || state.chart_display.with(|p| read(&p.indicators)));
        let apply: Rc<dyn Fn(&str) -> bool> = Rc::new(move |raw: &str| {
            let mut next = state.chart_display.with_untracked(|p| p.indicators.clone());
            if !write(&mut next, raw) {
                return false;
            }
            ctx.update(move |cfg| *cfg = next);
            true
        });
        col = col.child(param_input(
            ctx,
            label,
            test_id.to_string(),
            read_now,
            apply,
        ));
    }
    col.into_element()
}

fn indicator_editor(
    state: WorkspaceState,
    kind: IndicatorKind,
    editor: Signal<Option<IndicatorKind>>,
) -> impl IntoElement {
    let t = theme();
    let ctx = EditorCtx {
        state,
        kind,
        drafts: signal(BTreeMap::new()),
        color_open: signal(None),
    };

    let top_bar = view()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            button()
                .test_id("ind-config-back")
                .variant(ButtonVariant::Ghost)
                .size(UiSize::Sm)
                .accessibility_label("返回")
                .on_press(move |_: &LbPressEvent| editor.set(None))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(4.0))
                        .child(icon_chevron_left(14.0))
                        .child(
                            text(kind.label())
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                ),
        )
        .child(
            button()
                .test_id("ind-config-reset")
                .variant(ButtonVariant::Ghost)
                .size(UiSize::Sm)
                .icon_only(true)
                .accessibility_label("恢复默认")
                .on_press(move |_: &LbPressEvent| {
                    ctx.update(|cfg| reset_indicator(cfg, kind));
                    ctx.clear_drafts();
                })
                .child(icon_rotate_ccw(14.0)),
        );

    let body = match kind {
        IndicatorKind::Ma | IndicatorKind::Ema => ma_editor_sections(ctx),
        IndicatorKind::Boll | IndicatorKind::Macd | IndicatorKind::Rsi => view()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(section_heading("样式"))
            .child(slot_editor_styles(ctx))
            .child(separator().orientation(Axis::Horizontal))
            .child(section_heading("参数"))
            .child(slot_editor_params(ctx))
            .into_element(),
    };

    view()
        .test_id(&format!("ind-editor-{}", kind.as_str()))
        .flex()
        .flex_col()
        .w_full()
        .gap(px(12.0))
        .child(top_bar)
        .child(
            text(move || {
                state
                    .chart_display
                    .with(|p| indicator_summary(&p.indicators, kind))
            })
            .text_xs()
            .text_color(move || t.color(semantic::MUTED_FOREGROUND)),
        )
        .child(separator().orientation(Axis::Horizontal))
        .child(body)
}
